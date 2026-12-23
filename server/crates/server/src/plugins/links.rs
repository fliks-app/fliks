//! `/api/me/plugin-links` (`plugins.md` rule 82): the viewer's consent to a plugin's per-user calls.
use super::install::ie;
use super::routes::Bail;
use crate::http::{auth::SessionAuthed, validate::PathParams};
use crate::state::AppState;
use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    response::IntoResponse,
    routing::{delete, get},
};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use utoipa::OpenApi;

#[derive(OpenApi)]
#[openapi(paths(list, link, unlink))]
pub struct Doc;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/me/plugin-links", get(list))
        .route("/api/me/plugin-links/{pluginId}", delete(unlink).post(link))
}

type Res<T> = Result<T, Bail>;

fn fail(e: sqlx::Error) -> Bail {
    crate::http::AppError::from(e).into_response().into()
}

fn row((plugin, at): (String, DateTime<Utc>)) -> Value {
    json!({"pluginId": plugin, "linkedAt": at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)})
}

#[utoipa::path(get, path = "/api/me/plugin-links", responses((status = 200)))]
pub async fn list(State(st): State<AppState>, SessionAuthed(a): SessionAuthed) -> Res<Json<Value>> {
    let rows: Vec<(String, DateTime<Utc>)> = sqlx::query_as(
        r#"SELECT "pluginId", "linkedAt" FROM plugin_user_links WHERE "userId" = $1 ORDER BY "pluginId""#,
    )
    .bind(a.user.id)
    .fetch_all(&st.db)
    .await
    .map_err(fail)?;
    Ok(Json(rows.into_iter().map(row).collect()))
}

/// Whether `c` is an `account.connections` entry whose route opens an `account-link` page of plugin `id`.
fn routes_to_account_link(manifest: &Value, id: &str, c: &Value) -> bool {
    let Some(page) = c["action"]["path"]
        .as_str()
        .filter(|_| c["slot"] == "account.connections" && c["action"]["kind"] == "route")
        .and_then(|p| {
            p.strip_prefix("/plugins/")?
                .strip_prefix(id)?
                .strip_prefix('/')
        })
    else {
        return false;
    };
    manifest["ui"]["configPages"]
        .as_array()
        .is_some_and(|pages| {
            pages
                .iter()
                .any(|p| p["kind"] == "account-link" && p["id"].as_str() == Some(page))
        })
}

/// The scopes whose calls read or write a linked user's data.
pub(super) const SCOPES: &[&str] = &[
    "watched:read",
    "watched:write",
    "ratings:read",
    "ratings:write",
    "playback:live",
    "watchlist:write",
];

/// A registered plugin with a card in Connected accounts and one of `SCOPES`.
async fn linkable(st: &AppState, id: &str) -> Res<()> {
    let registered = st.plugins.registry.get(id).ok_or_else(|| {
        ie(
            StatusCode::NOT_FOUND,
            "PLUGIN_NOT_FOUND",
            format!("plugin \"{id}\" is not installed"),
        )
        .into_response()
    })?;
    let manifest = &registered.manifest;
    let carded = manifest["ui"]["contributions"]
        .as_array()
        .is_some_and(|c| c.iter().any(|c| routes_to_account_link(manifest, id, c)));
    let scoped = super::packages::granted_scopes(&st.db, id)
        .await
        .map_err(fail)?
        .is_some_and(|s| s.iter().any(|s| SCOPES.contains(&s.as_str())));
    if carded && scoped {
        return Ok(());
    }
    Err(ie(
        StatusCode::BAD_REQUEST,
        "PLUGIN_NOT_LINKABLE",
        format!("plugin \"{id}\" has no connected account to link"),
    )
    .into_response()
    .into())
}

#[utoipa::path(post, path = "/api/me/plugin-links/{pluginId}", responses((status = 200)))]
pub async fn link(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    PathParams(id): PathParams<String>,
) -> Res<Json<Value>> {
    linkable(&st, &id).await?;
    let linked = sqlx::query_as(
        r#"INSERT INTO plugin_user_links ("pluginId", "userId") VALUES ($1, $2)
           ON CONFLICT ("pluginId", "userId") DO UPDATE SET "pluginId" = EXCLUDED."pluginId"
           RETURNING "pluginId", "linkedAt""#,
    )
    .bind(&id)
    .bind(a.user.id)
    .fetch_one(&st.db)
    .await
    .map_err(fail)?;
    Ok(Json(row(linked)))
}

#[utoipa::path(delete, path = "/api/me/plugin-links/{pluginId}", responses((status = 204)))]
pub async fn unlink(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    PathParams(id): PathParams<String>,
) -> Res<StatusCode> {
    sqlx::query(r#"DELETE FROM plugin_user_links WHERE "pluginId" = $1 AND "userId" = $2"#)
        .bind(&id)
        .bind(a.user.id)
        .execute(&st.db)
        .await
        .map_err(fail)?;
    Ok(StatusCode::NO_CONTENT)
}
