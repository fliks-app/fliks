//! The `jobs` table: take, fencing, results and the sweeps. Every state change of a leased job is
//! conditioned on `(id, attempt, workerId)`, so a stale worker can never move a re-leased job.
use crate::libraries::path::disk;
use chrono::{DateTime, Utc};
use fliks_engine_core::api::{JobError, JobErrorClass};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction};
use std::{collections::HashMap, path::Path};

pub const LEASE_S: u32 = 60;
pub const HEARTBEAT_S: u32 = 15;
pub const LONG_POLL_S: u32 = 30;
/// Real failures (`engine`, `network`) before a job is `failed`.
pub const MAX_FAILURES: i32 = 3;
/// A restart gives each live lease this long to be heartbeated again.
const BOOT_GRACE_S: i64 = 120;
const STDERR_MAX: usize = 64 * 1024;

/// Leases survive a server restart: a restart must not throw away hours of encoding.
pub async fn boot(pool: &PgPool) -> sqlx::Result<()> {
    sqlx::query!(
        r#"UPDATE jobs SET "leaseUntil" = now() + make_interval(secs => $1)
           WHERE state = 'leased'"#,
        BOOT_GRACE_S as f64
    )
    .execute(pool)
    .await
    .map(drop)
}

/// Expired leases go back to the queue; a lost worker is not a failure.
pub async fn expire(pool: &PgPool) -> sqlx::Result<u64> {
    let r = sqlx::query!(
        r#"UPDATE jobs SET state = 'queued', "workerId" = NULL, "deviceId" = NULL, "leaseUntil" = NULL,
             progress = 0, "updatedAt" = now() WHERE state = 'leased' AND "leaseUntil" < now()"#,
    )
    .execute(pool)
    .await?;
    if r.rows_affected() > 0 {
        super::watch::changed();
    }
    Ok(r.rows_affected())
}

/// Leases of a revoked token's instances go back at once.
pub async fn release_token(pool: &PgPool, token_id: i32) -> sqlx::Result<u64> {
    let r = sqlx::query!(
        r#"UPDATE jobs SET state = 'queued', "workerId" = NULL, "deviceId" = NULL, "leaseUntil" = NULL,
             progress = 0, "updatedAt" = now() WHERE state = 'leased' AND "workerId" LIKE $1"#,
        format!("t{token_id}:%")
    )
    .execute(pool)
    .await?;
    if r.rows_affected() > 0 {
        super::watch::changed();
    }
    Ok(r.rows_affected())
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
}

pub struct Taken {
    pub id: i64,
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

/// The filesystem of a path (0 where the OS gives none: everything counts as one).
fn device_of(path: &Path) -> u64 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(path).map_or(0, |m| m.dev())
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        0
    }
}

/// Bytes still held by originals in the trash, per filesystem: `done` jobs whose result names a
/// `trashPath` that is not purged yet (written by the commit).
pub async fn unpurged_trash(pool: &PgPool) -> sqlx::Result<HashMap<u64, i64>> {
    let rows = sqlx::query!(
        r#"SELECT result ->> 'trashPath' AS "path!", "inSize" AS size FROM jobs
           WHERE state = 'done' AND result ? 'trashPath' AND NOT (result ? 'trashPurgedAt')"#,
    )
    .fetch_all(pool)
    .await?;
    Ok(tokio::task::spawn_blocking(move || {
        let mut by_dev: HashMap<u64, i64> = HashMap::new();
        for r in rows {
            let dev = Path::new(&r.path).parent().map_or(0, device_of);
            *by_dev.entry(dev).or_default() += r.size.unwrap_or(0);
        }
        by_dev
    })
    .await
    .unwrap_or_default())
}

