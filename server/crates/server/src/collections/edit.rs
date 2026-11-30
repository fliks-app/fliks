//! `PUT/DELETE /api/media/:id/collection` and `POST .../collection/reset`, and the book-only `/series`
//! aliases (`docs/spec/media-write.md`, `book-metadata.md` rule 26).
use super::write::{self, Pick};
use crate::{
    events::SseEvent,
    http::{
        AppError,
        auth::Authed,
        validate::{PathParams, ValidJson},
    },
    libraries::{Visibility, assert_media_accessible, visibility},
    media::{field_sources, service::body::Body},
    metadata::Res,
    state::AppState,
};
use axum::{Json, Router, extract::State, routing::post};
use fliks_domain::{
    acl::{Action, Subject},
    media::kind::MediaKind,
    metadata::{field::Field, limiter::Priority},
};
use serde_json::{Value, json};
use sqlx::PgConnection;

const GO: Priority = Priority::Interactive;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/media/{id}/collection",
            axum::routing::put(collection_put).delete(collection_delete),
        )
        .route("/api/media/{id}/collection/reset", post(collection_reset))
}

/// The media a collection edit targets, the kinds that have whole-work collections only.
pub(crate) struct Gate {
    media: i32,
    kind: MediaKind,
    vis: Visibility,
}

/// `books_only` is the `/series` alias: the released 400 for anything but a book.
pub(crate) async fn gate(
    st: &AppState,
    a: &Authed,
    id: Result<PathParams<i32>, AppError>,
    books_only: bool,
) -> Result<Gate, AppError> {
    a.require(Action::Update, Subject::Media)?;
    let PathParams(media) = id?;
    let vis = visibility(&st.db, a).await?;
    assert_media_accessible(&st.db, media, &vis).await?;
    let kind = sqlx::query_scalar!("SELECT type FROM media WHERE id = $1", media)
        .fetch_one(&st.db)
        .await?;
    let kind = MediaKind::parse(&kind);
    match kind {
        Some(MediaKind::Book) => {}
        Some(MediaKind::Movie | MediaKind::Series) if !books_only => {}
        _ if books_only => {
            return Err(AppError::bad_request(format!(
                "Media #{media} is not a book"
            )));
        }
        _ => {
            return Err(AppError::bad_request(format!(
                "Media #{media} has no collections"
            )));
        }
    }
    Ok(Gate {
        media,
        kind: kind.unwrap_or(MediaKind::Book),
        vis,
    })
}

/// `PUT /api/media/:id/collection`: the media's collection by hand, locked against a refresh.
#[utoipa::path(put, path = "/api/media/{id}/collection", responses((status = 200)))]
pub async fn collection_put(
    State(st): State<AppState>,
    a: Authed,
    id: Result<PathParams<i32>, AppError>,
    ValidJson(v): ValidJson<Value>,
) -> Res {
    let g = gate(&st, &a, id, false).await?;
    Ok(Json(json!({ "collection": put(&st, &g, v).await? })))
}

/// `DELETE /api/media/:id/collection`.
#[utoipa::path(delete, path = "/api/media/{id}/collection", responses((status = 200)))]
pub async fn collection_delete(
    State(st): State<AppState>,
    a: Authed,
    id: Result<PathParams<i32>, AppError>,
) -> Res {
    let g = gate(&st, &a, id, false).await?;
    Ok(Json(
        json!({ "collection": write_hand(&st, &g, None).await? }),
    ))
}

/// `POST /api/media/:id/collection/reset`: unlocks `collection` and reads the providers again.
#[utoipa::path(post, path = "/api/media/{id}/collection/reset", responses((status = 200)))]
pub async fn collection_reset(
    State(st): State<AppState>,
    a: Authed,
    id: Result<PathParams<i32>, AppError>,
) -> Res {
    let g = gate(&st, &a, id, false).await?;
    Ok(Json(json!({ "collection": reset(&st, &g).await? })))
}

