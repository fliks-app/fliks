//! `/api/tasks*` (`docs/spec/tasks.md`, Routes).
use super::{
    control::{self, ControlError},
    kinds, pause, schedules,
    store::{self, Filter, View},
    view,
};
use crate::{
    http::{AppError, auth::Authed, validate::int_query},
    state::AppState,
};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{delete, get, post, put},
};
use chrono::{DateTime, Utc};
use fliks_domain::{
    acl::{Action, Subject},
    js::iso,
};
use serde_json::{Map, Value, json};
use std::collections::HashMap;

#[derive(utoipa::OpenApi)]
#[openapi(paths(
    list,
    summary,
    detail,
    children,
    stop,
    pause_task,
    resume_task,
    prioritize,
    retry,
    interrupt,
    pause_all,
    resume_all,
    clear_history,
    schedules::list_schedules,
    schedules::list_on_demand,
    schedules::run_schedule,
    schedules::run_on_demand,
    schedules::set_schedule
))]
pub struct Doc;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/tasks", get(list))
        .route("/api/tasks/summary", get(summary))
        .route("/api/tasks/pause", post(pause_all))
        .route("/api/tasks/resume", post(resume_all))
        .route("/api/tasks/history", delete(clear_history))
        .route("/api/tasks/schedules", get(schedules::list_schedules))
        .route("/api/tasks/schedules/{name}", put(schedules::set_schedule))
        .route(
            "/api/tasks/schedules/{name}/run",
            post(schedules::run_schedule),
        )
        .route("/api/tasks/on-demand", get(schedules::list_on_demand))
        .route(
            "/api/tasks/on-demand/{name}/run",
            post(schedules::run_on_demand),
        )
        .route("/api/tasks/{id}", get(detail))
        .route("/api/tasks/{id}/children", get(children))
        .route("/api/tasks/{id}/stop", post(stop))
        .route("/api/tasks/{id}/pause", post(pause_task))
        .route("/api/tasks/{id}/resume", post(resume_task))
        .route("/api/tasks/{id}/prioritize", post(prioritize))
        .route("/api/tasks/{id}/retry", post(retry))
        .route("/api/tasks/{id}/interrupt", post(interrupt))
}

const STATES: [&str; 7] = [
    "queued",
    "running",
    "paused",
    "done",
    "failed",
    "cancelled",
    "skipped",
];
const ORIGINS: [&str; 8] = [
    "scheduled",
    "manual",
    "download",
    "library",
    "playback",
    "boot",
    "system",
    "watch",
];

fn db(e: sqlx::Error) -> AppError {
    AppError::internal(e.to_string())
}

fn not_found(id: i64) -> AppError {
    AppError::not_found(format!("Task #{id} not found"))
}

fn control_error(id: i64, e: ControlError) -> AppError {
    match e {
        ControlError::NotFound => not_found(id),
        ControlError::Conflict(reason) => AppError::conflict(reason),
        ControlError::Db(e) => db(e),
    }
}

fn read(a: &Authed) -> Result<(), AppError> {
    a.require(Action::Read, Subject::Settings)
}

fn manage(a: &Authed) -> Result<(), AppError> {
    a.require(Action::Manage, Subject::Settings)
}

/// `page` and `limit` as `/api/commands`: default 25, at most 100.
fn paging(q: &HashMap<String, String>) -> Result<(i64, i64), AppError> {
    let page = int_query(q.get("page"))?
        .filter(|p| *p != 0)
        .map_or(1, |p| p.max(1));
    let limit = int_query(q.get("limit"))?
        .filter(|l| *l != 0)
        .map_or(25, |l| l.clamp(1, 100));
    Ok((limit, (page - 1).saturating_mul(limit)))
}

fn one_of(
    q: &HashMap<String, String>,
    key: &str,
    allowed: &[&str],
) -> Result<Option<String>, AppError> {
    match q.get(key).filter(|v| !v.is_empty()) {
        None => Ok(None),
        Some(v) if allowed.contains(&v.as_str()) => Ok(Some(v.clone())),
        Some(v) => Err(AppError::bad_request(format!("Invalid {key}: {v}"))),
    }
}

fn kinds_of(category: &str) -> Vec<String> {
    kinds::all()
        .iter()
        .filter(|k| k.category == category)
        .map(|k| k.name.to_owned())
        .collect()
}

