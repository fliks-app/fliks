//! `/api/optimize/*`: queueing, job list and controls, worker tokens and the global settings.
use super::{enqueue, settings, store, tokens};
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
use sqlx::Row;
use std::collections::BTreeMap;

pub fn router() -> Router<AppState> {
    super::worker_router()
        .merge(super::control::router())
        .route("/api/optimize/jobs", get(list_jobs).post(enqueue))
        .route("/api/optimize/verify", post(verify))
        .route("/api/optimize/jobs/{id}", get(job_detail))
        .route("/api/optimize/jobs/{id}/retry", post(retry))
        .route("/api/optimize/jobs/{id}/cancel", post(cancel))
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobRow {
    id: i64,
    kind: String,
    media_file_id: Option<i32>,
    state: String,
    priority: i32,
    attempt: i32,
    failures: i32,
    progress: f32,
    paused: bool,
    worker_id: Option<String>,
    device_id: Option<String>,
    /// While leased: the device the job runs on when it is not `deviceId`.
    runs_on: Option<String>,
    error: Option<Value>,
    in_path: Option<String>,
    in_size: Option<i64>,
    out_size: Option<i64>,
    title: Option<String>,
    media_id: Option<i32>,
    media_type: Option<String>,
    library_id: Option<i32>,
    level: Option<String>,
    codec: Option<String>,
    duration_seconds: Option<f64>,
    /// The original can be brought back: kept, not purged, not restored yet.
    restorable: bool,
    #[serde(with = "iso_ms")]
    created_at: DateTime<Utc>,
    #[serde(with = "iso_ms")]
    updated_at: DateTime<Utc>,
}

#[utoipa::path(get, path = "/api/optimize/jobs", responses((status = 200)))]
pub async fn list_jobs(
    State(st): State<AppState>,
    authed: Authed,
    Query(q): Query<ListQuery>,
) -> Result<Json<Vec<JobRow>>, AppError> {
    manage_jobs(&authed)?;
    let vis = super::control::scope(&st, &authed).await?;
    let (libs, max_age, unrated) = crate::libraries::parts(vis.as_ref());
    let rows = sqlx::query(
        r#"SELECT j.id, j.kind, j."mediaFileId", j.state, j.priority, j.attempt, j.failures, j.progress, j.paused,
             j."workerId", j."deviceId", CASE WHEN j.state = 'leased' THEN j."runsOn" END AS runs_on, j.error, j."inPath", j."inSize", j."outSize", j."createdAt", j."updatedAt",
             CASE WHEN j.kind IN ('separate', 'align', 'melody') THEN COALESCE((SELECT i.title FROM item_parts ip
               JOIN items i ON i.id = ip."itemId" WHERE ip."mediaFileId" = j."mediaFileId"
               ORDER BY ip.version, i.id LIMIT 1), m.title) ELSE m.title END AS title,
             m.id AS media_id, m.type::text AS media_type, m."libraryId" AS library_id,
             j.payload #>> '{plan,level}' AS level,
             j.payload #>> '{plan,codec}' AS codec,
             (j.payload #>> '{info,durationSeconds}')::float8 AS duration,
             (j.kind = 'optimize' AND j.state = 'done' AND j.result #>> '{journal,backup}' IS NOT NULL
              AND NOT (j.result ? 'trashPurgedAt') AND NOT (j.result ? 'restore')) AS restorable
           FROM jobs j LEFT JOIN media_files f ON f.id = j."mediaFileId" LEFT JOIN media m ON m.id = f."mediaId"
           WHERE NOT (j.state = 'skipped' AND j.error->>'class' IN ('shared', 'ocr_pending'))
             AND ($1::text IS NULL OR j.state = $1) AND ($3::int IS NULL OR m."libraryId" = $3)
             AND ($4::int[] IS NULL OR media_visible(m."libraryId", m.type, m."ageRating", $4, $5, $6))
           ORDER BY CASE WHEN $1 = 'queued' THEN j.priority END DESC, CASE WHEN $1 = 'queued' THEN j.id END,
                    j.id DESC LIMIT $2"#,
    )
    .bind(q.state)
    .bind(q.limit.unwrap_or(100).clamp(1, 500))
    .bind(q.library_id)
    .bind(libs)
    .bind(max_age)
    .bind(unrated)
    .fetch_all(&st.db)
    .await
    .map_err(db)?;
    Ok(Json(
        rows.iter()
            .map(|r| JobRow {
                id: r.get("id"),
                kind: r.get("kind"),
                media_file_id: r.get("mediaFileId"),
                state: r.get("state"),
                priority: r.get("priority"),
                attempt: r.get("attempt"),
                failures: r.get("failures"),
                progress: r.get("progress"),
                paused: r.get("paused"),
                worker_id: r.get("workerId"),
                device_id: r.get("deviceId"),
                runs_on: r.get("runs_on"),
                error: r.get("error"),
                in_path: r.get("inPath"),
                in_size: r.get("inSize"),
                out_size: r.get("outSize"),
                title: r.get("title"),
                media_id: r.get("media_id"),
                media_type: r.get("media_type"),
                library_id: r.get("library_id"),
                level: r.get("level"),
                codec: r.get("codec"),
                duration_seconds: r.get("duration"),
                restorable: r.get("restorable"),
                created_at: r.get("createdAt"),
                updated_at: r.get("updatedAt"),
            })
            .collect(),
    ))
}

/// What a job does to its file: the diff decided at queueing, the probes before and after, and
/// what the encode really did.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobDetail {
    /// `changes` and `warnings`; absent on a job queued before the diff was kept.
    diff: Option<Value>,
    source: Option<Value>,
    output: Option<Value>,
    /// A planned re-encode whose video was copied reports `remux`.
    done_level: Option<String>,
    copy_reason: Option<String>,
    cpu_fallback: bool,
    /// The failure that sent the encode to the CPU.
    cpu_fallback_reason: Option<String>,
    /// Video savings the engine's samples predicted and the encode reached, in percent.
    sampled_savings_pct: Option<f64>,
    savings_pct: Option<f64>,
    /// Lowest mean SSIM of the output's check windows.
    ssim: Option<f64>,
    #[serde(with = "iso_ms::opt")]
    started_at: Option<DateTime<Utc>>,
    #[serde(with = "iso_ms::opt")]
    encoded_at: Option<DateTime<Utc>>,
    #[serde(with = "iso_ms::opt")]
    finished_at: Option<DateTime<Utc>>,
}

#[utoipa::path(get, path = "/api/optimize/jobs/{id}", responses((status = 200), (status = 404)))]
pub async fn job_detail(
    State(st): State<AppState>,
    authed: Authed,
    PathParams(id): PathParams<i64>,
) -> Result<Json<JobDetail>, AppError> {
    manage_jobs(&authed)?;
    super::control::require_job(&st, &authed, id).await?;
    let r = sqlx::query(
        r#"SELECT diff, payload -> 'info' AS source,
             CASE WHEN result ? 'video' THEN jsonb_build_object('video', result -> 'video',
               'audio', result -> 'audio', 'subtitles', result -> 'subtitles',
               'formatName', result -> 'formatName', 'formatBitRate', result -> 'formatBitRate') END AS output,
             result ->> 'level' AS done_level, result ->> 'copyReason' AS copy_reason,
             COALESCE((result ->> 'cpuFallback')::boolean, false) AS cpu_fallback,
             result ->> 'cpuFallbackReason' AS cpu_fallback_reason,
             (result ->> 'sampledSavingsPct')::float8 AS sampled_savings_pct,
             (result ->> 'savingsPct')::float8 AS savings_pct, (result ->> 'ssim')::float8 AS ssim,
             "startedAt", "encodedAt", "finishedAt"
           FROM jobs WHERE id = $1"#,
    )
    .bind(id)
    .fetch_one(&st.db)
    .await
    .map_err(db)?;
    Ok(Json(JobDetail {
        diff: r.get("diff"),
        source: r.get("source"),
        output: r.get("output"),
        done_level: r.get("done_level"),
        copy_reason: r.get("copy_reason"),
        cpu_fallback: r.get("cpu_fallback"),
        cpu_fallback_reason: r.get("cpu_fallback_reason"),
        sampled_savings_pct: r.get("sampled_savings_pct"),
        savings_pct: r.get("savings_pct"),
        ssim: r.get("ssim"),
        started_at: r.get("startedAt"),
        encoded_at: r.get("encodedAt"),
        finished_at: r.get("finishedAt"),
    }))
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
    st.queue.refresh_workers();
    st.queue.wake.notify_waiters();
    Ok(Json(body))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerRow {
    instance: String,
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
    #[serde(with = "iso_ms")]
    last_seen_at: DateTime<Utc>,
}

/// The instances seen within the last few minutes.
#[utoipa::path(get, path = "/api/optimize/workers", responses((status = 200)))]
pub async fn list_workers(
    State(st): State<AppState>,
    authed: Authed,
) -> Result<Json<Vec<WorkerRow>>, AppError> {
    manage_settings(&authed)?;
    let conf = settings::load(&st.db).await.map_err(db)?;
    let mut rows = Vec::new();
    for (key, w, silent) in st.queue.workers() {
        rows.push(WorkerRow {
            last_seen_at: Utc::now() - silent,
            karaoke: crate::karaoke::remote::eligible(&st, &key, &w).await,
            scope: w.principal.scope(),
            max_jobs: w
                .devices
                .iter()
                .map(|d| (d.id.clone(), conf.max_jobs(w.principal, &d.id, d.max_jobs)))
                .collect(),
            blocked: st.queue.blocked(&key),
            instance: key,
            engine_version: w.engine_version,
            token_id: match w.principal {
                super::Principal::Token(id) => Some(id),
                super::Principal::Local => None,
            },
            devices: w.devices,
        });
    }
    Ok(Json(rows))
}

#[utoipa::path(get, path = "/api/optimize/workers/tokens", responses((status = 200)))]
pub async fn list_tokens(
    State(st): State<AppState>,
    authed: Authed,
) -> Result<Json<Vec<tokens::WorkerToken>>, AppError> {
    manage_settings(&authed)?;
    Ok(Json(tokens::list(&st.db).await.map_err(db)?))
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
    super::remote::sweep(&st).await;
    st.queue.wake.notify_waiters();
    Ok(StatusCode::NO_CONTENT)
}

/// Renames, enables or disables a token, sets its path access and mappings; a disabled token loses its leases.
#[utoipa::path(patch, path = "/api/optimize/workers/tokens/{id}", responses((status = 204), (status = 404)))]
pub async fn patch_token(
    State(st): State<AppState>,
    authed: Authed,
    PathParams(id): PathParams<i32>,
    ValidJson(dto): ValidJson<tokens::Patch>,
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
    let Some(ended) = tokens::update(&st.db, id, &dto).await.map_err(db)? else {
        return Err(AppError::not_found("Not Found"));
    };
    // A changed access or mapping, or a disabled token, ends the leases taken under the old terms.
    if ended {
        store::release_token(&st.db, id).await.map_err(db)?;
        st.queue.unblock_token(id);
    }
    super::remote::sweep(&st).await;
    st.queue.wake.notify_waiters();
    Ok(StatusCode::NO_CONTENT)
}
