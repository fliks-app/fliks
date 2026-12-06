//! `/api/media` write routes and `DELETE /api/libraries/:id` (`docs/spec/media-write.md`).
pub(crate) mod artwork;
mod companions;
mod delete;
pub(crate) mod edit;
mod import;
mod metadata;
mod relocate;
mod tasks;
mod update;

pub use artwork::{
    __path_group_candidates, __path_group_pick, __path_group_preview, __path_group_upload,
    __path_item_candidates, __path_item_pick, __path_item_preview, __path_item_still,
    __path_item_upload, __path_media_candidates, __path_media_pick, __path_media_preview,
    __path_media_still, __path_media_upload, __path_person_candidates, __path_person_pick,
    __path_person_preview, __path_person_upload, group_candidates, group_pick, group_preview,
    group_upload, item_candidates, item_pick, item_preview, item_still, item_upload,
    media_candidates, media_pick, media_preview, media_still, media_upload, person_candidates,
    person_pick, person_preview, person_upload,
};
pub use companions::*;
pub use delete::*;
pub use edit::{
    __path_patch_edition_metadata, __path_patch_group_metadata, __path_patch_item_metadata,
    __path_patch_media_metadata, patch_edition_metadata, patch_group_metadata, patch_item_metadata,
    patch_media_metadata,
};
pub use import::*;
pub use metadata::*;
pub use relocate::*;
pub use tasks::*;
pub use update::*;

use super::hydrate;
use crate::{
    http::{
        AppError,
        auth::{Authed, Caller},
        validate::PathParams,
    },
    libraries::{assert_media_accessible, paths_visible, visibility},
    state::AppState,
};
use axum::{
    Router,
    routing::{delete as del, get, patch, post, put},
};
use fliks_domain::acl::{Action, Subject};
use serde_json::Value;
use sqlx::PgPool;

pub fn routes(r: Router<AppState>) -> Router<AppState> {
    artwork::routes(r)
        .route("/api/media", post(create))
        .route("/api/media/import/tmdb", post(import_tmdb))
        .route("/api/media/import", post(import_media))
        .route("/api/media/bulk", patch(bulk))
        .route("/api/media/seasons/{seasonId}", patch(patch_season))
        .route("/api/media/episodes/{episodeId}", patch(patch_episode))
        .route("/api/media/{id}", put(update).delete(remove))
        .route(
            "/api/media/{id}/items/monitored",
            patch(patch_items_monitored),
        )
        .route("/api/media/{id}/files/{fileId}", del(remove_file))
        .route("/api/media/{id}/library", patch(patch_library))
        .route("/api/media/{id}/move", post(move_media))
        .route("/api/media/{id}/profiles", patch(patch_profiles))
        .route("/api/media/{id}/grab-best", post(grab_best))
        .route("/api/media/{id}/identify", post(identify))
        .route("/api/media/{id}/music/candidates", get(album_candidates))
        .route("/api/media/{id}/refresh", post(refresh))
        .route(
            "/api/media/{id}/episodes/{episodeId}/refresh",
            post(refresh_episode),
        )
        .route("/api/media/{id}/rescan", post(rescan))
        .route("/api/media/{id}/metadata", patch(patch_media_metadata))
        .route(
            "/api/item-groups/{id}/metadata",
            patch(patch_group_metadata),
        )
        .route("/api/items/{id}/metadata", patch(patch_item_metadata))
        .route("/api/editions/{id}/metadata", patch(patch_edition_metadata))
        .route("/api/media/{id}/analyze", post(analyze))
        .route(
            "/api/media/{id}/files/{fileId}/companions",
            get(companions_list).delete(companions_delete),
        )
        .route(
            "/api/media/{id}/files/{fileId}/companions/download",
            get(companions_download),
        )
        .route(
            "/api/media/{id}/files/{fileId}/companions/edl",
            post(companions_edl),
        )
}

/// Guards before pipes: 403, then the id's 400, then the per-media gate's 404.
async fn gate(
    st: &AppState,
    a: &impl Caller,
    action: Action,
    id: Result<PathParams<i32>, AppError>,
) -> Result<i32, AppError> {
    a.require(action, Subject::Media)?;
    let PathParams(id) = id?;
    let vis = visibility(&st.db, a).await?;
    assert_media_accessible(&st.db, id, &vis).await?;
    Ok(id)
}

/// `ME` (rule 4): the eager relations only, relation ids `null` when unset.
pub async fn entity(db: &PgPool, id: i32, see_paths: bool) -> Result<Option<Value>, sqlx::Error> {
    let Some(mut v) = hydrate::items(db, &[id], see_paths).await?.pop() else {
        return Ok(None);
    };
    let meta = sqlx::query_scalar!(r#"SELECT media_details_json($1) AS "m: Value""#, id)
        .fetch_one(db)
        .await?;
    if let Some(o) = v.as_object_mut() {
        for k in ["files", "sizeOnDisk", "episodeStats"] {
            o.remove(k);
        }
        o.insert("metadata".into(), meta.unwrap_or(Value::Null));
    }
    Ok(Some(v))
}

pub async fn entity_or_404(st: &AppState, a: &impl Caller, id: i32) -> Result<Value, AppError> {
    entity(&st.db, id, paths_visible(a.perms()))
        .await?
        .ok_or_else(|| crate::libraries::media_not_found(id))
}

pub async fn detail_or_404(st: &AppState, a: &Authed, id: i32) -> Result<Value, AppError> {
    let acq = crate::acquisition::journal::status(&st.db, id).await?;
    hydrate::detail(&st.db, id, paths_visible(&a.perms), &acq)
        .await?
        .ok_or_else(|| crate::libraries::media_not_found(id))
}
