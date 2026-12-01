//! Separation on optimization workers: eligibility and the commit of their stems (`karaoke.md` rules 16-17).
use super::jobs::{self as kjobs, Step};
use super::stale::{Stamp, Wants};
use super::{run, store, verified_providers};
use crate::{
    events::SseEvent,
    http::AppError,
    queue::{self, Principal, Worker, store as jobs},
    settings,
    state::AppState,
};
use axum::Json;
use fliks_engine_core::api::{JobError, JobErrorClass, JobPriority, JobResultRequest, STEM_NAMES};
use serde_json::{Value, json};

pub use crate::queue::remote::upload_path;

/// A token worker with the feature and an accepted provider takes `Separate`, unless it failed on the model.
pub fn eligible_now(
    w: &Worker,
    blocked: bool,
    enabled_background: bool,
    background_cpu: bool,
    verified: &[String],
) -> bool {
    let has = |f: &str| w.features.iter().any(|x| x == f);
    enabled_background
        && matches!(w.principal, Principal::Token(_))
        && !blocked
        && has("karaoke-separate")
        && (background_cpu || verified.iter().any(|p| has(&format!("onnx-{p}"))))
}

pub async fn eligible(st: &AppState, key: &str, w: &Worker) -> bool {
    if !matches!(w.principal, Principal::Token(_))
        || !w.features.iter().any(|f| f == "karaoke-separate")
    {
        return false;
    }
    let enabled = settings::flag(&st.db, "karaoke.enabled", false).await
        && settings::flag(&st.db, "karaoke.background", true).await;
    eligible_now(
        w,
        st.queue.karaoke_blocked(key),
        enabled,
        settings::flag(&st.db, "karaoke.background_cpu", false).await,
        &verified_providers(st).await,
    )
}

/// Live workers that take `Separate` jobs now.
pub async fn eligible_workers(st: &AppState) -> usize {
    let mut n = 0;
    for (key, w, _) in st.queue.workers() {
        n += usize::from(eligible(st, &key, &w).await);
    }
    n
}

/// The stamp stems must carry: the main engine's separation model and revision (rule 12a).
pub async fn current_model(st: &AppState) -> Option<Stamp> {
    let models = super::engine_models(st).await.ok()?;
    Wants::of(&models).separate
}

pub fn profile_of(want: &Stamp) -> String {
    format!("karaoke:{}:{}:{}", want.model, want.version, want.revision)
}

fn error(class: JobErrorClass, message: impl Into<String>) -> JobError {
    JobError {
        class,
        message: message.into(),
        stderr_tail: None,
    }
}

fn db(e: sqlx::Error) -> AppError {
    e.into()
}

/// A leased `Separate` ends: a failure goes by its class, stems are verified and kept, the job deleted.
pub async fn result(
    st: &AppState,
    key: &str,
    id: i64,
    req: JobResultRequest,
) -> Result<Json<Value>, AppError> {
    let current = current_model(st).await;
    result_for(st, key, id, req, current.as_ref()).await
}

/// [`result`] against a known main-engine model (`None`: unknown, every job counts as current).
pub async fn result_for(
    st: &AppState,
    key: &str,
    id: i64,
    req: JobResultRequest,
    current: Option<&Stamp>,
) -> Result<Json<Value>, AppError> {
    let attempt = req.attempt as i32;
    let conflict = || AppError::bare(axum::http::StatusCode::CONFLICT);
    let (file, payload, priority): (Option<i32>, Value, i32) = sqlx::query_as(
        r#"SELECT t."mediaFileId", t.payload, t.priority FROM tasks t JOIN worker_jobs w ON w."taskId" = t.id
           WHERE w."jobId" = $1 AND w."workerId" = $2 AND t.attempt = $3 AND t.state = 'running'
             AND t.phase = 'leased'"#,
    )
    .bind(id)
    .bind(key)
    .bind(attempt)
    .fetch_optional(&st.db)
    .await
    .map_err(db)?
    .ok_or_else(conflict)?;
    let e = match (req.ok, req.error, req.separate) {
        (false, Some(e), _) => e,
        (false, None, _) => error(JobErrorClass::Engine, "failed without an error"),
        (true, _, None) => error(JobErrorClass::Engine, "separate result without stems"),
        (true, _, Some(out)) => match verify(st, id, attempt, &out).await {
            Some(e) => e,
            None => {
                return commit(
                    st,
                    key,
                    (id, attempt),
                    (file, &payload, priority),
                    out,
                    current,
                )
                .await;
            }
        },
    };
    if e.class == JobErrorClass::Model && !is_current(st, id, current).await {
        // The job names a version the main engine no longer has: no worker can serve it.
        drop_job(st, key, id, attempt).await.map_err(db)?;
        st.queue.wake.notify_waiters();
        return Ok(Json(json!({})));
    }
    if jobs::fail(&st.db, id, key, attempt, &e).await.map_err(db)? == jobs::Settled::Stale {
        return Err(conflict());
    }
    if e.class == JobErrorClass::Model {
        st.queue.block_karaoke(key);
    }
    after_failure(st).await;
    Ok(Json(json!({})))
}

