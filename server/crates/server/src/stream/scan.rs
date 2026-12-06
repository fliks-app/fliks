//! Source scans, the scan backfill and the stale-probe rescan (spec rules 48-51).
use super::{BACKFILL_EVERY, file::resolve_file, media_jobs::file_task};
use crate::{
    state::AppState,
    tasks::{self, Origin, OriginKind, TaskCtx, TaskError, band},
};
use fliks_engine_core::api::{
    JobKind, JobPriority, JobRequest, JobResult, MediaInfo, MediaRef, SourceScan,
};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicI32, Ordering},
    time::{Duration, UNIX_EPOCH},
};

pub(super) const BOOT_DELAY: Duration = Duration::from_secs(5 * 60);

#[derive(Default)]
pub struct Scans {
    /// Highest id the backfill attempted: a scan that fails leaves no row and must not come back.
    cursor: AtomicI32,
}

/// What the stored scan is checked against: the bytes' size and mtime.
struct Stat {
    size: u64,
    mtime_ms: f64,
}

impl Stat {
    async fn of(path: &Path) -> std::io::Result<Self> {
        let m = tokio::fs::metadata(path).await?;
        let d = m.modified()?.duration_since(UNIX_EPOCH).unwrap_or_default();
        Ok(Self {
            size: m.len(),
            mtime_ms: d.as_secs() as f64 * 1000.0 + f64::from(d.subsec_nanos()) / 1e6,
        })
    }

    /// `"<size>-<mtimeMs>"`: part of the engine's cache key.
    fn version(&self) -> String {
        format!(
            "{}-{}",
            self.size,
            fliks_engine_core::jsnum::js_string(self.mtime_ms)
        )
    }
}

/// The scan of the file as it is now and the version of its bytes.
pub struct Held {
    pub scan: Option<SourceScan>,
    pub version: Option<String>,
}

/// The stored scan; never scans. Puts back a clock break a re-probe dropped, in `info` and the row.
pub async fn lookup(st: &AppState, id: i32, path: &Path, info: Option<&mut MediaInfo>) -> Held {
    let stat = match Stat::of(path).await {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!("Cannot stat {}: {e}", path.display());
            return Held {
                scan: None,
                version: None,
            };
        }
    };
    let version = Some(stat.version());
    let row = sqlx::query!(
        r#"SELECT size, "mtimeMs" AS mtime_ms, scan FROM media_file_scans WHERE "mediaFileId" = $1"#,
        id
    )
    .fetch_optional(&st.db)
    .await;
    let row = match row {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!("Scan lookup failed for file #{id}: {e}");
            return Held {
                scan: None,
                version,
            };
        }
    };
    let scan = row
        .filter(|r| r.size as u64 == stat.size && r.mtime_ms == stat.mtime_ms)
        .and_then(|r| serde_json::from_value::<SourceScan>(r.scan).ok());
    if let (Some(info), Some(b)) = (info, scan.as_ref().and_then(|s| s.break_seconds))
        && info.timestamp_break_seconds != Some(Some(b))
    {
        info.timestamp_break_seconds = Some(Some(b));
        if let Err(e) = store_clock_break(st, id, &label(path), Some(b)).await {
            tracing::warn!("Clock break not restored: {e}");
        }
    }
    Held { scan, version }
}

