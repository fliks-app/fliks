//! Karaoke steps as worker tasks (`docs/spec/karaoke.md` rule 13): one task per step, each step's
//! end queues the next one with work; a finished step is a `karaoke_steps` row. The server's worker and
//! the optimization workers lease them.
use super::run::{self, Failure, Opts};
use super::stale::Aligned;
use super::{remote, store};
use crate::{
    events::SseEvent,
    queue::{enqueue::snapshot, store as queue_store},
    state::AppState,
    tasks::{
        Origin, OriginKind, TaskError,
        exec::worker::{self, FROM, LEGACY_STATE, NewWorkerJob},
    },
};
use fliks_engine_core::api::JobError;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;

pub const KINDS: [&str; 3] = ["separate", "align", "melody"];
pub use crate::queue::priority::{ATTENDED, BACKGROUND, PROGRAMME, USER};
/// Most queued or running preparations one user holds (rule 13).
const MAX_PER_USER: i64 = 2;
/// The condition of a row of [`FROM`] that is an active karaoke step.
const ACTIVE: &str =
    "t.kind IN ('separate', 'align', 'melody') AND t.state IN ('queued', 'running')";
/// Rows of [`FROM`] and `karaoke_steps` as one list of steps: id (the wire id), kind, wire state, file, payload,
/// error, result, finishedAt.
const STEPS: &str = r#"(SELECT w."jobId" AS id, t.kind, CASE WHEN t.state = 'running' THEN t.phase ELSE t.state END AS state,
      t."mediaFileId" AS file, t.payload, t.error, t.result, NULL::timestamptz AS "finishedAt"
    FROM tasks t JOIN worker_jobs w ON w."taskId" = t.id
    WHERE t.kind IN ('separate', 'align', 'melody') AND t.state IN ('queued', 'running')
  UNION ALL SELECT "jobId", kind, outcome, "mediaFileId", payload, error, result, "finishedAt" FROM karaoke_steps) s"#;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Step {
    Separate,
    Align,
    Melody,
}

impl Step {
    pub fn kind(self) -> &'static str {
        KINDS[self as usize]
    }

    pub fn of(kind: &str) -> Option<Self> {
        [Self::Separate, Self::Align, Self::Melody]
            .into_iter()
            .find(|s| s.kind() == kind)
    }
}

/// `payload.karaoke`: what the chain runs and for whom.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Meta {
    pub item: i32,
    #[serde(flatten)]
    pub opts: Opts,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<i32>,
    /// The re-processing batch of rule 41 that queued the chain.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub realign: Option<i64>,
    /// Rule 42's registry queued the chain: only such rows are ever deleted by it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub upcoming: bool,
}