/// `FOR UPDATE SKIP LOCKED` on the best queued job this device may run: its codec is encodable, `notBefore`
/// passed, the target disk has room for the source plus the unpurged trash.
pub async fn take(pool: &PgPool, w: &Want<'_>) -> sqlx::Result<Option<Taken>> {
    let mut tx = pool.begin().await?;
    // Two takes of one device must not both see a free slot.
    sqlx::query!(
        "SELECT pg_advisory_xact_lock(hashtext($1))",
        format!("take:{}:{}", w.key, w.device)
    )
    .execute(&mut *tx)
    .await?;
    let held = sqlx::query!(
        r#"SELECT count(*) FILTER (WHERE COALESCE("runsOn", "deviceId") = $2) AS "running!",
                  count(*) FILTER (WHERE "deviceId" = $2) AS "leased!"
           FROM jobs WHERE state = 'leased' AND "workerId" = $1"#,
        w.key,
        w.device
    )
    .fetch_one(&mut *tx)
    .await?;
    // Leases moved to the CPU (checks, a software redo) free the device for one more batch, no more.
    let max = i64::from(w.max_jobs);
    if held.running >= max || held.leased >= 2 * max {
        return Ok(None);
    }
    let rows = sqlx::query!(
        r#"SELECT id, kind, priority, "inPath" AS in_path, "inSize" AS in_size, "mediaFileId" AS media_file_id FROM jobs
           WHERE state = 'queued' AND "notBefore" <= now() AND (kind <> 'verify' OR $4)
             AND (kind <> 'separate' OR $6) AND kind NOT IN ('align', 'melody')
             AND ($4 OR (payload #>> '{plan,level}' IS DISTINCT FROM 'metadata'
                  AND CASE WHEN jsonb_typeof(payload #> '{plan,extraSubtitles}') = 'array'
                       THEN jsonb_array_length(payload #> '{plan,extraSubtitles}') ELSE 0 END = 0))
             AND (CASE WHEN payload #>> '{plan,codec}' IS NULL THEN $5
                    WHEN NOT $8 THEN false
                    WHEN payload #>> '{plan,software}' = 'true' THEN payload #>> '{plan,codec}' = ANY($2)
                    ELSE payload #>> '{plan,codec}' = ANY($1) OR payload #>> '{plan,codec}' = ANY($3)
                      OR (payload #>> '{plan,codec}' = ANY($7)
                          AND CASE WHEN jsonb_typeof(payload #> '{plan,extraSubtitles}') = 'array'
                              THEN jsonb_array_length(payload #> '{plan,extraSubtitles}') ELSE 0 END > 0) END)
           ORDER BY priority DESC, id LIMIT 16 FOR UPDATE SKIP LOCKED"#,
        w.hw,
        w.sw,
        w.fallback,
        w.local,
        w.device == CPU_DEVICE,
        w.karaoke,
        w.path_fallback,
        w.encodes
    )
    .fetch_all(&mut *tx)
    .await?;
    let mut trash: Option<HashMap<u64, i64>> = None;
    let mut chosen = None;
    for r in rows {
        let (id, kind, in_path, priority) = (r.id, r.kind, r.in_path, r.priority);
        if kind == "optimize" {
            let need = r.in_size.unwrap_or(0);
            if trash.is_none() {
                trash = Some(unpurged_trash(pool).await?);
            }
            let dir = in_path.as_deref().and_then(parent_of);
            if let Some(dir) = dir {
                let dev = device_of(dir);
                let held = trash
                    .as_ref()
                    .and_then(|t| t.get(&dev))
                    .copied()
                    .unwrap_or(0);
                let d = disk(&dir.to_string_lossy()).await;
                if d.accessible && d.free_space - held < need {
                    continue;
                }
            }
        }
        chosen = Some((id, kind, in_path, r.media_file_id, priority));
        break;
    }
    let Some((id, kind, in_path, media_file_id, priority)) = chosen else {
        return Ok(None);
    };
    let row = lease_in(&mut tx, id, w.key, w.device).await?;
    let attempt = row.attempt;
    let staged = match (kind == "optimize", in_path.as_deref().and_then(parent_of)) {
        (true, Some(dir)) => Some(
            dir.join(staged_name(id, attempt))
                .to_string_lossy()
                .into_owned(),
        ),
        _ => None,
    };
    sqlx::query!(
        r#"UPDATE jobs SET "stagedPath" = $2 WHERE id = $1"#,
        id,
        staged
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    super::watch::changed();
    Ok(Some(Taken {
        id,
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

/// The lease of a queued row chosen under `FOR UPDATE`.
async fn lease_in(
    tx: &mut Transaction<'_, Postgres>,
    id: i64,
    key: &str,
    device: &str,
) -> sqlx::Result<Leased> {
    sqlx::query_as!(
        Leased,
        r#"WITH old AS (SELECT "stagedPath" FROM jobs WHERE id = $1)
           UPDATE jobs SET state = 'leased', attempt = attempt + 1, "workerId" = $2, "deviceId" = $3, "runsOn" = NULL,
             "leaseUntil" = now() + make_interval(secs => $4), "startedAt" = now(),
             progress = 0, paused = false, "updatedAt" = now()
           WHERE id = $1 RETURNING attempt, payload, (SELECT "stagedPath" FROM old) AS old"#,
        id,
        key,
        device,
        f64::from(LEASE_S)
    )
    .fetch_one(&mut **tx)
    .await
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

/// The best queued karaoke step for the server's worker, leased like a worker's job.
pub async fn take_karaoke(pool: &PgPool, w: &KaraokeWant<'_>) -> sqlx::Result<Option<Taken>> {
    let mut tx = pool.begin().await?;
    sqlx::query!(
        "SELECT pg_advisory_xact_lock(hashtext($1))",
        format!("take:{}", w.key)
    )
    .execute(&mut *tx)
    .await?;
    let held = sqlx::query!(
        r#"SELECT count(*) AS "all!", count(*) FILTER (WHERE priority < $2) AS "unattended!"
           FROM jobs WHERE state = 'leased' AND "workerId" = $1"#,
        w.key,
        w.attended
    )
    .fetch_one(&mut *tx)
    .await?;
    if held.all >= w.slots {
        return Ok(None);
    }
    let floor = if held.unattended > 0 {
        w.attended
    } else {
        i32::MIN
    };
    let row = sqlx::query!(
        r#"SELECT id, kind, priority, "inPath" AS in_path, "mediaFileId" AS media_file_id FROM jobs
           WHERE state = 'queued' AND "notBefore" <= now() AND kind IN ('separate', 'align', 'melody')
             AND priority >= $1 AND (priority >= $2 OR ($3 AND (kind <> 'separate' OR $4)))
           ORDER BY priority DESC, id LIMIT 1 FOR UPDATE SKIP LOCKED"#,
        floor,
        w.attended,
        w.open,
        w.separate_unattended
    )
    .fetch_optional(&mut *tx)
    .await?;
    let Some(r) = row else { return Ok(None) };
    let l = lease_in(&mut tx, r.id, w.key, CPU_DEVICE).await?;
    tx.commit().await?;
    super::watch::changed();
    Ok(Some(Taken {
        id: r.id,
        attempt: l.attempt,
        kind: r.kind,
        priority: r.priority,
        payload: l.payload,
        in_path: r.in_path,
        media_file_id: r.media_file_id,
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

/// Ends a row [`lock_leased`] holds: `done`, with what it made.
pub async fn done_in(
    tx: &mut Transaction<'_, Postgres>,
    id: i64,
    result: Option<Value>,
) -> sqlx::Result<()> {
    sqlx::query!(
        r#"UPDATE jobs SET state = 'done', progress = 1, result = $2, "leaseUntil" = NULL,
             "finishedAt" = now(), "updatedAt" = now() WHERE id = $1"#,
        id,
        result
    )
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Instance hello: leases of `key` not in `held` go back to the queue; `held` entries the queue does not
/// know as leased to this instance are returned to abandon, the others get a fresh lease.
pub async fn hello(pool: &PgPool, key: &str, held: &[(i64, i32)]) -> sqlx::Result<Vec<i64>> {
    let mut tx = pool.begin().await?;
    let leased = sqlx::query!(
        r#"SELECT id, attempt FROM jobs WHERE state = 'leased' AND "workerId" = $1 FOR UPDATE"#,
        key
    )
    .fetch_all(&mut *tx)
    .await?;
    let leased: Vec<(i64, i32)> = leased.iter().map(|r| (r.id, r.attempt)).collect();
    let drop_ids: Vec<i64> = leased
        .iter()
        .filter(|j| !held.contains(j))
        .map(|j| j.0)
        .collect();
    sqlx::query!(
        r#"UPDATE jobs SET state = 'queued', "workerId" = NULL, "deviceId" = NULL, "leaseUntil" = NULL,
             progress = 0, "updatedAt" = now() WHERE id = ANY($1)"#,
        &drop_ids
    )
    .execute(&mut *tx)
    .await?;
    let keep: Vec<i64> = held
        .iter()
        .filter(|j| leased.contains(j))
        .map(|j| j.0)
        .collect();
    sqlx::query!(
        r#"UPDATE jobs SET "leaseUntil" = now() + make_interval(secs => $2) WHERE id = ANY($1)"#,
        &keep,
        f64::from(LEASE_S)
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    if !drop_ids.is_empty() {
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
}

/// `None` is the 409: `attempt` or `workerId` no longer match, or the job left the lease.
pub async fn heartbeat(
    pool: &PgPool,
    id: i64,
    key: &str,
    attempt: i32,
    progress: f64,
    paused: bool,
    runs_on: Option<&str>,
) -> sqlx::Result<Option<Beat>> {
    let row = sqlx::query!(
        r#"UPDATE jobs SET progress = $4, paused = $5, "runsOn" = $7, "updatedAt" = now(),
             "leaseUntil" = CASE WHEN state = 'leased' THEN now() + make_interval(secs => $6)
                                 ELSE "leaseUntil" END
           WHERE id = $1 AND "workerId" = $2 AND attempt = $3 AND state IN ('leased', 'cancelled')
           RETURNING state, COALESCE("leaseUntil", now()) AS "lease!""#,
        id,
        key,
        attempt,
        progress.clamp(0.0, 1.0) as f32,
        paused,
        f64::from(LEASE_S),
        runs_on
    )
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| Beat {
        lease_until: r.lease,
        cancel: r.state == "cancelled",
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
        JobErrorClass::Model => Next::Retry { delay_s: 60 },
        JobErrorClass::Engine | JobErrorClass::Network if failures + 1 >= MAX_FAILURES => {
            Next::Fail
        }
        JobErrorClass::Engine | JobErrorClass::Network => Next::Retry {
            delay_s: 60 << failures.clamp(0, 6),
        },
    }
}

fn class_name(c: JobErrorClass) -> String {
    serde_json::to_value(c)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

fn error_json(e: &JobError) -> Value {
    let mut tail = e.stderr_tail.clone().unwrap_or_default();
    if tail.len() > STDERR_MAX {
        let mut from = tail.len() - STDERR_MAX;
        while !tail.is_char_boundary(from) {
            from += 1;
        }
        tail = tail.split_off(from);
    }
    json!({ "class": class_name(e.class), "message": e.message, "stderr": tail })
}

struct Fenced {
    state: String,
    kind: String,
    failures: i32,
}

/// The row of a leased job, locked, when `(attempt, workerId)` still match.
async fn lock_fenced(
    tx: &mut Transaction<'_, Postgres>,
    id: i64,
    key: &str,
    attempt: i32,
) -> sqlx::Result<Option<Fenced>> {
    sqlx::query_as!(
        Fenced,
        r#"SELECT state, kind, failures FROM jobs
           WHERE id = $1 AND "workerId" = $2 AND attempt = $3 FOR UPDATE"#,
        id,
        key,
        attempt
    )
    .fetch_optional(&mut **tx)
    .await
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
    let state = if row.kind == "verify" {
        "done"
    } else {
        "staged"
    };
    sqlx::query!(
        r#"UPDATE jobs SET state = $2, progress = 1, "outSize" = $3, "outSha256" = $4, result = $5,
             "leaseUntil" = NULL, "finishedAt" = CASE WHEN $2 = 'done' THEN now() END,
             "encodedAt" = now(), "updatedAt" = now() WHERE id = $1"#,
        id,
        state,
        out_size,
        out_sha256,
        result
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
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
        sqlx::query!(
            r#"UPDATE jobs SET state = 'skipped', progress = 1, result = $2, "leaseUntil" = NULL,
                 error = '{"class": "nothing_to_do", "message": "the video was kept and nothing else changes"}'::jsonb,
                 "finishedAt" = now(), "updatedAt" = now() WHERE id = $1"#,
            id,
            result
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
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
    let failures = row.failures;
    let error = error_json(err);
    let (state, delay) = match next.unwrap_or_else(|| next_after(err.class, failures)) {
        Next::Fail => ("failed", 0),
        Next::Skip => ("skipped", 0),
        Next::Retry { delay_s } => ("queued", delay_s),
    };
    let real = i32::from(matches!(
        err.class,
        JobErrorClass::Engine | JobErrorClass::Network
    ));
    sqlx::query!(
        r#"UPDATE jobs SET state = $2, error = $3, failures = failures + $4,
             "notBefore" = CASE WHEN $2 = 'queued' THEN now() + make_interval(secs => $5) ELSE "notBefore" END,
             "workerId" = CASE WHEN $2 = 'queued' THEN NULL ELSE "workerId" END,
             "deviceId" = CASE WHEN $2 = 'queued' THEN NULL ELSE "deviceId" END,
             "leaseUntil" = NULL, progress = 0, result = COALESCE($6, result),
             "finishedAt" = CASE WHEN $2 = 'queued' THEN NULL ELSE now() END, "updatedAt" = now()
           WHERE id = $1"#,
        id,
        state,
        error,
        real,
        delay as f64,
        result
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    super::watch::changed();
    Ok(Settled::Done)
}

/// The `stagedPath` of a job the worker reports on, for the size check of a local result.
pub async fn staged_of(pool: &PgPool, id: i64) -> sqlx::Result<Option<String>> {
    Ok(
        sqlx::query_scalar!(r#"SELECT "stagedPath" FROM jobs WHERE id = $1"#, id)
            .fetch_optional(pool)
            .await?
            .flatten(),
    )
}

/// Whether the instance still holds the lease of this attempt.
pub async fn holds(pool: &PgPool, id: i64, key: &str, attempt: i32) -> sqlx::Result<bool> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM jobs WHERE id = $1 AND "workerId" = $2 AND attempt = $3 AND state = 'leased') AS "held!""#,
        id,
        key,
        attempt
    )
    .fetch_one(pool)
    .await
}

/// Cancels a job that is not being committed; whether it was.
pub async fn cancel(pool: &PgPool, id: i64) -> sqlx::Result<bool> {
    let n = sqlx::query!(
        r#"UPDATE jobs SET state = 'cancelled', "finishedAt" = now(), "updatedAt" = now(),
             error = '{"class":"cancelled","message":"cancelled by an admin"}'::jsonb
           WHERE id = $1 AND state IN ('queued', 'leased', 'staged')"#,
        id
    )
    .execute(pool)
    .await?
    .rows_affected();
    if n > 0 {
        super::watch::changed();
    }
    Ok(n > 0)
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
