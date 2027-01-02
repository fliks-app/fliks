//! Worker jobs (`tasks` + `worker_jobs`): take, fencing, results and the sweeps. Every state change of a leased job
//! is conditioned on `(jobId, attempt, workerId)`, so a stale worker can never move a re-leased job.
use crate::{
    libraries::path::disk,
    tasks::exec::worker::{self, FROM, Finish, LEGACY_STATE},
};
use chrono::{DateTime, Utc};
use fliks_engine_core::api::{JobError, JobErrorClass};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{PgExecutor, PgPool, Postgres, Row, Transaction};
use std::{collections::HashMap, path::Path};

pub const LEASE_S: u32 = 60;
pub const HEARTBEAT_S: u32 = 15;
pub const LONG_POLL_S: u32 = 30;
/// Real failures (`engine`, `network`) before a job is `failed`.
pub const MAX_FAILURES: i32 = 3;
/// A restart gives each live lease this long to be heartbeated again.
const BOOT_GRACE_S: i64 = 120;
const STDERR_MAX: usize = 64 * 1024;
/// Consecutive `busy` hand-backs of one job before it fails.
pub const BUSY_MAX: i64 = 24;
const LOST_SILENT: &str = "the worker stopped answering";
const LOST_RESTARTED: &str = "the worker restarted without this job";
/// Consecutive `lease_lost` requeues of one job before it fails: a job that kills its worker must end.
pub const LOST_MAX: i64 = 5;
const GIB: i64 = 1 << 30;
/// How long a job that does not fit the disk waits before the queue offers it again.
const NOSPACE_DELAY_S: i64 = 900;

/// Leases survive a server restart: a restart must not throw away hours of encoding.
pub async fn boot(pool: &PgPool) -> sqlx::Result<()> {
    sqlx::query(
        r#"UPDATE worker_jobs w SET "leaseUntil" = now() + make_interval(secs => $1)
           FROM tasks t WHERE t.id = w."taskId" AND t.state = 'running' AND t.phase = 'leased'"#,
    )
    .bind(BOOT_GRACE_S as f64)
    .execute(pool)
    .await
    .map(drop)
}

/// Back to the queue: the leased jobs matching `cond` (over `t` and `w`), their lease cleared. `lost` is
/// the message of the `lease_lost` error they keep, with the worker and device that held them.
fn requeue_sql(cond: &str, lost: Option<&str>) -> sqlx::AssertSqlSafe<String> {
    let error = lost.map_or_else(String::new, |m| {
        format!(
            r#", error = jsonb_build_object('class', 'lease_lost', 'message', '{m}', 'worker', w."workerId", 'device', w."deviceId",
                 'repeat', CASE WHEN t.error ->> 'class' = 'lease_lost' THEN COALESCE((t.error ->> 'repeat')::bigint, 1) + 1 ELSE 1 END)"#
        )
    });
    sqlx::AssertSqlSafe(format!(
        r#"WITH x AS (UPDATE tasks t SET state = 'queued', phase = NULL{error} FROM worker_jobs w
                      WHERE w."taskId" = t.id AND t.state = 'running' AND t.phase = 'leased' AND {cond}
                      RETURNING t.id)
           UPDATE worker_jobs SET "workerId" = NULL, "deviceId" = NULL, "leaseUntil" = NULL, progress = 0, "pauseReason" = NULL
           WHERE "taskId" IN (SELECT id FROM x)"#
    ))
}

/// Takes a leased job back from its worker (by task id): queued again, its lease cleared, so the worker's next
/// heartbeat and result no longer match. `false` when it is not leased.
pub async fn release(pool: &PgPool, task_id: i64) -> sqlx::Result<bool> {
    let n = sqlx::query(requeue_sql("t.id = $1", None))
        .bind(task_id)
        .execute(pool)
        .await?
        .rows_affected();
    if n > 0 {
        super::watch::changed();
    }
    Ok(n > 0)
}

/// A worker cut off for less than this past `leaseUntil` keeps its lease, which lines up with `LIVE`.
pub const LEASE_GRACE_S: i64 = 120;

/// The one definition of a live lease (over `w`), for the sweep and the HTTP read grant.
pub fn lease_alive() -> String {
    format!(r#"w."leaseUntil" >= now() - make_interval(secs => {LEASE_GRACE_S})"#)
}

/// Expired leases go back to the queue; a lost worker is not a failure.
pub async fn expire(pool: &PgPool) -> sqlx::Result<u64> {
    let r = sqlx::query(requeue_sql(
        &format!("NOT ({})", lease_alive()),
        Some(LOST_SILENT),
    ))
    .execute(pool)
    .await?;
    if r.rows_affected() > 0 {
        fail_lost(pool).await?;
        super::watch::changed();
    }
    Ok(r.rows_affected())
}

/// Ends the queued jobs whose lease was lost [`LOST_MAX`] times in a row.
async fn fail_lost(pool: &PgPool) -> sqlx::Result<()> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT w."jobId" AS id, t.error FROM {FROM}
           WHERE t.state = 'queued' AND t.error ->> 'class' = 'lease_lost'
             AND COALESCE((t.error ->> 'repeat')::bigint, 1) >= {LOST_MAX}"#
    )))
    .fetch_all(pool)
    .await?;
    for r in rows {
        let id: i64 = r.get("id");
        let mut tx = pool.begin().await?;
        // Locked and read again: a take since the first read may have leased it.
        let still = sqlx::query(sqlx::AssertSqlSafe(format!(
            r#"SELECT t.error FROM {FROM} WHERE w."jobId" = $1 AND t.state = 'queued'
                 AND t.error ->> 'class' = 'lease_lost'
                 AND COALESCE((t.error ->> 'repeat')::bigint, 1) >= {LOST_MAX} FOR UPDATE OF t SKIP LOCKED"#
        )))
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(still) = still else { continue };
        let mut error: Value = still.get("error");
        error["message"] = json!(format!("the worker was lost {LOST_MAX} times in a row"));
        let ended = worker::end_in(&mut tx, id, &Finish::failed(error, None, false)).await?;
        tx.commit().await?;
        worker::defer(ended);
    }
    Ok(())
}

