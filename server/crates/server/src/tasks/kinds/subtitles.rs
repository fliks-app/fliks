//! Subtitle kinds: sync, OCR, transcription, SRT extraction (and translation, in its own function).
use super::{Dup, Duplicates, Exemption, Kind, Limit};
use crate::{
    subtitles::{ocr, sync, to_srt, transcribe},
    tasks::model::band,
};
use futures_util::FutureExt;
use serde_json::Value;

pub fn kinds() -> Vec<Kind> {
    [sync_ocr_kinds(), translate_kinds()].concat()
}

fn num(p: &Value, key: &str) -> i64 {
    p[key].as_i64().unwrap_or_default()
}

fn join_dups() -> Duplicates {
    Duplicates {
        tick: Dup::Join,
        route: Dup::Join,
        running: Dup::Join,
    }
}

fn keep_old(old: &Value, _: &Value) -> Value {
    old.clone()
}

/// Sync, OCR, transcription and SRT extraction: server bodies that own their engine job; a stop drops the wait, which cancels it.
pub fn sync_ocr_kinds() -> Vec<Kind> {
    let sync = Kind {
        body: Some(|ctx| sync::body(ctx).boxed()),
        lane: |_, _| "subtitle-sync".to_owned(),
        limit: Limit::N(2),
        urgency_slots: true,
        dedupe: |p| Some(sync::dedupe_key(num(p, "subtitleId") as i32)),
        priority: band::USER,
        interruptible: true,
        exemption: Exemption::WhenManual,
        dup: join_dups(),
        merge: keep_old,
        activity: Some(|r| {
            Some({
                (
                    "SubtitleSync".to_owned(),
                    format!("SubtitleSync:{}", num(&r.payload, "subtitleId")),
                )
            })
        }),
        retry_delays: &[10, 60],
        ..Kind::server("SubtitleSync", "subtitles")
    };
    let ocr = Kind {
        body: Some(|ctx| ocr::body(ctx).boxed()),
        lane: |_, _| "subtitle-ocr".to_owned(),
        limit: Limit::Unlimited,
        dedupe: |p| Some(format!("ocr:{}:{}", num(p, "fileId"), num(p, "stream"))),
        priority: band::USER,
        interruptible: true,
        exemption: Exemption::WhenManual,
        dup: join_dups(),
        merge: keep_old,
        activity: Some(|r| {
            Some({
                (
                    "SubtitleOcr".to_owned(),
                    format!("SubtitleOcr:{}", num(&r.payload, "placeholder")),
                )
            })
        }),
        retry_delays: &[10, 60],
        on_end: Some(|st, ended| ocr::ended(st, ended).boxed()),
        ..Kind::server("SubtitleOcr", "subtitles")
    };
    let transcribe = Kind {
        body: Some(|ctx| transcribe::body(ctx).boxed()),
        lane: |_, _| "subtitle-transcribe".to_owned(),
        limit: Limit::Unlimited,
        dedupe: |p| {
            Some(format!(
                "transcribe:{}:{}",
                num(p, "fileId"),
                num(p, "audioIndex")
            ))
        },
        priority: band::USER,
        interruptible: true,
        exemption: Exemption::WhenManual,
        dup: join_dups(),
        merge: keep_old,
        activity: Some(|r| {
            Some({
                (
                    "SubtitleTranscribe".to_owned(),
                    format!("SubtitleTranscribe:{}", num(&r.payload, "placeholder")),
                )
            })
        }),
        ..Kind::server("SubtitleTranscribe", "subtitles")
    };
    let to_srt = Kind {
        body: Some(|ctx| to_srt::body(ctx).boxed()),
        lane: |_, _| "subtitle-to-srt".to_owned(),
        limit: Limit::Unlimited,
        dedupe: |p| Some(format!("to-srt:{}:{}", num(p, "fileId"), num(p, "stream"))),
        priority: band::USER,
        interruptible: true,
        exemption: Exemption::WhenManual,
        dup: join_dups(),
        merge: keep_old,
        activity: Some(|r| {
            Some((
                to_srt::KIND.to_owned(),
                format!("{}:{}", to_srt::KIND, num(&r.payload, "placeholder")),
            ))
        }),
        ..Kind::server(to_srt::KIND, "subtitles")
    };
    vec![sync, ocr, transcribe, to_srt]
}

pub fn translate_kinds() -> Vec<Kind> {
    use super::{Dup, Duplicates, Exemption, Limit, Restart};
    use crate::{subtitles::translate, tasks::model::band};
    use futures_util::FutureExt;
    vec![Kind {
        body: Some(|ctx| translate::body(ctx).boxed()),
        lane: |_, _| "subtitle-translate".to_owned(),
        // The concurrency setting is read inside the body (`translate::Gate`): a lane limit is static.
        limit: Limit::Unlimited,
        dedupe: translate::dedupe_key,
        priority: band::USER,
        interruptible: true,
        exemption: Exemption::WhenManual,
        dup: Duplicates {
            tick: Dup::Join,
            route: Dup::Refuse,
            running: Dup::Join,
        },
        on_restart: Restart::Resume,
        ..Kind::server(translate::KIND, "subtitles")
    }]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keys_and_lanes_follow_the_work() {
        let by = |name: &str| {
            sync_ocr_kinds()
                .into_iter()
                .find(|k| k.name == name)
                .unwrap()
        };
        let (s, o, t) = (
            by("SubtitleSync"),
            by("SubtitleOcr"),
            by("SubtitleTranscribe"),
        );
        assert_eq!(
            (s.dedupe)(&json!({"subtitleId": 7})).as_deref(),
            Some("sync:7")
        );
        assert_eq!(
            (o.dedupe)(&json!({"fileId": 3, "stream": 2})).as_deref(),
            Some("ocr:3:2")
        );
        assert_eq!(
            (t.dedupe)(&json!({"fileId": 3, "audioIndex": 1})).as_deref(),
            Some("transcribe:3:1")
        );
        assert_eq!((s.lane)("SubtitleSync", &json!({})), "subtitle-sync");
        assert_eq!(s.limit.cap(), 2);
        assert_eq!((o.lane)("SubtitleOcr", &json!({})), "subtitle-ocr");
        assert_eq!(
            (t.lane)("SubtitleTranscribe", &json!({})),
            "subtitle-transcribe"
        );
    }
}
