//! Importers: the watch-history and Seerr imports and the background passes the Arr imports leave behind.
use super::{Dup, Duplicates, Exemption, Kind, Restart};
use crate::{
    importers::{arr, lidarr, seerr},
    media_servers,
    tasks::{TaskError, model::band},
};
use futures_util::FutureExt;

fn import_kind(name: &'static str) -> Kind {
    Kind {
        priority: band::USER,
        exemption: Exemption::WhenManual,
        dup: Duplicates {
            tick: Dup::Ignore,
            route: Dup::Refuse,
            running: Dup::Refuse,
        },
        on_restart: Restart::Fail,
        ..Kind::server(name, "import", label(name))
    }
}

fn label(name: &str) -> &'static str {
    match name {
        "ImportWatchHistory" => "tasks.kind.ImportWatchHistory",
        "ImportSeerrRequests" => "tasks.kind.ImportSeerrRequests",
        "ImportLidarrFollowUp" => "tasks.kind.ImportLidarrFollowUp",
        _ => "tasks.kind.ImportSonarrFollowUp",
    }
}

pub fn kinds() -> Vec<Kind> {
    let watch_history = Kind {
        body: Some(|ctx| {
            async move {
                media_servers::run_watch_history(&ctx.st, &ctx.row.payload)
                    .await
                    .map_err(TaskError::Failed)
            }
            .boxed()
        }),
        lane: |k, p| {
            p["serverId"]
                .as_i64()
                .map_or_else(|| k.to_owned(), |i| format!("watch-history:{i}"))
        },
        dedupe: |p| p["serverId"].as_i64().map(|i| format!("watch-history:{i}")),
        legacy_producer: true,
        ..import_kind("ImportWatchHistory")
    };
    let seerr = Kind {
        body: Some(|ctx| {
            async move { seerr::run_task(&ctx.st).await.map_err(TaskError::Failed) }.boxed()
        }),
        dedupe: |_| Some("ImportSeerrRequests".to_owned()),
        legacy_producer: true,
        on_end: Some(seerr::ended),
        ..import_kind("ImportSeerrRequests")
    };
    let lidarr = Kind {
        body: Some(|ctx| {
            async move {
                lidarr::run_follow_up(&ctx.st, &ctx.row)
                    .await
                    .map_err(TaskError::Failed)
            }
            .boxed()
        }),
        ..import_kind("ImportLidarrFollowUp")
    };
    let sonarr = Kind {
        body: Some(|ctx| {
            async move {
                arr::run_follow_up(&ctx.st, &ctx.row.payload)
                    .await
                    .map_err(TaskError::Failed)
            }
            .boxed()
        }),
        ..import_kind("ImportSonarrFollowUp")
    };
    vec![watch_history, seerr, lidarr, sonarr]
}