/// The chain of a row; a `separate` the pass queued before chains existed runs every step.
pub async fn meta_of(st: &AppState, payload: &Value, file: i32) -> Option<Meta> {
    if let Some(m) = payload
        .get("karaoke")
        .and_then(|m| serde_json::from_value(m.clone()).ok())
    {
        return Some(m);
    }
    let item = store::track_of(&st.db, file).await.ok().flatten()?;
    Some(Meta {
        item,
        opts: Opts::ALL,
        user: None,
        realign: None,
        upcoming: false,
    })
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    Busy,
    Full,
    Unavailable,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Start {
    Queued,
    /// A job of the track is active already, or nothing is left to do.
    Idle,
    Refused(Refusal),
}

/// Queues the first step of `opts` with work on `item`; an active job of the track keeps going, raised
/// to `priority` with its own origin.
pub async fn enqueue(
    st: &AppState,
    item: i32,
    opts: Opts,
    priority: i32,
    user: Option<i32>,
    realign: Option<i64>,
    upcoming: bool,
) -> Start {
    let refused = |e: String| {
        tracing::warn!("karaoke of track #{item} not queued: {e}");
        Start::Refused(Refusal::Unavailable)
    };
    let file = match store::track_file(&st.db, item).await {
        Ok(Some(f)) => f,
        Ok(None) => return Start::Idle,
        Err(e) => return refused(e.to_string()),
    };
    match raise(st, file, priority).await {
        Ok(true) => return Start::Idle,
        Ok(false) => {}
        Err(e) => return refused(e.to_string()),
    }
    let step = match run::next_step(st, item, file, opts, None).await {
        Ok(Some(s)) => s,
        Ok(None) => return Start::Idle,
        Err(e) => return refused(e),
    };
    if step == Step::Separate && !super::caps(st).await.separate {
        return Start::Refused(Refusal::Unavailable);
    }
    if user.is_some() && step == Step::Separate {
        match store::total(&st.db).await {
            Ok(total) if total >= super::budget_bytes(st).await.saturating_mul(2) => {
                return Start::Refused(Refusal::Full);
            }
            Ok(_) => {}
            Err(e) => return refused(e.to_string()),
        }
    }
    let meta = Meta {
        item,
        opts,
        user,
        realign,
        upcoming,
    };
    match insert(st, file, step, meta, priority, None).await {
        Ok(Inserted::Yes) => Start::Queued,
        Ok(Inserted::Taken) => Start::Idle,
        Ok(Inserted::Busy) => Start::Refused(Refusal::Busy),
        Ok(Inserted::Other | Inserted::Dropped) => refused("another job holds the file".into()),
        Err(e) => refused(e),
    }
}

/// Whether the file has an active karaoke job, raising it to `priority` (ahead of the lane's queued tasks, as a
/// prioritize); a leased one passes the priority to the next steps of its chain.
async fn raise(st: &AppState, file: i32, priority: i32) -> sqlx::Result<bool> {
    let mut tx = st.db.begin().await?;
    lock_file(&mut tx, file).await?;
    let active: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT EXISTS (SELECT 1 FROM {FROM} WHERE t."mediaFileId" = $1 AND {ACTIVE})"#
    )))
    .bind(file)
    .fetch_one(&mut *tx)
    .await?;
    let n = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"UPDATE tasks t SET priority = $2,
             position = (SELECT COALESCE(min(position), 0) FROM tasks WHERE lane = 'karaoke' AND state = 'queued') - 1
           FROM worker_jobs w WHERE w."taskId" = t.id AND t."mediaFileId" = $1 AND {ACTIVE} AND t.priority < $2"#
    )))
    .bind(file)
    .bind(priority)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    tx.commit().await?;
    if n > 0 {
        worker::woke(st);
    }
    Ok(active)
}

enum Inserted {
    Yes,
    /// The file has an active karaoke job.
    Taken,
    /// Another kind of job (optimize, verify) holds the file.
    Other,
    /// The user holds [`MAX_PER_USER`] preparations.
    Busy,
    /// The step this one follows is gone (a `DELETE`) or its chain already went on.
    Dropped,
}

/// `result` of a step whose chain has not gone on yet: [`resume`] finds it after a crash.
const CHAIN: &str = "chain";

/// `result` marked [`CHAIN`], written with the step's end in the same transaction.
pub fn chained(mut result: Value) -> Value {
    result[CHAIN] = Value::Bool(true);
    result
}

/// The chain of step `id` (its wire id) went on or ended; false when another caller had cleared its mark already.
pub async fn settle(db: &sqlx::PgPool, id: i64) -> bool {
    let done = sqlx::query(
        r#"UPDATE karaoke_steps SET result = result - $2 WHERE "jobId" = $1 AND result ? $2"#,
    )
    .bind(id)
    .bind(CHAIN)
    .execute(db)
    .await;
    let active = sqlx::query(
        r#"UPDATE tasks SET result = result - $2 WHERE result ? $2
             AND id = (SELECT "taskId" FROM worker_jobs WHERE "jobId" = $1)"#,
    )
    .bind(id)
    .bind(CHAIN)
    .execute(db)
    .await;
    [done, active]
        .into_iter()
        .map(|r| {
            r.inspect_err(|e| tracing::warn!("karaoke job {id} chain mark not cleared: {e}"))
                .map_or(0, |r| r.rows_affected())
        })
        .sum::<u64>()
        > 0
}

