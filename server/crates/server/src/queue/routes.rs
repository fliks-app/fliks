//! `/engine/workers/hello` and `/engine/jobs/*` (`PROTOCOL.md`, "Worker protocol").
use super::{Principal, Worker, WorkerAuth, node, settings, store, tokens};
use crate::{
    http::{
        AppError,
        validate::{PathParams, ValidJson},
    },
    state::AppState,
    tasks::exec::worker::FROM,
};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{post, put},
};
use fliks_engine_core::api::{
    JobError, JobErrorClass, JobHeartbeatRequest, JobHeartbeatResponse, JobResultRequest,
    LeaseRequest, LeasedJob, PathMapping, UPLOAD_CHUNK_BYTES, UpdateUnavailable, WorkerHello,
    WorkerHelloResponse, WorkerSettings, WorkerSettingsRequest, WorkerUpdate, apply_path_mappings,
};
use serde_json::{Value, json};
use std::{collections::HashSet, time::Duration};
use tokio::time::{Instant, timeout_at};

pub fn worker_router() -> Router<AppState> {
    Router::new()
        .route("/engine/workers/hello", post(hello))
        .route("/engine/workers/settings", post(settings_feed))
        .route("/engine/jobs/lease", post(lease))
        .route("/engine/jobs/{id}/heartbeat", post(heartbeat))
        .route("/engine/jobs/{id}/result", post(result))
        .route(
            "/engine/jobs/{id}/output",
            put(super::remote::put_output).layer(DefaultBodyLimit::max(
                UPLOAD_CHUNK_BYTES as usize + 64 * 1024,
            )),
        )
}

/// The codecs a device encodes in hardware and in software (`lib*` encoders).
pub(super) fn codec_split(encoders: &[String]) -> (Vec<String>, Vec<String>) {
    let (sw, hw): (Vec<String>, Vec<String>) = encoders
        .iter()
        .cloned()
        .partition(|e| e.to_lowercase().starts_with("lib"));
    (codecs_of(&hw), codecs_of(&sw))
}

/// The video codecs an encoder list can produce, as the codec names a plan carries.
pub(super) fn codecs_of(encoders: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for e in encoders {
        let e = e.to_lowercase();
        let codec = if e.contains("av1") {
            "av1"
        } else if e.contains("hevc") || e.contains("265") {
            "hevc"
        } else if e.contains("264") || e.contains("avc") {
            "h264"
        } else {
            continue;
        };
        if !out.iter().any(|c| c == codec) {
            out.push(codec.to_owned());
        }
    }
    out
}

fn db(e: sqlx::Error) -> AppError {
    e.into()
}

async fn kind_of(pool: &sqlx::PgPool, id: i64) -> sqlx::Result<Option<String>> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT t.kind FROM {FROM} WHERE w."jobId" = $1"#
    )))
    .bind(id)
    .fetch_optional(pool)
    .await
}

fn conflict() -> AppError {
    AppError::bare(StatusCode::CONFLICT)
}

