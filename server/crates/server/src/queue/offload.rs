//! Analysis jobs (sprite, fingerprint, subtitle OCR) on remote workers
//! (`library-optimize-workers.md`, "Analysis jobs"). The task that needs one waits here.
use super::{Principal, Worker, remote, routes, settings, store};
use crate::{
    engine::{EngineError, JobProgress, Progress},
    http::AppError,
    state::AppState,
    tasks::{
        self, TaskState, band,
        exec::worker::{self, FROM, Finish, NewWorkerJob},
        model::Origin,
    },
};
use axum::{Json, http::StatusCode};
use fliks_engine_core::api::{
    BgJobState, JobError, JobErrorClass, JobKind, JobPriority, JobRequest, JobResult,
    JobResultRequest, SPRITE_NAME, SpriteMeta,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{path::Path, time::Duration};

pub const KIND: &str = "analysis";
/// How long a job may wait: a free worker holds a lease poll open, so one that has not taken it by then will not.
const PATIENCE: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 10 });
const POLL: Duration = Duration::from_secs(1);

/// The `hello.features` entry and the job type it stands for.
const TYPES: [(&str, &str); 3] = [
    ("sprite", "Sprite"),
    ("fingerprint", "Fingerprint"),
    ("subtitle-ocr", "SubtitleOcr"),
];

/// The analysis types `w` takes on `device` now.
pub fn types_of(st: &AppState, key: &str, w: &Worker, device: &str) -> Vec<String> {
    if !matches!(w.principal, Principal::Token(_))
        || device != store::CPU_DEVICE
        || st.queue.analysis_resting(key)
    {
        return vec![];
    }
    TYPES
        .iter()
        .filter(|(f, _)| w.features.iter().any(|x| x == f))
        .map(|(_, t)| (*t).to_owned())
        .collect()
}

/// `req` on a remote worker with room, else on the main engine. `task` leaves its lane while remote.
pub async fn run_job(
    st: &AppState,
    req: &JobRequest,
    progress: Option<Progress>,
    task: Option<i64>,
) -> Result<JobResult, EngineError> {
    match on_worker(st, req, progress.clone(), task).await {
        Some(r) => Ok(r),
        None => st.engine.run_job(req, progress).await,
    }
}

/// The result of `req` from a remote worker; `None` when none took it or it failed there.
pub async fn on_worker(
    st: &AppState,
    req: &JobRequest,
    progress: Option<Progress>,
    task: Option<i64>,
) -> Option<JobResult> {
    let kind = req.kind.name();
    if !TYPES.iter().any(|(_, t)| *t == kind) || req.media.media_file_id == 0 {
        return None;
    }
    let job = match enqueue(st, req).await {
        Ok(j) => j?,
        Err(e) => {
            tracing::warn!("{kind} not offered to the workers: {e}");
            return None;
        }
    };
    let mut leaving = Leaving {
        st: st.clone(),
        job: job.job_id,
        armed: true,
    };
    let ended = tokio::select! {
        e = tasks::wait_for(st, job.task_id) => e.ok(),
        () = given_up(st, job.job_id, progress, task) => None,
    };
    let ended = ended?;
    leaving.armed = false;
    if ended.state != TaskState::Done {
        let why = ended.error.as_ref().and_then(|e| e["message"].as_str());
        tracing::warn!(
            file = req.media.media_file_id,
            "{kind} left to the main engine: {}",
            why.unwrap_or("the worker did not finish it")
        );
        return None;
    }
    serde_json::from_value(ended.result.as_ref()?.get(KIND)?.clone()).ok()
}

/// Takes the job back from the queue or its worker when nobody waits for it any more.
struct Leaving {
    st: AppState,
    job: i64,
    armed: bool,
}

impl Drop for Leaving {
    fn drop(&mut self) {
        let (st, job) = (self.st.clone(), self.job);
        if let (true, Ok(rt)) = (self.armed, tokio::runtime::Handle::try_current()) {
            rt.spawn(async move {
                let error = json!({"class": "cancelled", "message": "no longer waited for"});
                if let Err(e) = worker::end(&st, job, Finish::skipped(error, None)).await {
                    tracing::warn!("analysis job {job} not withdrawn: {e}");
                }
                remote::sweep(&st).await;
            });
        }
    }
}