/// At start: the chains a crash stopped between a step's end and the next step go on; false when
/// some are left for a later try.
pub async fn resume(st: &AppState) -> bool {
    let rows: Vec<(i64, String, Option<i32>, Value, i32)> = match sqlx::query_as(
        r#"SELECT "jobId", kind, "mediaFileId", payload, priority FROM karaoke_steps
             WHERE result ? $1 ORDER BY id"#,
    )
    .bind(CHAIN)
    .fetch_all(&st.db)
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::warn!("karaoke chains not resumed: {e}");
            return false;
        }
    };
    let mut all = true;
    for (id, kind, file, payload, priority) in rows {
        let chain = match (Step::of(&kind), file) {
            (Some(step), Some(f)) => meta_of(st, &payload, f).await.map(|m| (step, f, m)),
            _ => None,
        };
        all &= match chain {
            Some((step, f, meta)) => advance(st, f, meta, priority, (step, id)).await,
            None => {
                settle(&st.db, id).await;
                true
            }
        };
    }
    all
}

/// Serialises the queueing and raising of a file's steps with the deletions ([`cancel`], [`drop_upcoming`]).
async fn lock_file(tx: &mut sqlx::PgConnection, file: i32) -> sqlx::Result<()> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
        .bind(format!("karaoke-file:{file}"))
        .execute(tx)
        .await
        .map(drop)
}

/// Inserts the row of `step`, replacing the finished row of the same step. A request (`after`
/// `None`) counts the user's; a chain's next step needs, and clears, the [`CHAIN`] mark of the row it follows.
async fn insert(
    st: &AppState,
    file: i32,
    step: Step,
    meta: Meta,
    priority: i32,
    after: Option<i64>,
) -> Result<Inserted, String> {
    let e = |e: sqlx::Error| e.to_string();
    let t = run::track(st, meta.item).await?;
    let mut payload = json!({ "karaoke": meta });
    let mut profile = format!("karaoke:{}", step.kind());
    if step == Step::Separate {
        let sep = remote::current_model(st)
            .await
            .ok_or("no separation model is installed")?;
        payload["info"] = json!(t.info.clone().ok_or("the file was not probed")?);
        payload["model"] = json!(sep.model);
        payload["modelVersion"] = json!(sep.version);
        payload["providers"] = json!(super::verified_providers(st).await);
        profile = remote::profile_of(&sep);
        payload["profile"] = json!(profile);
    }
    let snap = snapshot(t.path.clone())
        .await
        .ok_or("the file is not readable")?;
    let mut tx = st.db.begin().await.map_err(e)?;
    lock_file(&mut tx, file).await.map_err(e)?;
    if let Some(prev) = after {
        let held = sqlx::query(
            r#"UPDATE karaoke_steps SET result = result - $2 WHERE "jobId" = $1 AND result ? $2"#,
        )
        .bind(prev)
        .bind(CHAIN)
        .execute(&mut *tx)
        .await
        .map_err(e)?
        .rows_affected();
        if held == 0 {
            return Ok(Inserted::Dropped);
        }
    }
    if let Some(u) = meta.user.filter(|_| after.is_none()) {
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
            .bind(format!("karaoke-user:{u}"))
            .execute(&mut *tx)
            .await
            .map_err(e)?;
        let held: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            r#"SELECT count(*) FROM {FROM} WHERE {ACTIVE} AND t.payload #>> '{{karaoke,user}}' = $1::text"#
        )))
        .bind(u)
        .fetch_one(&mut *tx)
        .await
        .map_err(e)?;
        if held >= MAX_PER_USER {
            return Ok(Inserted::Busy);
        }
    }
    sqlx::query(r#"DELETE FROM karaoke_steps WHERE "mediaFileId" = $1 AND kind = $2"#)
        .bind(file)
        .bind(step.kind())
        .execute(&mut *tx)
        .await
        .map_err(e)?;
    let mut job = NewWorkerJob::new(step.kind(), payload, profile);
    job.media_file_id = Some(file);
    job.priority = priority;
    if priority >= ATTENDED {
        job.origin = Origin {
            user_id: meta.user,
            ..Origin::new(OriginKind::Playback)
        };
    }
    job.in_path = Some(snap.path.clone());
    job.in_size = Some(snap.size);
    job.in_mtime_ms = Some(snap.mtime_ms);
    job.in_dev = snap.dev;
    job.in_ino = snap.ino;
    let queued = match worker::enqueue_in(&mut tx, &job).await {
        Ok(q) => q,
        Err(TaskError::Db(d))
            if d.as_database_error()
                .and_then(|x| x.code())
                .is_some_and(|c| c == "23505") =>
        {
            return Ok(Inserted::Other);
        }
        Err(err) => return Err(err.to_string()),
    };
    if queued.joined {
        let karaoke: bool = sqlx::query_scalar("SELECT kind = ANY($2) FROM tasks WHERE id = $1")
            .bind(queued.task_id)
            .bind(&KINDS[..])
            .fetch_one(&mut *tx)
            .await
            .map_err(e)?;
        return Ok(if karaoke {
            Inserted::Taken
        } else {
            Inserted::Other
        });
    }
    tx.commit().await.map_err(e)?;
    worker::woke(st);
    st.queue.wake.notify_waiters();
    announce(st, meta.item, "queued", None, None).await;
    Ok(Inserted::Yes)
}

