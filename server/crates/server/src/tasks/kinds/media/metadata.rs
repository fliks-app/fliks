//! Identify, per-media refresh and move: a user's unit actions on one media.
use crate::{
    media::{service::move_body, write},
    tasks::{
        kinds::{Dup, Duplicates, Exemption, Kind, Limit, Restart},
        model::{TaskRow, band},
    },
};
use futures_util::FutureExt;
use serde_json::Value;

fn media_key(prefix: &'static str) -> impl Fn(&Value) -> Option<String> {
    move |p| Some(format!("{prefix}:{}", p["mediaId"].as_i64()?))
}

fn identify_key(p: &Value) -> Option<String> {
    media_key("identify")(p)
}

fn refresh_key(p: &Value) -> Option<String> {
    media_key("refresh-metadata")(p)
}

fn move_key(p: &Value) -> Option<String> {
    media_key("move")(p)
}

fn episode_key(p: &Value) -> Option<String> {
    Some(format!("refresh-episode:{}", p["episodeId"].as_i64()?))
}

fn media_id(row: &TaskRow) -> i32 {
    row.media_id.unwrap_or_default()
}

/// The unit action: normal band, refused while the same one is active, exempt when a user asked.
fn unit(name: &'static str, label: &'static str) -> Kind {
    Kind {
        limit: Limit::Unlimited,
        priority: band::NORMAL,
        exemption: Exemption::WhenManual,
        dup: Duplicates {
            tick: Dup::Ignore,
            route: Dup::Refuse,
            running: Dup::Ignore,
        },
        ..Kind::server(name, "library", label)
    }
}

pub fn kinds() -> Vec<Kind> {
    vec![
        Kind {
            body: Some(|ctx| write::identify_body(ctx).boxed()),
            dedupe: identify_key,
            activity: Some(|r| Some(("Identify".into(), format!("Identify:{}", media_id(r))))),
            ..unit("Identify", "tasks.kind.Identify")
        },
        Kind {
            body: Some(|ctx| write::refresh_body(ctx).boxed()),
            dedupe: refresh_key,
            lane: |_, p| match p["bulk"].as_bool() {
                Some(true) => "refresh-bulk".to_owned(),
                _ => format!("refresh:{}", p["mediaId"].as_i64().unwrap_or_default()),
            },
            limit: Limit::One,
            activity: Some(|r| {
                Some({
                    (
                        "RefreshMetadata".into(),
                        format!("RefreshMetadata:{}", media_id(r)),
                    )
                })
            }),
            ..unit("RefreshMediaMetadata", "tasks.kind.RefreshMediaMetadata")
        },
        Kind {
            body: Some(|ctx| write::refresh_episode_body(ctx).boxed()),
            dedupe: episode_key,
            activity: Some(|r| {
                Some({
                    (
                        "RefreshEpisodeMetadata".into(),
                        format!(
                            "RefreshEpisodeMetadata:{}",
                            r.payload["episodeId"].as_i64().unwrap_or_default()
                        ),
                    )
                })
            }),
            ..unit(
                "RefreshEpisodeMetadata",
                "tasks.kind.RefreshEpisodeMetadata",
            )
        },
        Kind {
            body: Some(|ctx| move_body(ctx).boxed()),
            dedupe: move_key,
            activity: Some(|r| Some(("MediaMove".into(), format!("MediaMove:{}", media_id(r))))),
            // A hard stop mid-move would leave links the boot journal rollback alone undoes.
            stoppable: false,
            on_restart: Restart::Rollback,
            ..unit("MediaMove", "tasks.kind.MediaMove")
        },
    ]
}