/// Leases of a revoked token's instances go back at once.
pub async fn release_token(pool: &PgPool, token_id: i32) -> sqlx::Result<u64> {
    let r = sqlx::query(requeue_sql(r#"w."workerId" LIKE $1"#, None))
        .bind(format!("t{token_id}:%"))
        .execute(pool)
        .await?;
    if r.rows_affected() > 0 {
        super::watch::changed();
    }
    Ok(r.rows_affected())
}

/// What one device of a worker holds now: leases it took, those running on it (a lease can run its checks
/// on the CPU), and those of them paused.
#[derive(Default, Clone, Copy, Serialize)]
pub struct Load {
    pub leased: i64,
    pub running: i64,
    pub paused: i64,
}

/// The load of each device of the instance `key`, from its leases.
pub async fn device_load<'e>(
    ex: impl PgExecutor<'e>,
    key: &str,
) -> sqlx::Result<HashMap<String, Load>> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT w."deviceId" AS device, COALESCE(w."runsOn", w."deviceId") AS runs,
                  w."pauseReason" IS NOT NULL AS paused
           FROM {FROM} WHERE t.state = 'running' AND t.phase = 'leased' AND w."workerId" = $1"#
    )))
    .bind(key)
    .fetch_all(ex)
    .await?;
    let mut out: HashMap<String, Load> = HashMap::new();
    for r in rows {
        let (device, runs, paused): (Option<String>, Option<String>, bool) =
            (r.get("device"), r.get("runs"), r.get("paused"));
        if let Some(d) = device {
            out.entry(d).or_default().leased += 1;
        }
        if let Some(d) = runs {
            let l = out.entry(d).or_default();
            l.running += 1;
            l.paused += i64::from(paused);
        }
    }
    Ok(out)
}

/// The pause reason of each of the leased tasks `ids` that is paused.
pub async fn pause_reasons(pool: &PgPool, ids: &[i64]) -> sqlx::Result<HashMap<i64, String>> {
    let rows: Vec<(i64, String)> = sqlx::query_as(
        r#"SELECT "taskId", "pauseReason" FROM worker_jobs
           WHERE "taskId" = ANY($1) AND "pauseReason" IS NOT NULL"#,
    )
    .bind(ids)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().collect())
}

/// The device id of a worker's CPU lane.
pub(super) const CPU_DEVICE: &str = "cpu";

/// What the lease needs to know about the asking device.
pub struct Want<'a> {
    pub key: &'a str,
    pub device: &'a str,
    /// Codecs the device encodes in hardware, in software, and the software ones no eligible device
    /// encodes in hardware (a hardware-planned job falls back to those only).
    pub hw: &'a [String],
    pub sw: &'a [String],
    pub fallback: &'a [String],
    /// `fallback` against the path-reading workers only, for the plans only they can take.
    pub path_fallback: &'a [String],
    pub max_jobs: u32,
    /// False when the device is capped at 0: it takes no job with a codec.
    pub encodes: bool,
    /// The worker reads the library by path: only then can it run a verification, a metadata edit or a sidecar.
    pub local: bool,
    /// The worker may run a karaoke `Separate` (`karaoke::remote::eligible`).
    pub karaoke: bool,
    /// The analysis job types it may run (`offload::types_of`).
    pub analysis: &'a [String],
}

pub struct Taken {
    pub id: i64,
    /// The task row behind the job (`id` is the worker wire id).
    pub task: i64,
    pub attempt: i32,
    pub kind: String,
    pub priority: i32,
    pub payload: Value,
    pub in_path: Option<String>,
    pub media_file_id: Option<i32>,
    pub staged_path: Option<String>,
    /// The previous attempt's staging file, to delete.
    pub old_staged: Option<String>,
}

/// The staging file of an attempt, beside the source on the same filesystem.
pub fn staged_name(id: i64, attempt: i32) -> String {
    format!(".fliks-opt-{id}-{attempt}.tmp")
}

/// Whether `path` is exactly the staging file `staged_name` makes for job `id`, whatever the attempt.
pub fn is_staged_of(path: &Path, id: i64) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let Some(n) = name
        .strip_prefix(&format!(".fliks-opt-{id}-"))
        .and_then(|r| r.strip_suffix(".tmp"))
    else {
        return false;
    };
    !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())
}

fn parent_of(path: &str) -> Option<&Path> {
    Path::new(path)
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
}