/// A step (its kind and row) ended `done` or for good: the next step with work is queued, else the
/// viewers hear the end. False when the next step could not be read: the row keeps its mark.
pub async fn advance(
    st: &AppState,
    file: i32,
    meta: Meta,
    priority: i32,
    (after, id): (Step, i64),
) -> bool {
    let queued = match run::next_step(st, meta.item, file, meta.opts, Some(after)).await {
        Ok(Some(step)) => match insert(st, file, step, meta, priority, Some(id)).await {
            Ok(Inserted::Dropped) => return true,
            Ok(i) => matches!(i, Inserted::Yes | Inserted::Taken),
            Err(e) => {
                tracing::warn!("karaoke {step:?} of item #{} not queued: {e}", meta.item);
                false
            }
        },
        Ok(None) => false,
        Err(e) => {
            tracing::warn!("karaoke of item #{} paused: {e}", meta.item);
            st.karaoke
                .resume
                .store(true, std::sync::atomic::Ordering::Relaxed);
            return false;
        }
    };
    // Only the caller that clears the mark speaks: a resume racing a live advance stays silent.
    if settle(&st.db, id).await && !queued {
        announce_end(st, meta.item, file).await;
    }
    if priority < ATTENDED {
        st.karaoke.kick.notify_one();
    }
    true
}

/// A leased step failed: routed by its class, keeping the failure and a rejection on the row (rule 8).
pub async fn failed(
    st: &AppState,
    (id, key, attempt): (i64, &str, i32),
    (file, meta, priority): (i32, Meta, i32),
    step: Step,
    failure: Failure,
    rejected: Option<Box<Aligned>>,
) {
    tracing::warn!("karaoke {step:?} of item #{} failed: {failure}", meta.item);
    let err = JobError {
        class: failure.class(),
        message: failure.to_string(),
        stderr_tail: None,
    };
    let result = chained(json!({ "failure": failure, "rejected": rejected }));
    if let Err(e) = queue_store::fail_with(&st.db, id, key, attempt, &err, Some(result)).await {
        return tracing::warn!("karaoke job {id} failure not recorded: {e}");
    }
    worker::drain(st).await;
    st.queue.wake.notify_waiters();
    let ended: Option<String> =
        sqlx::query_scalar(r#"SELECT outcome FROM karaoke_steps WHERE "jobId" = $1"#)
            .bind(id)
            .fetch_optional(&st.db)
            .await
            .ok()
            .flatten();
    match ended.as_deref() {
        Some("failed" | "skipped") => {
            advance(st, file, meta, priority, (step, id)).await;
        }
        Some(_) => {}
        None => {
            settle(&st.db, id).await;
            if requeued(&st.db, id).await {
                announce(st, meta.item, "queued", None, None).await;
            } else {
                announce_end(st, meta.item, file).await;
            }
        }
    }
}

/// The step is waiting again (a retry); a cancelled one is not.
async fn requeued(db: &sqlx::PgPool, id: i64) -> bool {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT EXISTS (SELECT 1 FROM {FROM} WHERE w."jobId" = $1 AND t.state = 'queued')"#
    )))
    .bind(id)
    .fetch_one(db)
    .await
    .unwrap_or(false)
}