fn label(path: &Path) -> String {
    path.file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

/// Sets that one key in place, so a re-probe written meanwhile is not overwritten.
async fn store_clock_break(
    st: &AppState,
    id: i32,
    label: &str,
    secs: Option<f64>,
) -> sqlx::Result<()> {
    let value = secs.map_or(Value::Null, |s| serde_json::json!(s));
    sqlx::query!(
        r#"UPDATE media_files SET "streamInfo" = jsonb_set("streamInfo", '{timestampBreakSeconds}', $2::jsonb)
           WHERE id = $1"#,
        id,
        value
    )
    .execute(&st.db)
    .await?;
    if let Some(s) = secs {
        tracing::warn!("\"{label}\": the timestamps break at {s}s; playback ends there");
    }
    Ok(())
}

/// `schedule` as an import follow-up, detached: new bytes (an import, a changed file).
pub fn spawn_scan(st: &AppState, id: i32, path: std::path::PathBuf, info: Option<MediaInfo>) {
    let st = st.clone();
    tokio::spawn(async move {
        let origin = Origin::new(OriginKind::Library);
        schedule(&st, id, &path, info, band::PROGRAMME, origin).await;
    });
}

/// Enqueues the scan of the file unless its current version was scanned; never fails. A scan task
/// already active for the file is joined. Returns the task id.
pub async fn schedule(
    st: &AppState,
    id: i32,
    path: &Path,
    info: Option<MediaInfo>,
    band: i32,
    origin: Origin,
) -> Option<i64> {
    schedule_under(st, id, path, info, band, origin, None).await
}

/// `schedule` as a child of `parent` (an enrichment).
pub async fn schedule_under(
    st: &AppState,
    id: i32,
    path: &Path,
    info: Option<MediaInfo>,
    band: i32,
    origin: Origin,
    parent: Option<i64>,
) -> Option<i64> {
    let info = info.filter(|i| !i.video.is_empty())?;
    if lookup(st, id, path, None).await.scan.is_some() {
        return None;
    }
    let version = match Stat::of(path).await {
        Ok(s) => s.version(),
        Err(e) => {
            tracing::warn!("Source scan failed for \"{}\": {e}", label(path));
            return None;
        }
    };
    let payload = json!({"fileId": id, "path": path, "info": info, "version": version});
    let new = file_task(st, "SourceScan", id, payload)
        .await?
        .priority(band)
        .origin(origin);
    let new = match parent {
        Some(p) => new.parent(p),
        None => new,
    };
    match tasks::enqueue(st, new).await {
        Ok(queued) => Some(queued.id),
        Err(e) => {
            tracing::warn!("Source scan not queued for \"{}\": {e}", label(path));
            None
        }
    }
}

/// Stores the scan a `SourceScan` task's engine job returned, for the bytes the task was queued for.
pub(crate) async fn scan_done(
    st: &AppState,
    payload: &Value,
    scan: &SourceScan,
) -> Result<(), String> {
    let id = payload["fileId"]
        .as_i64()
        .and_then(|i| i32::try_from(i).ok())
        .ok_or("payload has no fileId")?;
    let path = PathBuf::from(payload["path"].as_str().ok_or("payload has no path")?);
    let version = payload["version"]
        .as_str()
        .ok_or("payload has no version")?;
    let prior = payload["info"]["timestampBreakSeconds"].as_f64();
    if store(st, id, &path, version, scan, prior).await? {
        tracing::info!(
            "\"{}\" scanned: {} keyframes",
            label(&path),
            scan.keyframes.len()
        );
    }
    Ok(())
}

/// Scans bytes with no row yet as a High-priority job, waiting at most `wait` (then cancelled);
/// `None` when it fails or is late. Also returns the version of the bytes read.
pub async fn scan_now(
    st: &AppState,
    path: &Path,
    info: &MediaInfo,
    wait: Duration,
) -> Option<(SourceScan, String)> {
    let before = Stat::of(path).await.ok()?.version();
    let req = JobRequest {
        kind: JobKind::Scan { info: info.clone() },
        media: MediaRef {
            media_file_id: 0,
            path: path.to_string_lossy().into_owned(),
        },
        priority: Some(JobPriority::High),
        force: false,
    };
    let id = st.engine.submit_job(&req).await.ok()?;
    let done = tokio::time::timeout(wait, st.engine.wait_job(id.clone(), &req, None)).await;
    let Ok(Ok(JobResult::Scan { scan })) = done else {
        let _ = st.engine.cancel_job(&id).await;
        return None;
    };
    (Stat::of(path).await.ok()?.version() == before).then_some((scan, before))
}

/// `"<size>-<mtimeMs>"` of the bytes at `path`.
pub async fn version_of(path: &Path) -> Option<String> {
    Stat::of(path).await.ok().map(|s| s.version())
}

/// Stores the scan of bytes already read, `version` being the file's when it was read.
pub async fn keep_now(
    st: &AppState,
    id: i32,
    path: &Path,
    version: &str,
    scan: &SourceScan,
    prior: Option<f64>,
) {
    if let Err(e) = store(st, id, path, version, scan, prior).await {
        tracing::warn!("Keeping the scan of \"{}\" failed: {e}", label(path));
    }
}

/// Keeps the scan a remux open ran (`OpenSessionResponse.scan`), detached; `version` is the
/// file's at the lookup before that open.
pub fn keep(
    st: &AppState,
    id: i32,
    path: PathBuf,
    version: String,
    scan: SourceScan,
    prior: Option<f64>,
) {
    let st = st.clone();
    tokio::spawn(async move { keep_now(&st, id, &path, &version, &scan, prior).await });
}

/// Stores `scan` of the bytes at `version`; false when the file changed since (the scan is dropped).
async fn store(
    st: &AppState,
    id: i32,
    path: &Path,
    version: &str,
    scan: &SourceScan,
    prior: Option<f64>,
) -> Result<bool, String> {
    let label = label(path);
    let after = Stat::of(path).await.map_err(|e| e.to_string())?;
    if after.version() != version {
        tracing::warn!("\"{label}\" changed while it was scanned; scan dropped");
        return Ok(false);
    }
    let json = serde_json::to_value(scan).map_err(|e| e.to_string())?;
    sqlx::query!(
        r#"INSERT INTO media_file_scans ("mediaFileId", size, "mtimeMs", scan) VALUES ($1, $2, $3, $4)
               ON CONFLICT ("mediaFileId") DO UPDATE SET size = EXCLUDED.size,
                 "mtimeMs" = EXCLUDED."mtimeMs", scan = EXCLUDED.scan, "updatedAt" = now()"#,
        id,
        after.size as i64,
        after.mtime_ms,
        json
    )
    .execute(&st.db)
    .await
    .map_err(|e| e.to_string())?;
    if scan.break_seconds != prior {
        store_clock_break(st, id, &label, scan.break_seconds)
            .await
            .map_err(|e| e.to_string())?;
    }
    Ok(true)
}

/// One file per minute past the cursor, only once the process is past its boot probes.
pub(super) fn spawn_backfill(st: AppState) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(BACKFILL_EVERY);
        tick.tick().await;
        loop {
            tick.tick().await;
            backfill_tick(&st).await;
        }
    });
}