/// Besides its own conditions a queued job starts when the global pause does not hold it, no root is
/// paused and its `after` edges are met.
const STARTABLE: &str = r#"(NOT $PAUSE OR t.exempt)
    AND (t.exempt OR NOT EXISTS (SELECT 1 FROM tasks r WHERE r.id = t."rootId" AND r.state = 'paused'))
    AND NOT EXISTS (SELECT 1 FROM task_deps d JOIN tasks p ON p.id = d."dependsOn"
                    WHERE d."taskId" = t.id AND p.state IN ('queued', 'running', 'paused'))"#;

/// `FOR UPDATE SKIP LOCKED` on the best queued job this device may run: its codec is encodable, `notBefore`
/// passed, the target disk has room for the source.
pub async fn take(pool: &PgPool, w: &Want<'_>) -> sqlx::Result<Option<Taken>> {
    let paused = crate::tasks::pause::status(pool).await?.active;
    let mut tx = pool.begin().await?;
    // Two takes of one device must not both see a free slot.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
        .bind(format!("take:{}:{}", w.key, w.device))
        .execute(&mut *tx)
        .await?;
    let load = device_load(&mut *tx, w.key)
        .await?
        .remove(w.device)
        .unwrap_or_default();
    let (running, leased) = (load.running, load.leased);
    // Leases moved to the CPU (checks, a software redo) free the device for one more batch, no more.
    let max = i64::from(w.max_jobs);
    if running >= max || leased >= 2 * max {
        return Ok(None);
    }
    let startable = STARTABLE.replace("$PAUSE", "$9");
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT t.id AS task, w."jobId" AS id, t.kind, t.priority, w."inPath" AS in_path, w."inSize" AS in_size,
                  t."mediaFileId" AS media_file_id
           FROM {FROM}
           WHERE t.state = 'queued' AND t."notBefore" <= now() AND t.kind IN ('optimize', 'verify', 'separate', 'analysis')
             AND (t.kind <> 'verify' OR $4) AND (t.kind <> 'separate' OR $6)
             AND (t.kind <> 'analysis' OR (t.attempt = 0 AND t.payload #>> '{{job,type}}' = ANY($10)))
             AND ($4 OR (t.payload #>> '{{plan,level}}' IS DISTINCT FROM 'metadata'
                  AND CASE WHEN jsonb_typeof(t.payload #> '{{plan,extraSubtitles}}') = 'array'
                       THEN jsonb_array_length(t.payload #> '{{plan,extraSubtitles}}') ELSE 0 END = 0))
             AND (CASE WHEN t.payload #>> '{{plan,codec}}' IS NULL THEN $5
                    WHEN NOT $8 THEN false
                    WHEN t.payload #>> '{{plan,software}}' = 'true' THEN $5 AND t.payload #>> '{{plan,codec}}' = ANY($2)
                    ELSE t.payload #>> '{{plan,codec}}' = ANY($1) OR t.payload #>> '{{plan,codec}}' = ANY($3)
                      OR (t.payload #>> '{{plan,codec}}' = ANY($7)
                          AND CASE WHEN jsonb_typeof(t.payload #> '{{plan,extraSubtitles}}') = 'array'
                              THEN jsonb_array_length(t.payload #> '{{plan,extraSubtitles}}') ELSE 0 END > 0) END)
             AND {startable}
           ORDER BY t.priority DESC, t.position, t.id LIMIT 16 FOR UPDATE OF t SKIP LOCKED"#
    )))
    .bind(w.hw)
    .bind(w.sw)
    .bind(w.fallback)
    .bind(w.local)
    .bind(w.device == CPU_DEVICE)
    .bind(w.karaoke)
    .bind(w.path_fallback)
    .bind(w.encodes)
    .bind(paused)
    .bind(w.analysis)
    .fetch_all(&mut *tx)
    .await?;
    let floor = i64::from(super::settings::load(pool).await?.trash_min_free_gb) * GIB;
    let mut free: HashMap<String, Option<i64>> = HashMap::new();
    let mut chosen = None;
    let mut marked = false;
    for r in rows {
        let (task, id, kind, in_path, priority): (i64, i64, String, Option<String>, i32) = (
            r.get("task"),
            r.get("id"),
            r.get("kind"),
            r.get("in_path"),
            r.get("priority"),
        );
        if kind == "optimize"
            && let Some(dir) = in_path.as_deref().and_then(parent_of)
        {
            let need = r.get::<Option<i64>, _>("in_size").unwrap_or(0);
            let dir = dir.to_string_lossy().into_owned();
            if !free.contains_key(&dir) {
                let d = disk(&dir).await;
                free.insert(dir.clone(), d.accessible.then_some(d.free_space));
            }
            if let Some(Some(space)) = free
                .get(&dir)
                .filter(|s| s.is_some_and(|s| s < need + floor))
            {
                let error = json!({
                    "class": "nospace",
                    "message": format!("{need} bytes needed plus {floor} kept free, {space} free on {dir}"),
                    "need": need,
                    "free": space,
                });
                sqlx::query(
                    r#"UPDATE tasks SET error = $2, "notBefore" = now() + make_interval(secs => $3) WHERE id = $1"#,
                )
                .bind(task)
                .bind(error)
                .bind(NOSPACE_DELAY_S as f64)
                .execute(&mut *tx)
                .await?;
                marked = true;
                continue;
            }
        }
        let file: Option<i32> = r.get("media_file_id");
        chosen = Some((task, id, kind, in_path, file, priority));
        break;
    }
    let Some((task, id, kind, in_path, media_file_id, priority)) = chosen else {
        if marked {
            tx.commit().await?;
            super::watch::changed();
        }
        return Ok(None);
    };
    let row = lease_in(&mut tx, task, w.key, w.device).await?;
    let attempt = row.attempt;
    let staged = match (kind == "optimize", in_path.as_deref().and_then(parent_of)) {
        (true, Some(dir)) => Some(
            dir.join(staged_name(id, attempt))
                .to_string_lossy()
                .into_owned(),
        ),
        _ => None,
    };
    sqlx::query(r#"UPDATE worker_jobs SET "stagedPath" = $2 WHERE "taskId" = $1"#)
        .bind(task)
        .bind(&staged)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    super::watch::changed();
    Ok(Some(Taken {
        id,
        task,
        attempt,
        kind,
        priority,
        payload: row.payload,
        in_path,
        media_file_id,
        old_staged: row.old.filter(|o| Some(o) != staged.as_ref()),
        staged_path: staged,
    }))
}

struct Leased {
    attempt: i32,
    payload: Value,
    old: Option<String>,
}

/// The lease of a queued task chosen under `FOR UPDATE`.
async fn lease_in(
    tx: &mut Transaction<'_, Postgres>,
    task: i64,
    key: &str,
    device: &str,
) -> sqlx::Result<Leased> {
    let r = sqlx::query(
        r#"WITH old AS (SELECT "stagedPath" FROM worker_jobs WHERE "taskId" = $1),
                t AS (UPDATE tasks SET state = 'running', phase = 'leased', attempt = attempt + 1,
                        "startedAt" = now() WHERE id = $1 RETURNING attempt, payload),
                w AS (UPDATE worker_jobs SET "workerId" = $2, "deviceId" = $3, "runsOn" = NULL,
                        "leaseUntil" = now() + make_interval(secs => $4), progress = 0, "pauseReason" = NULL
                      WHERE "taskId" = $1)
           SELECT t.attempt, t.payload, (SELECT "stagedPath" FROM old) AS old FROM t"#,
    )
    .bind(task)
    .bind(key)
    .bind(device)
    .bind(f64::from(LEASE_S))
    .fetch_one(&mut **tx)
    .await?;
    Ok(Leased {
        attempt: r.get("attempt"),
        payload: r.get("payload"),
        old: r.get("old"),
    })
}

/// What the server's own karaoke worker may lease now (`karaoke::worker`).
pub struct KaraokeWant<'a> {
    pub key: &'a str,
    pub slots: i64,
    /// Priorities from this one up are a request someone waits for; the others share one slot.
    pub attended: i32,
    /// An unattended `separate` may run here (the local pass may separate).
    pub separate_unattended: bool,
    /// Queue not paused and inside its window: unattended jobs may start.
    pub open: bool,
}

/// The best queued karaoke step for the server's worker, leased like a worker's job: an attended
/// `separate` first (it makes a song singable), then by priority.
pub async fn take_karaoke(pool: &PgPool, w: &KaraokeWant<'_>) -> sqlx::Result<Option<Taken>> {
    let paused = crate::tasks::pause::status(pool).await?.active;
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
        .bind(format!("take:{}", w.key))
        .execute(&mut *tx)
        .await?;
    let held = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT count(*) AS total, count(*) FILTER (WHERE t.priority < $2) AS unattended
           FROM {FROM} WHERE t.state = 'running' AND t.phase = 'leased' AND w."workerId" = $1"#
    )))
    .bind(w.key)
    .bind(w.attended)
    .fetch_one(&mut *tx)
    .await?;
    let (total, unattended): (i64, i64) = (held.get("total"), held.get("unattended"));
    if total >= w.slots {
        return Ok(None);
    }
    let floor = if unattended > 0 { w.attended } else { i32::MIN };
    let startable = STARTABLE.replace("$PAUSE", "$5");
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT t.id AS task, w."jobId" AS id, t.kind, t.priority, w."inPath" AS in_path,
                  t."mediaFileId" AS media_file_id
           FROM {FROM}
           WHERE t.state = 'queued' AND t."notBefore" <= now() AND t.kind IN ('separate', 'align', 'melody')
             AND t.priority >= $1 AND (t.priority >= $2 OR ($3 AND (t.kind <> 'separate' OR $4)))
             AND {startable}
           ORDER BY (t.kind = 'separate' AND t.priority >= $2) DESC, t.priority DESC, t.position, t.id
           LIMIT 1 FOR UPDATE OF t SKIP LOCKED"#
    )))
    .bind(floor)
    .bind(w.attended)
    .bind(w.open)
    .bind(w.separate_unattended)
    .bind(paused)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(r) = row else { return Ok(None) };
    let l = lease_in(&mut tx, r.get("task"), w.key, CPU_DEVICE).await?;
    tx.commit().await?;
    super::watch::changed();
    Ok(Some(Taken {
        id: r.get("id"),
        task: r.get("task"),
        attempt: l.attempt,
        kind: r.get("kind"),
        priority: r.get("priority"),
        payload: l.payload,
        in_path: r.get("in_path"),
        media_file_id: r.get("media_file_id"),
        staged_path: None,
        old_staged: None,
    }))
}

/// Locks a leased row for its commit; false when the fence no longer holds (cancelled, re-leased).
pub async fn lock_leased(
    tx: &mut Transaction<'_, Postgres>,
    id: i64,
    key: &str,
    attempt: i32,
) -> sqlx::Result<bool> {
    Ok(lock_fenced(tx, id, key, attempt)
        .await?
        .is_some_and(|r| r.state == "leased"))
}

/// Ends a row [`lock_leased`] holds: `done`, with what it made. The caller announces the result
/// (`worker::announce`) after its commit.
#[must_use = "announce the end after the commit"]
pub async fn done_in(
    tx: &mut Transaction<'_, Postgres>,
    id: i64,
    result: Option<Value>,
) -> sqlx::Result<Option<crate::tasks::Ended>> {
    worker::end_in(tx, id, &Finish::done(result)).await
}

/// Instance hello: leases of `key` not in `held` go back to the queue; `held` entries the queue does not
/// know as leased to this instance are returned to abandon, the others get a fresh lease.
pub async fn hello(pool: &PgPool, key: &str, held: &[(i64, i32)]) -> sqlx::Result<Vec<i64>> {
    let mut tx = pool.begin().await?;
    let leased = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT w."jobId" AS id, t.attempt FROM {FROM}
           WHERE t.state = 'running' AND t.phase = 'leased' AND w."workerId" = $1 FOR UPDATE OF t, w"#
    )))
    .bind(key)
    .fetch_all(&mut *tx)
    .await?;
    let leased: Vec<(i64, i32)> = leased
        .iter()
        .map(|r| (r.get("id"), r.get("attempt")))
        .collect();
    let drop_ids: Vec<i64> = leased
        .iter()
        .filter(|j| !held.contains(j))
        .map(|j| j.0)
        .collect();
    sqlx::query(requeue_sql(r#"w."jobId" = ANY($1)"#, Some(LOST_RESTARTED)))
        .bind(&drop_ids)
        .execute(&mut *tx)
        .await?;
    let keep: Vec<i64> = held
        .iter()
        .filter(|j| leased.contains(j))
        .map(|j| j.0)
        .collect();
    sqlx::query(
        r#"UPDATE worker_jobs SET "leaseUntil" = now() + make_interval(secs => $2) WHERE "jobId" = ANY($1)"#,
    )
    .bind(&keep)
    .bind(f64::from(LEASE_S))
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    if !drop_ids.is_empty() {
        fail_lost(pool).await?;
        super::watch::changed();
    }
    Ok(held
        .iter()
        .filter(|j| !leased.contains(j))
        .map(|j| j.0)
        .collect())
}

pub struct Beat {
    pub lease_until: DateTime<Utc>,
    pub cancel: bool,
    pub kind: String,
}

/// `None` is the 409: `attempt` or `workerId` no longer match, or the job left the lease.
pub async fn heartbeat(
    pool: &PgPool,
    id: i64,
    key: &str,
    attempt: i32,
    progress: f64,
    pause_reason: Option<&str>,
    runs_on: Option<&str>,
) -> sqlx::Result<Option<Beat>> {
    let row = sqlx::query(
        r#"UPDATE worker_jobs w SET progress = $4, "pauseReason" = $5, "runsOn" = $7,
             "leaseUntil" = CASE WHEN t.state = 'running' THEN now() + make_interval(secs => $6)
                                 ELSE w."leaseUntil" END
           FROM tasks t
           WHERE t.id = w."taskId" AND w."jobId" = $1 AND w."workerId" = $2 AND t.attempt = $3
             AND ((t.state = 'running' AND t.phase = 'leased') OR t.state = 'cancelled')
           RETURNING t.state AS state, t.kind, COALESCE(w."leaseUntil", now()) AS lease"#,
    )
    .bind(id)
    .bind(key)
    .bind(attempt)
    .bind(progress.clamp(0.0, 1.0) as f32)
    .bind(pause_reason)
    .bind(f64::from(LEASE_S))
    .bind(runs_on)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| Beat {
        lease_until: r.get("lease"),
        cancel: r.get::<String, _>("state") == "cancelled",
        kind: r.get("kind"),
    }))
}

