//! `derived_audio`: rows, identity, eviction, invalidation and the file sweep (`docs/spec/karaoke.md` rules 11-15).
use super::stale::{Stamp, Stems};
use crate::{engine::EngineError, paths, queue::store as jobs, state::AppState};
use fliks_engine_core::api::{JobKind, JobPriority, JobRequest, MediaRef};
use sha2::Digest;
use sqlx::PgPool;
use std::path::{Path, PathBuf};

pub const KINDS: [&str; 2] = ["vocals", "instrumental"];
/// A row this young is in use by the run that made it: eviction leaves it.
const EVICT_GRACE_MINUTES: i32 = 10;

#[derive(sqlx::FromRow, Debug, Clone)]
pub struct Row {
    pub kind: String,
    pub model: String,
    #[sqlx(rename = "modelVersion")]
    pub model_version: String,
    pub provider: String,
    pub path: String,
    pub size: i64,
    #[sqlx(rename = "durationMs")]
    pub duration_ms: i32,
    pub revision: i32,
    #[sqlx(rename = "audioSha256")]
    pub audio: Option<String>,
    #[sqlx(rename = "fileAudioSha256")]
    pub file_audio: Option<String>,
}

impl Row {
    fn stems(&self) -> Stems<'_> {
        Stems {
            by: Stamp {
                model: self.model.clone(),
                version: self.model_version.clone(),
                revision: self.revision.max(0) as u32,
            },
            audio: self.audio.as_deref(),
        }
    }

    /// Imported, or made as `want` would make it today from the file's audio now.
    pub fn current(&self, want: Option<&Stamp>) -> bool {
        self.provider == IMPORT
            || want.is_some_and(|w| !self.stems().stale(w, self.file_audio.as_deref()))
    }
}

/// `audioSha256` of the vocals among `rows`, which the lyrics steps read.
pub fn vocals_audio(rows: &[Row]) -> Option<&str> {
    rows.iter()
        .find(|r| r.kind == "vocals")
        .and_then(|r| r.audio.as_deref())
}

pub fn dir() -> PathBuf {
    paths::cache_dir().join("karaoke")
}

pub fn file_dir(file: i32) -> PathBuf {
    dir().join(file.to_string())
}

pub async fn rows(db: &PgPool, file: i32) -> sqlx::Result<Vec<Row>> {
    sqlx::query_as(
        r#"SELECT kind, model, "modelVersion", provider, path, size, "durationMs", revision,
             "audioSha256", "fileAudioSha256"
           FROM derived_audio WHERE "mediaFileId" = $1 ORDER BY kind"#,
    )
    .bind(file)
    .fetch_all(db)
    .await
}

/// The provider of an imported stem (an UltraStar `#VOCALS`/`#INSTRUMENTAL` file), kept by eviction and model changes.
pub const IMPORT: &str = "import";

/// The file a track's stems derive from, as SQL over the item expression `item`: its newest version, what plays.
pub(crate) fn track_file_sql(item: &str) -> String {
    format!(
        r#"SELECT ip."mediaFileId" FROM item_parts ip WHERE ip."itemId" = {item}
           ORDER BY ip.version DESC, ip.position LIMIT 1"#
    )
}

pub async fn track_file(db: &PgPool, item: i32) -> sqlx::Result<Option<i32>> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(track_file_sql("$1")))
        .bind(item)
        .fetch_optional(db)
        .await
}

/// The track whose stems `file` holds: the item it is the [`track_file`] of.
pub async fn track_of(db: &PgPool, file: i32) -> sqlx::Result<Option<i32>> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT p."itemId" FROM item_parts p WHERE p."mediaFileId" = $1
           AND p."mediaFileId" = ({}) ORDER BY p."itemId" LIMIT 1"#,
        track_file_sql(r#"p."itemId""#)
    )))
    .bind(file)
    .fetch_optional(db)
    .await
}