/// Rule 13: a `DELETE` of the track removes its steps, a leased one included: its worker's next
/// heartbeat stops the work and its fenced commit writes nothing.
pub async fn cancel(db: &sqlx::PgPool, files: &[i32]) -> sqlx::Result<()> {
    let mut files = files.to_vec();
    files.sort_unstable();
    let mut tx = db.begin().await?;
    for f in &files {
        lock_file(&mut tx, *f).await?;
    }
    // A commit under way holds its row: the delete waits for it and sees its `done`.
    sqlx::query(
        r#"DELETE FROM tasks WHERE "mediaFileId" = ANY($1) AND kind IN ('separate', 'align', 'melody')
             AND state IN ('queued', 'running')"#,
    )
    .bind(&files)
    .execute(&mut *tx)
    .await?;
    sqlx::query(r#"DELETE FROM karaoke_steps WHERE "mediaFileId" = ANY($1)"#)
        .bind(&files)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    crate::queue::watch::changed();
    Ok(())
}

/// Rule 42: deletes the queued tasks of `item` the registry queued, unless a user raised them.
pub async fn drop_upcoming(st: &AppState, item: i32) -> sqlx::Result<()> {
    let Some(file) = store::track_file(&st.db, item).await? else {
        return Ok(());
    };
    let mut tx = st.db.begin().await?;
    lock_file(&mut tx, file).await?;
    let dropped = sqlx::query(
        r#"DELETE FROM tasks WHERE kind IN ('separate', 'align', 'melody') AND state = 'queued' AND priority < $1
             AND "mediaFileId" = $2 AND payload #>> '{karaoke,upcoming}' = 'true'"#,
    )
    .bind(USER)
    .bind(file)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    tx.commit().await?;
    if dropped > 0 {
        worker::woke(st);
        announce_end(st, item, file).await;
    }
    Ok(())
}

/// An admin cancelled step `id` (`/api/optimize/jobs/.../cancel`): its viewers hear the chain ended.
pub async fn on_cancel(st: &AppState, id: i64) {
    let row: Option<(Option<i32>, Value)> = sqlx::query_as(
        r#"SELECT t."mediaFileId", t.payload FROM tasks t JOIN worker_jobs w ON w."taskId" = t.id
           WHERE w."jobId" = $1 AND t.kind IN ('separate', 'align', 'melody')"#,
    )
    .bind(id)
    .fetch_optional(&st.db)
    .await
    .ok()
    .flatten();
    if let Some((Some(file), payload)) = row
        && let Some(meta) = meta_of(st, &payload, file).await
    {
        announce_end(st, meta.item, file).await;
    }
}

/// The track's active job as the state shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Active {
    pub leased: bool,
    pub kind: String,
    /// The worker's percent, 0 to 100, once it reported one.
    pub progress: Option<f64>,
}

impl Active {
    pub fn state(&self) -> &'static str {
        if self.leased { "running" } else { "queued" }
    }

    pub fn stage(&self) -> Option<&str> {
        self.leased.then_some(self.kind.as_str())
    }

    fn of(kind: String, state: &str, progress: f32) -> Self {
        let leased = state == "leased";
        Self {
            leased,
            kind,
            progress: (leased && progress > 0.0).then(|| f64::from(progress) * 100.0),
        }
    }
}