/// The body of a `PUT` (`id`, `name`, `position`), written and answered as `{id, name, position, positionLabel}`.
pub(crate) async fn put(st: &AppState, g: &Gate, v: Value) -> Result<Option<Value>, AppError> {
    let b = Body::new(v, &["id", "name", "position"])?;
    let id = b.id("id")?.flatten();
    let name = b.str("name")?.flatten().map(|n| n.trim().to_owned());
    if id.is_none() && name.as_deref().is_none_or(str::is_empty)
        || name.as_deref().is_some_and(|n| n.chars().count() > 255)
    {
        return Err(AppError::bad_request(vec![
            "name must be between 1 and 255 characters".to_owned(),
        ]));
    }
    let at = b.str("position")?.flatten();
    if at.as_deref().is_some_and(|p| p.chars().count() > 100) {
        return Err(AppError::bad_request(vec![
            "position must be shorter than or equal to 100 characters".to_owned(),
        ]));
    }
    let pick = match (id, name.as_deref()) {
        (Some(id), _) => Pick::Id(id),
        (None, name) => Pick::Name(name.unwrap_or_default()),
    };
    write_hand(st, g, Some((pick, at.as_deref()))).await
}

pub(crate) async fn delete(st: &AppState, g: &Gate) -> Result<Option<Value>, AppError> {
    write_hand(st, g, None).await
}

/// Unlocks `collection`, then refreshes the media from its providers and files (a 503 when a provider is
/// unavailable, the lock then already gone).
pub(crate) async fn reset(st: &AppState, g: &Gate) -> Result<Option<Value>, AppError> {
    field_sources::unlock(&st.db, g.media, &[Field::Collection]).await?;
    match g.kind {
        MediaKind::Book => {
            crate::ingest::books::refresh_media(st, g.media, GO)
                .await
                .map_err(|e| match e.retry {
                    true => {
                        AppError::with_message(axum::http::StatusCode::SERVICE_UNAVAILABLE, e.cause)
                    }
                    false => AppError::internal_shown(e.cause),
                })?;
        }
        _ => {
            crate::media::service::refresh_metadata(st, g.media, false, GO).await?;
        }
    }
    Ok(current(&mut *st.db.acquire().await?, g.media).await?)
}

async fn current(c: &mut PgConnection, media: i32) -> sqlx::Result<Option<Value>> {
    Ok(sqlx::query_scalar!(
        r#"SELECT jsonb_build_object('id', c.id, 'name', c.name, 'position', e.position::float8,
                                     'positionLabel', e."positionLabel") AS "json: Value"
           FROM collection_entries e JOIN collections c ON c.id = e."collectionId"
           WHERE e."mediaId" = $1 AND e."itemId" IS NULL ORDER BY c.id LIMIT 1"#,
        media
    )
    .fetch_optional(c)
    .await?
    .flatten())
}

async fn write_hand(
    st: &AppState,
    g: &Gate,
    entry: Option<(Pick<'_>, Option<&str>)>,
) -> Result<Option<Value>, AppError> {
    let media = g.media;
    let mut tx = st.db.begin().await?;
    if matches!(entry, Some((Pick::Name(_), _))) {
        sqlx::query!("SELECT pg_advisory_xact_lock(hashtext('books:link'))")
            .execute(&mut *tx)
            .await?;
    }
    crate::media::service::orphans::hold(&mut tx).await?;
    let title = sqlx::query_scalar!("SELECT title FROM media WHERE id = $1 FOR UPDATE", media)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| crate::libraries::media_not_found(media))?;
    let label = if g.kind == MediaKind::Book {
        "Series"
    } else {
        "Collection"
    };
    if let Some((Pick::Id(id), _)) = &entry {
        let ok = sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM collection_entries e JOIN media m ON m.id = e."mediaId"
                              WHERE e."collectionId" = $1 AND e."itemId" IS NULL AND m.type = $5
                                AND media_visible(m."libraryId", m.type, m."ageRating", $2, $3, $4)) AS "ok!""#,
            id,
            &g.vis.libs,
            g.vis.max_age,
            g.vis.unrated,
            g.kind.as_str()
        )
        .fetch_one(&mut *tx)
        .await?;
        if !ok {
            return Err(AppError::not_found(format!("{label} #{id} not found")));
        }
    }
    let id = match &entry {
        Some((Pick::Id(id), _)) => Some(*id),
        _ => None,
    };
    if !write::hand(&mut tx, media, entry).await? {
        return Err(AppError::not_found(format!(
            "{label} #{} not found",
            id.unwrap_or_default()
        )));
    }
    field_sources::lock(&mut *tx, media, Field::Collection).await?;
    let collection = current(&mut tx, media).await?;
    tx.commit().await?;
    st.hub.emit_scoped(
        crate::events::Scope::Media(media),
        SseEvent::MetadataRefreshed {
            media_id: i64::from(media),
            title,
            manual: true,
        },
    );
    Ok(collection)
}
