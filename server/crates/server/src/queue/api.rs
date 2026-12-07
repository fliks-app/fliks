//! `/api/optimize/*`: queueing, job list and controls, worker tokens and the global settings.
use super::{enqueue, legacy, node, settings, store, tokens};
use crate::{
    http::{
        AppError,
        auth::Authed,
        json::iso_ms,
        validate::{PathParams, ValidJson},
    },
    state::AppState,
};
use axum::{
    Json, Router,
    extract::{Query, State},
    http::StatusCode,
    routing::{delete, get, post},
};
use chrono::{DateTime, Utc};
use fliks_domain::acl::{Action, Subject};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};

pub fn router() -> Router<AppState> {
    super::worker_router()
        .merge(super::control::router())
        .route("/api/optimize/jobs", get(list_jobs).post(enqueue))
        .route("/api/optimize/verify", post(verify))
        .route("/api/optimize/jobs/{id}", get(job_detail))
        .route("/api/optimize/jobs/{id}/retry", post(retry))
        .route("/api/optimize/jobs/{id}/cancel", post(cancel))
        .route("/api/optimize/encodes", get(list_encodes))
        .route("/api/optimize/encodes/{id}", get(encode_detail))
        .route("/api/optimize/encodes/{id}/restore", post(restore_encode))
        .route(
            "/api/optimize/settings",
            get(get_settings).put(put_settings),
        )
        .route("/api/optimize/workers", get(list_workers))
        .route(
            "/api/optimize/workers/tokens",
            get(list_tokens).post(create_token),
        )
        .route(
            "/api/optimize/workers/tokens/{id}",
            delete(revoke_token).patch(patch_token),
        )
}

fn db(e: sqlx::Error) -> AppError {
    e.into()
}

fn manage_jobs(a: &Authed) -> Result<(), AppError> {
    a.require(Action::Manage, Subject::Library)
}