/// The kinds `file` still needs from `Separate`: neither imported nor current for `want` (`None`: only imports count).
pub async fn missing(
    db: &PgPool,
    file: i32,
    want: Option<&Stamp>,
) -> sqlx::Result<Vec<&'static str>> {
    let rows = rows(db, file).await?;
    let mut out = vec![];
    for k in KINDS {
        let mut held = false;
        for r in rows.iter().filter(|r| r.kind == k) {
            if r.current(want) && tokio::fs::try_exists(&r.path).await.unwrap_or(false) {
                held = true;
            }
        }
        if !held {
            out.push(k);
        }
    }
    Ok(out)
}

/// Every kind of `file` is imported or current for `want`, on disk.
pub async fn valid(db: &PgPool, file: i32, want: &Stamp) -> sqlx::Result<bool> {
    Ok(missing(db, file, Some(want)).await?.is_empty())
}

pub struct New<'a> {
    pub file: i32,
    pub kind: &'a str,
    pub model: &'a str,
    pub model_version: &'a str,
    pub provider: &'a str,
    pub path: &'a str,
    pub size: i64,
    pub duration_ms: i32,
    pub revision: u32,
    /// [`audio_sha256`] of the source when the stem was made; `None` for an import.
    pub audio: Option<&'a str>,
}

/// Replaces the row of `(file, kind)`; the file it named before is removed.
pub async fn put(db: &PgPool, n: &New<'_>) -> sqlx::Result<()> {
    let old = put_in(&mut *db.acquire().await?, n).await?;
    if let Some(o) = old {
        let _ = tokio::fs::remove_file(o).await;
    }
    Ok(())
}

/// [`put`] on a caller's connection; the replaced file is returned, for the caller to remove once committed.
pub async fn put_in(db: &mut sqlx::PgConnection, n: &New<'_>) -> sqlx::Result<Option<String>> {
    let old: Option<String> = sqlx::query_scalar(
        r#"SELECT path FROM derived_audio WHERE "mediaFileId" = $1 AND kind = $2"#,
    )
    .bind(n.file)
    .bind(n.kind)
    .fetch_optional(&mut *db)
    .await?;
    sqlx::query(
        r#"INSERT INTO derived_audio ("mediaFileId", kind, model, "modelVersion", provider, path, size, "durationMs",
             revision, "audioSha256", "fileAudioSha256")
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $10)
           ON CONFLICT ("mediaFileId", kind) DO UPDATE SET model = EXCLUDED.model,
             "modelVersion" = EXCLUDED."modelVersion", provider = EXCLUDED.provider, path = EXCLUDED.path,
             size = EXCLUDED.size, "durationMs" = EXCLUDED."durationMs", revision = EXCLUDED.revision,
             "audioSha256" = EXCLUDED."audioSha256", "fileAudioSha256" = EXCLUDED."fileAudioSha256",
             "lastUsedAt" = now()"#,
    )
    .bind(n.file)
    .bind(n.kind)
    .bind(n.model)
    .bind(n.model_version)
    .bind(n.provider)
    .bind(n.path)
    .bind(n.size)
    .bind(n.duration_ms)
    .bind(n.revision as i32)
    .bind(n.audio)
    .execute(&mut *db)
    .await?;
    Ok(old.filter(|o| o != n.path))
}