/// What a `result` call did to the job.
#[derive(Debug, PartialEq, Eq)]
pub enum Settled {
    /// Fencing mismatch.
    Stale,
    Done,
}

/// How a failed job proceeds: the state it lands in, a retry delay, and whether it counts as a failure.
#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    Fail,
    Skip,
    Retry { delay_s: i64 },
}

pub fn next_after(class: JobErrorClass, failures: i32) -> Next {
    match class {
        JobErrorClass::Access
        | JobErrorClass::Io
        | JobErrorClass::Corrupt
        | JobErrorClass::Damaged
        | JobErrorClass::Verify
        | JobErrorClass::Unsupported => Next::Fail,
        JobErrorClass::Stale => Next::Skip,
        JobErrorClass::Nospace => Next::Retry { delay_s: 900 },
        JobErrorClass::Busy => Next::Retry { delay_s: 300 },
        JobErrorClass::Hardware => Next::Retry { delay_s: 0 },
        JobErrorClass::Model => Next::Retry { delay_s: 60 },
        JobErrorClass::Engine | JobErrorClass::Network if failures + 1 >= MAX_FAILURES => {
            Next::Fail
        }
        JobErrorClass::Engine | JobErrorClass::Network => Next::Retry {
            delay_s: 60 << failures.clamp(0, 6),
        },
    }
}