fn manage_settings(a: &Authed) -> Result<(), AppError> {
    a.require(Action::Manage, Subject::Settings)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EnqueueDto {
    media_file_ids: Vec<i32>,
    /// "Force re-encode".
    #[serde(default)]
    force: bool,
    #[serde(default)]
    priority: i32,
}

/// Queue, "Optimize…" and "Force re-encode" (`force`).
#[utoipa::path(post, path = "/api/optimize/jobs", responses((status = 201)))]
pub async fn enqueue(
    State(st): State<AppState>,
    authed: Authed,
    ValidJson(dto): ValidJson<EnqueueDto>,
) -> Result<(StatusCode, Json<Vec<enqueue::Queued>>), AppError> {
    manage_jobs(&authed)?;
    if dto.media_file_ids.is_empty() || dto.media_file_ids.len() > 500 {
        return Err(AppError::bad_request("mediaFileIds must hold 1 to 500 ids"));
    }
    super::control::require_files(&st, &authed, &dto.media_file_ids).await?;
    let out = enqueue::queue_files(&st, &dto.media_file_ids, dto.force, dto.priority)
        .await
        .map_err(db)?;
    Ok((StatusCode::CREATED, Json(out)))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VerifyDto {
    media_file_ids: Vec<i32>,
    #[serde(default)]
    priority: i32,
}

/// Full read and decode of the source files, on demand.
#[utoipa::path(post, path = "/api/optimize/verify", responses((status = 201)))]
pub async fn verify(
    State(st): State<AppState>,
    authed: Authed,
    ValidJson(dto): ValidJson<VerifyDto>,
) -> Result<(StatusCode, Json<Vec<enqueue::Queued>>), AppError> {
    manage_jobs(&authed)?;
    if dto.media_file_ids.is_empty() || dto.media_file_ids.len() > 500 {
        return Err(AppError::bad_request("mediaFileIds must hold 1 to 500 ids"));
    }
    super::control::require_files(&st, &authed, &dto.media_file_ids).await?;
    let out = super::auto::queue_verify(&st, &dto.media_file_ids, dto.priority)
        .await
        .map_err(db)?;
    Ok((StatusCode::CREATED, Json(out)))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ListQuery {
    state: Option<String>,
    library_id: Option<i32>,
    limit: Option<i64>,
}

#[utoipa::path(get, path = "/api/optimize/jobs", responses((status = 200)))]
pub async fn list_jobs(
    State(st): State<AppState>,
    authed: Authed,
    Query(q): Query<ListQuery>,
) -> Result<Json<Vec<legacy::JobRow>>, AppError> {
    manage_jobs(&authed)?;
    let vis = super::control::scope(&st, &authed).await?;
    let limit = q.limit.unwrap_or(100).clamp(1, 500);
    let rows = legacy::list(&st, vis.as_ref(), q.state, q.library_id, limit)
        .await
        .map_err(db)?;
    Ok(Json(rows))
}

#[utoipa::path(get, path = "/api/optimize/jobs/{id}", responses((status = 200), (status = 404)))]
pub async fn job_detail(
    State(st): State<AppState>,
    authed: Authed,
    PathParams(id): PathParams<i64>,
) -> Result<Json<legacy::JobDetail>, AppError> {
    manage_jobs(&authed)?;
    let vis = super::control::scope(&st, &authed).await?;
    legacy::job_detail(&st.db, id, vis.as_ref())
        .await
        .map_err(db)?
        .map(Json)
        .ok_or_else(|| AppError::not_found(format!("Job #{id} not found")))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EncodesQuery {
    page: Option<i64>,
    limit: Option<i64>,
}

#[derive(Serialize)]
pub struct EncodePage {
    data: Vec<legacy::EncodeRow>,
    total: i64,
}

/// The finished encodes, newest first.
#[utoipa::path(get, path = "/api/optimize/encodes", responses((status = 200)))]
pub async fn list_encodes(
    State(st): State<AppState>,
    authed: Authed,
    Query(q): Query<EncodesQuery>,
) -> Result<Json<EncodePage>, AppError> {
    manage_jobs(&authed)?;
    if q.page.is_some_and(|p| p < 1) {
        return Err(AppError::bad_request("page must not be less than 1"));
    }
    let vis = super::control::scope(&st, &authed).await?;
    let limit = q.limit.unwrap_or(25).clamp(1, 100);
    let offset = (q.page.unwrap_or(1) - 1) * limit;
    let (data, total) = legacy::encodes(&st.db, vis.as_ref(), offset, limit)
        .await
        .map_err(db)?;
    Ok(Json(EncodePage { data, total }))
}

#[utoipa::path(get, path = "/api/optimize/encodes/{id}", responses((status = 200), (status = 404)))]
pub async fn encode_detail(
    State(st): State<AppState>,
    authed: Authed,
    PathParams(id): PathParams<i64>,
) -> Result<Json<legacy::JobDetail>, AppError> {
    manage_jobs(&authed)?;
    let vis = super::control::scope(&st, &authed).await?;
    legacy::encode_detail(&st.db, id, vis.as_ref())
        .await
        .map_err(db)?
        .map(Json)
        .ok_or_else(|| AppError::not_found(format!("Encode #{id} not found")))
}

/// Brings the original back; the optimized file takes its place in the trash or `.orig`.
#[utoipa::path(post, path = "/api/optimize/encodes/{id}/restore", responses((status = 200), (status = 404), (status = 409)))]
pub async fn restore_encode(
    State(st): State<AppState>,
    authed: Authed,
    PathParams(id): PathParams<i64>,
) -> Result<Json<Value>, AppError> {
    manage_jobs(&authed)?;
    let vis = super::control::scope(&st, &authed).await?;
    let job = legacy::encode_job_id(&st.db, id, vis.as_ref())
        .await
        .map_err(db)?
        .ok_or_else(|| AppError::not_found(format!("Encode #{id} not found")))?;
    super::recover::restore(&st, job)
        .await
        .map_err(AppError::conflict)?;
    super::emit_managers(&st, crate::events::SseEvent::OptimizeQueueChanged {}).await;
    Ok(Json(json!({})))
}

#[utoipa::path(post, path = "/api/optimize/jobs/{id}/retry", responses((status = 200), (status = 409)))]
pub async fn retry(
    State(st): State<AppState>,
    authed: Authed,
    PathParams(id): PathParams<i64>,
) -> Result<Json<Value>, AppError> {
    manage_jobs(&authed)?;
    super::control::require_job(&st, &authed, id).await?;
    match enqueue::retry(&st, id).await.map_err(db)? {
        Some(()) => Ok(Json(json!({}))),
        None => Err(AppError::conflict(
            "only a failed or skipped job on an unchanged file, without another active job, can be retried; queue the file again otherwise",
        )),
    }
}

#[utoipa::path(post, path = "/api/optimize/jobs/{id}/cancel", responses((status = 200), (status = 409)))]
pub async fn cancel(
    State(st): State<AppState>,
    authed: Authed,
    PathParams(id): PathParams<i64>,
) -> Result<Json<Value>, AppError> {
    manage_jobs(&authed)?;
    super::control::require_job(&st, &authed, id).await?;
    if store::cancel(&st.db, id).await.map_err(db)? {
        crate::karaoke::jobs::on_cancel(&st, id).await;
        Ok(Json(json!({})))
    } else {
        Err(AppError::conflict("the job is finished or being committed"))
    }
}

#[utoipa::path(get, path = "/api/optimize/settings", responses((status = 200)))]
pub async fn get_settings(
    State(st): State<AppState>,
    authed: Authed,
) -> Result<Json<settings::Settings>, AppError> {
    manage_settings(&authed)?;
    Ok(Json(settings::load(&st.db).await.map_err(db)?))
}

#[utoipa::path(put, path = "/api/optimize/settings", responses((status = 200)))]
pub async fn put_settings(
    State(st): State<AppState>,
    authed: Authed,
    ValidJson(body): ValidJson<settings::Settings>,
) -> Result<Json<settings::Settings>, AppError> {
    manage_settings(&authed)?;
    body.check().map_err(AppError::bad_request)?;
    // Pause and resume have their own routes: a stale form must not flip the queue.
    let mut body = body;
    body.paused = settings::load(&st.db).await.map_err(db)?.paused;
    settings::save(&st.db, &body).await.map_err(db)?;
    crate::settings::notify_changed(&st, &[settings::KEY.to_owned()], None).await;
    st.queue.settings_changed.notify_waiters();
    st.queue.wake.notify_waiters();
    Ok(Json(body))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerRow {
    /// None for a token whose worker has not connected since the server started.
    instance: Option<String>,
    /// The token's name; none for the engine beside the server.
    name: Option<String>,
    /// Seen within `LIVE`.
    online: bool,
    /// Per device id: its leases, those running on it, those paused.
    load: HashMap<String, store::Load>,
    engine_version: String,
    token_id: Option<i32>,
    devices: Vec<fliks_engine_core::api::WorkerDevice>,
    /// The worker takes karaoke separation jobs now.
    karaoke: bool,
    /// The prefix of its scoped `deviceMaxJobs` keys.
    scope: String,
    /// Per device id: the cap its leases apply, 0 = no encode.
    max_jobs: BTreeMap<String, u32>,
    /// It could not open a file: leased nothing until it restarts or its token changes.
    blocked: bool,
    /// Its token reads over HTTP but its engine cannot read from the worker URL: leased nothing.
    needs_update: bool,
    #[serde(with = "iso_ms::opt")]
    last_seen_at: Option<DateTime<Utc>>,
}

/// The known workers: the latest instance of each, and the tokens that have not connected yet.
#[utoipa::path(get, path = "/api/optimize/workers", responses((status = 200)))]
pub async fn list_workers(
    State(st): State<AppState>,
    authed: Authed,
) -> Result<Json<Vec<WorkerRow>>, AppError> {
    manage_settings(&authed)?;
    let conf = settings::load(&st.db).await.map_err(db)?;
    let tokens = tokens::list(&st.db).await.map_err(db)?;
    let mut rows = Vec::new();
    for (key, w, silent) in st.queue.known() {
        let token = match w.principal {
            super::Principal::Token(id) => tokens.iter().find(|t| t.id == id),
            super::Principal::Local => None,
        };
        let needs_update = token.is_some_and(|t| {
            !w.features
                .iter()
                .any(|f| f == super::routes::RELATIVE_INPUT)
                && t.path_access != "shared"
        });
        rows.push(WorkerRow {
            needs_update,
            name: token.map(|t| t.name.clone()),
            online: silent < super::LIVE,
            load: store::device_load(&st.db, &key).await.map_err(db)?,
            last_seen_at: Some(Utc::now() - silent),
            karaoke: crate::karaoke::remote::eligible(&st, &key, &w).await,
            scope: w.principal.scope(),
            max_jobs: w
                .devices
                .iter()
                .map(|d| (d.id.clone(), conf.max_jobs(w.principal, &d.id, d.max_jobs)))
                .collect(),
            blocked: st.queue.blocked(&key),
            instance: Some(key),
            engine_version: w.engine_version,
            token_id: match w.principal {
                super::Principal::Token(id) => Some(id),
                super::Principal::Local => None,
            },
            devices: w.devices,
        });
    }
    for t in tokens
        .iter()
        .filter(|t| t.enabled && super::node::leases(&t.role))
    {
        let scope = super::Principal::Token(t.id).scope();
        if rows.iter().any(|r| r.scope == scope) {
            continue;
        }
        rows.push(WorkerRow {
            instance: None,
            name: Some(t.name.clone()),
            online: false,
            load: HashMap::new(),
            engine_version: String::new(),
            token_id: Some(t.id),
            devices: vec![],
            karaoke: false,
            scope,
            max_jobs: BTreeMap::new(),
            blocked: false,
            needs_update: false,
            last_seen_at: t.last_seen_at,
        });
    }
    Ok(Json(rows))
}

/// A token and, for a node, the front's view of it.
#[derive(Serialize)]
pub struct TokenRow {
    #[serde(flatten)]
    token: tokens::WorkerToken,
    /// `GET /v1/nodes` entry of the token without its `url`; null for a `jobs` token or while the front is down.
    node: Option<Value>,
}

#[utoipa::path(get, path = "/api/optimize/workers/tokens", responses((status = 200)))]
pub async fn list_tokens(
    State(st): State<AppState>,
    authed: Authed,
) -> Result<Json<Vec<TokenRow>>, AppError> {
    manage_settings(&authed)?;
    let list = tokens::list(&st.db).await.map_err(db)?;
    let nodes = if list.iter().any(|t| node::plays(&t.role)) {
        st.engine.nodes().await.unwrap_or_default()
    } else {
        vec![]
    };
    Ok(Json(
        list.into_iter()
            .map(|token| {
                let id = format!("t{}", token.id);
                let node = nodes
                    .iter()
                    .find(|n| n.id == id)
                    .filter(|_| node::plays(&token.role))
                    .and_then(|n| serde_json::to_value(n).ok())
                    .map(|mut v| {
                        v.as_object_mut().map(|o| o.remove("url"));
                        v
                    });
                TokenRow { token, node }
            })
            .collect(),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TokenDto {
    name: String,
}

/// The plaintext token, shown once.
#[derive(Serialize)]
pub struct Issued {
    #[serde(flatten)]
    row: tokens::WorkerToken,
    token: String,
}

#[utoipa::path(post, path = "/api/optimize/workers/tokens", responses((status = 201)))]
pub async fn create_token(
    State(st): State<AppState>,
    authed: Authed,
    ValidJson(dto): ValidJson<TokenDto>,
) -> Result<(StatusCode, Json<Issued>), AppError> {
    manage_settings(&authed)?;
    let name = dto.name.trim();
    if name.is_empty() || name.len() > 80 {
        return Err(AppError::bad_request("name must hold 1 to 80 characters"));
    }
    let (row, token) = tokens::create(&st.db, name).await.map_err(db)?;
    Ok((StatusCode::CREATED, Json(Issued { row, token })))
}

/// Revokes the token and puts the leases of its workers back in the queue.
#[utoipa::path(delete, path = "/api/optimize/workers/tokens/{id}", responses((status = 204), (status = 404)))]
pub async fn revoke_token(
    State(st): State<AppState>,
    authed: Authed,
    PathParams(id): PathParams<i32>,
) -> Result<StatusCode, AppError> {
    manage_settings(&authed)?;
    if !tokens::revoke(&st.db, id).await.map_err(db)? {
        return Err(AppError::not_found("Not Found"));
    }
    store::release_token(&st.db, id).await.map_err(db)?;
    st.queue.drop_token(id);
    st.engine.nodes_changed().await;
    super::remote::sweep(&st).await;
    st.queue.wake.notify_waiters();
    Ok(StatusCode::NO_CONTENT)
}

/// Renames, enables or disables a token, sets its path access, mappings and node fields; a disabled token loses its leases.
#[utoipa::path(patch, path = "/api/optimize/workers/tokens/{id}", responses((status = 204), (status = 404)))]
pub async fn patch_token(
    State(st): State<AppState>,
    authed: Authed,
    PathParams(id): PathParams<i32>,
    ValidJson(mut dto): ValidJson<tokens::Patch>,
) -> Result<StatusCode, AppError> {
    manage_settings(&authed)?;
    if dto
        .name
        .as_deref()
        .is_some_and(|n| n.trim().is_empty() || n.len() > 80)
    {
        return Err(AppError::bad_request("name must hold 1 to 80 characters"));
    }
    if dto
        .path_access
        .as_deref()
        .is_some_and(|a| a != "none" && a != "shared")
    {
        return Err(AppError::bad_request("pathAccess must be none or shared"));
    }
    if dto.path_mappings.as_ref().is_some_and(|m| {
        m.iter()
            .any(|m| m.from.trim().is_empty() || m.to.trim().is_empty())
    }) {
        return Err(AppError::bad_request("a mapping needs both paths"));
    }
    let Some((role, url)) = tokens::node_fields(&st.db, id).await.map_err(db)? else {
        return Err(AppError::not_found("Not Found"));
    };
    dto.playback_url = dto.playback_url.map(|u| u.map(|u| u.trim().to_owned()));
    let url = dto.playback_url.clone().unwrap_or(url);
    node::check_role(dto.role.as_deref().unwrap_or(&role), url.as_deref())?;
    node::check_cap("maxSessions", dto.max_sessions.flatten())?;
    node::check_cap("maxTranscodes", dto.max_transcodes.flatten())?;
    if let Some(s) = &dto.node_settings {
        node::check_settings(s)?;
    }
    // Two concurrent patches can each pass the check and break the constraint together.
    let changed = match tokens::update(&st.db, id, &dto).await {
        Err(sqlx::Error::Database(e)) if e.constraint() == Some("worker_tokens_playback_url") => {
            return Err(node::url_required());
        }
        r => r.map_err(db)?,
    };
    let Some(changed) = changed else {
        return Err(AppError::not_found("Not Found"));
    };
    // A changed access or mapping, or a disabled token, ends the leases taken under the old terms.
    if changed.ended {
        store::release_token(&st.db, id).await.map_err(db)?;
        st.queue.unblock_token(id);
    }
    // A new role, URL or state: the node says hello again to pick up its token or its refusal.
    if changed.node {
        st.queue.drop_token(id);
    }
    st.engine.nodes_changed().await;
    super::remote::sweep(&st).await;
    st.queue.wake.notify_waiters();
    Ok(StatusCode::NO_CONTENT)
}