pub async fn active(db: &sqlx::PgPool, file: i32) -> sqlx::Result<Option<Active>> {
    let row: Option<(String, String, f32)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        r#"SELECT t.kind, {LEGACY_STATE}, w.progress FROM {FROM} WHERE t."mediaFileId" = $1 AND {ACTIVE} LIMIT 1"#
    )))
    .bind(file)
    .fetch_optional(db)
    .await?;
    Ok(row.map(|(k, s, p)| Active::of(k, &s, p)))
}

/// The active jobs of the [`store::track_file`] of each of `items`.
pub async fn active_items(db: &sqlx::PgPool, items: &[i32]) -> sqlx::Result<HashMap<i32, Active>> {
    let rows: Vec<(i32, String, String, f32)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        r#"SELECT u.id, t.kind, {LEGACY_STATE}, w.progress FROM unnest($1::int[]) u(id)
           JOIN tasks t ON t."mediaFileId" = ({}) AND {ACTIVE} JOIN worker_jobs w ON w."taskId" = t.id"#,
        store::track_file_sql("u.id")
    )))
    .bind(items)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(i, k, s, p)| (i, Active::of(k, &s, p)))
        .collect())
}

/// What a failed row says: the server's own `Failure`, else a worker's error by its class.
fn failure_of(error: Option<&Value>, result: Option<&Value>) -> Option<Failure> {
    if let Some(f) = result
        .and_then(|r| r.get("failure"))
        .and_then(|f| serde_json::from_value(f.clone()).ok())
    {
        return Some(f);
    }
    let e = error?;
    let message = e["message"].as_str().unwrap_or_default().to_owned();
    Some(match e["class"].as_str() {
        Some("model") => Failure::ModelMissing { message },
        Some("unsupported") => Failure::Unsupported { message },
        Some("cancelled") => Failure::Cancelled,
        _ => Failure::Failed { message },
    })
}

/// The last failures of a file's steps (rule 8): of its `separate`, and of its lyrics steps.
#[derive(Default)]
pub struct Failures {
    pub separate: Option<Failure>,
    pub lyrics: Option<Failure>,
}

pub async fn failures(db: &sqlx::PgPool, file: i32) -> sqlx::Result<Failures> {
    let rows: Vec<(String, Option<Value>, Option<Value>)> = sqlx::query_as(
        r#"SELECT kind, error, result FROM karaoke_steps WHERE "mediaFileId" = $1
             AND outcome = 'failed' ORDER BY id DESC"#,
    )
    .bind(file)
    .fetch_all(db)
    .await?;
    let mut out = Failures::default();
    for (kind, error, result) in rows {
        let slot = match kind.as_str() {
            "separate" => &mut out.separate,
            _ => &mut out.lyrics,
        };
        if slot.is_none() {
            *slot = failure_of(error.as_ref(), result.as_ref());
        }
    }
    Ok(out)
}

/// The `Align` that last rejected the lyrics of `file` (rule 18).
pub async fn rejected(db: &sqlx::PgPool, file: i32) -> sqlx::Result<Option<Aligned>> {
    let r: Option<sqlx::types::Json<Aligned>> = sqlx::query_scalar(
        r#"SELECT result -> 'rejected' FROM karaoke_steps WHERE "mediaFileId" = $1 AND kind = 'align'
             AND outcome = 'failed' AND jsonb_typeof(result -> 'rejected') = 'object' ORDER BY id DESC LIMIT 1"#,
    )
    .bind(file)
    .fetch_optional(db)
    .await?;
    Ok(r.map(|r| r.0))
}

/// The rejections of every track whose lyrics an aligner rejected, by item.
pub async fn rejections(db: &sqlx::PgPool) -> sqlx::Result<HashMap<i32, Aligned>> {
    let rows: Vec<(i32, sqlx::types::Json<Aligned>)> = sqlx::query_as(
        r#"SELECT (payload #>> '{karaoke,item}')::int, result -> 'rejected' FROM karaoke_steps
           WHERE kind = 'align' AND outcome = 'failed' AND jsonb_typeof(result -> 'rejected') = 'object'
             AND payload #> '{karaoke,item}' IS NOT NULL ORDER BY id"#,
    )
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(|(i, r)| (i, r.0)).collect())
}

