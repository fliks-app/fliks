//! The member's routes: received, open, dismiss (`shares.md`, "Members").
use super::{manage::shown, opened, summary};
use crate::{
    access::share::{self, Share},
    http::{AppError, auth::Authed, auth::SessionAuthed, validate::PathParams},
    libraries::visibility,
    social::likes::liked_keys,
    state::AppState,
};
use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    routing::{get, post},
};
use chrono::{DateTime, Utc};
use fliks_domain::js::iso;
use serde_json::{Value, json};
use utoipa::OpenApi;

#[derive(OpenApi)]
#[openapi(paths(received, open, dismiss))]
pub struct Doc;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/shares/received", get(received))
        .route("/api/shares/{id}/open", post(open))
        .route("/api/shares/{id}/dismiss", post(dismiss))
}

fn not_found() -> AppError {
    AppError::not_found("Share not found")
}

/// The share as the member `a` may open it now.
async fn open_to(
    st: &AppState,
    a: &Authed,
    id: i32,
    stamp: &str,
) -> Result<Option<Share>, AppError> {
    let Some(sid) = a.session else {
        return Ok(None);
    };
    Ok(share::load(&st.db, id, stamp, Some((a.user.id, sid))).await?)
}

#[utoipa::path(get, path = "/api/shares/received", responses((status = 200)))]
async fn received(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
) -> Result<Json<Vec<Value>>, AppError> {
    let rows: Vec<(i32, String, DateTime<Utc>)> = sqlx::query_as(
        r#"SELECT s.id, s.stamp, s."createdAt" FROM share_members sm JOIN shares s ON s.id = sm."shareId"
           WHERE sm."userId" = $1 AND sm."dismissedAt" IS NULL
           ORDER BY s."createdAt" DESC, s.id DESC"#,
    )
    .bind(a.user.id)
    .fetch_all(&st.db)
    .await?;
    let mine = visibility(&st.db, &a).await?;
    let mut out = Vec::with_capacity(rows.len());
    for (id, stamp, created_at) in rows {
        let Some(share) = open_to(&st, &a, id, &stamp).await? else {
            continue;
        };
        // The member's age limit on top of the owner's view.
        let visible = share.media_ids(&st.db).await?;
        let mut targets = shown(&st.db, &[id], &share.owner_visibility()).await?;
        targets.retain(|t| t.available && visible.contains(&t.target.media_id()));
        if targets.is_empty() {
            continue;
        }
        let library: Vec<i32> = sqlx::query_scalar(
            r#"SELECT id FROM media WHERE id = ANY($1)
                 AND media_visible("libraryId", type, "ageRating", $2, $3, $4)"#,
        )
        .bind(&visible)
        .bind(&mine.libs)
        .bind(mine.max_age)
        .bind(mine.unrated)
        .fetch_all(&st.db)
        .await?;
        let liked = liked_keys(&st.db, a.user.id, &visible).await?;
        let mut v = summary(&st, &share).await;
        v["id"] = json!(id);
        v["createdAt"] = json!(iso(created_at));
        v["targets"] = targets
            .iter()
            .map(|t| {
                let mut v = t.json();
                v["inLibrary"] = json!(library.contains(&t.target.media_id()));
                v["liked"] = json!(liked.contains(&t.target.like_key()));
                v
            })
            .collect();
        out.push(v);
    }
    Ok(Json(out))
}

#[utoipa::path(post, path = "/api/shares/{id}/open", responses((status = 200)))]
async fn open(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    PathParams(id): PathParams<i32>,
) -> Result<Json<Value>, AppError> {
    let stamp: Option<String> = sqlx::query_scalar("SELECT stamp FROM shares WHERE id = $1")
        .bind(id)
        .fetch_optional(&st.db)
        .await?;
    let stamp = stamp.ok_or_else(not_found)?;
    let share = open_to(&st, &a, id, &stamp).await?.ok_or_else(not_found)?;
    opened(&st, &share).await
}

#[utoipa::path(post, path = "/api/shares/{id}/dismiss", responses((status = 204)))]
async fn dismiss(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    PathParams(id): PathParams<i32>,
) -> Result<StatusCode, AppError> {
    let done = sqlx::query(
        r#"UPDATE share_members SET "dismissedAt" = now() WHERE "shareId" = $1 AND "userId" = $2"#,
    )
    .bind(id)
    .bind(a.user.id)
    .execute(&st.db)
    .await?;
    if done.rows_affected() == 0 {
        return Err(not_found());
    }
    Ok(StatusCode::NO_CONTENT)
}