fn filter(q: &HashMap<String, String>) -> Result<Filter, AppError> {
    let category = q
        .get("category")
        .map(String::as_str)
        .filter(|c| !c.is_empty());
    let media_id = int_query(q.get("mediaId"))?
        .map(i32::try_from)
        .transpose()
        .map_err(|_| AppError::bad_request("Invalid mediaId"))?;
    Ok(Filter {
        kinds: category.map(kinds_of),
        other: category == Some("other"),
        excluded: q
            .get("exclude")
            .map(String::as_str)
            .filter(|c| !c.is_empty())
            .map(kinds_of),
        state: one_of(q, "state", &STATES)?,
        origin: one_of(q, "origin", &ORIGINS)?,
        q: q.get("q").filter(|v| !v.is_empty()).cloned(),
        media_id,
        scheduled_successes: q.get("scheduled").is_some_and(|v| v == "true"),
    })
}

#[utoipa::path(get, path = "/api/tasks", responses((status = 200)))]
pub async fn list(
    State(st): State<AppState>,
    a: Authed,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    read(&a)?;
    let view_kind = match q.get("view").map(String::as_str) {
        None | Some("live") => View::Live,
        Some("flat") => View::Flat,
        Some("history") => View::History,
        Some(v) => return Err(AppError::bad_request(format!("Invalid view: {v}"))),
    };
    let f = filter(&q)?;
    let (limit, offset) = paging(&q)?;
    let (rows, total) = store::list(&st.db, view_kind, &f, limit, offset)
        .await
        .map_err(db)?;
    let mut counts = Map::new();
    let per_kind = store::kind_counts(&st.db, view_kind, f.scheduled_successes)
        .await
        .map_err(db)?;
    for (kind, n) in per_kind {
        let slot = counts
            .entry(view::category(&kind).to_owned())
            .or_insert(json!(0));
        *slot = json!(slot.as_i64().unwrap_or(0) + n);
    }
    let data = view::rows(&st, &rows, view_kind == View::Live)
        .await
        .map_err(db)?;
    let paused = view::paused(&st).await.map_err(db)?;
    Ok(Json(
        json!({ "data": data, "total": total, "counts": counts, "paused": paused }),
    ))
}

#[utoipa::path(get, path = "/api/tasks/{id}", responses((status = 200), (status = 404)))]
pub async fn detail(
    State(st): State<AppState>,
    a: Authed,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    read(&a)?;
    let row = store::get(&st.db, id)
        .await
        .map_err(db)?
        .ok_or_else(|| not_found(id))?;
    let mut out = view::rows(&st, &[row], true).await.map_err(db)?.remove(0);
    let ancestors = store::ancestors(&st.db, id).await.map_err(db)?;
    out["ancestors"] = json!(ancestors);
    Ok(Json(out))
}

#[utoipa::path(get, path = "/api/tasks/{id}/children", responses((status = 200), (status = 404)))]
pub async fn children(
    State(st): State<AppState>,
    a: Authed,
    Path(id): Path<i64>,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    read(&a)?;
    store::get(&st.db, id)
        .await
        .map_err(db)?
        .ok_or_else(|| not_found(id))?;
    let (limit, offset) = paging(&q)?;
    let (rows, total) = store::children(&st.db, id, limit, offset)
        .await
        .map_err(db)?;
    let data = view::rows(&st, &rows, false).await.map_err(db)?;
    Ok(Json(json!({ "data": data, "total": total })))
}

#[utoipa::path(get, path = "/api/tasks/summary", responses((status = 200)))]
pub async fn summary(
    State(st): State<AppState>,
    a: Authed,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    read(&a)?;
    let since = match q.get("since").filter(|s| !s.is_empty()) {
        Some(s) => DateTime::parse_from_rfc3339(s)
            .map_err(|_| AppError::bad_request("Invalid since"))?
            .with_timezone(&Utc),
        None => DateTime::UNIX_EPOCH,
    };
    let failures = store::failures_since(&st.db, since).await.map_err(db)?;
    let status = pause::status(&st.db).await.map_err(db)?;
    let waiting: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM tasks WHERE "parentId" IS NULL AND "originKind" = 'download'
             AND kind IN ('Import', 'VolumeImport') AND state IN ('queued', 'paused')"#,
    )
    .fetch_one(&st.db)
    .await
    .map_err(db)?;
    Ok(Json(json!({
        "playbacks": st.presence.size(),
        "downloadsAwaitingImport": waiting,
        "failuresSince": failures,
        "paused": { "active": status.active, "since": status.since.map(iso), "until": status.until.map(iso) },
    })))
}

