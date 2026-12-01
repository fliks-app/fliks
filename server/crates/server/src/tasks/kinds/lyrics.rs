//! One lyrics fetch per track (`docs/spec/music.md` rule 69).
use crate::{
    lyrics::providers,
    tasks::{
        TaskError,
        kinds::{Dup, Duplicates, Kind, Limit, Restart},
        model::band,
    },
};
use fliks_domain::metadata::limiter::Priority;
use futures_util::FutureExt;
use serde_json::Value;

fn track_key(p: &Value) -> Option<String> {
    Some(format!("lyrics:{}", p["trackId"].as_i64()?))
}

pub fn kinds() -> Vec<Kind> {
    vec![Kind {
        body: Some(|ctx| {
            async move {
                let track = ctx.row.payload["trackId"]
                    .as_i64()
                    .and_then(|i| i32::try_from(i).ok())
                    .ok_or_else(|| TaskError::Failed("lyrics.bad_track".into()))?;
                providers::fetch(&ctx.st, track, false, Priority::Background)
                    .await
                    .map(|()| None)
                    .map_err(TaskError::Failed)
            }
            .boxed()
        }),
        lane: |_, _| "lyrics".to_owned(),
        limit: Limit::N(2),
        dedupe: track_key,
        priority: band::BACKGROUND,
        dup: Duplicates {
            tick: Dup::Join,
            route: Dup::Join,
            running: Dup::Join,
        },
        on_restart: Restart::Resume,
        legacy_producer: false,
        internal: true,
        ..Kind::server("LyricsFetch", "library", "tasks.kind.LyricsFetch")
    }]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_fetch_is_keyed_by_its_track_in_the_lyrics_lane() {
        let k = &kinds()[0];
        assert_eq!((k.dedupe)(&json!({"trackId": 9})), Some("lyrics:9".into()));
        assert_eq!((k.lane)("LyricsFetch", &json!({})), "lyrics");
        assert_eq!(k.limit.cap(), 2);
    }
}