/// Whether the job's model version is the main engine's installed one.
async fn is_current(st: &AppState, id: i64, current: Option<&Stamp>) -> bool {
    let Some(cur) = current else {
        return true;
    };
    let hash: Option<String> =
        sqlx::query_scalar(r#"SELECT "profileHash" FROM worker_jobs WHERE "jobId" = $1"#)
            .bind(id)
            .fetch_optional(&st.db)
            .await
            .ok()
            .flatten();
    hash.is_none_or(|h| h == profile_of(cur))
}

/// Deletes the leased job (fenced) and its uploads; whether the fence held.
async fn drop_job(st: &AppState, key: &str, id: i64, attempt: i32) -> sqlx::Result<bool> {
    let n = sqlx::query(
        r#"DELETE FROM tasks t USING worker_jobs w WHERE w."taskId" = t.id AND w."jobId" = $1
             AND w."workerId" = $2 AND t.attempt = $3 AND t.state = 'running' AND t.phase = 'leased'"#,
    )
    .bind(id)
    .bind(key)
    .bind(attempt)
    .execute(&st.db)
    .await?
    .rows_affected();
    for name in STEM_NAMES {
        let _ = tokio::fs::remove_file(upload_path(id, attempt, name)).await;
    }
    crate::queue::remote::sweep(st).await;
    crate::tasks::exec::worker::woke(st);
    Ok(n > 0)
}

/// A job that landed `failed` stays: `unprepared` leaves its track out for this model.
async fn after_failure(st: &AppState) {
    crate::tasks::exec::worker::drain(st).await;
    crate::queue::remote::sweep(st).await;
    st.queue.wake.notify_waiters();
}

/// Each stem the host keeps must match its upload (size and SHA-256); a `guide` upload is ignored.
async fn verify(
    st: &AppState,
    id: i64,
    attempt: i32,
    out: &fliks_engine_core::api::SeparateOutput,
) -> Option<JobError> {
    for name in store::KINDS {
        let Some(stem) = out.stems.iter().find(|s| s.name == name) else {
            return Some(error(
                JobErrorClass::Network,
                format!("the {name} stem is missing"),
            ));
        };
        let path = upload_path(id, attempt, name);
        let e = queue::remote::output_error(
            st,
            (id, attempt, name),
            &path.to_string_lossy(),
            stem.size as i64,
            &stem.sha256,
        )
        .await;
        if e.is_some() {
            return e;
        }
    }
    None
}

async fn commit(
    st: &AppState,
    key: &str,
    (id, attempt): (i64, i32),
    (file, payload, priority): (Option<i32>, &Value, i32),
    out: fliks_engine_core::api::SeparateOutput,
    current: Option<&Stamp>,
) -> Result<Json<Value>, AppError> {
    let conflict = || AppError::bare(axum::http::StatusCode::CONFLICT);
    let item = match file {
        Some(f) => store::track_of(&st.db, f)
            .await
            .map_err(db)?
            .map(|i| (f, i)),
        None => None,
    };
    // Stems the main engine counts as outdated would be separated again at once.
    let made = stamp_of(&out);
    let wanted = current.is_none_or(|m| !made.stale(m));
    if current.is_some_and(|m| made.model == m.model && made.version == m.version && !wanted) {
        // An older engine on the worker: it gets no karaoke job until its next hello.
        st.queue.block_karaoke(key);
    }
    if item.is_none() || !wanted {
        tracing::info!(
            job = id,
            ?file,
            wanted,
            "karaoke worker stems discarded: no current track or model"
        );
    }
    let fail = |e: JobError| async move {
        if jobs::fail(&st.db, id, key, attempt, &e).await.map_err(db)? == jobs::Settled::Stale {
            return Err(conflict());
        }
        after_failure(st).await;
        Ok(Json(json!({})))
    };
    let mut moved = vec![];
    if let Some((f, _)) = item.filter(|_| wanted) {
        // The audio the stems are made from, hashed on the main engine (rule 12).
        let audio = match source_audio(st, f, (id, key, attempt)).await {
            Ok(a) => a,
            Err(e) => return fail(error(JobErrorClass::Engine, e)).await,
        };
        moved = match move_stems(st, f, id, attempt, &out, &audio).await {
            Ok(m) => m,
            Err(e) => return fail(error(JobErrorClass::Io, e)).await,
        };
    }
    let rows: Vec<store::New<'_>> = moved.iter().map(|(to, n)| n.as_new(to)).collect();
    let committed = store::commit_stems(st, (id, key, attempt), &rows).await;
    for name in STEM_NAMES {
        let _ = tokio::fs::remove_file(upload_path(id, attempt, name)).await;
    }
    if !matches!(committed, Ok(true)) {
        for (to, _) in &moved {
            let _ = tokio::fs::remove_file(to).await;
        }
        return Err(committed.map_err(db).err().unwrap_or_else(conflict));
    }
    if out.provider == "cpu" && !settings::flag(&st.db, "karaoke.background_cpu", false).await {
        st.queue.block_karaoke(key);
    }
    crate::queue::remote::sweep(st).await;
    run::evict(st).await;
    queue::emit_managers(st, SseEvent::OptimizeQueueChanged {}).await;
    let chain = match file {
        Some(f) => kjobs::meta_of(st, payload, f).await.map(|m| (f, m)),
        None => None,
    };
    match chain {
        Some((f, meta)) => {
            kjobs::advance(st, f, meta, priority, (Step::Separate, id)).await;
        }
        None => {
            kjobs::settle(&st.db, id).await;
        }
    }
    Ok(Json(json!({})))
}

/// [`store::audio_sha256`] of `file` as the library holds it now; the lease is renewed meanwhile,
/// the worker having stopped its heartbeats.
async fn source_audio(
    st: &AppState,
    file: i32,
    (id, key, attempt): (i64, &str, i32),
) -> Result<String, String> {
    let (path, _) = crate::ingest::post_import::file_path(st, file)
        .await
        .map_err(|e| e.to_string())?
        .ok_or("the file has no contained path")?;
    let decode = store::audio_sha256(st, file, &path, JobPriority::Normal);
    tokio::pin!(decode);
    let every = std::time::Duration::from_secs(u64::from(jobs::HEARTBEAT_S));
    loop {
        tokio::select! {
            r = &mut decode => return r.map_err(|e| e.to_string()),
            () = tokio::time::sleep(every) => {
                let _ = jobs::heartbeat(&st.db, id, key, attempt, 1.0, false, None).await;
            }
        }
    }
}

fn stamp_of(out: &fliks_engine_core::api::SeparateOutput) -> Stamp {
    Stamp {
        model: out.model.clone(),
        version: out.model_version.clone(),
        revision: out.revision,
    }
}

/// One stem moved next to the others of its file, to be recorded.
pub struct Moved {
    kind: &'static str,
    size: i64,
    model: String,
    model_version: String,
    provider: String,
    duration_ms: i32,
    file: i32,
    revision: u32,
    audio: String,
}

impl Moved {
    fn as_new<'a>(&'a self, path: &'a str) -> store::New<'a> {
        store::New {
            file: self.file,
            kind: self.kind,
            model: &self.model,
            model_version: &self.model_version,
            provider: &self.provider,
            path,
            size: self.size,
            duration_ms: self.duration_ms,
            revision: self.revision,
            audio: Some(&self.audio),
        }
    }
}

/// Moves the uploads of the missing kinds next to the stems of the file (none when they are valid).
async fn move_stems(
    st: &AppState,
    file: i32,
    id: i64,
    attempt: i32,
    out: &fliks_engine_core::api::SeparateOutput,
    audio: &str,
) -> Result<Vec<(String, Moved)>, String> {
    let missing = store::missing(&st.db, file, Some(&stamp_of(out)))
        .await
        .map_err(|e| e.to_string())?;
    if missing.is_empty() {
        return Ok(vec![]);
    }
    let dir = store::file_dir(file);
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| e.to_string())?;
    let tag = crate::config::random_hex(4);
    let mut moved: Vec<(String, Moved)> = vec![];
    for name in missing {
        let stem = out
            .stems
            .iter()
            .find(|s| s.name == name)
            .ok_or("stem missing")?;
        let to = dir.join(format!("{name}-{tag}.opus"));
        if let Err(e) = tokio::fs::rename(upload_path(id, attempt, name), &to).await {
            for (p, _) in &moved {
                let _ = tokio::fs::remove_file(p).await;
            }
            return Err(e.to_string());
        }
        moved.push((
            to.to_string_lossy().into_owned(),
            Moved {
                kind: name,
                size: stem.size as i64,
                model: out.model.clone(),
                model_version: out.model_version.clone(),
                provider: out.provider.clone(),
                duration_ms: (out.duration_seconds * 1000.0).round() as i32,
                file,
                revision: out.revision,
                audio: audio.to_owned(),
            },
        ));
    }
    Ok(moved)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn worker(principal: Principal, features: &[&str]) -> Worker {
        Worker {
            principal,
            engine_version: "1".into(),
            devices: vec![],
            features: features.iter().map(|f| (*f).to_owned()).collect(),
        }
    }

    #[test]
    fn eligibility_needs_a_token_worker_the_feature_and_an_accepted_provider() {
        let tok = || Principal::Token(1);
        let verified = ["cuda".to_owned()];
        let ok = |w: &Worker, blocked, bg, cpu| eligible_now(w, blocked, bg, cpu, &verified);
        let gpu = worker(tok(), &["karaoke-separate", "onnx-cuda"]);
        assert!(ok(&gpu, false, true, false));
        assert!(!ok(&gpu, true, true, false), "blocked");
        assert!(!ok(&gpu, false, false, false), "background off");
        assert!(!ok(
            &worker(Principal::Local, &["karaoke-separate", "onnx-cuda"]),
            false,
            true,
            false
        ));
        assert!(
            !ok(&worker(tok(), &["onnx-cuda"]), false, true, false),
            "no feature"
        );
        let cpu_only = worker(tok(), &["karaoke-separate", "onnx-cpu"]);
        assert!(!ok(&cpu_only, false, true, false));
        assert!(
            ok(&cpu_only, false, true, true),
            "background_cpu accepts it"
        );
    }
}
