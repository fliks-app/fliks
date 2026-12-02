//! The `tasks` table: insert with duplicates (D6), transitions, completion and retention (D3, D13), reads.
//! The unique index on an active `dedupeKey` is the only dedupe authority.
use super::{
    TaskError,
    kinds::{self, Dup, Kind},
    model::{NewTask, Origin, OriginKind, TaskRow, TaskState},
    pause,
};
use chrono::{DateTime, Utc};
use serde_json::{Map, Value, json};
use sqlx::{FromRow, PgPool, Postgres, Row, Transaction};
use std::collections::HashMap;

type Tx<'a> = Transaction<'a, Postgres>;

/// `error.key` of a task cancelled without a user of its own: its ancestor stopped or failed.
pub const ROOT_STOPPED: &str = "tasks.error.root_stopped";
const DEPENDENCY_STOPPED: &str = "tasks.error.dependency_stopped";
/// An `error.key` with this prefix ends the task `skipped`: its body had nothing to do yet.
pub const SKIPPED_PREFIX: &str = "tasks.skipped.";

/// With `$1` the task, selects the ids of its descendants as `d`.
macro_rules! with_descendants {
    ($tail:literal) => {
        concat!(
            r#"WITH RECURSIVE d AS (SELECT id FROM tasks WHERE "parentId" = $1
               UNION ALL SELECT t.id FROM tasks t JOIN d ON t."parentId" = d.id) "#,
            $tail
        )
    };
}

/// Where a request comes from, which decides the duplicate policy (D6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    /// A schedule's tick.
    Tick,
    /// A run route.
    Route,
    /// Any other caller.
    Call,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Created,
    Joined,
    Rerun,
    Ignored,
    Refused,
}

#[derive(Debug, Clone, Copy)]
pub struct Enqueued {
    pub id: i64,
    /// The id is an existing task, not a new one.
    pub joined: bool,
    pub outcome: Outcome,
}

/// A task that reached its final state.
#[derive(Debug, Clone)]
pub struct Ended {
    /// The row as it was before the end.
    pub row: TaskRow,
    pub state: TaskState,
    pub error: Option<Value>,
    pub result: Option<Value>,
    /// Retention removed the row.
    pub deleted: bool,
}

/// The duplicate policy of a request for an active task.
pub fn policy(kind: &Kind, entry: Entry, queued: bool) -> Dup {
    match entry {
        Entry::Tick => kind.dup.tick,
        Entry::Route => kind.dup.route,
        Entry::Call if queued => Dup::Join,
        Entry::Call => kind.dup.running,
    }
}

/// D13: the body's own outcome decides; children's failures only show in the counts.
pub fn final_state(error: Option<&Value>, stopped: bool) -> TaskState {
    let key = error.and_then(|e| e.get("key")).and_then(Value::as_str);
    if stopped || key == Some(ROOT_STOPPED) {
        TaskState::Cancelled
    } else if key.is_some_and(|k| k.starts_with(SKIPPED_PREFIX)) {
        TaskState::Skipped
    } else if error.is_some() {
        TaskState::Failed
    } else {
        TaskState::Done
    }
}

/// History keeps what a person, a schedule, a download or a library started, and every row `/api/commands` shows;
/// internal and system work only when it failed.
pub fn keeps_history(
    kind: Option<&Kind>,
    origin: OriginKind,
    state: TaskState,
    failed_children: i64,
    in_bulk: bool,
) -> bool {
    let internal = kind.is_some_and(|k| k.internal);
    let legacy = kind.is_some_and(|k| k.legacy_producer) && !internal && !in_bulk;
    let quiet = !legacy && (internal || origin == OriginKind::System);
    !quiet || state == TaskState::Failed || failed_children > 0
}

fn counts_into(result: Option<Value>, counts: &HashMap<String, i64>) -> Value {
    let mut obj = match result {
        Some(Value::Object(o)) => o,
        Some(other) => Map::from_iter([("value".to_owned(), other)]),
        None => Map::new(),
    };
    let mut merged = match obj.remove("counts") {
        Some(Value::Object(o)) => o,
        _ => Map::new(),
    };
    for state in ["done", "failed", "skipped", "cancelled"] {
        merged.insert(state.into(), json!(counts.get(state).copied().unwrap_or(0)));
    }
    obj.insert("counts".into(), Value::Object(merged));
    Value::Object(obj)
}

/// What a root's history row says when its body did not: a stop, or a partial failure.
fn summary_of(state: TaskState, stopped: bool, counts: &HashMap<String, i64>) -> Option<Value> {
    let n = |k: &str| counts.get(k).copied().unwrap_or(0);
    if state == TaskState::Cancelled && stopped {
        Some(json!({ "key": "tasks.summary.stopped" }))
    } else if state == TaskState::Done && n("failed") > 0 {
        let done = n("done") + n("skipped");
        Some(
            json!({ "key": "tasks.summary.partial", "params": { "done": done, "failed": n("failed") } }),
        )
    } else {
        None
    }
}

pub fn is_unique_violation(e: &sqlx::Error) -> bool {
    e.as_database_error()
        .and_then(|d| d.code())
        .is_some_and(|c| c == "23505")
}

/// The parent of a child being inserted, share-locked: a stop marks it under the same lock order.
async fn get_in(tx: &mut Tx<'_>, id: i64) -> sqlx::Result<Option<TaskRow>> {
    sqlx::query_as("SELECT * FROM tasks WHERE id = $1 FOR SHARE")
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
}

