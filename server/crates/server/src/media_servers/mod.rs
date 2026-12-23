//! Emby, Jellyfin and Plex media servers (`docs/spec/media-servers.md`).
mod db;
mod dispatch;
mod emby;
mod import;
mod plex;
mod routes;

use crate::state::AppState;
use axum::{Router, routing::get, routing::post};
use utoipa::OpenApi;

pub use dispatch::{dispatch, dispatch_detached};
pub(crate) use routes::run_watch_history;

const EMBY: &str = "emby";
const JELLYFIN: &str = "jellyfin";
const PLEX: &str = "plex";
/// `(type, label)` of the types with a provider; `local` has none.
const PROVIDERS: [(&str, &str); 3] = [(EMBY, "Emby"), (JELLYFIN, "Jellyfin"), (PLEX, "Plex")];
/// Every provider refreshes its whole library, so each supports every event.
const EVENTS: [&str; 7] = [
    "download.complete",
    "subtitle.downloaded",
    "subtitle.upgraded",
    "subtitle.synced",
    "file.deleted",
    "media.deleted",
    "library.rescan",
];

fn has_provider(kind: &str) -> bool {
    PROVIDERS.iter().any(|(t, _)| *t == kind)
}

/// The routes of this domain, merged into the API document by `app::openapi`.
#[derive(OpenApi)]
#[openapi(paths(
    routes::types,
    routes::create,
    routes::list,
    routes::get_one,
    routes::update,
    routes::remove,
    routes::test,
    routes::import_watch_history
))]
pub struct Doc;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/media-servers/types", get(routes::types))
        .route("/api/media-servers", get(routes::list).post(routes::create))
        .route(
            "/api/media-servers/{id}",
            get(routes::get_one)
                .put(routes::update)
                .delete(routes::remove),
        )
        .route("/api/media-servers/{id}/test", post(routes::test))
        .route(
            "/api/media-servers/{id}/import-watch-history",
            post(routes::import_watch_history),
        )
}
