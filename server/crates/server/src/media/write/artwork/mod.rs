//! Image candidates, picking, upload and frame capture of every level (`docs/spec/media-write.md` rules 18-20).
pub(crate) mod auto;
mod candidates;
mod capture;
mod slot;

use self::{
    candidates::{Pick, bytes, current, language, list},
    slot::{Level, Slot, resolve},
};
use crate::{
    http::{
        AppError,
        auth::Authed,
        validate::{PathParams, ValidJson},
    },
    images::upload,
    media::{
        field_sources::{self, set_locked},
        service::body::Body,
    },
    state::AppState,
};
use axum::{
    Json, Router,
    extract::{Multipart, State, multipart::MultipartRejection},
    http::{
        StatusCode,
        header::{CACHE_CONTROL, CONTENT_TYPE},
    },
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use fliks_domain::acl::{Action, Subject};
use fliks_engine_core::api::JobPriority;
use serde_json::{Value, json};

type Ids = Result<PathParams<(i32, String)>, AppError>;

async fn slot_of(st: &AppState, a: &Authed, level: Level, ids: Ids) -> Result<Slot, AppError> {
    a.require(Action::Update, Subject::Media)?;
    let PathParams((id, name)) = ids?;
    resolve(st, a, level, id, &name).await
}

fn unavailable(e: String) -> AppError {
    tracing::warn!("image capture: {e}");
    AppError::with_message(StatusCode::SERVICE_UNAVAILABLE, e)
}

/// Stores `bytes` (or the source of a pick) on the slot's target, sets the column and locks it.
async fn save(st: &AppState, slot: &Slot, stored: Option<String>) -> Result<Json<Value>, AppError> {
    let url = stored.ok_or_else(|| {
        AppError::with_message(StatusCode::BAD_GATEWAY, "The image could not be stored")
    })?;
    let mut tx = st.db.begin().await?;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"UPDATE {} SET "{}" = $2 WHERE id = $1"#,
        slot.table, slot.column
    )))
    .bind(slot.id)
    .bind(&url)
    .execute(&mut *tx)
    .await?;
    match (slot.field, slot.owner, slot.media) {
        (Some(field), _, Some(media)) => field_sources::lock(&mut *tx, media, field).await?,
        (_, Some(owner), _) => set_locked(&mut *tx, owner, slot.id, &[slot.column], &[]).await?,
        _ => {}
    }
    tx.commit().await?;
    let url = st.image_keys.ring().await.wrap(&url);
    Ok(Json(json!({ "url": url, "locked": true })))
}

async fn candidates(
    st: &AppState,
    a: &Authed,
    level: Level,
    ids: Ids,
) -> Result<Json<Value>, AppError> {
    let slot = slot_of(st, a, level, ids).await?;
    let list = list(st, &slot).await?;
    let ring = st.image_keys.ring().await;
    Ok(Json(json!({
        "current": current(st, &slot).await?,
        "language": language(st, &slot).await?.iso1,
        "candidates": list.iter().map(|c| c.json(&slot, &ring)).collect::<Vec<_>>(),
    })))
}

async fn pick(
    st: &AppState,
    a: &Authed,
    level: Level,
    ids: Ids,
    v: Value,
) -> Result<Json<Value>, AppError> {
    let slot = slot_of(st, a, level, ids).await?;
    let b = Body::new(v, &["candidateId"])?;
    let id = b
        .str("candidateId")?
        .flatten()
        .ok_or_else(|| AppError::bad_request(vec!["candidateId should not be empty".to_owned()]))?;
    let cand = list(st, &slot)
        .await?
        .into_iter()
        .find(|c| c.id == id)
        .ok_or_else(|| AppError::bad_request("Unknown image candidate"))?;
    let stored = match &cand.pick {
        Pick::Url(u) => st.images.download_and_store(u, &slot.target).await,
        Pick::Sidecar(p) => st.images.store_from_disk(p, &slot.target).await,
        other => match bytes(st, other).await.map_err(unavailable)? {
            Some(b) => st.images.store_bytes(b, &slot.target).await,
            None => return Err(AppError::bad_request("The file has no such image")),
        },
    };
    save(st, &slot, stored).await
}

async fn upload_image(
    st: &AppState,
    a: &Authed,
    level: Level,
    ids: Ids,
    file: Result<Multipart, MultipartRejection>,
) -> Result<Json<Value>, AppError> {
    let slot = slot_of(st, a, level, ids).await?;
    let image = if slot.name == "logo" {
        upload::read_logo(file, "Image", None).await?
    } else {
        upload::read_image(file, "Image").await?
    };
    let stored = st.images.store_bytes(image, &slot.target).await;
    save(st, &slot, stored).await
}

async fn still(
    st: &AppState,
    a: &Authed,
    level: Level,
    ids: Ids,
    v: Value,
) -> Result<Json<Value>, AppError> {
    let slot = slot_of(st, a, level, ids).await?;
    let b = Body::new(v, &["atSeconds"])?;
    let at = b
        .num("atSeconds")?
        .flatten()
        .filter(|n| n.is_finite() && *n >= 0.0)
        .ok_or_else(|| {
            AppError::bad_request(vec![
                "atSeconds must be a number of seconds, 0 or more".to_owned(),
            ])
        })?;
    let file = slot
        .capture
        .ok_or_else(|| AppError::bad_request("This slot has no frame capture"))?;
    let frame = capture::frame(st, file, Some(at), JobPriority::High)
        .await
        .map_err(unavailable)?;
    let stored = st.images.store_bytes(frame, &slot.target).await;
    save(st, &slot, stored).await
}