/// Records the stems a leased `separate` made and ends the job `done`, in one transaction held by its
/// fence; false (nothing written) when the lease was lost or cancelled meanwhile.
pub async fn commit_stems(
    st: &AppState,
    (id, key, attempt): (i64, &str, i32),
    rows: &[New<'_>],
) -> sqlx::Result<bool> {
    let mut tx = st.db.begin().await?;
    if !jobs::lock_leased(&mut tx, id, key, attempt).await? {
        return Ok(false);
    }
    let mut old = vec![];
    for n in rows {
        old.extend(put_in(&mut tx, n).await?);
    }
    if let Some(n) = rows.first()
        && changed_since_queued(&mut tx, id, n.file).await?
    {
        // The audio the file holds now is unknown: the stems are stale until it is hashed again.
        let paths: Vec<&str> = rows.iter().map(|r| r.path).collect();
        sqlx::query(
            r#"UPDATE derived_audio SET "fileAudioSha256" = NULL WHERE "mediaFileId" = $1 AND path = ANY($2)"#,
        )
        .bind(n.file)
        .bind(paths)
        .execute(&mut *tx)
        .await?;
    }
    let ended = jobs::done_in(
        &mut tx,
        id,
        Some(super::jobs::chained(serde_json::json!({}))),
    )
    .await?;
    tx.commit().await?;
    if let Some(e) = ended {
        crate::tasks::exec::worker::announce(st, e).await;
    }
    for o in old {
        let _ = tokio::fs::remove_file(o).await;
    }
    Ok(true)
}

/// The file on disk differs from job `id`'s snapshot. The share lock on its `media_files` row makes a
/// rescan wait for the commit, so its re-identify sees the new stems.
async fn changed_since_queued(
    tx: &mut sqlx::PgConnection,
    id: i64,
    file: i32,
) -> sqlx::Result<bool> {
    sqlx::query("SELECT 1 FROM media_files WHERE id = $1 FOR SHARE")
        .bind(file)
        .execute(&mut *tx)
        .await?;
    let (path, size, mtime): (Option<String>, Option<i64>, Option<i64>) = sqlx::query_as(
        r#"SELECT "inPath", "inSize", "inMtimeMs" FROM worker_jobs WHERE "jobId" = $1"#,
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    let Some(path) = path else {
        return Ok(false);
    };
    // Gone from that path (a move by the layout): nothing to compare, a rescan of its new place decides.
    let now = crate::queue::enqueue::snapshot(path.into()).await;
    Ok(now.is_some_and(|n| Some(n.size) != size || Some(n.mtime_ms) != mtime))
}

/// Rule 12: SHA-256 of the file's audio as the engine's `Pcm` job decodes it (24 kHz mono), so a tag
/// edit keeps the identity and a new recording does not.
pub async fn audio_sha256(
    st: &AppState,
    file: i32,
    source: &Path,
    priority: JobPriority,
) -> Result<String, EngineError> {
    let io = |e: std::io::Error| EngineError::Other(e.to_string());
    let tmp = dir().join(HASHING);
    tokio::fs::create_dir_all(&tmp).await.map_err(io)?;
    let out = tmp.join(format!("{file}-{}.s16le", crate::config::random_hex(4)));
    let req = JobRequest {
        kind: JobKind::Pcm {
            output: out.to_string_lossy().into_owned(),
            rate: None,
            channels: None,
        },
        media: MediaRef {
            media_file_id: file as u32,
            path: source.to_string_lossy().into_owned(),
        },
        priority: Some(priority),
        force: false,
    };
    let hashed = match st.engine.run_job(&req, None).await {
        Ok(_) => crate::queue::remote::hash_file(&out).await.map_err(io),
        Err(e) => Err(e),
    };
    let _ = tokio::fs::remove_file(&out).await;
    let digest = hashed?.1.finalize();
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

/// Where [`audio_sha256`] decodes, inside the stems folder; the sweep removes what a crash left.
const HASHING: &str = ".hashing";

/// Rule 12: `file` changed on disk; the audio its generated stems are compared with is hashed again
/// (kept as it was when the decode fails).
pub async fn reidentify(st: &AppState, file: i32, source: &Path) -> sqlx::Result<()> {
    let generated: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM derived_audio WHERE "mediaFileId" = $1 AND provider <> 'import')"#,
    )
    .bind(file)
    .fetch_one(&st.db)
    .await?;
    if !generated {
        return Ok(());
    }
    let audio = match audio_sha256(st, file, source, JobPriority::Low).await {
        Ok(h) => h,
        Err(e) => {
            tracing::warn!("audio of file #{file} not hashed again: {e}");
            return Ok(());
        }
    };
    sqlx::query(r#"UPDATE derived_audio SET "fileAudioSha256" = $2 WHERE "mediaFileId" = $1"#)
        .bind(file)
        .bind(audio)
        .execute(&st.db)
        .await
        .map(drop)
}

/// The file of a served stem.
pub async fn serve(db: &PgPool, file: i32, kind: &str) -> sqlx::Result<Option<String>> {
    sqlx::query_scalar(r#"SELECT path FROM derived_audio WHERE "mediaFileId" = $1 AND kind = $2"#)
        .bind(file)
        .bind(kind)
        .fetch_optional(db)
        .await
}

/// Marks every stem of `file` as used: a karaoke request for its track (rule 14).
pub async fn touch(db: &PgPool, file: i32) -> sqlx::Result<()> {
    sqlx::query(r#"UPDATE derived_audio SET "lastUsedAt" = now() WHERE "mediaFileId" = $1"#)
        .bind(file)
        .execute(db)
        .await
        .map(drop)
}

async fn unlink(paths: Vec<String>) -> u64 {
    for p in &paths {
        let _ = tokio::fs::remove_file(p).await;
        if let Some(dir) = Path::new(p).parent() {
            let _ = tokio::fs::remove_dir(dir).await;
        }
    }
    paths.len() as u64
}

/// Copies `src` as the `kind` stem of `file`, unless that import already holds a copy of the same size.
pub async fn import(
    db: &PgPool,
    file: i32,
    kind: &str,
    src: &Path,
    duration_ms: i32,
) -> std::io::Result<()> {
    let size = tokio::fs::metadata(src).await?.len() as i64;
    let held: Option<(String, i64)> = sqlx::query_as(
        r#"SELECT path, size FROM derived_audio WHERE "mediaFileId" = $1 AND kind = $2 AND provider = $3"#,
    )
    .bind(file)
    .bind(kind)
    .bind(IMPORT)
    .fetch_optional(db)
    .await
    .map_err(std::io::Error::other)?;
    if let Some((p, s)) = held
        && s == size
        && tokio::fs::try_exists(&p).await.unwrap_or(false)
    {
        return Ok(());
    }
    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("bin")
        .to_lowercase();
    let dir = file_dir(file);
    tokio::fs::create_dir_all(&dir).await?;
    let to = dir.join(format!("{kind}-{}.{ext}", crate::config::random_hex(4)));
    tokio::fs::copy(src, &to).await?;
    let to = to.to_string_lossy().into_owned();
    put(
        db,
        &New {
            file,
            kind,
            model: "ultrastar",
            model_version: "1",
            provider: IMPORT,
            path: &to,
            size,
            duration_ms,
            revision: 1,
            audio: None,
        },
    )
    .await
    .map_err(std::io::Error::other)
}

/// The imported stems of `file` whose kind is not in `keep`.
pub async fn drop_imports(db: &PgPool, file: i32, keep: &[&str]) -> sqlx::Result<u64> {
    let keep: Vec<String> = keep.iter().map(|k| (*k).to_owned()).collect();
    let paths = sqlx::query_scalar(
        r#"DELETE FROM derived_audio WHERE "mediaFileId" = $1 AND provider = $2 AND kind <> ALL($3) RETURNING path"#,
    )
    .bind(file)
    .bind(IMPORT)
    .bind(keep)
    .fetch_all(db)
    .await?;
    Ok(unlink(paths).await)
}

/// Every stem of these files (a replaced source, a deleted track).
pub async fn invalidate_files(db: &PgPool, files: &[i32]) -> sqlx::Result<u64> {
    let paths = sqlx::query_scalar(
        r#"DELETE FROM derived_audio WHERE "mediaFileId" = ANY($1) RETURNING path"#,
    )
    .bind(files.to_vec())
    .fetch_all(db)
    .await?;
    Ok(unlink(paths).await)
}

/// Deletes the rows whose file is gone (a lost cache): they would report `ready` for stems that 404.
pub async fn drop_missing(db: &PgPool) -> sqlx::Result<u64> {
    let rows: Vec<(i32, String, String)> =
        sqlx::query_as(r#"SELECT "mediaFileId", kind, path FROM derived_audio"#)
            .fetch_all(db)
            .await?;
    let mut removed = 0;
    for (file, kind, path) in rows {
        if tokio::fs::try_exists(&path).await.unwrap_or(true) {
            continue;
        }
        removed += sqlx::query(
            r#"DELETE FROM derived_audio WHERE "mediaFileId" = $1 AND kind = $2 AND path = $3"#,
        )
        .bind(file)
        .bind(kind)
        .bind(path)
        .execute(db)
        .await?
        .rows_affected();
    }
    Ok(removed)
}

/// The bytes the budget can act on: imports are copies of library files that eviction never removes.
pub async fn total(db: &PgPool) -> sqlx::Result<i64> {
    sqlx::query_scalar(
        r#"SELECT COALESCE(sum(size), 0)::bigint FROM derived_audio WHERE provider <> 'import'"#,
    )
    .fetch_one(db)
    .await
}

/// Rule 16: tracks with no karaoke job running, with `separate` those lacking a stem current for `want`
/// ([`Stems::stale`]), then with `sync` those with lyrics and no word timing.
pub async fn unprepared(
    db: &PgPool,
    skip: &[i32],
    limit: i64,
    want: &Stamp,
    separate: bool,
    sync: bool,
) -> sqlx::Result<Vec<i32>> {
    let profile = super::remote::profile_of(want);
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT id FROM (
             SELECT i.id, f.file,
               (SELECT count(DISTINCT d.kind) FROM derived_audio d WHERE d."mediaFileId" = f.file
                  AND (d.provider = 'import' OR (d.model = $4 AND d."modelVersion" = $5
                       AND d.revision >= $7 AND d."audioSha256" = d."fileAudioSha256"))) AS held,
               EXISTS (SELECT 1 FROM derived_audio d WHERE d."mediaFileId" = f.file) AS stale
             FROM items i JOIN track_details td ON td."itemId" = i.id
             JOIN LATERAL ({}) f(file) ON true
             WHERE i.id <> ALL($1)
               AND NOT EXISTS (SELECT 1 FROM tasks k WHERE k."mediaFileId" = f.file
                               AND k.kind IN ('separate', 'align', 'melody') AND k.state IN ('queued', 'running'))) t
           WHERE ($8 AND held < {kinds}
                  AND NOT EXISTS (SELECT 1 FROM karaoke_steps j WHERE j."mediaFileId" = t.file AND j.kind = 'separate'
                                  AND j.outcome = 'failed' AND j.payload ->> 'profile' = $3))
              OR (held >= {kinds} AND $6
                  AND EXISTS (SELECT 1 FROM lyrics l WHERE l."itemId" = t.id AND l.kind = 'main'
                              AND l.source <> 'generated')
                  AND NOT EXISTS (SELECT 1 FROM lyrics l WHERE l."itemId" = t.id AND l.kind = 'main'
                                  AND l.sync = 'word')
                  AND NOT EXISTS (SELECT 1 FROM karaoke_steps j WHERE j."mediaFileId" = t.file AND j.kind = 'align'
                                  AND j.outcome = 'failed'))
           ORDER BY held >= {kinds}, stale, id DESC LIMIT $2"#,
        track_file_sql("i.id"),
        kinds = KINDS.len()
    )))
    .bind(skip)
    .bind(limit)
    .bind(profile)
    .bind(&want.model)
    .bind(&want.version)
    .bind(sync)
    .bind(want.revision as i32)
    .bind(separate)
    .fetch_all(db)
    .await
}

/// The tracks of `items` whose [`track_file`] holds every kind.
pub async fn ready_tracks(db: &PgPool, items: &[i32]) -> sqlx::Result<Vec<i32>> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT t.id FROM unnest($1::int[]) t(id)
           WHERE (SELECT count(DISTINCT d.kind) FROM derived_audio d
                  WHERE d."mediaFileId" = ({})) >= {}"#,
        track_file_sql("t.id"),
        KINDS.len()
    )))
    .bind(items)
    .fetch_all(db)
    .await
}

