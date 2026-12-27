//! `/api/playlists/*` (`docs/spec/playlists.md`): playlists, items, members, saves, and the
//! auto-remove of watched items.
mod access;
mod items;
mod m3u;
mod routes;
pub(crate) mod smart;
mod view;

use crate::{
    events::{Hub, SseEvent},
    state::AppState,
};
use axum::{
    Router,
    extract::DefaultBodyLimit,
    routing::{delete, get, post, put},
};
use sqlx::PgPool;

pub use access::{Playlist, Role, assert_role};
pub use items::*;
pub use m3u::*;
pub use routes::*;
pub use view::visible_for_owner;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/playlists", get(routes::list).post(routes::create))
        .route("/api/playlists/preview", post(routes::preview))
        .route(
            "/api/playlists/import-m3u",
            post(m3u::import_m3u).layer(DefaultBodyLimit::max(2 * 1024 * 1024 + 64 * 1024)),
        )
        .route("/api/playlists/{id}/export.m3u", get(m3u::export_m3u))
        .route(
            "/api/playlists/{id}",
            get(routes::get_one)
                .patch(routes::update)
                .delete(routes::remove),
        )
        .route(
            "/api/playlists/{id}/items",
            get(items::items).post(items::add_item),
        )
        .route("/api/playlists/{id}/items/order", put(items::reorder))
        .route(
            "/api/playlists/{id}/items/by-media/{mediaId}",
            delete(items::remove_by_media),
        )
        .route(
            "/api/playlists/{id}/items/{itemId}",
            delete(items::remove_item),
        )
        .route(
            "/api/playlists/{id}/members",
            get(routes::members).post(routes::add_member),
        )
        .route(
            "/api/playlists/{id}/members/{userId}",
            delete(routes::remove_member),
        )
        .route(
            "/api/playlists/{id}/save",
            post(routes::save).delete(routes::unsave),
        )
}

/// Tells the owner's devices to refetch the playlist (`playlists.md` Events).
fn changed(hub: &Hub, owner: i32, playlist_id: i32) {
    hub.emit_to_user(owner, SseEvent::PlaylistChanged { playlist_id });
}

/// Drops the finished items from the user's own auto-remove playlists.
/// A failure is logged, never returned: it must not break recording the watch.
pub async fn remove_watched_from_auto_playlists(db: &PgPool, hub: &Hub, user: i32, items: &[i32]) {
    if items.is_empty() {
        return;
    }
    let touched = sqlx::query_scalar!(
        r#"WITH gone AS (
             DELETE FROM playlist_items
             WHERE "playlistId" IN (SELECT id FROM playlists WHERE "ownerId" = $1 AND "autoRemoveWatched")
               AND "itemId" = ANY($2)
             RETURNING "playlistId")
           SELECT DISTINCT "playlistId" AS "id!" FROM gone"#,
        user,
        items
    )
    .fetch_all(db)
    .await;
    match touched {
        Ok(ids) => ids.into_iter().for_each(|id| changed(hub, user, id)),
        Err(e) => tracing::warn!(user, error = %e, "playlist auto-remove failed"),
    }
}