#[utoipa::path(post, path = "/engine/workers/hello", responses((status = 200)))]
pub async fn hello(
    State(st): State<AppState>,
    WorkerAuth(who): WorkerAuth,
    ValidJson(body): ValidJson<WorkerHello>,
) -> Result<Json<WorkerHelloResponse>, AppError> {
    let key = who.owner_key(&body.instance_id);
    if let Principal::Token(id) = who {
        match st.queue.claim(id, &key) {
            super::Claim::Refused => {
                return Err(AppError::coded(
                    StatusCode::CONFLICT,
                    "token_in_use",
                    json!({}),
                ));
            }
            super::Claim::Replaced(old) => {
                tracing::warn!("worker token {id}: instance {old} replaced by {key}");
                store::hello(&st.db, &old, &[]).await.map_err(db)?;
            }
            super::Claim::Kept => {}
        }
    }
    if who == Principal::Local {
        for old in st.queue.replace_locals(&key) {
            store::hello(&st.db, &old, &[]).await.map_err(db)?;
        }
    }
    let held: Vec<(i64, i32)> = body
        .jobs
        .iter()
        .map(|j| (i64::from(j.id), j.attempt as i32))
        .collect();
    let abandon = store::hello(&st.db, &key, &held).await.map_err(db)?;
    super::remote::sweep(&st).await;
    let mut role = "jobs".to_owned();
    if let Principal::Token(id) = who {
        tokens::touch(&st.db, id).await.map_err(db)?;
        role = tokens::role(&st.db, id)
            .await
            .map_err(db)?
            .ok_or_else(|| AppError::bare(StatusCode::UNAUTHORIZED))?;
    }
    let (update, update_unavailable) = update_offer(&st, &role, &body).await;
    let conf = settings::load(&st.db).await.map_err(db)?;
    let settings = worker_settings(&conf, who, &body.devices);
    // A `playback` node only keeps alive: it is never a job worker, so it is not registered.
    if node::leases(&role) {
        let kick = matches!(who, Principal::Token(_))
            && body.features.iter().any(|f| f == "karaoke-separate");
        st.queue.register(
            key,
            Worker {
                principal: who,
                engine_version: body.engine_version,
                devices: body.devices,
                features: body.features,
            },
        );
        st.queue.wake.notify_waiters();
        if kick {
            st.karaoke.kick.notify_one();
        }
    }
    let node_token = match who {
        Principal::Token(id) if node::plays(&role) => Some(node::token(&st.node_key, id)),
        _ => None,
    };
    Ok(Json(WorkerHelloResponse {
        settings,
        abandon: abandon
            .into_iter()
            .filter_map(|i| u32::try_from(i).ok())
            .collect(),
        node_token,
        jobs: (!node::leases(&role)).then_some(false),
        update,
        update_unavailable,
    }))
}

/// The settings a worker applies, equal to a hello answer's: the settings long-poll compares them.
fn worker_settings(
    conf: &settings::Settings,
    who: Principal,
    devices: &[fliks_engine_core::api::WorkerDevice],
) -> WorkerSettings {
    let reserves = devices
        .iter()
        .map(|d| (d.id.clone(), conf.gpu_reserve(who, &d.id)))
        .collect();
    // A cap of 0 still runs the jobs that encode nothing, on the declared slots.
    let limits = devices
        .iter()
        .map(|d| match conf.max_jobs(who, d) {
            0 => (d.id.clone(), d.max_jobs),
            n => (d.id.clone(), n),
        })
        .collect();
    WorkerSettings {
        lease_s: store::LEASE_S,
        heartbeat_s: store::HEARTBEAT_S,
        long_poll_s: store::LONG_POLL_S,
        upload_chunk_bytes: UPLOAD_CHUNK_BYTES,
        cpu_weight: Some(conf.cpu_weight),
        gpu_playback_before_pause: Some(conf.gpu_playback_before_pause),
        device_gpu_playback_before_pause: reserves,
        device_max_jobs: limits,
    }
}

/// Long-poll: 200 with the settings once they differ from the worker's, 204 after `LONG_POLL_S`.
#[utoipa::path(post, path = "/engine/workers/settings", responses((status = 200), (status = 204)))]
pub async fn settings_feed(
    State(st): State<AppState>,
    WorkerAuth(who): WorkerAuth,
    ValidJson(req): ValidJson<WorkerSettingsRequest>,
) -> Result<Response, AppError> {
    let key = who.owner_key(&req.worker_id);
    let deadline = Instant::now() + st.queue.settings_poll.get();
    loop {
        let mut changed = std::pin::pin!(st.queue.settings_changed.notified());
        changed.as_mut().enable();
        let Some(worker) = st.queue.worker(&key) else {
            return Err(AppError::not_found("unknown worker: send hello first"));
        };
        let conf = settings::load(&st.db).await.map_err(db)?;
        let now = worker_settings(&conf, who, &worker.devices);
        if now != req.settings {
            return Ok(Json(now).into_response());
        }
        if timeout_at(deadline, changed).await.is_err() {
            return Ok(StatusCode::NO_CONTENT.into_response());
        }
    }
}

/// What a node that runs another engine than the front hears: the release to move to, or why none (N8).
async fn update_offer(
    st: &AppState,
    role: &str,
    hello: &WorkerHello,
) -> (Option<WorkerUpdate>, Option<UpdateUnavailable>) {
    let front = st.engine.hello().await;
    match front {
        Some(f) if node::plays(role) && f.engine_version != hello.engine_version => {
            let pack = hello.pack.as_deref().unwrap_or_default();
            match node::offer(&f.engine_version, hello.platform.as_deref(), pack) {
                Ok(u) => (Some(u), None),
                Err(r) => (None, Some(r)),
            }
        }
        _ => (None, None),
    }
}