/// A failure message without what changes between two runs of the same crash: addresses and the
/// attempt's staging file name.
fn fingerprint(message: Option<&str>) -> String {
    static NOISE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"0x[0-9a-fA-F]+|\.fliks-opt-\d+-\d+\.tmp").expect("valid regex")
    });
    NOISE
        .replace_all(message.unwrap_or_default(), "~")
        .into_owned()
}

fn class_name(c: JobErrorClass) -> String {
    serde_json::to_value(c)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

fn error_json(e: &JobError, worker: &str, device: Option<&str>) -> Value {
    let mut tail = e.stderr_tail.clone().unwrap_or_default();
    if tail.len() > STDERR_MAX {
        let mut from = tail.len() - STDERR_MAX;
        while !tail.is_char_boundary(from) {
            from += 1;
        }
        tail = tail.split_off(from);
    }
    json!({
        "class": class_name(e.class), "message": e.message, "stderr": tail,
        "worker": worker, "device": device,
    })
}

struct Fenced {
    state: String,
    kind: String,
    failures: i32,
    device: Option<String>,
    /// The plan already runs in software.
    software: bool,
    /// The error the previous attempt left.
    error: Option<Value>,
}

/// The row of a leased job, locked, when `(attempt, workerId)` still match; `state` is the wire state.
async fn lock_fenced(
    tx: &mut Transaction<'_, Postgres>,
    id: i64,
    key: &str,
    attempt: i32,
) -> sqlx::Result<Option<Fenced>> {
    let r = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT {LEGACY_STATE} AS state, t.kind, w.failures, w."deviceId" AS device, t.error,
             COALESCE(t.payload #>> '{{plan,software}}' = 'true', false) AS software FROM {FROM}
           WHERE w."jobId" = $1 AND w."workerId" = $2 AND t.attempt = $3 FOR UPDATE OF t, w"#
    )))
    .bind(id)
    .bind(key)
    .bind(attempt)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(r.map(|r| Fenced {
        state: r.get("state"),
        kind: r.get("kind"),
        failures: r.get("failures"),
        device: r.get("device"),
        software: r.get("software"),
        error: r.get("error"),
    }))
}