/// Inserts a task, or joins the active one with the same key.
pub async fn insert(db: &PgPool, new: NewTask, entry: Entry) -> Result<Enqueued, TaskError> {
    for _ in 0..3 {
        let mut tx = db.begin().await?;
        match insert_in(&mut tx, &new, entry).await {
            Ok(out) => {
                tx.commit().await?;
                return Ok(out);
            }
            Err(TaskError::Db(e)) if is_unique_violation(&e) => continue,
            Err(e) => return Err(e),
        }
    }
    Err(TaskError::Failed("dedupe key contended".into()))
}

/// Whether an active task holds the dedupe key.
pub async fn key_active(db: &PgPool, key: &str) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM tasks WHERE "dedupeKey" = $1 AND state IN ('queued', 'running', 'paused'))"#,
    )
    .bind(key)
    .fetch_one(db)
    .await
}

/// [`insert`] inside the caller's transaction: one attempt, a unique violation aborts the transaction.
pub async fn insert_in(
    tx: &mut Tx<'_>,
    new: &NewTask,
    entry: Entry,
) -> Result<Enqueued, TaskError> {
    let kind = kinds::lookup(&new.kind)
        .ok_or_else(|| TaskError::Failed(format!("unknown task kind {}", new.kind)))?;
    let key = (kind.dedupe)(&new.payload);
    let parent = match new.parent {
        Some(id) => Some(
            get_in(tx, id)
                .await?
                .ok_or_else(|| TaskError::Failed(format!("parent task {id} is gone")))?,
        ),
        None => None,
    };
    if parent.as_ref().is_some_and(|p| p.stopped_by.is_some()) {
        return Err(TaskError::Cancelled);
    }
    let origin = parent
        .as_ref()
        .map_or_else(|| new.origin.clone(), TaskRow::origin);
    let inherits = parent.as_ref().map(|p| {
        let inherited = kinds::lookup(&p.kind).is_none_or(|k| k.exempt_inherited);
        (p.exempt, inherited)
    });
    let exempt = new.exempt || pause::exempt_for(kind, &origin, inherits);
    if let Some(k) = &key
        && let Some(existing) = active_by_key(tx, k).await?
    {
        return Ok(join(tx, kind, &existing, new, exempt, entry).await?);
    }
    let id = insert_row(
        tx,
        kind,
        new,
        key.as_deref(),
        parent.as_ref(),
        &origin,
        exempt,
    )
    .await?;
    Ok(Enqueued {
        id,
        joined: false,
        outcome: Outcome::Created,
    })
}

async fn active_by_key(tx: &mut Tx<'_>, key: &str) -> sqlx::Result<Option<TaskRow>> {
    sqlx::query_as(
        r#"SELECT * FROM tasks WHERE "dedupeKey" = $1 AND state IN ('queued', 'running', 'paused') FOR UPDATE"#,
    )
    .bind(key)
    .fetch_optional(&mut **tx)
    .await
}

async fn insert_row(
    tx: &mut Tx<'_>,
    kind: &Kind,
    new: &NewTask,
    key: Option<&str>,
    parent: Option<&TaskRow>,
    origin: &Origin,
    exempt: bool,
) -> sqlx::Result<i64> {
    // The id is the position: lanes order by enqueue.
    let id: i64 = sqlx::query_scalar("SELECT nextval(pg_get_serial_sequence('tasks', 'id'))")
        .fetch_one(&mut **tx)
        .await?;
    sqlx::query(
        r#"INSERT INTO tasks (id, "parentId", "rootId", kind, lane, "dedupeKey", payload, "mediaId",
             "mediaFileId", subject, label, state, priority, position, "notBefore", exempt,
             "originKind", "originUserId", "originRef")
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, 'queued', $12, $1,
             COALESCE($13::timestamptz, now()), $14, $15, $16, $17)"#,
    )
    .bind(id)
    .bind(parent.map(|p| p.id))
    .bind(parent.map_or(id, |p| p.root_id))
    .bind(&new.kind)
    .bind((kind.lane)(&new.kind, &new.payload))
    .bind(key)
    .bind(&new.payload)
    .bind(new.media_id)
    .bind(new.media_file_id)
    .bind(&new.subject)
    .bind(&new.label)
    .bind(new.priority.unwrap_or(kind.priority))
    .bind(new.not_before)
    .bind(exempt)
    .bind(origin.kind.as_str())
    .bind(origin.user_id)
    .bind(&origin.reference)
    .execute(&mut **tx)
    .await?;
    add_deps(tx, id, new).await?;
    Ok(id)
}