/// How a worker reaches the files of a lease.
pub(super) enum Reach {
    /// By path, translated by the mappings of its token (none for the local engine).
    Path(Vec<PathMapping>),
    /// Over HTTP: the data plane at the worker's own URL, and an upload for the output.
    Http,
}

/// The `hello.features` entry of a worker that reads a path `inputUrl` from its worker URL.
pub(super) const RELATIVE_INPUT: &str = "relative-input-url";

fn leased(t: store::Taken, reach: &Reach, token: Option<String>) -> Result<LeasedJob, AppError> {
    let mut payload = t.payload;
    let map = |p: String| match reach {
        Reach::Path(m) if !m.is_empty() => apply_path_mappings(m, &p),
        _ => p,
    };
    if let Reach::Path(m) = reach
        && !m.is_empty()
        && let Some(Value::Array(subs)) = payload.pointer_mut("/plan/extraSubtitles")
    {
        for x in subs {
            if let Some(Value::String(p)) = x.get_mut("path") {
                *p = apply_path_mappings(m, p);
            }
        }
    }
    let wire = match t.kind.as_str() {
        "separate" => match payload {
            Value::Object(mut o) => {
                o.insert("type".into(), "Separate".into());
                Value::Object(o)
            }
            other => other,
        },
        super::offload::KIND => payload["job"].take(),
        "verify" => json!({ "type": "Verify", "payload": payload }),
        _ => json!({ "type": "Optimize", "payload": payload }),
    };
    let kind = serde_json::from_value(wire)
        .map_err(|e| AppError::internal_shown(format!("job {} payload: {e}", t.id)))?;
    let (input_path, staged_path, input_url) = match reach {
        Reach::Path(_) => (t.in_path.map(map), t.staged_path.map(map), None),
        Reach::Http => (
            None,
            None,
            t.media_file_id
                .map(|f| format!("/api/stream/{f}?download=1")),
        ),
    };
    Ok(LeasedJob {
        id: t.id as u32,
        attempt: t.attempt as u32,
        lease_s: store::LEASE_S,
        kind,
        input_path,
        staged_path,
        input_url,
        input_token: token,
    })
}

/// Long-poll: 200 with a job, or 204 after `LONG_POLL_S`.
#[utoipa::path(post, path = "/engine/jobs/lease", responses((status = 200), (status = 204)))]
pub async fn lease(
    State(st): State<AppState>,
    WorkerAuth(who): WorkerAuth,
    ValidJson(req): ValidJson<LeaseRequest>,
) -> Result<Response, AppError> {
    let key = who.owner_key(&req.worker_id);
    let Some(worker) = st.queue.worker(&key) else {
        return Err(AppError::not_found("unknown worker: send hello first"));
    };
    let Some(device) = worker.devices.iter().find(|d| d.id == req.device_id) else {
        return Err(AppError::not_found("unknown device"));
    };
    match req.not_ready {
        Some(reason) => {
            st.queue.set_not_ready(&key, &device.id, reason);
            return Ok(StatusCode::NO_CONTENT.into_response());
        }
        None => st.queue.clear_not_ready(&key, &device.id),
    }
    let deadline = Instant::now() + Duration::from_secs(u64::from(store::LONG_POLL_S));
    loop {
        let mut woken = std::pin::pin!(st.queue.wake.notified());
        woken.as_mut().enable();
        let reach = reach_of(&st, who).await?;
        let local = matches!(reach, Reach::Path(_));
        let conf = settings::load(&st.db).await.map_err(db)?;
        if !needs_update(&st, &worker, &reach).await
            && !conf.paused
            && conf.open_now()
            && !st.queue.blocked(&key)
        {
            let (hw, sw) = codec_split(&device.encoders);
            let (anywhere, by_path) = hardware_codecs(&st, &conf).await;
            let without = |elsewhere: &HashSet<String>| -> Vec<String> {
                sw.iter()
                    .filter(|c| !elsewhere.contains(*c))
                    .cloned()
                    .collect()
            };
            let (fallback, path_fallback) = (without(&anywhere), without(&by_path));
            let cap = conf.max_jobs(who, device);
            let karaoke = crate::karaoke::remote::eligible(&st, &key, &worker).await;
            let analysis = super::offload::types_of(&st, &key, &worker, &device.id);
            let want = store::Want {
                key: &key,
                device: &device.id,
                hw: &hw,
                sw: &sw,
                fallback: &fallback,
                path_fallback: &path_fallback,
                // Capped at 0, the device still runs the jobs that encode nothing, on its own slots.
                max_jobs: if cap == 0 { device.max_jobs } else { cap },
                encodes: cap > 0,
                local,
                karaoke,
                analysis: &analysis,
            };
            if let Some(t) = store::take(&st.db, &want).await.map_err(db)? {
                if let Some(old) = t.old_staged.clone() {
                    super::cleanup::remove_staged(t.id, old).await;
                }
                let token = match (&reach, t.media_file_id) {
                    (Reach::Http, Some(f)) => {
                        Some(st.queue.mint(&st.grant_key, t.id, t.attempt, f))
                    }
                    _ => None,
                };
                return Ok(Json(leased(t, &reach, token)?).into_response());
            }
        }
        let wait = deadline
            .saturating_duration_since(Instant::now())
            .min(Duration::from_secs(10));
        let _ = tokio::time::timeout(wait, woken).await;
        if Instant::now() >= deadline {
            return Ok(StatusCode::NO_CONTENT.into_response());
        }
    }
}