/// Follows a job: its progress, and its task out of its lane while leased. Returns when nobody took it or its
/// worker held it for `PATIENCE`, or when its worker is lost.
async fn given_up(st: &AppState, job: i64, progress: Option<Progress>, task: Option<i64>) {
    // Since when it waits: for a worker, or for the playback of the one that has it.
    let mut idle = tokio::time::Instant::now();
    let mut away = None;
    loop {
        tokio::time::sleep(POLL).await;
        let row: Option<(String, i32, f32, Option<String>)> =
            sqlx::query_as(sqlx::AssertSqlSafe(format!(
                r#"SELECT t.state, t.attempt, w.progress, w."pauseReason" FROM {FROM} WHERE w."jobId" = $1"#
            )))
            .bind(job)
            .fetch_optional(&st.db)
            .await
            .unwrap_or_default();
        let Some((state, attempt, done, pause)) = row else {
            continue;
        };
        let leased = state == "running";
        if leased && pause.is_none() {
            idle = tokio::time::Instant::now();
        }
        if (state == "queued" && attempt > 0) || idle.elapsed() >= PATIENCE {
            return;
        }
        if leased && away.is_none() {
            away = task.map(|t| st.tasks.away(t));
        }
        if let (Some(p), true) = (&progress, leased) {
            let reason = pause.map(Value::String);
            p(JobProgress {
                pct: f64::from(done) * 100.0,
                state: match reason {
                    Some(_) => BgJobState::Paused,
                    None => BgJobState::Running,
                },
                device: None,
                pause_reason: reason.and_then(|r| serde_json::from_value(r).ok()),
            });
        }
    }
}

/// Size and mtime of the file, which the job is bound to.
async fn snapshot(path: &str) -> std::io::Result<(i64, i64)> {
    let m = tokio::fs::metadata(path).await?;
    let mtime = m
        .modified()?
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    Ok((m.len() as i64, mtime.as_millis() as i64))
}

/// Queues `req` when a worker has room for it, or joins the same job left by a run a restart cut: its worker may
/// not have said hello again yet.
async fn enqueue(
    st: &AppState,
    req: &JobRequest,
) -> Result<Option<worker::EnqueuedJob>, Box<dyn std::error::Error + Send + Sync>> {
    // The main engine says what is wrong with a file nobody can read.
    let Ok((size, mtime)) = snapshot(&req.media.path).await else {
        return Ok(None);
    };
    let wire = serde_json::to_value(&req.kind)?;
    let key = crate::hex(&Sha256::digest(
        json!([wire, req.media.path, size, mtime]).to_string(),
    ));
    let active = tasks::store::key_active(&st.db, &format!("{KIND}:{key}")).await?;
    if !active {
        let held = matches!(req.kind, JobKind::Sprite { .. }) && !req.force;
        if !known(st, req.kind.name())
            || (held && st.engine.has_sprite(req.media.media_file_id).await?)
        {
            return Ok(None);
        }
    }
    // One at a time: two jobs must not both count on the same free slot.
    let _turn = st.queue.offload_turn.lock().await;
    if !active && room(st, req.kind.name()).await? <= 0 {
        return Ok(None);
    }
    let mut job = NewWorkerJob::new(KIND, json!({"job": wire, "key": key}), "");
    job.media_file_id = Some(req.media.media_file_id as i32);
    job.priority = match req.priority {
        Some(JobPriority::High) => band::USER,
        Some(JobPriority::Low) => band::BACKGROUND,
        _ => band::NORMAL,
    };
    job.origin = Origin::system().unlisted();
    job.in_path = Some(req.media.path.clone());
    job.in_size = Some(size);
    job.in_mtime_ms = Some(mtime);
    let out = worker::enqueue(st, job).await?;
    st.queue.wake.notify_waiters();
    Ok(Some(out))
}

fn known(st: &AppState, kind: &str) -> bool {
    st.queue
        .workers()
        .iter()
        .any(|(key, w, _)| types_of(st, key, w, store::CPU_DEVICE).contains(&kind.to_owned()))
}

/// Free places for `kind` on the workers that would lease it now, less the jobs already offered.
async fn room(st: &AppState, kind: &str) -> sqlx::Result<i64> {
    let conf = settings::load(&st.db).await?;
    if conf.paused || !conf.open_now() {
        return Ok(0);
    }
    let mut free = 0;
    for (key, w, _) in st.queue.workers() {
        let Some(cpu) = w.devices.iter().find(|d| d.id == store::CPU_DEVICE) else {
            continue;
        };
        if !types_of(st, &key, &w, &cpu.id).iter().any(|t| t == kind)
            || st.queue.blocked(&key)
            || st.queue.not_ready(&key).contains_key(&cpu.id)
        {
            continue;
        }
        let Ok(reach) = routes::reach_of(st, w.principal).await else {
            continue;
        };
        if routes::needs_update(st, &w, &reach).await {
            continue;
        }
        let max = match conf.max_jobs(w.principal, cpu) {
            0 => cpu.max_jobs,
            n => n,
        };
        let load = store::device_load(&st.db, &key).await?;
        let running = load.get(&cpu.id).map_or(0, |l| l.running);
        free += (i64::from(max) - running).max(0);
    }
    let offered: i64 =
        sqlx::query_scalar("SELECT count(*) FROM tasks WHERE kind = $1 AND state = 'queued'")
            .bind(KIND)
            .fetch_one(&st.db)
            .await?;
    Ok(free - offered)
}