async fn add_deps(tx: &mut Tx<'_>, id: i64, new: &NewTask) -> sqlx::Result<()> {
    let edges = new
        .after
        .iter()
        .map(|d| (*d, "after"))
        .chain(new.requires.iter().map(|d| (*d, "requires")));
    for (dep, edge) in edges.filter(|(d, _)| *d != id) {
        sqlx::query(
            r#"INSERT INTO task_deps ("taskId", "dependsOn", edge) VALUES ($1, $2, $3)
               ON CONFLICT DO NOTHING"#,
        )
        .bind(id)
        .bind(dep)
        .bind(edge)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

async fn join(
    tx: &mut Tx<'_>,
    kind: &Kind,
    existing: &TaskRow,
    new: &NewTask,
    exempt: bool,
    entry: Entry,
) -> sqlx::Result<Enqueued> {
    let queued = existing.state == TaskState::Queued;
    let outcome = match policy(kind, entry, queued) {
        Dup::Join => Outcome::Joined,
        Dup::Rerun => Outcome::Rerun,
        Dup::Ignore => Outcome::Ignored,
        Dup::Refuse => Outcome::Refused,
    };
    let merged = (kind.merge)(&existing.payload, &new.payload);
    match outcome {
        Outcome::Joined if queued => {
            sqlx::query(
                r#"UPDATE tasks SET priority = GREATEST(priority, $2),
                     "notBefore" = CASE WHEN $3 THEN GREATEST("notBefore", COALESCE($4::timestamptz, "notBefore"))
                                        ELSE "notBefore" END,
                     payload = $5 WHERE id = $1"#,
            )
            .bind(existing.id)
            .bind(new.priority.unwrap_or(kind.priority))
            .bind(kind.rearms)
            .bind(new.not_before)
            .bind(&merged)
            .execute(&mut **tx)
            .await?;
            add_deps(tx, existing.id, new).await?;
        }
        Outcome::Rerun => {
            sqlx::query(r#"UPDATE tasks SET "rerunRequested" = true, payload = $2 WHERE id = $1"#)
                .bind(existing.id)
                .bind(&merged)
                .execute(&mut **tx)
                .await?;
        }
        _ => {}
    }
    if exempt && matches!(outcome, Outcome::Joined | Outcome::Rerun) {
        mark_exempt(tx, existing.id).await?;
    }
    Ok(Enqueued {
        id: existing.id,
        joined: true,
        outcome,
    })
}

/// An exempt requester frees the task and its queued descendants (D6).
async fn mark_exempt(tx: &mut Tx<'_>, id: i64) -> sqlx::Result<()> {
    sqlx::query(with_descendants!(
        r#"UPDATE tasks SET exempt = true WHERE NOT exempt AND
           ((id = $1 AND state IN ('queued', 'running', 'paused'))
            OR (state = 'queued' AND id IN (SELECT id FROM d)))"#
    ))
    .bind(id)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub async fn get(db: &PgPool, id: i64) -> sqlx::Result<Option<TaskRow>> {
    sqlx::query_as("SELECT * FROM tasks WHERE id = $1")
        .bind(id)
        .fetch_optional(db)
        .await
}

/// `queued -> running`; `None` when something else took the row first.
pub async fn start(db: &PgPool, id: i64) -> sqlx::Result<Option<TaskRow>> {
    sqlx::query_as(
        r#"UPDATE tasks SET state = 'running', "startedAt" = COALESCE("startedAt", now()), error = NULL,
             phase = CASE WHEN "parentId" IS NULL THEN 'body' ELSE phase END
           WHERE id = $1 AND state = 'queued' RETURNING *"#,
    )
    .bind(id)
    .fetch_optional(db)
    .await
}

pub async fn set_phase(db: &PgPool, id: i64, phase: &str) -> sqlx::Result<()> {
    sqlx::query("UPDATE tasks SET phase = $2 WHERE id = $1 AND state = 'running'")
        .bind(id)
        .bind(phase)
        .execute(db)
        .await
        .map(drop)
}

/// The engine job an `engine` task waits for, so a restart reattaches to it.
pub async fn set_engine_job(db: &PgPool, id: i64, job: Option<&str>) -> sqlx::Result<()> {
    sqlx::query(r#"UPDATE tasks SET "engineJobId" = $2 WHERE id = $1"#)
        .bind(id)
        .bind(job)
        .execute(db)
        .await
        .map(drop)
}

pub async fn reset_recoveries(db: &PgPool, id: i64) -> sqlx::Result<()> {
    sqlx::query("UPDATE tasks SET recoveries = 0 WHERE id = $1 AND recoveries <> 0")
        .bind(id)
        .execute(db)
        .await
        .map(drop)
}

/// The body ended well: keep its result and wait for the children (`phase = children`).
pub async fn body_done(
    db: &PgPool,
    id: i64,
    result: Option<Value>,
    release_key: bool,
) -> sqlx::Result<bool> {
    let n = sqlx::query(
        r#"UPDATE tasks SET result = $2, recoveries = 0, phase = 'children',
             "dedupeKey" = CASE WHEN $3 THEN NULL ELSE "dedupeKey" END
           WHERE id = $1 AND state = 'running'"#,
    )
    .bind(id)
    .bind(result)
    .bind(release_key)
    .execute(db)
    .await?
    .rows_affected();
    Ok(n > 0)
}

/// The body failed for good: the row ends `failed` once its descendants ended.
pub async fn body_failed(db: &PgPool, id: i64, error: &Value) -> sqlx::Result<bool> {
    let n = sqlx::query(
        r#"UPDATE tasks SET error = $2, phase = 'children' WHERE id = $1 AND state = 'running'"#,
    )
    .bind(id)
    .bind(error)
    .execute(db)
    .await?
    .rows_affected();
    Ok(n > 0)
}

/// The body was stopped: it ends `cancelled` once its descendants ended, with no user behind it the marker says so.
pub async fn body_stopped(db: &PgPool, id: i64) -> sqlx::Result<bool> {
    let n = sqlx::query(
        r#"UPDATE tasks SET phase = 'children',
             error = CASE WHEN "stoppedBy" IS NULL THEN COALESCE(error, $2) ELSE error END
           WHERE id = $1 AND state = 'running'"#,
    )
    .bind(id)
    .bind(json!({ "key": ROOT_STOPPED }))
    .execute(db)
    .await?
    .rows_affected();
    Ok(n > 0)
}

/// Back to the queue for another attempt after `delay_secs`.
pub async fn retry_later(
    db: &PgPool,
    id: i64,
    delay_secs: u64,
    error: &Value,
) -> sqlx::Result<bool> {
    let delay = i64::try_from(delay_secs).unwrap_or(i64::MAX / 2);
    let n = sqlx::query(
        r#"UPDATE tasks SET state = 'queued', attempt = attempt + 1, error = $2, phase = NULL,
             "startedAt" = NULL, "notBefore" = now() + make_interval(secs => $3::double precision)
           WHERE id = $1 AND state = 'running'"#,
    )
    .bind(id)
    .bind(error)
    .bind(delay as f64)
    .execute(db)
    .await?
    .rows_affected();
    Ok(n > 0)
}

/// Cancels the queued and paused descendants at once and marks the running ones; returns the running ids to signal.
pub async fn cancel_descendants(
    db: &PgPool,
    id: i64,
    stopped_by: Option<i32>,
) -> sqlx::Result<Vec<i64>> {
    let marker = json!({ "key": ROOT_STOPPED });
    sqlx::query(with_descendants!(
        r#"UPDATE tasks SET state = 'cancelled', "endedAt" = now(), error = $2, "stoppedBy" = $3
           WHERE state IN ('queued', 'paused') AND id IN (SELECT id FROM d)"#
    ))
    .bind(id)
    .bind(&marker)
    .bind(stopped_by)
    .execute(db)
    .await?;
    sqlx::query_scalar(with_descendants!(
        r#"UPDATE tasks SET error = $2, "stoppedBy" = $3
           WHERE state = 'running' AND id IN (SELECT id FROM d) RETURNING id"#
    ))
    .bind(id)
    .bind(&marker)
    .bind(stopped_by)
    .fetch_all(db)
    .await
}

/// Ends a task whose body is over and whose descendants all ended (D3, D13); `None` when it is not there yet.
pub async fn try_complete(db: &PgPool, id: i64) -> Result<Option<Ended>, TaskError> {
    let mut tx = db.begin().await?;
    let Some(row) = sqlx::query_as::<_, TaskRow>("SELECT * FROM tasks WHERE id = $1 FOR UPDATE")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
    else {
        return Ok(None);
    };
    if row.state != TaskState::Running || row.phase.as_deref() != Some("children") {
        return Ok(None);
    }
    let active: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM tasks WHERE "parentId" = $1 AND state IN ('queued', 'running', 'paused'))"#,
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    if active {
        return Ok(None);
    }
    let state = final_state(row.error.as_ref(), row.stopped_by.is_some());
    let counts: HashMap<String, i64> = sqlx::query_as::<_, (String, i64)>(with_descendants!(
        "SELECT t.state, count(*) FROM tasks t JOIN d ON d.id = t.id GROUP BY t.state"
    ))
    .bind(id)
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .collect();
    let mut result = counts_into(row.result.clone(), &counts);
    if let Some(rollup) = kinds::lookup(&row.kind).and_then(|k| k.rollup) {
        let done: Vec<Value> = sqlx::query_scalar(
            r#"SELECT result FROM tasks WHERE "parentId" = $1 AND state = 'done' AND result IS NOT NULL"#,
        )
        .bind(id)
        .fetch_all(&mut *tx)
        .await?;
        if let (Some(c), Value::Object(extra)) = (result.get_mut("counts"), rollup(&done))
            && let Some(c) = c.as_object_mut()
        {
            c.extend(extra);
        }
    }
    if row.is_root()
        && result.get("summary").is_none()
        && let Some(summary) = summary_of(state, row.stopped_by.is_some(), &counts)
    {
        result["summary"] = summary;
    }
    let error = (state != TaskState::Done)
        .then(|| row.error.clone())
        .flatten();
    sqlx::query(
        r#"UPDATE tasks SET state = $2, "endedAt" = now(), error = $3, result = $4, phase = NULL
           WHERE id = $1"#,
    )
    .bind(id)
    .bind(state.as_str())
    .bind(&error)
    .bind(&result)
    .execute(&mut *tx)
    .await?;
    let mut deleted = false;
    if row.is_root() {
        retain(&mut tx, id).await?;
        let failed = counts.get("failed").copied().unwrap_or(0);
        if !keeps_history(
            kinds::lookup(&row.kind),
            row.origin_kind,
            state,
            failed,
            row.in_bulk(),
        ) {
            sqlx::query("DELETE FROM tasks WHERE id = $1")
                .bind(id)
                .execute(&mut *tx)
                .await?;
            deleted = true;
        }
    }
    tx.commit().await?;
    Ok(Some(Ended {
        row,
        state,
        error,
        result: Some(result),
        deleted,
    }))
}

/// D13: a kept descendant moves under the root, the rest of the tree goes.
async fn retain(tx: &mut Tx<'_>, root: i64) -> sqlx::Result<()> {
    sqlx::query(with_descendants!(
        r#"UPDATE tasks SET "parentId" = $1 WHERE "parentId" <> $1 AND id IN
           (SELECT t.id FROM tasks t JOIN d ON d.id = t.id WHERE (t.state = 'failed'
             OR (t.state = 'skipped' AND COALESCE(t.error ->> 'key', '') LIKE 'tasks.skipped.%')
             OR (t.state = 'cancelled' AND COALESCE(t.error ->> 'key', '') <> 'tasks.error.root_stopped')))"#
    ))
    .bind(root)
    .execute(&mut **tx)
    .await?;
    sqlx::query(with_descendants!(
        r#"DELETE FROM tasks WHERE id IN
           (SELECT t.id FROM tasks t JOIN d ON d.id = t.id WHERE NOT (t.state = 'failed'
             OR (t.state = 'skipped' AND COALESCE(t.error ->> 'key', '') LIKE 'tasks.skipped.%')
             OR (t.state = 'cancelled' AND COALESCE(t.error ->> 'key', '') <> 'tasks.error.root_stopped')))"#
    ))
    .bind(root)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Running rows whose body is over and whose descendants ended.
pub async fn settled(db: &PgPool) -> sqlx::Result<Vec<i64>> {
    sqlx::query_scalar(
        r#"SELECT p.id FROM tasks p WHERE p.state = 'running' AND p.phase = 'children'
           AND NOT EXISTS (SELECT 1 FROM tasks c WHERE c."parentId" = p.id
                           AND c.state IN ('queued', 'running', 'paused'))"#,
    )
    .fetch_all(db)
    .await
}

/// `requires`: a dependent whose predecessor failed or was stopped is skipped with its reason.
pub async fn skip_unmet(db: &PgPool) -> sqlx::Result<Vec<Option<i64>>> {
    let mut parents = vec![];
    for _ in 0..10 {
        let skipped: Vec<Option<i64>> = sqlx::query_scalar(
            r#"UPDATE tasks t SET state = 'skipped', "endedAt" = now(),
                 error = COALESCE(s.error, $1::jsonb)
               FROM (SELECT DISTINCT ON (d."taskId") d."taskId" AS id, p.error
                     FROM task_deps d JOIN tasks p ON p.id = d."dependsOn"
                     WHERE d.edge = 'requires' AND (p.state IN ('failed', 'cancelled')
                       OR (p.state = 'skipped' AND p.error IS NOT NULL))) s
               WHERE t.id = s.id AND t.state = 'queued' RETURNING t."parentId""#,
        )
        .bind(json!({ "key": DEPENDENCY_STOPPED }))
        .fetch_all(db)
        .await?;
        if skipped.is_empty() {
            break;
        }
        parents.extend(skipped);
    }
    Ok(parents)
}

/// The queued tasks the dispatcher may start now, at most `per_lane` of each lane, best first.
pub async fn pick(db: &PgPool, global_pause: bool, per_lane: i64) -> sqlx::Result<Vec<TaskRow>> {
    sqlx::query_as(
        r#"SELECT q.* FROM (SELECT DISTINCT lane FROM tasks WHERE state = 'queued') l
           CROSS JOIN LATERAL (
             SELECT t.* FROM tasks t
             WHERE t.state = 'queued' AND t.lane = l.lane AND t.kind = ANY($1) AND t."notBefore" <= now()
               AND (NOT $2 OR t.exempt)
               AND NOT EXISTS (SELECT 1 FROM task_deps d JOIN tasks p ON p.id = d."dependsOn"
                               WHERE d."taskId" = t.id AND (p.state = 'running'
                                 OR (p.state IN ('queued', 'paused') AND (p.attempt = 0 OR d.edge = 'requires'))))
               AND (t.exempt OR NOT EXISTS (SELECT 1 FROM tasks r WHERE r.id = t."rootId" AND r.state = 'paused'))
             ORDER BY t.priority DESC, t.position, t.id LIMIT $3
           ) q ORDER BY q.priority DESC, q.position, q.id"#,
    )
    .bind(kinds::dispatched())
    .bind(global_pause)
    .bind(per_lane)
    .fetch_all(db)
    .await
}

/// The earliest `notBefore` still ahead, to wake the dispatcher on.
pub async fn next_not_before(db: &PgPool) -> sqlx::Result<Option<DateTime<Utc>>> {
    sqlx::query_scalar(
        r#"SELECT min("notBefore") FROM tasks WHERE state = 'queued' AND "notBefore" > now()"#,
    )
    .fetch_one(db)
    .await
}

pub async fn lowest_position(db: &PgPool, lane: &str) -> sqlx::Result<Option<i64>> {
    sqlx::query_scalar("SELECT min(position) FROM tasks WHERE lane = $1 AND state = 'queued'")
        .bind(lane)
        .fetch_one(db)
        .await
}

/// Another queued task of the lane starts before this one.
pub async fn queued_ahead(db: &PgPool, row: &TaskRow) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM tasks WHERE lane = $1 AND state = 'queued' AND id <> $2
             AND (priority > $3 OR (priority = $3 AND (position, id) < ($4, $2))))"#,
    )
    .bind(&row.lane)
    .bind(row.id)
    .bind(row.priority)
    .bind(row.position)
    .fetch_one(db)
    .await
}

pub async fn has_queued_descendants(db: &PgPool, id: i64) -> sqlx::Result<bool> {
    sqlx::query_scalar(with_descendants!(
        "SELECT EXISTS (SELECT 1 FROM tasks t JOIN d ON d.id = t.id WHERE t.state = 'queued')"
    ))
    .bind(id)
    .fetch_one(db)
    .await
}

/// The task's ancestors' ids, root first (deep link).
pub async fn ancestors(db: &PgPool, id: i64) -> sqlx::Result<Vec<i64>> {
    sqlx::query_scalar(
        r#"WITH RECURSIVE a AS (SELECT "parentId" AS id, 1 AS depth FROM tasks WHERE id = $1
             UNION ALL SELECT t."parentId", a.depth + 1 FROM tasks t JOIN a ON t.id = a.id WHERE t."parentId" IS NOT NULL)
           SELECT id FROM a WHERE id IS NOT NULL ORDER BY depth DESC"#,
    )
    .bind(id)
    .fetch_all(db)
    .await
}

/// Counts of a task's direct children, for the row's descendants fields.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ChildStats {
    pub total: i64,
    pub active: i64,
    pub failed: i64,
}