/// A token worker leases nothing until it reads from its own worker URL (unless it shares the
/// library) and runs the front's engine version.
pub(super) async fn needs_update(st: &AppState, w: &Worker, reach: &Reach) -> bool {
    let front = st.engine.hello().await.map(|f| f.engine_version);
    outdated(w, reach, front.as_deref())
}

pub(super) fn outdated(w: &Worker, reach: &Reach, front: Option<&str>) -> bool {
    if !matches!(w.principal, Principal::Token(_)) {
        return false;
    }
    let old = !matches!(reach, Reach::Path(_)) && !w.features.iter().any(|f| f == RELATIVE_INPUT);
    old || front.is_some_and(|f| f != w.engine_version)
}

/// Whether a live CPU device could redo the job's plan in software.
async fn cpu_can_redo(st: &AppState, id: i64) -> Result<bool, AppError> {
    let Some(codec) = store::plan_codec(&st.db, id).await.map_err(db)? else {
        return Ok(true);
    };
    let conf = settings::load(&st.db).await.map_err(db)?;
    for (key, w, _) in st.queue.workers() {
        let Ok(reach) = reach_of(st, w.principal).await else {
            continue;
        };
        if st.queue.blocked(&key) || needs_update(st, &w, &reach).await {
            continue;
        }
        let cpu = w.devices.iter().find(|d| d.id == store::CPU_DEVICE);
        if cpu.is_some_and(|d| {
            conf.max_jobs(w.principal, d) > 0 && codec_split(&d.encoders).1.contains(&codec)
        }) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Codecs an eligible live device encodes in hardware: on every worker, and on the path-reading ones.
async fn hardware_codecs(
    st: &AppState,
    conf: &settings::Settings,
) -> (HashSet<String>, HashSet<String>) {
    let (mut anywhere, mut by_path) = (HashSet::new(), HashSet::new());
    for (key, w, _) in st.queue.workers() {
        let Ok(reach) = reach_of(st, w.principal).await else {
            continue;
        };
        if needs_update(st, &w, &reach).await || st.queue.blocked(&key) {
            continue;
        }
        let path = matches!(reach, Reach::Path(_));
        for d in &w.devices {
            if conf.max_jobs(w.principal, d) == 0 {
                continue;
            }
            for c in codec_split(&d.encoders).0 {
                if path {
                    by_path.insert(c.clone());
                }
                anywhere.insert(c);
            }
        }
    }
    (anywhere, by_path)
}

/// Read on every poll, so a revoke or a mapping change reaches a long-poll in flight.
pub(super) async fn reach_of(st: &AppState, who: Principal) -> Result<Reach, AppError> {
    let Principal::Token(id) = who else {
        return Ok(Reach::Path(vec![]));
    };
    let a = tokens::access(&st.db, id)
        .await
        .map_err(db)?
        .ok_or_else(|| AppError::bare(StatusCode::UNAUTHORIZED))?;
    // A node whose role changed to `playback` mid-poll is sent back to say hello.
    if !a.leases {
        return Err(AppError::not_found("unknown worker: send hello first"));
    }
    if a.shared {
        return Ok(Reach::Path(a.mappings));
    }
    Ok(Reach::Http)
}

/// What the engine reported about the work, kept in the task's `result`.
fn result_meta(req: &JobResultRequest) -> serde_json::Map<String, Value> {
    let mut meta = serde_json::Map::new();
    for (k, v) in [
        ("level", json!(req.level)),
        ("copyReason", json!(req.copy_reason)),
        ("sampledSavingsPct", json!(req.sampled_savings_pct)),
        ("savingsPct", json!(req.savings_pct)),
        ("ssim", json!(req.ssim)),
    ] {
        if !v.is_null() {
            meta.insert(k.into(), v);
        }
    }
    meta
}

/// The reason a heartbeat reports: the engine's own, else `unknown` for a worker that only sends `paused`.
fn pause_of(req: &JobHeartbeatRequest) -> Option<String> {
    match req.pause_reason {
        Some(r) => serde_json::to_value(r)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned)),
        None => req.paused.then(|| "unknown".to_owned()),
    }
}