#[utoipa::path(post, path = "/api/tasks/{id}/stop", responses((status = 204), (status = 404), (status = 409)))]
pub async fn stop(
    State(st): State<AppState>,
    a: Authed,
    Path(id): Path<i64>,
) -> Result<StatusCode, AppError> {
    manage(&a)?;
    control::stop(&st, id, Some(a.user.id))
        .await
        .map_err(|e| control_error(id, e))?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(post, path = "/api/tasks/{id}/pause", responses((status = 204), (status = 404), (status = 409)))]
pub async fn pause_task(
    State(st): State<AppState>,
    a: Authed,
    Path(id): Path<i64>,
) -> Result<StatusCode, AppError> {
    manage(&a)?;
    control::pause(&st, id)
        .await
        .map_err(|e| control_error(id, e))?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(post, path = "/api/tasks/{id}/resume", responses((status = 204), (status = 404), (status = 409)))]
pub async fn resume_task(
    State(st): State<AppState>,
    a: Authed,
    Path(id): Path<i64>,
) -> Result<StatusCode, AppError> {
    manage(&a)?;
    control::resume(&st, id)
        .await
        .map_err(|e| control_error(id, e))?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(post, path = "/api/tasks/{id}/prioritize", responses((status = 204), (status = 404), (status = 409)))]
pub async fn prioritize(
    State(st): State<AppState>,
    a: Authed,
    Path(id): Path<i64>,
) -> Result<StatusCode, AppError> {
    manage(&a)?;
    control::prioritize(&st, id)
        .await
        .map_err(|e| control_error(id, e))?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(post, path = "/api/tasks/{id}/retry", responses((status = 204), (status = 404), (status = 409)))]
pub async fn retry(
    State(st): State<AppState>,
    a: Authed,
    Path(id): Path<i64>,
) -> Result<StatusCode, AppError> {
    manage(&a)?;
    control::retry(&st, id, Some(a.user.id))
        .await
        .map_err(|e| control_error(id, e))?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(post, path = "/api/tasks/{id}/interrupt", responses((status = 204), (status = 404), (status = 409)))]
pub async fn interrupt(
    State(st): State<AppState>,
    a: Authed,
    Path(id): Path<i64>,
) -> Result<StatusCode, AppError> {
    manage(&a)?;
    control::interrupt(&st, id)
        .await
        .map_err(|e| control_error(id, e))?;
    Ok(StatusCode::NO_CONTENT)
}

/// The body is optional: no body pauses until resumed.
#[utoipa::path(post, path = "/api/tasks/pause", responses((status = 200), (status = 400)))]
pub async fn pause_all(
    State(st): State<AppState>,
    a: Authed,
    body: Bytes,
) -> Result<Json<Value>, AppError> {
    manage(&a)?;
    let until = if body.iter().all(u8::is_ascii_whitespace) {
        None
    } else {
        let v: Value = serde_json::from_slice(&body)
            .map_err(|_| AppError::bad_request("Invalid JSON body"))?;
        match v.get("until") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(
                DateTime::parse_from_rfc3339(s)
                    .map_err(|_| AppError::bad_request("Invalid until"))?
                    .with_timezone(&Utc),
            ),
            Some(_) => return Err(AppError::bad_request("Invalid until")),
        }
    };
    if until.is_some_and(|u| u <= Utc::now()) {
        return Err(AppError::bad_request("until must be in the future"));
    }
    let status = pause::set(&st, until)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;
    Ok(Json(
        json!({ "active": status.active, "until": status.until.map(iso) }),
    ))
}

#[utoipa::path(post, path = "/api/tasks/resume", responses((status = 200)))]
pub async fn resume_all(State(st): State<AppState>, a: Authed) -> Result<Json<Value>, AppError> {
    manage(&a)?;
    pause::clear(&st)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;
    Ok(Json(json!({ "active": false, "until": null })))
}

#[utoipa::path(delete, path = "/api/tasks/history", responses((status = 200)))]
pub async fn clear_history(State(st): State<AppState>, a: Authed) -> Result<Json<Value>, AppError> {
    manage(&a)?;
    let deleted = store::clear_history(&st.db, None).await.map_err(db)?;
    st.tasks.changed(&st.hub);
    Ok(Json(json!({ "deleted": deleted })))
}