pub(super) async fn backfill_tick(st: &AppState) {
    if st.stream.booted.elapsed() < BOOT_DELAY || backfill_busy(st, "SourceScan").await {
        return;
    }
    backfill_one(st).await;
}

/// A background task of `kind` is still live: the engine can hold it a whole playback, so the backfill
/// waits for it instead of piling up one per tick.
pub(super) async fn backfill_busy(st: &AppState, kind: &str) -> bool {
    sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM tasks WHERE kind = $1 AND priority = $2
             AND state IN ('queued', 'running', 'paused'))"#,
    )
    .bind(kind)
    .bind(band::BACKGROUND)
    .fetch_one(&st.db)
    .await
    .unwrap_or(false)
}

async fn backfill_one(st: &AppState) {
    let cursor = &st.stream.scans.cursor;
    let next = sqlx::query_scalar!(
        r#"SELECT mf.id AS "id!" FROM media_files mf
           LEFT JOIN media_file_scans mfs ON mfs."mediaFileId" = mf.id
           WHERE mfs.id IS NULL AND mf.id > $1 AND mf."streamInfo" -> 'video' -> 0 IS NOT NULL
           ORDER BY mf.id ASC LIMIT 1"#,
        cursor.load(Ordering::Acquire)
    )
    .fetch_optional(&st.db)
    .await;
    let id = match next {
        Ok(Some(id)) => id,
        Ok(None) => return,
        Err(e) => return tracing::warn!("Scan backfill: {e}"),
    };
    cursor.store(id, Ordering::Release);
    match resolve_file(st, None, i64::from(id)).await {
        Ok(f) => {
            schedule(
                st,
                id,
                &f.absolute,
                f.info,
                band::BACKGROUND,
                Origin::system(),
            )
            .await;
        }
        Err(e) => tracing::warn!("Scan backfill: file #{id} unresolvable, skipping: {e:?}"),
    }
}

/// Queues a re-probe of a row the engine reports stale; never blocks the caller. A file whose
/// last re-probe failed or was rejected is left alone: no retry on every play.
pub fn spawn_stale_reprobe(st: AppState, id: i32, path: std::path::PathBuf) {
    tokio::spawn(async move {
        let last: Option<String> = sqlx::query_scalar(
            r#"SELECT state FROM tasks WHERE kind = 'Reprobe' AND "mediaFileId" = $1
               ORDER BY id DESC LIMIT 1"#,
        )
        .bind(id)
        .fetch_optional(&st.db)
        .await
        .unwrap_or_else(|e| {
            tracing::warn!("Re-probe history of file #{id}: {e}");
            None
        });
        if last.as_deref() == Some("failed") {
            return;
        }
        let payload = json!({"fileId": id, "path": path});
        let Some(new) = file_task(&st, "Reprobe", id, payload).await else {
            return;
        };
        let new = new
            .priority(band::URGENT)
            .origin(Origin::new(OriginKind::Playback));
        if let Err(e) = tasks::enqueue(&st, new).await {
            tracing::warn!("Re-probe of file #{id} not queued: {e}");
        }
    });
}