pub async fn child_stats(db: &PgPool, ids: &[i64]) -> sqlx::Result<HashMap<i64, ChildStats>> {
    let rows: Vec<(i64, i64, i64, i64)> = sqlx::query_as(
        r#"SELECT "parentId", count(*),
                  count(*) FILTER (WHERE state IN ('queued', 'running', 'paused')),
                  count(*) FILTER (WHERE state = 'failed')
           FROM tasks WHERE "parentId" = ANY($1) GROUP BY "parentId""#,
    )
    .bind(ids)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, total, active, failed)| {
            (
                id,
                ChildStats {
                    total,
                    active,
                    failed,
                },
            )
        })
        .collect())
}

/// Children in the D18 order: failed, running, paused, queued, stable by creation; the done are counted, not listed.
pub async fn children(
    db: &PgPool,
    parent: i64,
    limit: i64,
    offset: i64,
) -> sqlx::Result<(Vec<TaskRow>, i64)> {
    let rows = sqlx::query(
        r#"SELECT *, count(*) OVER () AS total FROM tasks
           WHERE "parentId" = $1 AND state <> 'done'
             AND NOT (state = 'skipped' AND COALESCE(error ->> 'key', '') NOT LIKE 'tasks.skipped.%')
           ORDER BY CASE state WHEN 'failed' THEN 0 WHEN 'running' THEN 1 WHEN 'paused' THEN 2
                               WHEN 'queued' THEN 3 ELSE 4 END, "createdAt", id
           LIMIT $2 OFFSET $3"#,
    )
    .bind(parent)
    .bind(limit)
    .bind(offset)
    .fetch_all(db)
    .await?;
    page(rows)
}