/// A successful result: a `Verify` is `done`, an `Optimize` waits `staged` for the commit.
/// A repeated result of the same attempt (its answer was lost) answers the same.
pub async fn succeed(
    pool: &PgPool,
    id: i64,
    key: &str,
    attempt: i32,
    out_size: i64,
    out_sha256: Option<&str>,
    result: Option<Value>,
) -> sqlx::Result<Settled> {
    let mut tx = pool.begin().await?;
    let Some(row) = lock_fenced(&mut tx, id, key, attempt).await? else {
        return Ok(Settled::Stale);
    };
    if row.state != "leased" {
        return Ok(Settled::Done);
    }
    sqlx::query(
        r#"UPDATE worker_jobs SET progress = 1, "outSize" = $2, "outSha256" = $3, "leaseUntil" = NULL,
             "encodedAt" = now() WHERE "jobId" = $1"#,
    )
    .bind(id)
    .bind(out_size)
    .bind(out_sha256)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        r#"UPDATE tasks SET phase = CASE WHEN kind = 'verify' THEN phase ELSE 'staged' END,
             result = CASE WHEN result ? 'cpuFallback' THEN COALESCE($2, '{}'::jsonb)
                 || jsonb_build_object('cpuFallback', result -> 'cpuFallback', 'cpuFallbackReason', result -> 'cpuFallbackReason')
               ELSE $2 END
           WHERE id = (SELECT "taskId" FROM worker_jobs WHERE "jobId" = $1)"#,
    )
    .bind(id)
    .bind(&result)
    .execute(&mut *tx)
    .await?;
    let ended = if row.kind == "verify" {
        worker::end_in(&mut tx, id, &Finish::done(None)).await?
    } else {
        None
    };
    tx.commit().await?;
    worker::defer(ended);
    super::watch::changed();
    Ok(Settled::Done)
}

/// The worker found nothing to write (the video was copied and the plan holds nothing else): the job is
/// `skipped` and remembers what the encode decided.
pub async fn skip_nothing(
    pool: &PgPool,
    id: i64,
    key: &str,
    attempt: i32,
    result: Value,
) -> sqlx::Result<Settled> {
    let mut tx = pool.begin().await?;
    let Some(row) = lock_fenced(&mut tx, id, key, attempt).await? else {
        return Ok(Settled::Stale);
    };
    if row.state == "leased" {
        let error = json!({"class": "nothing_to_do", "message": "the video was kept and nothing else changes"});
        let ended = worker::end_in(&mut tx, id, &Finish::skipped(error, Some(result))).await?;
        tx.commit().await?;
        worker::defer(ended);
        super::watch::changed();
    }
    Ok(Settled::Done)
}

/// A failed result, routed by its class (`next_after`).
pub async fn fail(
    pool: &PgPool,
    id: i64,
    key: &str,
    attempt: i32,
    err: &JobError,
) -> sqlx::Result<Settled> {
    fail_with(pool, id, key, attempt, err, None).await
}

/// [`fail`], keeping `result` (what the attempt learned) on the row.
pub async fn fail_with(
    pool: &PgPool,
    id: i64,
    key: &str,
    attempt: i32,
    err: &JobError,
    result: Option<Value>,
) -> sqlx::Result<Settled> {
    settle(pool, id, key, attempt, err, result, None).await
}

/// A manual retry gives the GPU another chance after a hardware hand-back.
pub fn retry_payload(mut payload: Value, result: Option<&Value>) -> Value {
    if result.is_some_and(|r| r["cpuFallback"] == true) {
        payload["plan"]["software"] = false.into();
    }
    payload
}

