//! Queueing: "Queue", "Optimize…", "Force re-encode" and "Retry" write resolved jobs (plan and codec included).
use super::ocr;
use crate::{
    events::SseEvent,
    ingest::fsx,
    optimize::{diff, select},
    state::AppState,
    tasks::{
        TaskError,
        exec::{
            TaskCtx,
            worker::{self, NewWorkerJob},
        },
        model::{NewTask, Origin},
        store::{self, Entry},
    },
};
use fliks_engine_core::api::{MediaInfo, OptimizePayload, OptimizePlan};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::Row;
use std::time::UNIX_EPOCH;

/// The library's profile as a comparison context; none only when it has no profile.
pub(crate) async fn context(st: &AppState, library: i32) -> sqlx::Result<Option<select::Context>> {
    let row = sqlx::query(
        r#"SELECT l."allowRename" AS allow_rename, p.document FROM libraries l
           JOIN optimize_profiles p ON p.id = l."optimizeProfileId" WHERE l.id = $1"#,
    )
    .bind(library)
    .fetch_optional(&st.db)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let profile = serde_json::from_value(row.get("document")).map_err(|e| {
        sqlx::Error::Decode(format!("optimize profile of library #{library}: {e}").into())
    })?;
    select::Context::load(
        &st.db,
        profile,
        row.get("allow_rename"),
        &st.queue.capabilities(),
    )
    .await
    .map(Some)
}

/// The plan of a difference, with the OCR it needs (`OcrPending` while that runs), and the hash of what it changes.
async fn planned(
    st: &AppState,
    ctx: &select::Context,
    l: &Loaded,
    d: &diff::Diff,
) -> Result<(OptimizePlan, String), Outcome> {
    let extra = if d
        .changes
        .iter()
        .any(|c| matches!(c, diff::Change::Ocr { .. }))
    {
        let o = ocr::extra_subtitles(st, &l.folder, &l.info, l.id, ctx.force).await;
        if o.pending {
            return Err(Outcome::OcrPending);
        }
        o.done
    } else {
        vec![]
    };
    let plan = d
        .plan(&ctx.profile, &l.info, &ctx.audio_playable, &extra)
        .ok_or(Outcome::NothingToDo)?;
    let json = serde_json::to_string(&d.changes).map_err(|_| Outcome::NothingToDo)?;
    Ok((plan, crate::device_tokens::hash(&json)[..16].to_owned()))
}

pub(super) struct Loaded {
    pub id: i32,
    pub info: MediaInfo,
    folder: String,
    snap: Snapshot,
}