fn page(rows: Vec<sqlx::postgres::PgRow>) -> sqlx::Result<(Vec<TaskRow>, i64)> {
    let total = rows.first().map_or(Ok(0), |r| r.try_get("total"))?;
    let data = rows
        .iter()
        .map(TaskRow::from_row)
        .collect::<sqlx::Result<_>>()?;
    Ok((data, total))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Live,
    Flat,
    History,
}

/// The `GET /api/tasks` filters; `kinds` is the set of the requested category.
#[derive(Debug, Default, Clone)]
pub struct Filter {
    pub kinds: Option<Vec<String>>,
    /// The category is `other`: kinds the registry does not know belong to it.
    pub other: bool,
    pub state: Option<String>,
    pub origin: Option<String>,
    pub q: Option<String>,
    pub media_id: Option<i32>,
    /// Scheduled runs that succeeded are hidden from the history unless asked for.
    pub scheduled_successes: bool,
}

const ACTIVE: &str = "('queued', 'running', 'paused')";
const KIND_IN: &str = "(KIND = ANY($1) OR ($2::bool AND KIND <> ALL($7)))";

/// The rows a view lists before the filters; `shown` is the placeholder of the scheduled-successes flag.
fn view_set(view: View, shown: &str) -> String {
    match view {
        View::Live => format!(r#"t."parentId" IS NULL AND t.state IN {ACTIVE}"#),
        View::Flat => format!(
            r#"(t.state IN {ACTIVE} OR (t.state = 'failed' AND EXISTS
                 (SELECT 1 FROM tasks r WHERE r.id = t."rootId" AND r.state IN {ACTIVE})))"#
        ),
        View::History => format!(
            r#"t."parentId" IS NULL AND t.state IN ('done', 'failed', 'cancelled', 'skipped')
             AND ({shown}::bool OR NOT (t."originKind" = 'scheduled' AND t.state = 'done'
                                        AND COALESCE((t.result #>> '{{counts,failed}}')::int, 0) = 0))"#
        ),
    }
}

fn filters(view: View) -> String {
    let own = KIND_IN.replace("KIND", "t.kind");
    let descendant = KIND_IN.replace("KIND", "d.kind");
    let (category, media) = if view == View::Flat {
        (own, r#"t."mediaId" = $6"#.to_owned())
    } else {
        (
            format!(
                r#"({own} OR EXISTS (SELECT 1 FROM tasks d WHERE d."rootId" = t.id
                     AND d.state IN {ACTIVE} AND {descendant}))"#
            ),
            r#"(t."mediaId" = $6 OR EXISTS (SELECT 1 FROM tasks d WHERE d."rootId" = t.id AND d."mediaId" = $6))"#
                .to_owned(),
        )
    };
    format!(
        r#"($1::text[] IS NULL OR {category}) AND ($6::int IS NULL OR {media})
           AND ($3::text IS NULL OR t.state = $3 OR ($3 = 'failed' AND t.state = 'done'
                AND COALESCE((t.result #>> '{{counts,failed}}')::int, 0) > 0)) AND ($4::text IS NULL OR t."originKind" = $4)
           AND ($5::text IS NULL OR t.subject ->> 'title' ILIKE $5)"#
    )
}

const ROOT_ORDER: &str = r#"CASE t.state WHEN 'running' THEN 0 WHEN 'paused' THEN 1 ELSE 2 END,
    (t."originKind" = 'playback') DESC, COALESCE(t."startedAt", t."createdAt") DESC, t.id DESC"#;

fn order(view: View) -> String {
    match view {
        View::Live => ROOT_ORDER.to_owned(),
        View::Flat => format!("(t.state <> 'failed'), {ROOT_ORDER}"),
        View::History => r#"t."endedAt" DESC NULLS LAST, t.id DESC"#.to_owned(),
    }
}

/// A page of the view in the order of D18, and the number of matching rows before the page.
pub async fn list(
    db: &PgPool,
    view: View,
    f: &Filter,
    limit: i64,
    offset: i64,
) -> sqlx::Result<(Vec<TaskRow>, i64)> {
    let like = f.q.as_ref().map(|q| {
        let escaped = q
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        format!("%{escaped}%")
    });
    let sql = format!(
        "SELECT t.*, count(*) OVER () AS total FROM tasks t WHERE {} AND {} ORDER BY {} LIMIT $9 OFFSET $10",
        view_set(view, "$8"),
        filters(view),
        order(view)
    );
    let known: Vec<String> = kinds::all().iter().map(|k| k.name.to_owned()).collect();
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(&f.kinds)
        .bind(f.other)
        .bind(&f.state)
        .bind(&f.origin)
        .bind(like)
        .bind(f.media_id)
        .bind(known)
        .bind(f.scheduled_successes)
        .bind(limit)
        .bind(offset)
        .fetch_all(db)
        .await?;
    page(rows)
}

/// Roots of the view per kind, before the filters (the `counts` of the envelope).
pub async fn kind_counts(
    db: &PgPool,
    view: View,
    scheduled_successes: bool,
) -> sqlx::Result<HashMap<String, i64>> {
    let history = view == View::History;
    let set = view_set(if history { View::History } else { View::Live }, "$1");
    let sql = format!("SELECT t.kind, count(*) FROM tasks t WHERE {set} GROUP BY t.kind");
    let mut q = sqlx::query_as::<_, (String, i64)>(sqlx::AssertSqlSafe(sql));
    if history {
        q = q.bind(scheduled_successes);
    }
    Ok(q.fetch_all(db).await?.into_iter().collect())
}

/// Failures of ended roots since `since`, partial ones included (the history badge).
pub async fn failures_since(db: &PgPool, since: DateTime<Utc>) -> sqlx::Result<i64> {
    sqlx::query_scalar(
        r#"SELECT count(*) FROM tasks WHERE "parentId" IS NULL AND "endedAt" > $1 AND "retriedBy" IS NULL
             AND (state = 'failed' OR COALESCE((result #>> '{counts,failed}')::int, 0) > 0)"#,
    )
    .bind(since)
    .fetch_one(db)
    .await
}

/// The newest ended root of each kind (last run, health check).
pub async fn last_roots(db: &PgPool, kinds: &[String]) -> sqlx::Result<HashMap<String, TaskRow>> {
    let rows: Vec<TaskRow> = sqlx::query_as(
        r#"SELECT DISTINCT ON (kind) * FROM tasks
           WHERE "parentId" IS NULL AND kind = ANY($1) AND state IN ('done', 'failed', 'cancelled', 'skipped')
           ORDER BY kind, "endedAt" DESC NULLS LAST, id DESC"#,
    )
    .bind(kinds)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(|r| (r.kind.clone(), r)).collect())
}

/// Ended roots, or only those of `kinds`; active rows stay.
pub async fn clear_history(db: &PgPool, kinds: Option<&[String]>) -> sqlx::Result<u64> {
    let n = sqlx::query(
        r#"DELETE FROM tasks WHERE "parentId" IS NULL AND state IN ('done', 'failed', 'cancelled', 'skipped')
             AND ($1::text[] IS NULL OR kind = ANY($1))"#,
    )
    .bind(kinds)
    .execute(db)
    .await?
    .rows_affected();
    Ok(n)
}

pub async fn any_active_of(db: &PgPool, kinds: &[String]) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM tasks WHERE kind = ANY($1) AND state IN ('queued', 'running', 'paused'))",
    )
    .bind(kinds)
    .fetch_one(db)
    .await
}

/// The rows running now, or only those of `kinds`.
pub async fn running_of(db: &PgPool, kinds: Option<&[String]>) -> sqlx::Result<Vec<TaskRow>> {
    sqlx::query_as(
        "SELECT * FROM tasks WHERE state = 'running' AND ($1::text[] IS NULL OR kind = ANY($1)) ORDER BY id",
    )
        .bind(kinds)
        .fetch_all(db)
        .await
}

pub async fn user_names(db: &PgPool, ids: &[i32]) -> sqlx::Result<HashMap<i32, String>> {
    let rows: Vec<(i32, String)> =
        sqlx::query_as("SELECT id, username FROM users WHERE id = ANY($1)")
            .bind(ids)
            .fetch_all(db)
            .await?;
    Ok(rows.into_iter().collect())
}

pub async fn states_of(db: &PgPool, ids: &[i64]) -> sqlx::Result<HashMap<i64, TaskState>> {
    let rows: Vec<(i64, String)> = sqlx::query_as("SELECT id, state FROM tasks WHERE id = ANY($1)")
        .bind(ids)
        .fetch_all(db)
        .await?;
    Ok(rows
        .into_iter()
        .filter_map(|(id, s)| TaskState::try_from(s).ok().map(|s| (id, s)))
        .collect())
}

/// The kind of the first unended predecessor of each task.
pub async fn pending_deps(db: &PgPool, ids: &[i64]) -> sqlx::Result<HashMap<i64, String>> {
    let rows: Vec<(i64, String)> = sqlx::query_as(
        r#"SELECT DISTINCT ON (d."taskId") d."taskId", t.kind FROM task_deps d
           JOIN tasks t ON t.id = d."dependsOn"
           WHERE d."taskId" = ANY($1) AND t.state IN ('queued', 'running', 'paused')
           ORDER BY d."taskId", d."dependsOn""#,
    )
    .bind(ids)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().collect())
}

/// Running tasks per lane.
pub async fn lane_running(db: &PgPool, lanes: &[String]) -> sqlx::Result<HashMap<String, i64>> {
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "SELECT lane, count(*) FROM tasks WHERE state = 'running' AND lane = ANY($1) GROUP BY lane",
    )
    .bind(lanes)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().collect())
}

/// Roots older than 30 days (720 hours, as the old command prune); their trees go with them.
pub async fn prune(db: &PgPool) -> sqlx::Result<u64> {
    let n = sqlx::query(
        r#"DELETE FROM tasks WHERE "parentId" IS NULL AND "createdAt" < now() - interval '720 hours'
             AND state IN ('done', 'failed', 'cancelled', 'skipped')"#,
    )
    .execute(db)
    .await?
    .rows_affected();
    tracing::info!("PruneOldTasks: deleted {n} task(s) older than 30 days");
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tasks::kinds::lookup;

    #[test]
    fn duplicate_policy_follows_the_entry_point() {
        let backup = lookup("Backup").unwrap();
        assert_eq!(policy(backup, Entry::Tick, false), Dup::Ignore);
        assert_eq!(policy(backup, Entry::Route, true), Dup::Refuse);
        assert_eq!(policy(backup, Entry::Call, true), Dup::Join);
        assert_eq!(policy(backup, Entry::Call, false), Dup::Join);
        let sources = lookup("RefreshPluginSources").unwrap();
        assert_eq!(policy(sources, Entry::Call, false), Dup::Ignore);
    }

    #[test]
    fn the_body_decides_the_final_state() {
        assert_eq!(final_state(None, false), TaskState::Done);
        assert_eq!(
            final_state(Some(&json!({"key": "x"})), false),
            TaskState::Failed
        );
        assert_eq!(final_state(None, true), TaskState::Cancelled);
        assert_eq!(
            final_state(Some(&json!({"key": ROOT_STOPPED})), false),
            TaskState::Cancelled
        );
    }

    #[test]
    fn history_keeps_by_origin() {
        let internal = Kind {
            internal: true,
            ..Kind::server("X", "c", "l")
        };
        let plain = Kind::server("Y", "c", "l");
        let legacy = Kind {
            legacy_producer: true,
            ..Kind::server("Z", "c", "l")
        };
        let keep = |k: Option<&Kind>, o, s, f| keeps_history(k, o, s, f, false);
        assert!(keep(Some(&plain), OriginKind::Manual, TaskState::Done, 0));
        assert!(keep(
            Some(&plain),
            OriginKind::Scheduled,
            TaskState::Done,
            0
        ));
        assert!(!keep(Some(&plain), OriginKind::System, TaskState::Done, 0));
        assert!(keep(Some(&legacy), OriginKind::System, TaskState::Done, 0));
        assert!(!keeps_history(
            Some(&legacy),
            OriginKind::System,
            TaskState::Done,
            0,
            true
        ));
        assert!(keep(Some(&plain), OriginKind::System, TaskState::Failed, 0));
        assert!(keep(Some(&plain), OriginKind::System, TaskState::Done, 2));
        assert!(!keep(
            Some(&internal),
            OriginKind::Library,
            TaskState::Done,
            0
        ));
        assert!(keep(
            Some(&internal),
            OriginKind::Library,
            TaskState::Failed,
            0
        ));
    }

    #[test]
    fn counts_merge_into_the_result_and_keep_the_total() {
        let counts = HashMap::from([("done".to_owned(), 3), ("failed".to_owned(), 1)]);
        let out = counts_into(Some(json!({"counts": {"total": 9}, "x": 1})), &counts);
        assert_eq!(out["counts"]["total"], 9);
        assert_eq!(out["counts"]["done"], 3);
        assert_eq!(out["counts"]["skipped"], 0);
        assert_eq!(out["x"], 1);
    }
}