/// A hardware failure with no CPU device left to redo it in software: the job ends.
pub async fn fail_final(
    pool: &PgPool,
    id: i64,
    key: &str,
    attempt: i32,
    err: &JobError,
) -> sqlx::Result<Settled> {
    settle(pool, id, key, attempt, err, None, Some(Next::Fail)).await
}

/// The codec a job's plan encodes to.
pub async fn plan_codec(pool: &PgPool, id: i64) -> sqlx::Result<Option<String>> {
    Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT t.payload #>> '{{plan,codec}}' FROM {FROM} WHERE w."jobId" = $1"#
    )))
    .bind(id)
    .fetch_optional(pool)
    .await?
    .flatten())
}

/// A failure of the worker, not of the job: queued again at once for another worker, not counted.
pub async fn hand_back(
    pool: &PgPool,
    id: i64,
    key: &str,
    attempt: i32,
    err: &JobError,
) -> sqlx::Result<Settled> {
    settle(
        pool,
        id,
        key,
        attempt,
        err,
        None,
        Some(Next::Retry { delay_s: 0 }),
    )
    .await
}

async fn settle(
    pool: &PgPool,
    id: i64,
    key: &str,
    attempt: i32,
    err: &JobError,
    result: Option<Value>,
    next: Option<Next>,
) -> sqlx::Result<Settled> {
    let mut tx = pool.begin().await?;
    let Some(row) = lock_fenced(&mut tx, id, key, attempt).await? else {
        return Ok(Settled::Stale);
    };
    if row.state != "leased" {
        return Ok(Settled::Done);
    }
    let mut error = error_json(err, key, row.device.as_deref());
    let real = matches!(err.class, JobErrorClass::Engine | JobErrorClass::Network);
    let prev = row.error.as_ref();
    let same_class = prev.is_some_and(|p| p["class"] == error["class"]);
    let mut next = next;
    let mut result = result;
    let hardware = err.class == JobErrorClass::Hardware && next.is_none();
    let to_software = hardware && !row.software;
    if hardware {
        // A hardware failure moves the plan to software once; on a software plan it ends the job.
        next = Some(if to_software {
            Next::Retry { delay_s: 0 }
        } else {
            Next::Fail
        });
        if to_software {
            result = Some(json!({ "cpuFallback": true, "cpuFallbackReason": err.message }));
        }
    }
    if next.is_none() {
        let again = same_class
            && prev.is_some_and(|p| {
                fingerprint(p["message"].as_str()) == fingerprint(error["message"].as_str())
            });
        if err.class == JobErrorClass::Engine && again {
            next = Some(Next::Fail);
        } else if err.class == JobErrorClass::Busy {
            let repeat = prev
                .filter(|_| same_class)
                .and_then(|p| p["repeat"].as_i64())
                .unwrap_or(0)
                + 1;
            error["repeat"] = json!(repeat);
            if repeat >= BUSY_MAX {
                error["message"] =
                    json!(format!("busy {BUSY_MAX} times in a row: {}", err.message));
                next = Some(Next::Fail);
            }
        }
    }
    let ended = match next.unwrap_or_else(|| next_after(err.class, row.failures)) {
        Next::Fail => worker::end_in(&mut tx, id, &Finish::failed(error, result, real)).await?,
        Next::Skip => worker::end_in(&mut tx, id, &Finish::skipped(error, result)).await?,
        Next::Retry { delay_s } => {
            sqlx::query(
                r#"UPDATE tasks SET state = 'queued', phase = NULL, error = $2, result = CASE WHEN $4::jsonb IS NULL THEN result ELSE COALESCE(result, '{}'::jsonb) || $4::jsonb END,
                     payload = CASE WHEN $5 THEN jsonb_set(payload, '{plan,software}', 'true') ELSE payload END,
                     "notBefore" = now() + make_interval(secs => $3)
                   WHERE id = (SELECT "taskId" FROM worker_jobs WHERE "jobId" = $1)"#,
            )
            .bind(id)
            .bind(&error)
            .bind(delay_s as f64)
            .bind(&result)
            .bind(to_software)
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                r#"UPDATE worker_jobs SET failures = failures + $2, "workerId" = NULL, "deviceId" = NULL,
                     "leaseUntil" = NULL, progress = 0, "pauseReason" = NULL WHERE "jobId" = $1"#,
            )
            .bind(id)
            .bind(i32::from(real))
            .execute(&mut *tx)
            .await?;
            None
        }
    };
    tx.commit().await?;
    worker::defer(ended);
    super::watch::changed();
    Ok(Settled::Done)
}

/// The `stagedPath` of a job the worker reports on, for the size check of a local result.
pub async fn staged_of(pool: &PgPool, id: i64) -> sqlx::Result<Option<String>> {
    Ok(
        sqlx::query_scalar(r#"SELECT "stagedPath" FROM worker_jobs WHERE "jobId" = $1"#)
            .bind(id)
            .fetch_optional(pool)
            .await?
            .flatten(),
    )
}

/// Whether the instance still holds the lease of this attempt.
pub async fn holds(pool: &PgPool, id: i64, key: &str, attempt: i32) -> sqlx::Result<bool> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT EXISTS (SELECT 1 FROM {FROM} WHERE w."jobId" = $1 AND w."workerId" = $2 AND t.attempt = $3
             AND t.state = 'running' AND t.phase = 'leased')"#
    )))
    .bind(id)
    .bind(key)
    .bind(attempt)
    .fetch_one(pool)
    .await
}