#[utoipa::path(post, path = "/engine/jobs/{id}/heartbeat", responses((status = 200), (status = 409)))]
pub async fn heartbeat(
    State(st): State<AppState>,
    WorkerAuth(who): WorkerAuth,
    PathParams(id): PathParams<i64>,
    ValidJson(req): ValidJson<JobHeartbeatRequest>,
) -> Result<Json<JobHeartbeatResponse>, AppError> {
    let key = who.owner_key(&req.worker_id);
    st.queue.touch(&key);
    let pause = pause_of(&req);
    let beat = store::heartbeat(
        &st.db,
        id,
        &key,
        req.attempt as i32,
        req.progress,
        pause.as_deref(),
        req.device_id.as_deref(),
    )
    .await
    .map_err(db)?;
    let Some(beat) = beat else {
        super::remote::sweep(&st).await;
        return Err(conflict());
    };
    let info = super::BeatInfo {
        pause_reason: pause,
        runs_on: req.device_id.clone(),
        stage: req
            .stage
            .and_then(|s| serde_json::to_value(s).ok())
            .and_then(|v| v.as_str().map(str::to_owned)),
        uploaded: req.uploaded,
    };
    if beat.kind != super::offload::KIND {
        super::beat_events(&st, id, req.progress, info).await;
    }
    Ok(Json(JobHeartbeatResponse {
        lease_until: beat.lease_until.timestamp_millis() as f64,
        cancel: beat.cancel,
    }))
}

#[utoipa::path(post, path = "/engine/jobs/{id}/result", responses((status = 200), (status = 409)))]
pub async fn result(
    State(st): State<AppState>,
    WorkerAuth(who): WorkerAuth,
    PathParams(id): PathParams<i64>,
    ValidJson(req): ValidJson<JobResultRequest>,
) -> Result<Json<Value>, AppError> {
    let key = who.owner_key(&req.worker_id);
    st.queue.touch(&key);
    let attempt = req.attempt as i32;
    let out_size = req.out_size as i64;
    let kind: Option<String> = kind_of(&st.db, id).await.map_err(db)?;
    if kind.as_deref() == Some("separate") {
        return crate::karaoke::remote::result(&st, &key, id, req).await;
    }
    if kind.as_deref() == Some(super::offload::KIND) {
        return super::offload::result(&st, &key, id, req).await;
    }
    let meta = result_meta(&req);
    if req.ok && req.nothing_to_do {
        let r = store::skip_nothing(&st.db, id, &key, attempt, Value::Object(meta))
            .await
            .map_err(db)?;
        return match r {
            store::Settled::Stale => Err(conflict()),
            store::Settled::Done => {
                super::emit_managers(&st, crate::events::SseEvent::OptimizeQueueChanged {}).await;
                Ok(Json(json!({})))
            }
        };
    }
    let failure = match (req.ok, req.error) {
        (false, Some(e)) => Some(e),
        (false, None) => Some(missing("failed without an error")),
        (true, _) => {
            if !store::holds(&st.db, id, &key, attempt).await.map_err(db)? {
                return Err(conflict());
            }
            output_error(&st, who, id, attempt, &req.out_sha256, out_size).await?
        }
    };
    let settled = match failure {
        // A remote worker that cannot open the file hands the job to another worker.
        Some(e)
            if matches!(who, Principal::Token(_))
                && matches!(e.class, JobErrorClass::Io | JobErrorClass::Access) =>
        {
            st.queue.block(&key);
            store::hand_back(&st.db, id, &key, attempt, &e).await
        }
        Some(e) if e.class == JobErrorClass::Hardware && !cpu_can_redo(&st, id).await? => {
            store::fail_final(&st.db, id, &key, attempt, &e).await
        }
        Some(e) => store::fail(&st.db, id, &key, attempt, &e).await,
        None => {
            let mut info = req
                .out_info
                .as_ref()
                .and_then(|i| serde_json::to_value(i).ok());
            // The result is the output's probe; what the encode did rides along as extra keys.
            if let Some(Value::Object(o)) = info.as_mut() {
                o.extend(meta);
            }
            store::succeed(
                &st.db,
                id,
                &key,
                attempt,
                out_size,
                req.out_sha256.as_deref(),
                info,
            )
            .await
        }
    }
    .map_err(db)?;
    match settled {
        store::Settled::Stale => {
            super::remote::sweep(&st).await;
            Err(conflict())
        }
        store::Settled::Done => {
            super::remote::sweep(&st).await;
            st.queue.wake.notify_waiters();
            Ok(Json(json!({})))
        }
    }
}

