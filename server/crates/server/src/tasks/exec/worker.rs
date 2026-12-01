//! The worker executor: leased jobs (optimize, verify, karaoke steps) are tasks the dispatcher never starts.
//! The lease protocol lives in `S/queue`; a job enters here (`enqueue`) and leaves here (`end`).
use crate::{
    state::AppState,
    sync::MutexExt,
    tasks::{
        TaskError, dispatcher,
        model::{NewTask, Origin, TaskRow, TaskState},
        store::{self, Ended, Entry},
    },
};
use chrono::{DateTime, Utc};
use serde_json::{Map, Value, json};
use sqlx::{PgPool, Postgres, Transaction};
use std::sync::Mutex;

type Tx<'a> = Transaction<'a, Postgres>;

/// An active worker job: its task and its lease row.
pub const FROM: &str = r#"tasks t JOIN worker_jobs w ON w."taskId" = t.id"#;

/// The wire state (`queued`, `leased`, `staged`, `committing`, or the task's final state) of a row of [`FROM`].
pub const LEGACY_STATE: &str = "CASE WHEN t.state = 'running' THEN t.phase ELSE t.state END";

/// The task behind a wire job id.
pub async fn task_id_of(db: &PgPool, job_id: i64) -> sqlx::Result<Option<i64>> {
    sqlx::query_scalar(r#"SELECT "taskId" FROM worker_jobs WHERE "jobId" = $1"#)
        .bind(job_id)
        .fetch_optional(db)
        .await
}

#[derive(Debug, Clone)]
pub struct NewWorkerJob {
    pub kind: String,
    pub media_file_id: Option<i32>,
    pub payload: Value,
    pub profile_hash: String,
    /// A band (`band::*`), clamped into -10..=3.
    pub priority: i32,
    pub parent: Option<i64>,
    pub origin: Origin,
    pub in_path: Option<String>,
    pub in_size: Option<i64>,
    pub in_mtime_ms: Option<i64>,
    pub in_dev: Option<i64>,
    pub in_ino: Option<i64>,
    pub diff: Option<Value>,
    pub not_before: Option<DateTime<Utc>>,
}

impl NewWorkerJob {
    pub fn new(kind: impl Into<String>, payload: Value, profile_hash: impl Into<String>) -> Self {
        Self {
            kind: kind.into(),
            media_file_id: None,
            payload,
            profile_hash: profile_hash.into(),
            priority: crate::tasks::band::NORMAL,
            parent: None,
            origin: Origin::system(),
            in_path: None,
            in_size: None,
            in_mtime_ms: None,
            in_dev: None,
            in_ino: None,
            diff: None,
            not_before: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnqueuedJob {
    /// The wire id.
    pub job_id: i64,
    pub task_id: i64,
    /// The job was already active for the file.
    pub joined: bool,
}

/// Inserts the task and its lease row in the caller's transaction, or joins the file's active job.
/// A unique violation aborts the transaction; the caller wakes the queue after its commit.
pub async fn enqueue_in(tx: &mut Tx<'_>, job: &NewWorkerJob) -> Result<EnqueuedJob, TaskError> {
    let mut payload = job.payload.clone();
    if let (Some(file), Some(obj)) = (job.media_file_id, payload.as_object_mut()) {
        obj.insert("mediaFileId".into(), json!(file));
    }
    let mut new = NewTask::new(&job.kind)
        .payload(payload)
        .priority(job.priority.clamp(-10, 3))
        .origin(job.origin.clone());
    new.media_file_id = job.media_file_id;
    new.parent = job.parent;
    new.not_before = job.not_before;
    let out = store::insert_in(tx, &new, Entry::Call).await?;
    if out.joined {
        let job_id = sqlx::query_scalar(r#"SELECT "jobId" FROM worker_jobs WHERE "taskId" = $1"#)
            .bind(out.id)
            .fetch_one(&mut **tx)
            .await?;
        return Ok(EnqueuedJob {
            job_id,
            task_id: out.id,
            joined: true,
        });
    }
    let job_id = sqlx::query_scalar(
        r#"INSERT INTO worker_jobs ("taskId", "profileHash", "inPath", "inSize", "inMtimeMs", "inDev", "inIno", diff)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING "jobId""#,
    )
    .bind(out.id)
    .bind(&job.profile_hash)
    .bind(&job.in_path)
    .bind(job.in_size)
    .bind(job.in_mtime_ms)
    .bind(job.in_dev)
    .bind(job.in_ino)
    .bind(&job.diff)
    .fetch_one(&mut **tx)
    .await?;
    Ok(EnqueuedJob {
        job_id,
        task_id: out.id,
        joined: false,
    })
}

/// One job in its own transaction, then the wake-ups.
pub async fn enqueue(st: &AppState, job: NewWorkerJob) -> Result<EnqueuedJob, TaskError> {
    for _ in 0..3 {
        let mut tx = st.db.begin().await?;
        match enqueue_in(&mut tx, &job).await {
            Ok(out) => {
                tx.commit().await?;
                woke(st);
                return Ok(out);
            }
            Err(TaskError::Db(e)) if store::is_unique_violation(&e) => {}
            Err(e) => return Err(e),
        }
    }
    Err(TaskError::Failed("dedupe key contended".into()))
}

/// After a commit that added or moved worker jobs.
pub fn woke(st: &AppState) {
    st.tasks.changed(&st.hub);
    crate::queue::watch::changed();
}

/// How a job ends; `result` keys are merged into what the task already holds.
#[derive(Debug, Clone)]
pub struct Finish {
    pub state: TaskState,
    pub error: Option<Value>,
    pub result: Option<Value>,
    /// The attempt counts as a failure of the job (`failures + 1`).
    pub real_failure: bool,
}

impl Finish {
    fn to(state: TaskState, error: Option<Value>, result: Option<Value>) -> Self {
        Self {
            state,
            error,
            result,
            real_failure: false,
        }
    }

    pub fn done(result: Option<Value>) -> Self {
        Self::to(TaskState::Done, None, result)
    }

    pub fn skipped(error: Value, result: Option<Value>) -> Self {
        Self::to(TaskState::Skipped, Some(error), result)
    }

    pub fn failed(error: Value, result: Option<Value>, real_failure: bool) -> Self {
        Self {
            real_failure,
            ..Self::to(TaskState::Failed, Some(error), result)
        }
    }

    pub fn cancelled(error: Value) -> Self {
        Self::to(TaskState::Cancelled, Some(error), None)
    }
}

const ENCODE_COLS: &str = r#""jobId", kind, outcome, "mediaFileId", payload, "profileHash", priority, attempt, failures,
    "deviceId", "runsOn", error, result, diff, "inPath", "inSize", "inMtimeMs", "inDev", "inIno", "stagedPath",
    "outSize", "outSha256", "trashPath", "trashPurgedAt", "ocrTrash", "ocrPurgedAt", "restoreJournal", "restoredAt",
    "createdAt", "startedAt", "encodedAt", "finishedAt""#;

const ENCODE_SELECT: &str = r#"w."jobId", t.kind, t.state, t."mediaFileId", t.payload, w."profileHash", t.priority,
    t.attempt, w.failures, w."deviceId", w."runsOn", t.error,
    t.result - 'trashPath' - 'trashPurgedAt' - 'ocrTrash' - 'ocrPurgedAt' - 'restore' - 'restoredAt', w.diff,
    w."inPath", w."inSize", w."inMtimeMs", w."inDev", w."inIno", w."stagedPath", w."outSize", w."outSha256",
    t.result ->> 'trashPath', (t.result ->> 'trashPurgedAt')::timestamptz, t.result -> 'ocrTrash',
    (t.result ->> 'ocrPurgedAt')::timestamptz, t.result -> 'restore', (t.result ->> 'restoredAt')::timestamptz,
    t."createdAt", t."startedAt", w."encodedAt", now()"#;

/// Ends the active job in the caller's transaction (the caller holds the lease fence): task state, fact row,
/// retention. `None` when the job already ended. Announce the result with [`announce`] after the commit.
pub async fn end_in(tx: &mut Tx<'_>, job_id: i64, fin: &Finish) -> sqlx::Result<Option<Ended>> {
    let Some(row) = sqlx::query_as::<_, TaskRow>(sqlx::AssertSqlSafe(format!(
        r#"SELECT t.* FROM {FROM} WHERE w."jobId" = $1 AND t.state IN ('queued', 'running') FOR UPDATE OF t"#
    )))
    .bind(job_id)
    .fetch_optional(&mut **tx)
    .await?
    else {
        return Ok(None);
    };
    let mut result: Map<String, Value> = match row.result.clone() {
        Some(Value::Object(o)) => o,
        _ => Map::new(),
    };
    if let Some(Value::Object(extra)) = &fin.result {
        result.extend(extra.clone());
    }
    let result = (!result.is_empty()).then_some(Value::Object(result));
    let state = fin.state;
    sqlx::query(
        r#"UPDATE tasks SET state = $2, error = $3, result = $4, phase = NULL, "endedAt" = now() WHERE id = $1"#,
    )
    .bind(row.id)
    .bind(state.as_str())
    .bind(&fin.error)
    .bind(&result)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        r#"UPDATE worker_jobs SET "leaseUntil" = NULL, failures = failures + $3,
             progress = CASE WHEN $2 IN ('done', 'skipped') THEN 1 ELSE progress END,
             "stagedPath" = CASE WHEN $2 = 'done' THEN NULL ELSE "stagedPath" END
           WHERE "taskId" = $1"#,
    )
    .bind(row.id)
    .bind(state.as_str())
    .bind(i32::from(fin.real_failure))
    .execute(&mut **tx)
    .await?;
    if state != TaskState::Cancelled {
        write_fact(tx, &row, state, fin).await?;
    }
    let mut deleted = false;
    if row.is_root()
        && state != TaskState::Cancelled
        && !store::keeps_history(
            crate::tasks::kinds::lookup(&row.kind),
            row.origin_kind,
            state,
            0,
            false,
        )
    {
        sqlx::query("DELETE FROM tasks WHERE id = $1")
            .bind(row.id)
            .execute(&mut **tx)
            .await?;
        deleted = true;
    }
    Ok(Some(Ended {
        row,
        state,
        error: fin.error.clone(),
        result,
        deleted,
    }))
}

async fn write_fact(
    tx: &mut Tx<'_>,
    row: &TaskRow,
    state: TaskState,
    fin: &Finish,
) -> sqlx::Result<()> {
    if matches!(row.kind.as_str(), "optimize" | "verify") {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            r#"INSERT INTO optimize_encodes ({ENCODE_COLS}) SELECT {ENCODE_SELECT} FROM {FROM}
               WHERE t.id = $1 ON CONFLICT ("jobId") DO NOTHING"#
        )))
        .bind(row.id)
        .execute(&mut **tx)
        .await?;
        let ocr_pending = fin
            .error
            .as_ref()
            .and_then(|e| e["class"].as_str())
            .is_some_and(|c| c == "ocr_pending");
        if let Some(file) = row.media_file_id
            && ((row.kind == "verify" && state == TaskState::Done)
                || (state == TaskState::Skipped && ocr_pending))
        {
            sqlx::query(
                r#"INSERT INTO media_file_optimization ("mediaFileId", "lastVerifiedAt", "reviewSharedAt")
                   VALUES ($1, CASE WHEN $2 THEN now() END, CASE WHEN $3 THEN now() END)
                   ON CONFLICT ("mediaFileId") DO UPDATE SET
                     "lastVerifiedAt" = COALESCE(EXCLUDED."lastVerifiedAt", media_file_optimization."lastVerifiedAt"),
                     "reviewSharedAt" = COALESCE(EXCLUDED."reviewSharedAt", media_file_optimization."reviewSharedAt")"#,
            )
            .bind(file)
            .bind(row.kind == "verify" && state == TaskState::Done)
            .bind(ocr_pending)
            .execute(&mut **tx)
            .await?;
        }
    } else {
        sqlx::query(
            r#"INSERT INTO karaoke_steps ("jobId", kind, outcome, "mediaFileId", payload, priority, error, result,
                 "createdAt", "finishedAt")
               SELECT w."jobId", t.kind, t.state, t."mediaFileId", t.payload, t.priority, t.error, t.result,
                 t."createdAt", now() FROM tasks t JOIN worker_jobs w ON w."taskId" = t.id WHERE t.id = $1
               ON CONFLICT ("jobId") DO NOTHING"#,
        )
        .bind(row.id)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

/// The events and wake-ups of an ended job, and the completion of the parent that waited for it.
pub async fn announce(st: &AppState, ended: Ended) {
    let parent = ended.row.parent_id;
    dispatcher::on_ended(st, ended).await;
    if let Some(p) = parent {
        dispatcher::complete_chain(st, p).await;
    }
    crate::queue::watch::changed();
}

static PENDING: Mutex<Vec<Ended>> = Mutex::new(Vec::new());

/// An end committed where no `AppState` is at hand: announced by the next [`drain`].
pub fn defer(ended: Option<Ended>) {
    if let Some(e) = ended {
        PENDING.lock_clean().push(e);
        crate::queue::watch::changed();
    }
}

/// Announces the deferred ends.
pub async fn drain(st: &AppState) {
    let ended = std::mem::take(&mut *PENDING.lock_clean());
    for e in ended {
        announce(st, e).await;
    }
}

/// The single place a worker job ends, in its own transaction; `false` when it had already ended.
pub async fn end(st: &AppState, job_id: i64, fin: Finish) -> Result<bool, TaskError> {
    let mut tx = st.db.begin().await?;
    let ended = end_in(&mut tx, job_id, &fin).await?;
    tx.commit().await?;
    let done = ended.is_some();
    if let Some(e) = ended {
        announce(st, e).await;
    }
    Ok(done)
}