/// The latest batch of rule 41: whether jobs of it are active, its tracks and how many are finished.
pub async fn realign_progress(db: &sqlx::PgPool) -> sqlx::Result<(bool, i64, i64)> {
    let (total, active): (i64, i64) = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        r#"WITH b AS (SELECT max((payload #>> '{{karaoke,realign}}')::bigint) AS b FROM {STEPS})
           SELECT count(DISTINCT file), count(DISTINCT file) FILTER (WHERE state IN ('queued', 'leased'))
           FROM {STEPS}, b WHERE (payload #>> '{{karaoke,realign}}')::bigint = b.b"#
    )))
    .fetch_one(db)
    .await?;
    Ok((active > 0, total, total - active))
}

/// The outcome of the last re-processing (rule 41) of each of `items` that has one and is finished.
pub(crate) async fn realign_results(
    db: &sqlx::PgPool,
    items: &[i32],
) -> sqlx::Result<HashMap<i32, super::aligner::RealignResult>> {
    type R = (
        i32,
        String,
        Option<Value>,
        Option<Value>,
        Option<chrono::DateTime<chrono::Utc>>,
    );
    let rows: Vec<R> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        r#"SELECT (payload #>> '{{karaoke,item}}')::int, state, error, result, "finishedAt" FROM {STEPS}
           WHERE payload #> '{{karaoke,realign}}' IS NOT NULL
             AND (payload #>> '{{karaoke,item}}')::int = ANY($1) ORDER BY id"#
    )))
    .bind(items)
    .fetch_all(db)
    .await?;
    let mut by_item: HashMap<i32, Vec<R>> = HashMap::new();
    for r in rows {
        by_item.entry(r.0).or_default().push(r);
    }
    Ok(by_item
        .into_iter()
        .filter(|(_, rows)| {
            !rows
                .iter()
                .any(|r| matches!(r.1.as_str(), "queued" | "leased"))
        })
        .map(|(item, rows)| {
            let at = rows.iter().filter_map(|r| r.4).max();
            let rejected = rows.iter().find_map(|r| {
                r.3.as_ref()
                    .and_then(|v| serde_json::from_value::<Aligned>(v["rejected"].clone()).ok())
            });
            let failure = rows
                .iter()
                .filter(|r| r.1 == "failed")
                .find_map(|r| failure_of(r.2.as_ref(), r.3.as_ref()));
            let result =
                super::aligner::RealignResult::new(rejected.map(|r| r.matched), failure, at);
            (item, result)
        })
        .collect())
}

fn event(item: i32, state: &str, stage: Option<&str>, progress: Option<f64>) -> SseEvent {
    SseEvent::KaraokeJobChanged {
        item_id: i64::from(item),
        state: state.to_owned(),
        stage: stage.map(str::to_owned),
        progress: progress.map(Into::into),
    }
}

/// Tells the track's viewers how its preparation stands.
pub async fn announce(
    st: &AppState,
    item: i32,
    state: &str,
    stage: Option<&str>,
    progress: Option<f64>,
) {
    let ev = event(item, state, stage, progress);
    st.hub.emit_to_users(&viewers(st, item).await, ev);
}

/// The chain ended: `ready` with every stem, `failed` after a failed `separate`, else `none`.
pub(super) async fn announce_end(st: &AppState, item: i32, file: i32) {
    let state = if run::stems_present(st, file).await {
        "ready"
    } else if failures(&st.db, file)
        .await
        .is_ok_and(|f| f.separate.is_some())
    {
        "failed"
    } else {
        "none"
    };
    announce(st, item, state, None, None).await;
}