async fn stored_info(st: &AppState, id: i32) -> sqlx::Result<Option<MediaInfo>> {
    let row = sqlx::query_scalar!(r#"SELECT "streamInfo" FROM media_files WHERE id = $1"#, id)
        .fetch_optional(&st.db)
        .await?;
    Ok(row.flatten().and_then(|v| serde_json::from_value(v).ok()))
}

/// The `Reprobe` body: a rejected or failed probe ends the task `failed`, which is what stops the retries.
pub(crate) async fn reprobe_task(ctx: TaskCtx) -> Result<Option<Value>, TaskError> {
    let p = &ctx.row.payload;
    let missing = |what: &str| TaskError::Failed(format!("payload has no {what}"));
    let id = p["fileId"]
        .as_i64()
        .and_then(|i| i32::try_from(i).ok())
        .ok_or_else(|| missing("fileId"))?;
    let path = PathBuf::from(p["path"].as_str().ok_or_else(|| missing("path"))?);
    reprobe(&ctx.st, id, &path)
        .await
        .map(|()| None)
        .map_err(TaskError::Failed)
}

/// A scan of the stored info follows every outcome, so a file never stays unscanned for a failed probe.
async fn scan_after(st: &AppState, id: i32, path: &Path, info: Option<MediaInfo>) {
    schedule(st, id, path, info, band::BACKGROUND, Origin::system()).await;
}

async fn reprobe(st: &AppState, id: i32, path: &Path) -> Result<(), String> {
    let run = async {
        let before = Stat::of(path).await.map_err(|e| e.to_string())?;
        let probed = st
            .engine
            .probe(&path.to_string_lossy(), false, false, false)
            .await;
        let fresh = match probed {
            Ok(p) if p.ok => p.info.ok_or("probe answered without info")?,
            Ok(p) => return Err(p.error.unwrap_or_else(|| "probe failed".into())),
            Err(e) => return Err(e.to_string()),
        };
        let after = Stat::of(path).await.map_err(|e| e.to_string())?;
        if before.version() != after.version() {
            tracing::warn!(
                "\"{}\" changed during re-probe; result dropped",
                path.display()
            );
            return Ok(());
        }
        let Some(stored) = stored_info(st, id).await.map_err(|e| e.to_string())? else {
            return Ok(());
        };
        let broken = fresh.error.is_some()
            || fresh.format_name.as_deref().is_none_or(str::is_empty)
            || (!stored.video.is_empty() && fresh.video.is_empty());
        if broken {
            return Err(format!(
                "re-probe looks broken: {}; keeping the stored streamInfo",
                fresh.error.as_deref().unwrap_or("no video stream detected")
            ));
        }
        let mut fresh = fresh;
        if let (Some(o), Some(v)) = (stored.video.first(), fresh.video.first_mut()) {
            v.crop = o.crop.clone();
            v.crop_stable = o.crop_stable;
        }
        if let Some(Some(b)) = stored.timestamp_break_seconds {
            fresh.timestamp_break_seconds = Some(Some(b));
        }
        let json = serde_json::to_value(&fresh).map_err(|e| e.to_string())?;
        sqlx::query!(
            r#"UPDATE media_files SET "streamInfo" = $2 WHERE id = $1"#,
            id,
            json
        )
        .execute(&st.db)
        .await
        .map_err(|e| e.to_string())?;
        tracing::info!(
            "Re-probed stale streamInfo for file #{id} \"{}\"",
            path.display()
        );
        scan_after(st, id, path, Some(fresh)).await;
        Ok::<(), String>(())
    };
    if let Err(e) = run.await {
        tracing::warn!(
            "Background re-probe failed for file #{id} \"{}\": {e}",
            path.display()
        );
        if let Ok(Some(stored)) = stored_info(st, id).await {
            scan_after(st, id, path, Some(stored)).await;
        }
        return Err(e);
    }
    Ok(())
}

#[cfg(test)]
mod backfill_tests {
    use super::*;

    #[sqlx::test(migrations = false)]
    async fn the_backfill_waits_while_its_previous_task_is_live(pool: sqlx::PgPool) {
        crate::db::migrate(&pool).await.unwrap();
        let st = AppState::new(
            pool.clone(),
            crate::config::Config::from_lookup(|_| None),
            "0123456789abcdef0123456789abcdef",
        );
        assert!(!backfill_busy(&st, "SourceScan").await);
        let new = tasks::NewTask::new("SourceScan")
            .payload(serde_json::json!({"fileId": 1, "path": "/m/a.mkv", "info": {}}))
            .priority(band::BACKGROUND);
        tasks::enqueue(&st, new).await.unwrap();
        assert!(backfill_busy(&st, "SourceScan").await);
        assert!(!backfill_busy(&st, "GenerateSprite").await);
    }
}
