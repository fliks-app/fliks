//! Book kinds: the m4b merge of a media's parts and the pass over the books no merge stamped yet.
use super::{Dup, Duplicates, Kind, Restart};
use crate::{
    ingest::books::{self, merge},
    tasks::model::band,
};
use futures_util::FutureExt;
use serde_json::Value;

fn merge_key(p: &Value) -> Option<String> {
    Some(format!("merge:{}", p["mediaId"].as_i64()?))
}

fn drain_key(_: &Value) -> Option<String> {
    Some("drain".to_owned())
}

pub fn kinds() -> Vec<Kind> {
    vec![
        // A settle during the run reruns it; a queued one joins and moves its quiet period.
        Kind {
            body: Some(|ctx| merge::body(ctx).boxed()),
            lane: |_, _| "book-merge".to_owned(),
            dedupe: merge_key,
            priority: band::PROGRAMME,
            rearms: true,
            interruptible: false,
            dup: Duplicates {
                tick: Dup::Join,
                route: Dup::Join,
                running: Dup::Rerun,
            },
            // Five automatic retries; a failure the parts explain ends the task done.
            retry_delays: &[60, 120, 240, 480, 960],
            on_restart: Restart::Resume,
            legacy_producer: false,
            ..Kind::server("BookMerge", "library", "tasks.kind.BookMerge")
        },
        // One global pass; an outage retries every 5 minutes for a day.
        Kind {
            body: Some(|ctx| books::drain_body(ctx).boxed()),
            lane: |_, _| "book-drain".to_owned(),
            dedupe: drain_key,
            priority: band::PROGRAMME,
            dup: Duplicates {
                tick: Dup::Join,
                route: Dup::Join,
                running: Dup::Rerun,
            },
            retry_delays: &[300; 288],
            on_restart: Restart::Resume,
            legacy_producer: false,
            internal: true,
            ..Kind::server("BookDrain", "library", "tasks.kind.BookDrain")
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn merge_and_drain_keys_and_lanes() {
        let all = kinds();
        let m = &all[0];
        assert_eq!(
            (m.dedupe)(&json!({"mediaId": 7})).as_deref(),
            Some("merge:7")
        );
        assert_eq!((m.lane)(m.name, &json!({})), "book-merge");
        let d = &all[1];
        assert_eq!((d.dedupe)(&json!({})).as_deref(), Some("drain"));
        assert_eq!(d.retry_delays.len(), 288);
    }
}