fn error(class: JobErrorClass, message: impl Into<String>) -> JobError {
    JobError {
        class,
        message: message.into(),
        stderr_tail: None,
    }
}

/// A leased analysis ends at its first result: a failure leaves the job to the main engine.
pub async fn result(
    st: &AppState,
    key: &str,
    id: i64,
    req: JobResultRequest,
) -> Result<Json<Value>, AppError> {
    let conflict = || AppError::bare(StatusCode::CONFLICT);
    let attempt = req.attempt as i32;
    if !store::holds(&st.db, id, key, attempt).await? {
        return Err(conflict());
    }
    let made = match (req.ok, req.error, req.analysis) {
        (true, _, Some(r)) => {
            let sheet = (req.out_size as i64, req.out_sha256.unwrap_or_default());
            accept(st, (id, attempt), &r, sheet).await?.map(|()| r)
        }
        (true, _, None) => Err(error(JobErrorClass::Engine, "no analysis in the result")),
        (false, e, _) => {
            Err(e.unwrap_or_else(|| error(JobErrorClass::Engine, "failed without an error")))
        }
    };
    let _ = tokio::fs::remove_file(remote::upload_path(id, attempt, SPRITE_NAME)).await;
    let fin = match made {
        Ok(r) => Finish::done(Some(json!({ KIND: r }))),
        Err(e) => {
            // Stopped for playback, a replaced file or a failed import say nothing about the worker.
            let its_own = !req.ok && !matches!(e.class, JobErrorClass::Busy | JobErrorClass::Stale);
            if its_own || e.class == JobErrorClass::Engine {
                st.queue.rest_analysis(key);
            }
            Finish::skipped(json!({"class": e.class, "message": e.message}), None)
        }
    };
    let mut tx = st.db.begin().await?;
    if !store::lock_leased(&mut tx, id, key, attempt).await? {
        return Err(conflict());
    }
    let ended = worker::end_in(&mut tx, id, &fin).await?;
    tx.commit().await?;
    if let Some(e) = ended {
        worker::announce(st, e).await;
    }
    remote::sweep(st).await;
    st.queue.wake.notify_waiters();
    Ok(Json(json!({})))
}

/// Checks a result against its job and hands a sprite to the main engine, which serves it.
async fn accept(
    st: &AppState,
    (id, attempt): (i64, i32),
    made: &JobResult,
    (size, sha): (i64, String),
) -> Result<Result<(), JobError>, AppError> {
    type Job = (Option<String>, Option<i32>, String, i64, i64);
    let (kind, file, path, in_size, in_mtime): Job = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        r#"SELECT t.payload #>> '{{job,type}}', t."mediaFileId", w."inPath", w."inSize", w."inMtimeMs"
           FROM {FROM} WHERE w."jobId" = $1"#
    )))
    .bind(id)
    .fetch_optional(&st.db)
    .await?
    .ok_or_else(|| AppError::bare(StatusCode::CONFLICT))?;
    let of = match made {
        JobResult::Sprite { .. } => "Sprite",
        JobResult::Fingerprint { .. } => "Fingerprint",
        JobResult::SubtitleOcr { .. } => "SubtitleOcr",
        _ => "",
    };
    if kind.as_deref() != Some(of) {
        return Ok(Err(error(JobErrorClass::Engine, "another kind of result")));
    }
    if snapshot(&path).await.ok() != Some((in_size, in_mtime)) {
        return Ok(Err(error(
            JobErrorClass::Stale,
            "the file changed meanwhile",
        )));
    }
    let (JobResult::Sprite { sprite }, Some(file)) = (made, file) else {
        return Ok(Ok(()));
    };
    let sheet = remote::upload_path(id, attempt, SPRITE_NAME);
    let at = sheet.to_string_lossy();
    if let Some(e) = remote::output_error(st, (id, attempt, SPRITE_NAME), &at, size, &sha).await {
        return Ok(Err(e));
    }
    Ok(import(st, file as u32, &sheet, sprite).await)
}

async fn import(
    st: &AppState,
    file: u32,
    sheet: &Path,
    sprite: &SpriteMeta,
) -> Result<(), JobError> {
    st.engine
        .import_sprite(file, sheet, sprite)
        .await
        .map_err(|e| error(JobErrorClass::Io, format!("sprite not imported: {e}")))
}

#[cfg(test)]
#[path = "offload_tests.rs"]
mod tests;
