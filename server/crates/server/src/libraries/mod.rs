//! `/api/libraries/*` (`docs/spec/libraries.md`): library CRUD, per-user access and the library ACL helpers.
pub mod acl;
mod db;
pub mod folders;
pub mod order;
pub(crate) mod path;
mod routes;
pub mod watch;

use crate::state::AppState;
use axum::{
    Router,
    routing::{get, patch, post},
};

pub use acl::{
    Visibility, accessible_library_ids, assert_file_accessible, assert_media_accessible,
    assert_media_visible, key_scope, library_ids_of, media_not_found, parts, visibility,
    visibility_of,
};
pub use db::{Folder, default_quality_profile, metadata_profile, paths_visible};
pub use folders::assert_in_library as assert_folder_in_library;
pub use path::{disk, sanitize as sanitize_path, warn_overlapping_folders};
pub use routes::*;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/libraries", get(routes::list).post(routes::create))
        .route("/api/libraries/mine", get(routes::mine))
        .route(
            "/api/libraries/{id}",
            get(routes::get_one)
                .patch(routes::update)
                .delete(crate::media::remove_library),
        )
        .route("/api/libraries/{id}/folders", post(folders::add))
        .route(
            "/api/libraries/{id}/folders/{folderId}",
            patch(folders::patch).delete(folders::remove),
        )
        .route("/api/libraries/{id}/watch", get(watch::watch_status))
        .route(
            "/api/libraries/{id}/watch/confirm",
            post(watch::watch_confirm),
        )
        .route(
            "/api/libraries/{id}/access",
            get(routes::access_get).put(routes::access_put),
        )
}