/// A heartbeat of a leased karaoke step, from a worker or the server's own: the viewers see its progress.
pub async fn on_beat(st: &AppState, id: i64, progress: f64) {
    let row: Option<(String, Option<i32>, Value)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        r#"SELECT t.kind, t."mediaFileId", t.payload FROM {FROM} WHERE w."jobId" = $1 AND {ACTIVE}
             AND t.phase = 'leased'"#
    )))
    .bind(id)
    .fetch_optional(&st.db)
    .await
    .ok()
    .flatten();
    let Some((kind, Some(file), payload)) = row else {
        return;
    };
    if let Some(meta) = meta_of(st, &payload, file).await {
        let pct = (progress > 0.0).then(|| progress.clamp(0.0, 1.0) * 100.0);
        announce(st, meta.item, "running", Some(&kind), pct).await;
    }
}

/// Enabled readers of the track's library, plus the users who see every library.
async fn viewers(st: &AppState, item: i32) -> Vec<i32> {
    sqlx::query_scalar::<_, i32>(
        r#"SELECT u.id FROM users u LEFT JOIN roles r ON r.id = u."roleId"
           WHERE u.enabled AND (u."isAdmin" OR r.permissions ? 'manage:all'
             OR (r.permissions ? 'media.read' AND EXISTS (
               SELECT 1 FROM items i JOIN media m ON m.id = i."mediaId"
               JOIN editions e ON e.id = i."editionId"
               WHERE i.id = $1 AND media_visible(
                 m."libraryId", m.type, m."ageRating",
                 ARRAY(SELECT a."libraryId" FROM library_user_access a WHERE a."userId" = u.id),
                 NULL, true))))
           ORDER BY u.id"#,
    )
    .bind(item)
    .fetch_all(&st.db)
    .await
    .unwrap_or_else(|e| {
        tracing::error!(error = %e, "karaoke event audience");
        vec![]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_names_its_kind_and_back() {
        for s in [Step::Separate, Step::Align, Step::Melody] {
            assert_eq!(Step::of(s.kind()), Some(s));
        }
        assert!(Step::Separate < Step::Align && Step::Align < Step::Melody);
        assert_eq!(Step::of("optimize"), None);
    }

    #[test]
    fn a_row_without_a_chain_runs_every_step_and_a_chain_round_trips() {
        let m = Meta {
            item: 4,
            opts: Opts::ALL,
            user: Some(7),
            realign: None,
            upcoming: false,
        };
        let v = serde_json::to_value(m).unwrap();
        assert_eq!(v["item"], 4);
        assert_eq!(v["user"], 7);
        assert!(v.get("realign").is_none() && v.get("upcoming").is_none());
        assert_eq!(serde_json::from_value::<Meta>(v).unwrap(), m);
        let marked = Meta {
            upcoming: true,
            ..m
        };
        let v = serde_json::to_value(marked).unwrap();
        assert_eq!(v["upcoming"], true);
        assert_eq!(serde_json::from_value::<Meta>(v).unwrap(), marked);
    }

    #[test]
    fn a_failed_row_reads_the_server_failure_else_the_worker_class() {
        let low = json!(Failure::LyricsTooLong);
        assert_eq!(
            failure_of(None, Some(&json!({"failure": low}))),
            Some(Failure::LyricsTooLong)
        );
        let worker = json!({"class": "model", "message": "m"});
        assert!(matches!(
            failure_of(Some(&worker), Some(&Value::Null)),
            Some(Failure::ModelMissing { .. })
        ));
        assert_eq!(failure_of(None, None), None);
    }

    #[test]
    fn a_queued_job_has_no_stage_and_a_leased_one_its_kind_and_percent() {
        let q = Active::of("separate".into(), "queued", 0.5);
        assert_eq!((q.state(), q.stage(), q.progress), ("queued", None, None));
        let l = Active::of("align".into(), "leased", 0.25);
        assert_eq!(
            (l.state(), l.stage(), l.progress),
            ("running", Some("align"), Some(25.0))
        );
        assert_eq!(Active::of("melody".into(), "leased", 0.0).progress, None);
    }
}
