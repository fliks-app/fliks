//! Comic kinds: the pass that reads the issue covers (`comics.md` rule 46).
use super::{Dup, Duplicates, Kind, Restart};
use crate::{ingest::comics, tasks::model::band};
use futures_util::FutureExt;
use serde_json::Value;

fn covers_key(_: &Value) -> Option<String> {
    Some("covers".to_owned())
}

pub fn kinds() -> Vec<Kind> {
    vec![Kind {
        body: Some(|ctx| comics::covers_body(ctx).boxed()),
        lane: |_, _| "comic-covers".to_owned(),
        dedupe: covers_key,
        priority: band::PROGRAMME,
        dup: Duplicates {
            tick: Dup::Join,
            route: Dup::Join,
            running: Dup::Rerun,
        },
        on_restart: Restart::Resume,
        internal: true,
        ..Kind::server("ComicCovers", "library")
    }]
}