pub(super) async fn load(
    st: &AppState,
    id: i32,
    skip_hardlinked: bool,
) -> sqlx::Result<Result<Loaded, Outcome>> {
    let row = sqlx::query(
        r#"SELECT f."relativePath" AS rel, f."streamInfo" AS info, lf.path AS folder, f.size, f."mtimeMs" AS mtime
           FROM media_files f JOIN library_folders lf ON lf.id = f."folderId" WHERE f.id = $1"#,
    )
    .bind(id)
    .fetch_optional(&st.db)
    .await?;
    let Some(row) = row else {
        return Ok(Err(Outcome::Missing));
    };
    let info = row
        .get::<Option<serde_json::Value>, _>("info")
        .and_then(|v| serde_json::from_value::<MediaInfo>(v).ok());
    let Some(info) = info else {
        return Ok(Err(Outcome::Unprobed));
    };
    let (folder, rel): (String, String) = (row.get("folder"), row.get("rel"));
    let snap = match fsx::locate(&folder, &rel) {
        Some(abs) => snapshot(abs).await,
        None => None,
    };
    let (size, mtime): (i64, Option<i64>) = (row.get("size"), row.get("mtime"));
    Ok(match snap {
        Some(snap) if snap.symlink || (skip_hardlinked && snap.nlink > 1) => Err(Outcome::Shared),
        Some(snap) if snap.size != size || mtime.is_some_and(|m| m != snap.mtime_ms) => {
            Err(Outcome::Stale)
        }
        Some(snap) => Ok(Loaded {
            id,
            info,
            folder,
            snap,
        }),
        None => Err(Outcome::Missing),
    })
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Queued,
    /// An active job already exists for the file.
    Active,
    /// No such file, or not readable on disk.
    Missing,
    /// The file has no probe, so no plan.
    Unprobed,
    /// Nothing to resolve: the file already matches.
    NothingToDo,
    /// A symlink, or a hard-linked file the profile leaves alone: an external tool owns the bytes.
    Shared,
    /// The file on disk is not the one the probe describes: a rescan first.
    Stale,
    /// The OCR of its image tracks is running: queue the file again once it is done.
    OcrPending,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Queued {
    pub media_file_id: i32,
    pub outcome: Outcome,
    pub job_id: Option<i64>,
}

pub(super) fn done(media_file_id: i32, outcome: Outcome) -> Queued {
    Queued {
        media_file_id,
        outcome,
        job_id: None,
    }
}

pub struct Snapshot {
    pub path: String,
    pub size: i64,
    pub mtime_ms: i64,
    pub dev: Option<i64>,
    pub ino: Option<i64>,
    pub nlink: u64,
    /// The library entry itself is a symlink.
    pub symlink: bool,
}

/// The identity the worker checks again before it swaps anything (`stale`).
pub async fn snapshot(abs: std::path::PathBuf) -> Option<Snapshot> {
    tokio::task::spawn_blocking(move || stat(&abs)).await.ok()?
}

fn stat(abs: &std::path::Path) -> Option<Snapshot> {
    let symlink = std::fs::symlink_metadata(abs).is_ok_and(|m| m.file_type().is_symlink());
    let (real, meta) = fsx::regular_source(abs).ok()?;
    let mtime_ms = meta
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_millis() as i64;
    #[cfg(unix)]
    let (dev, ino, nlink) = {
        use std::os::unix::fs::MetadataExt;
        (
            Some(meta.dev() as i64),
            Some(meta.ino() as i64),
            meta.nlink(),
        )
    };
    #[cfg(not(unix))]
    let (dev, ino, nlink) = (None, None, 1);
    Some(Snapshot {
        path: real.to_string_lossy().into_owned(),
        size: meta.len() as i64,
        mtime_ms,
        dev,
        ino,
        nlink,
        symlink,
    })
}

/// Where a job hangs: a batch root as parent, or the origin of a root job.
pub(super) struct Src {
    pub parent: Option<i64>,
    pub origin: Origin,
}

impl Src {
    pub fn of(origin: Origin) -> Self {
        Self {
            parent: None,
            origin,
        }
    }

    pub fn child(root: i64) -> Self {
        Self::of(Origin::system()).under(root)
    }

    fn under(mut self, root: i64) -> Self {
        self.parent = Some(root);
        self
    }
}

fn db_err(e: TaskError) -> sqlx::Error {
    match e {
        TaskError::Db(e) => e,
        e => sqlx::Error::Protocol(e.to_string()),
    }
}

/// Queues one job per file, a file at a time so one failure does not hide the rest.
pub async fn queue_files(
    st: &AppState,
    ids: &[i32],
    force: bool,
    priority: i32,
) -> sqlx::Result<Vec<Queued>> {
    let src = Src::of(Origin::manual(None));
    let mut out = Vec::with_capacity(ids.len());
    for &id in ids {
        let q = queue_one(st, id, force, priority, false, None, &src).await?;
        if q.outcome == Outcome::OcrPending {
            mark_review(st, id).await?;
        }
        out.push(q);
    }
    st.queue.wake.notify_waiters();
    super::emit_managers(st, SseEvent::OptimizeQueueChanged {}).await;
    Ok(out)
}

/// A new file of a library that optimizes them: queued now, to start once it is `min_age_days` old.
pub async fn queue_new(st: &AppState, id: i32) -> sqlx::Result<Queued> {
    let src = Src::of(Origin::system());
    queue_new_cached(st, id, &mut Cache::new(), super::priority::NORMAL, &src).await
}

/// Each library's `Context`, loaded once for a pass over many files.
pub type Cache = std::collections::HashMap<i32, Option<select::Context>>;

pub(super) async fn queue_new_cached(
    st: &AppState,
    id: i32,
    cache: &mut Cache,
    priority: i32,
    src: &Src,
) -> sqlx::Result<Queued> {
    let q = queue_one(st, id, false, priority, true, Some(cache), src).await?;
    if matches!(q.outcome, Outcome::Shared | Outcome::OcrPending) {
        mark_review(st, id).await?;
    }
    if q.outcome == Outcome::Queued {
        st.queue.wake.notify_waiters();
        super::emit_managers(st, SseEvent::OptimizeQueueChanged {}).await;
    }
    Ok(q)
}

/// Once per file: `shared` files are looked at again by the review pass, `ocr_pending` ones are queued
/// when their OCR ends.
async fn mark_review(st: &AppState, id: i32) -> sqlx::Result<()> {
    let r = sqlx::query(
        r#"INSERT INTO media_file_optimization ("mediaFileId", "reviewSharedAt") VALUES ($1, now())
           ON CONFLICT ("mediaFileId") DO UPDATE SET "reviewSharedAt" = now()
           WHERE media_file_optimization."reviewSharedAt" IS NULL"#,
    )
    .bind(id)
    .execute(&st.db)
    .await?;
    if r.rows_affected() > 0 {
        super::watch::changed();
    }
    Ok(())
}

/// The OCR of a file's tracks ended (done or failed): a file that waited for it is queued now.
pub async fn after_ocr(st: &AppState, file: i32) {
    let waited = sqlx::query(
        r#"UPDATE media_file_optimization SET "reviewSharedAt" = NULL
           WHERE "mediaFileId" = $1 AND "reviewSharedAt" IS NOT NULL"#,
    )
    .bind(file)
    .execute(&st.db)
    .await;
    if waited.is_ok_and(|w| w.rows_affected() > 0)
        && let Err(e) = queue_files(st, &[file], false, 0).await
    {
        tracing::warn!(file, "queueing after the OCR failed: {e}");
    }
}

async fn queue_one(
    st: &AppState,
    id: i32,
    force: bool,
    priority: i32,
    new_file: bool,
    cache: Option<&mut Cache>,
    src: &Src,
) -> sqlx::Result<Queued> {
    let library: Option<i32> = sqlx::query_scalar(
        r#"SELECT m."libraryId" FROM media_files f JOIN media m ON m.id = f."mediaId"
           JOIN libraries l ON l.id = m."libraryId"
           WHERE f.id = $1
             AND (NOT $2 OR (l."optimizeNewFiles" AND f."createdAt" >= l."optimizeNewFilesSince"))"#,
    )
    .bind(id)
    .bind(new_file)
    .fetch_optional(&st.db)
    .await?;
    let Some(library) = library else {
        return Ok(done(id, Outcome::Missing));
    };
    let loaded = match cache {
        Some(c) => match c.get(&library) {
            Some(x) => x.clone(),
            None => c
                .entry(library)
                .or_insert(context(st, library).await?)
                .clone(),
        },
        None => context(st, library).await?,
    };
    let Some(mut ctx) = loaded else {
        return Ok(done(id, Outcome::NothingToDo));
    };
    ctx.force = force;
    // The age gate becomes the job's `notBefore`: the file is queued now and waits.
    let min_age = if new_file {
        std::mem::take(&mut ctx.profile.eligible.min_age_days)
    } else {
        0
    };
    let l = match load(st, id, ctx.profile.eligible.skip_hardlinked).await? {
        Ok(l) => l,
        Err(o) => return Ok(done(id, o)),
    };
    let mut found = None;
    select::analyze(&st.db, library, Some(&[id]), &ctx, |c| {
        found = Some(c.outcome)
    })
    .await?;
    let Some(diff::Outcome::Diff(d)) = found else {
        return Ok(done(id, Outcome::NothingToDo));
    };
    insert(st, &ctx, &l, &d, priority, min_age, src).await
}

/// Every file of a library with a difference: the count now, the queueing in an `OptimizeBatch` root
/// (the OCR of image tracks can take long).
pub async fn queue_library(
    st: &AppState,
    library: i32,
    priority: i32,
    user: Option<i32>,
) -> sqlx::Result<usize> {
    let Some(ctx) = context(st, library).await? else {
        return Ok(0);
    };
    let mut n = 0;
    select::analyze(&st.db, library, None, &ctx, |c| {
        n += usize::from(matches!(c.outcome, diff::Outcome::Diff(_)));
    })
    .await?;
    if n > 0 {
        let batch = json!({"mode": "library", "libraryId": library, "priority": priority});
        start_batch(st, batch, priority, Origin::manual(user))
            .await
            .map_err(db_err)?;
    }
    Ok(n)
}

/// An `OptimizeBatch` root; a batch with the same key still active takes the payload.
pub(super) async fn start_batch(
    st: &AppState,
    payload: Value,
    priority: i32,
    origin: Origin,
) -> Result<(), TaskError> {
    let new = NewTask::new("OptimizeBatch")
        .payload(payload)
        .priority(priority.clamp(-10, 3))
        .origin(origin);
    store::insert(&st.db, new, Entry::Call).await?;
    st.tasks.wake();
    st.tasks.changed(&st.hub);
    Ok(())
}

const CHUNK: usize = 50;

enum Todo {
    Optimize(i32, diff::Diff),
    New(i32),
    Verify(i32),
}

impl Todo {
    fn file(&self) -> i32 {
        match self {
            Self::Optimize(id, _) | Self::New(id) | Self::Verify(id) => *id,
        }
    }
}

/// The body of an `OptimizeBatch`: one worker job per file under the root, in chunks. A resumed body
/// skips the files that already have a child.
pub async fn batch(ctx: TaskCtx) -> Result<Option<Value>, TaskError> {
    let (st, root) = (&ctx.st, ctx.row.id);
    let p = &ctx.row.payload;
    let mode = p["mode"].as_str().unwrap_or_default();
    let priority = p["priority"].as_i64().unwrap_or(0) as i32;
    let mut library_ctx = None;
    let mut todo = vec![];
    match mode {
        "library" => {
            let library = p["libraryId"].as_i64().unwrap_or(0) as i32;
            if let Some(c) = context(st, library).await? {
                select::analyze(&st.db, library, None, &c, |f| {
                    if let diff::Outcome::Diff(d) = f.outcome {
                        todo.push(Todo::Optimize(f.media_file_id, d));
                    }
                })
                .await?;
                library_ctx = Some(c);
            }
        }
        "review" => {
            todo = super::auto::review_ids(st, 0, i64::MAX)
                .await?
                .into_iter()
                .map(Todo::New)
                .collect();
        }
        "verify" => {
            todo = serde_json::from_value::<Vec<i32>>(p["files"].clone())
                .unwrap_or_default()
                .into_iter()
                .map(Todo::Verify)
                .collect();
        }
        _ => {}
    }
    let had: Vec<i32> = sqlx::query_scalar(
        r#"SELECT "mediaFileId" FROM tasks WHERE "parentId" = $1 AND "mediaFileId" IS NOT NULL"#,
    )
    .bind(root)
    .fetch_all(&st.db)
    .await?;
    todo.retain(|t| !had.contains(&t.file()));
    let total = (had.len() + todo.len()) as u64;
    sqlx::query(
        r#"UPDATE tasks SET result = COALESCE(result, '{}'::jsonb)
             || jsonb_build_object('counts', jsonb_build_object('total', $2::bigint)) WHERE id = $1"#,
    )
    .bind(root)
    .bind(total as i64)
    .execute(&st.db)
    .await?;
    let src = Src::child(root);
    let mut cache = Cache::new();
    let mut seen = had.len() as u64;
    for (n, chunk) in todo.chunks(CHUNK).enumerate() {
        if n > 0 && mode == "review" {
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
        }
        ctx.reset_recoveries().await?;
        for t in chunk {
            let queued = match (t, &library_ctx) {
                (Todo::Optimize(id, d), Some(c)) => {
                    match load(st, *id, c.profile.eligible.skip_hardlinked).await {
                        Ok(Ok(l)) => insert(st, c, &l, d, priority, 0, &src).await,
                        Ok(Err(o)) => Ok(done(*id, o)),
                        Err(e) => Err(e),
                    }
                }
                (Todo::New(id), _) => queue_new_cached(st, *id, &mut cache, priority, &src).await,
                (Todo::Verify(id), _) => super::auto::verify_one(st, *id, priority, &src).await,
                (Todo::Optimize(id, _), None) => Ok(done(*id, Outcome::NothingToDo)),
            };
            if let Err(e) = queued {
                tracing::warn!(file = t.file(), "batch queueing: {e}");
            }
        }
        seen += chunk.len() as u64;
        ctx.report(seen, Some(total));
    }
    st.queue.wake.notify_waiters();
    super::emit_managers(st, SseEvent::OptimizeQueueChanged {}).await;
    Ok(None)
}

async fn insert(
    st: &AppState,
    ctx: &select::Context,
    l: &Loaded,
    d: &diff::Diff,
    priority: i32,
    min_age_days: u32,
    src: &Src,
) -> sqlx::Result<Queued> {
    let (plan, hash) = match planned(st, ctx, l, d).await {
        Ok(p) => p,
        Err(o) => return Ok(done(l.id, o)),
    };
    let payload = json!(OptimizePayload {
        info: l.info.clone(),
        plan,
        staged_path: None,
        input_url: None,
        input_token: None,
    });
    let diff = serde_json::to_value(d).ok();
    insert_job(
        st,
        "optimize",
        l,
        payload,
        diff,
        &hash,
        priority,
        min_age_days,
        src,
    )
    .await
}

/// The one write of a job: it joins the file's active job when there is one. `notBefore` is the file's
/// creation plus `min_age_days`.
#[allow(clippy::too_many_arguments)]
pub(super) async fn insert_job(
    st: &AppState,
    kind: &str,
    l: &Loaded,
    payload: Value,
    diff: Option<Value>,
    hash: &str,
    priority: i32,
    min_age_days: u32,
    src: &Src,
) -> sqlx::Result<Queued> {
    let (id, snap) = (l.id, &l.snap);
    let not_before = if min_age_days > 0 {
        sqlx::query_scalar::<_, chrono::DateTime<chrono::Utc>>(
            r#"SELECT ("createdAt" + make_interval(days => $2))::timestamptz FROM media_files WHERE id = $1"#,
        )
        .bind(id)
        .bind(min_age_days as i32)
        .fetch_optional(&st.db)
        .await?
    } else {
        None
    };
    let mut job = NewWorkerJob::new(kind, payload, hash);
    job.media_file_id = Some(id);
    job.priority = priority;
    job.parent = src.parent;
    job.origin = src.origin.clone();
    job.in_path = Some(snap.path.clone());
    job.in_size = Some(snap.size);
    job.in_mtime_ms = Some(snap.mtime_ms);
    job.in_dev = snap.dev;
    job.in_ino = snap.ino;
    job.diff = diff;
    job.not_before = not_before;
    let out = worker::enqueue(st, job).await.map_err(db_err)?;
    Ok(if out.joined {
        done(id, Outcome::Active)
    } else {
        Queued {
            media_file_id: id,
            outcome: Outcome::Queued,
            job_id: Some(out.job_id),
        }
    })
}

/// "Retry": a `failed` or `skipped` encode goes back to the queue with a fresh source snapshot, or `None` when it
/// is not retryable (or another job of the file is active).
pub async fn retry(st: &AppState, id: i64) -> sqlx::Result<Option<()>> {
    let row = sqlx::query(
        r#"SELECT kind, "mediaFileId", payload, result, "profileHash", priority, diff, "inPath", "inSize", "inMtimeMs"
           FROM optimize_encodes WHERE "jobId" = $1 AND outcome IN ('failed', 'skipped')
             AND "mediaFileId" IS NOT NULL AND COALESCE(error->>'class', '') NOT IN ('shared', 'ocr_pending')"#,
    )
    .bind(id)
    .fetch_optional(&st.db)
    .await?;
    let Some(row) = row else { return Ok(None) };
    let in_path: Option<String> = row.get("inPath");
    let snap = match &in_path {
        Some(p) => snapshot(p.into()).await,
        None => None,
    };
    // The plan addresses streams by index: a replaced file needs a new job, not this one.
    let Some(snap) = snap.filter(|s| {
        row.get::<Option<i64>, _>("inSize") == Some(s.size)
            && row.get::<Option<i64>, _>("inMtimeMs") == Some(s.mtime_ms)
    }) else {
        return Ok(None);
    };
    let mut job = NewWorkerJob::new(
        row.get::<String, _>("kind"),
        super::store::retry_payload(
            row.get("payload"),
            row.get::<Option<Value>, _>("result").as_ref(),
        ),
        row.get::<String, _>("profileHash"),
    );
    job.media_file_id = row.get("mediaFileId");
    job.priority = row.get("priority");
    job.origin = Origin::manual(None);
    job.in_path = in_path;
    job.in_size = Some(snap.size);
    job.in_mtime_ms = Some(snap.mtime_ms);
    job.in_dev = snap.dev;
    job.in_ino = snap.ino;
    job.diff = row.get("diff");
    if worker::enqueue(st, job).await.map_err(db_err)?.joined {
        return Ok(None);
    }
    sqlx::query(r#"DELETE FROM optimize_encodes WHERE "jobId" = $1"#)
        .bind(id)
        .execute(&st.db)
        .await?;
    st.queue.wake.notify_waiters();
    Ok(Some(()))
}

#[cfg(all(test, unix))]
mod tests {
    use super::stat;

    #[test]
    fn a_symlink_and_a_hard_link_are_seen_before_anything_is_queued() {
        let dir = std::env::temp_dir().join(format!("fliks-snap-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (real, link, hard) = (dir.join("a.mkv"), dir.join("s.mkv"), dir.join("h.mkv"));
        std::fs::write(&real, b"x").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        std::fs::hard_link(&real, &hard).unwrap();
        assert!(stat(&link).unwrap().symlink);
        let plain = stat(&hard).unwrap();
        assert!(!plain.symlink && plain.nlink == 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