async fn preview(
    st: &AppState,
    a: &Authed,
    level: Level,
    ids: Result<PathParams<(i32, String, String)>, AppError>,
) -> Result<Response, AppError> {
    a.require(Action::Update, Subject::Media)?;
    let PathParams((id, name, cand)) = ids?;
    let slot = resolve(st, a, level, id, &name).await?;
    let cand = list(st, &slot)
        .await?
        .into_iter()
        .find(|c| c.id == cand)
        .ok_or_else(|| AppError::not_found("Unknown image candidate"))?;
    let body = bytes(st, &cand.pick)
        .await
        .map_err(unavailable)?
        .ok_or_else(|| AppError::not_found("The candidate has no preview of its own"))?;
    let mime = image::guess_format(&body).map_or("image/jpeg", |f| f.to_mime_type());
    Ok((
        [(CONTENT_TYPE, mime), (CACHE_CONTROL, "private, max-age=60")],
        body,
    )
        .into_response())
}

/// One handler per level and route, each a thin call into the shared bodies above.
macro_rules! level {
    ($($level:expr, $cand:ident, $pick:ident, $up:ident, $prev:ident, $c:literal, $p:literal, $v:literal;)*) => {$(
        #[utoipa::path(get, path = $c, responses((status = 200)))]
        pub async fn $cand(State(st): State<AppState>, a: Authed, ids: Ids) -> Result<Json<Value>, AppError> {
            candidates(&st, &a, $level, ids).await
        }
        #[utoipa::path(put, path = $p, responses((status = 200)))]
        pub async fn $pick(State(st): State<AppState>, a: Authed, ids: Ids, ValidJson(v): ValidJson<Value>) -> Result<Json<Value>, AppError> {
            pick(&st, &a, $level, ids, v).await
        }
        #[utoipa::path(post, path = $p, responses((status = 200)))]
        pub async fn $up(State(st): State<AppState>, a: Authed, ids: Ids, file: Result<Multipart, MultipartRejection>) -> Result<Json<Value>, AppError> {
            upload_image(&st, &a, $level, ids, file).await
        }
        #[utoipa::path(get, path = $v, responses((status = 200)))]
        pub async fn $prev(State(st): State<AppState>, a: Authed, ids: Result<PathParams<(i32, String, String)>, AppError>) -> Result<Response, AppError> {
            preview(&st, &a, $level, ids).await
        }
    )*};
}

/// The frame capture of a movie's fanart and of an episode's still.
macro_rules! framed {
    ($($level:expr, $name:ident, $path:literal;)*) => {$(
        #[utoipa::path(post, path = $path, responses((status = 200)))]
        pub async fn $name(State(st): State<AppState>, a: Authed, ids: Ids, ValidJson(v): ValidJson<Value>) -> Result<Json<Value>, AppError> {
            still(&st, &a, $level, ids, v).await
        }
    )*};
}

level! {
    Level::Media, media_candidates, media_pick, media_upload, media_preview,
        "/api/media/{id}/images/{slot}/candidates", "/api/media/{id}/images/{slot}",
        "/api/media/{id}/images/{slot}/candidates/{candidateId}/preview";
    Level::Group, group_candidates, group_pick, group_upload, group_preview,
        "/api/item-groups/{id}/images/{slot}/candidates", "/api/item-groups/{id}/images/{slot}",
        "/api/item-groups/{id}/images/{slot}/candidates/{candidateId}/preview";
    Level::Item, item_candidates, item_pick, item_upload, item_preview,
        "/api/items/{id}/images/{slot}/candidates", "/api/items/{id}/images/{slot}",
        "/api/items/{id}/images/{slot}/candidates/{candidateId}/preview";
    Level::Person, person_candidates, person_pick, person_upload, person_preview,
        "/api/persons/{id}/images/{slot}/candidates", "/api/persons/{id}/images/{slot}",
        "/api/persons/{id}/images/{slot}/candidates/{candidateId}/preview";
}

framed! {
    Level::Media, media_still, "/api/media/{id}/images/{slot}/still";
    Level::Item, item_still, "/api/items/{id}/images/{slot}/still";
}

pub fn routes(r: Router<AppState>) -> Router<AppState> {
    r.route(
        "/api/media/{id}/images/{slot}/candidates",
        get(media_candidates),
    )
    .route(
        "/api/media/{id}/images/{slot}",
        put(media_pick)
            .post(media_upload)
            .layer(upload::body_limit()),
    )
    .route("/api/media/{id}/images/{slot}/still", post(media_still))
    .route(
        "/api/media/{id}/images/{slot}/candidates/{candidateId}/preview",
        get(media_preview),
    )
    .route(
        "/api/item-groups/{id}/images/{slot}/candidates",
        get(group_candidates),
    )
    .route(
        "/api/item-groups/{id}/images/{slot}",
        put(group_pick)
            .post(group_upload)
            .layer(upload::body_limit()),
    )
    .route(
        "/api/item-groups/{id}/images/{slot}/candidates/{candidateId}/preview",
        get(group_preview),
    )
    .route(
        "/api/items/{id}/images/{slot}/candidates",
        get(item_candidates),
    )
    .route(
        "/api/items/{id}/images/{slot}",
        put(item_pick).post(item_upload).layer(upload::body_limit()),
    )
    .route("/api/items/{id}/images/{slot}/still", post(item_still))
    .route(
        "/api/items/{id}/images/{slot}/candidates/{candidateId}/preview",
        get(item_preview),
    )
    .route(
        "/api/persons/{id}/images/{slot}/candidates",
        get(person_candidates),
    )
    .route(
        "/api/persons/{id}/images/{slot}",
        put(person_pick)
            .post(person_upload)
            .layer(upload::body_limit()),
    )
    .route(
        "/api/persons/{id}/images/{slot}/candidates/{candidateId}/preview",
        get(person_preview),
    )
}