fn missing(message: &str) -> fliks_engine_core::api::JobError {
    fliks_engine_core::api::JobError {
        class: fliks_engine_core::api::JobErrorClass::Engine,
        message: message.to_owned(),
        stderr_tail: None,
    }
}

/// An optimize result needs its output: a path-reading worker's staged file must match the size it
/// reports, a remote worker's upload its size and SHA-256.
async fn output_error(
    st: &AppState,
    who: Principal,
    id: i64,
    attempt: i32,
    sha: &Option<String>,
    size: i64,
) -> Result<Option<fliks_engine_core::api::JobError>, AppError> {
    let kind: Option<String> = kind_of(&st.db, id).await.map_err(db)?;
    if kind.as_deref() != Some("optimize") {
        return Ok(None);
    }
    let Some(sha) = sha.as_deref().filter(|_| size > 0) else {
        return Ok(Some(missing("optimize result without an output")));
    };
    let by_path = match who {
        Principal::Local => true,
        Principal::Token(t) => tokens::access(&st.db, t)
            .await
            .map_err(db)?
            .is_some_and(|a| a.shared),
    };
    let staged = store::staged_of(&st.db, id).await.map_err(db)?;
    if !by_path {
        let Some(path) = staged else {
            return Ok(Some(JobError {
                class: JobErrorClass::Network,
                message: "the staged output of the job is unknown".into(),
                stderr_tail: None,
            }));
        };
        return Ok(super::remote::output_error(st, (id, attempt, ""), &path, size, sha).await);
    }
    let Some(path) = staged else {
        return Ok(None);
    };
    let on_disk = tokio::fs::metadata(&path)
        .await
        .map(|m| m.len() as i64)
        .ok();
    Ok(
        (on_disk != Some(size)).then(|| fliks_engine_core::api::JobError {
            class: fliks_engine_core::api::JobErrorClass::Network,
            message: format!("staged output holds {on_disk:?} bytes, the worker reported {size}"),
            stderr_tail: None,
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::{codecs_of, result_meta};
    use serde_json::json;

    #[test]
    fn an_optimize_result_keeps_what_the_engine_measured() {
        let req = serde_json::from_value(json!({ "workerId": "w", "attempt": 1, "ok": true,
            "outSize": 4, "level": "reencode",
            "sampledSavingsPct": 30.5, "savingsPct": 25.0, "ssim": 0.99 }))
        .unwrap();
        assert_eq!(
            serde_json::Value::Object(result_meta(&req)),
            json!({ "level": "reencode",
                "sampledSavingsPct": 30.5, "savingsPct": 25.0, "ssim": 0.99 })
        );
    }

    #[test]
    fn encoders_map_to_plan_codecs() {
        let e = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            codecs_of(&e(&["libx265", "hevc_nvenc", "libx264"])),
            ["hevc", "h264"]
        );
        assert_eq!(codecs_of(&e(&["libsvtav1", "av1_qsv"])), ["av1"]);
        assert!(codecs_of(&e(&["aac"])).is_empty());
    }
}