/// Cancels a job that is not being committed; whether it was.
pub async fn cancel(pool: &PgPool, id: i64) -> sqlx::Result<bool> {
    let error = json!({"class": "cancelled", "message": "cancelled by an admin"});
    cancel_with(pool, id, error).await
}

/// [`cancel`] with the error the cancelled job keeps.
pub async fn cancel_with(pool: &PgPool, id: i64, error: Value) -> sqlx::Result<bool> {
    let mut tx = pool.begin().await?;
    let state: Option<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT {LEGACY_STATE} FROM {FROM} WHERE w."jobId" = $1 FOR UPDATE OF t, w"#
    )))
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    if !matches!(state.as_deref(), Some("queued" | "leased" | "staged")) {
        return Ok(false);
    }
    let ended = worker::end_in(&mut tx, id, &Finish::cancelled(error)).await?;
    tx.commit().await?;
    worker::defer(ended);
    super::watch::changed();
    Ok(true)
}

/// Rows for the queue tests: a job through the real enqueue, its wire state, its lease.
#[cfg(test)]
pub(super) mod testing {
    use super::*;
    use crate::tasks::exec::worker::{NewWorkerJob, enqueue_in};

    pub async fn insert(
        pool: &PgPool,
        kind: &str,
        file: Option<i32>,
        payload: Value,
        priority: i32,
        in_path: Option<&str>,
    ) -> i64 {
        let mut job = NewWorkerJob::new(kind, payload, "h");
        job.media_file_id = file;
        job.priority = priority;
        job.in_path = in_path.map(str::to_owned);
        job.in_size = in_path.map(|_| 1);
        let mut tx = pool.begin().await.unwrap();
        let out = enqueue_in(&mut tx, &job).await.unwrap();
        tx.commit().await.unwrap();
        out.job_id
    }

    /// The wire state, from the active task or the fact row of an ended one.
    pub async fn state(pool: &PgPool, id: i64) -> String {
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            r#"SELECT state FROM (SELECT w."jobId" AS id, {LEGACY_STATE} AS state FROM {FROM}
                                  UNION ALL SELECT "jobId", outcome FROM optimize_encodes
                                  UNION ALL SELECT "jobId", outcome FROM karaoke_steps) j
               WHERE id = $1 LIMIT 1"#
        )))
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
    }

    /// Attempt 1 leased to `worker` for a minute.
    pub async fn lease(pool: &PgPool, id: i64, worker: &str, staged: Option<&str>) {
        sqlx::query(
            r#"UPDATE tasks SET state = 'running', phase = 'leased', attempt = 1
               WHERE id = (SELECT "taskId" FROM worker_jobs WHERE "jobId" = $1)"#,
        )
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            r#"UPDATE worker_jobs SET "workerId" = $2, "leaseUntil" = now() + interval '1 minute',
                 "stagedPath" = $3 WHERE "jobId" = $1"#,
        )
        .bind(id)
        .bind(worker)
        .bind(staged)
        .execute(pool)
        .await
        .unwrap();
    }

    /// Back to `queued` with the lease cleared.
    pub async fn requeue(pool: &PgPool, id: i64) {
        sqlx::query(requeue_sql(r#"w."jobId" = $1"#, None))
            .bind(id)
            .execute(pool)
            .await
            .unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_staging_files_of_the_job_match() {
        let p = |s: &str| Path::new(s).to_path_buf();
        assert!(is_staged_of(&p("/m/a/.fliks-opt-7-2.tmp"), 7));
        assert!(!is_staged_of(&p("/m/a/.fliks-opt-7-2.tmp"), 8));
        assert!(!is_staged_of(&p("/m/a/.fliks-opt-7-x.tmp"), 7));
        assert!(!is_staged_of(&p("/m/a/movie.mkv"), 7));
        assert_eq!(staged_name(7, 2), ".fliks-opt-7-2.tmp");
    }

    #[test]
    fn a_crash_repeated_with_other_addresses_and_attempt_files_has_one_fingerprint() {
        let a = "[hevc_vaapi @ 0x55d0c8a1b2c0] Failed to create encode pipeline: -22 (Invalid argument)\n\
                 Error writing /m/show/.fliks-opt-7-1.tmp";
        let b = "[hevc_vaapi @ 0x7f3a90004a80] Failed to create encode pipeline: -22 (Invalid argument)\n\
                 Error writing /m/show/.fliks-opt-7-2.tmp";
        assert_eq!(fingerprint(Some(a)), fingerprint(Some(b)));
        assert_ne!(fingerprint(Some(a)), fingerprint(Some("other crash")));
    }

    #[test]
    fn errors_are_routed_by_class() {
        use JobErrorClass::*;
        assert_eq!(next_after(Corrupt, 0), Next::Fail);
        assert_eq!(next_after(Unsupported, 0), Next::Fail);
        assert_eq!(next_after(Stale, 0), Next::Skip);
        assert_eq!(next_after(Busy, 2), Next::Retry { delay_s: 300 });
        assert_eq!(next_after(Engine, 0), Next::Retry { delay_s: 60 });
        assert_eq!(next_after(Engine, 1), Next::Retry { delay_s: 120 });
        assert_eq!(next_after(Network, 2), Next::Fail);
        assert_eq!(next_after(Model, 5), Next::Retry { delay_s: 60 });
    }
}