/// Rule 14: the file last used longest ago first, all its rows at once, until the total fits `budget` bytes.
pub async fn evict(db: &PgPool, budget: i64) -> sqlx::Result<u64> {
    let mut removed = 0;
    while total(db).await? > budget {
        let paths: Vec<String> = sqlx::query_scalar(
            // The outer qual is re-evaluated on a row a concurrent commit rewrote, so it survives.
            r#"DELETE FROM derived_audio WHERE "mediaFileId" = (
                 SELECT "mediaFileId" FROM derived_audio GROUP BY "mediaFileId"
                 HAVING bool_and(provider <> 'import') AND max("lastUsedAt") < now() - make_interval(mins => $1)
                 ORDER BY max("lastUsedAt") LIMIT 1)
               AND provider <> 'import' AND "lastUsedAt" < now() - make_interval(mins => $1)
               RETURNING path"#,
        )
        .bind(EVICT_GRACE_MINUTES)
        .fetch_all(db)
        .await?;
        if paths.is_empty() {
            break;
        }
        removed += unlink(paths).await;
    }
    Ok(removed)
}

/// Rule 15: directories of vanished files, files no row names and decodes a crash left.
pub async fn sweep(st: &AppState) -> std::io::Result<()> {
    if let Ok(mut left) = tokio::fs::read_dir(dir().join(HASHING)).await {
        while let Some(f) = left.next_entry().await? {
            if !is_young(&f.path()).await {
                let _ = tokio::fs::remove_file(f.path()).await;
            }
        }
    }
    let Ok(mut top) = tokio::fs::read_dir(dir()).await else {
        return Ok(());
    };
    while let Some(entry) = top.next_entry().await? {
        let path = entry.path();
        let Some(file) = entry
            .file_name()
            .to_str()
            .and_then(|n| n.parse::<i32>().ok())
        else {
            continue;
        };
        // A leased `separate` writes the folder (the engine, or a worker's commit).
        let separating: bool = sqlx::query_scalar(
            r#"SELECT EXISTS (SELECT 1 FROM tasks WHERE "mediaFileId" = $1 AND kind = 'separate'
                 AND state = 'running' AND phase = 'leased')"#,
        )
        .bind(file)
        .fetch_one(&st.db)
        .await
        .map_err(std::io::Error::other)?;
        if separating {
            continue;
        }
        let known: Vec<String> =
            sqlx::query_scalar(r#"SELECT path FROM derived_audio WHERE "mediaFileId" = $1"#)
                .bind(file)
                .fetch_all(&st.db)
                .await
                .map_err(std::io::Error::other)?;
        if known.is_empty() && !is_young(&path).await {
            let _ = tokio::fs::remove_dir_all(&path).await;
            continue;
        }
        let Ok(mut inner) = tokio::fs::read_dir(&path).await else {
            continue;
        };
        while let Some(f) = inner.next_entry().await? {
            let p = f.path();
            let named = known.iter().any(|k| Path::new(k) == p);
            if !named && !is_young(&p).await {
                let _ = tokio::fs::remove_file(&p).await;
            }
        }
    }
    Ok(())
}

/// A file a run is still writing or has not recorded yet.
async fn is_young(p: &Path) -> bool {
    tokio::fs::metadata(p)
        .await
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_none_or(|age| {
            age < std::time::Duration::from_secs(60 * u64::from(EVICT_GRACE_MINUTES.unsigned_abs()))
        })
}
