//! `staged` cleanup: a staging file is deleted by its exact name, never by a pattern (plan, "Cleanup and space").
use super::store::is_staged_of;
use crate::tasks::exec::worker::{self, Finish};
use fliks_engine_core::api::{SPRITE_NAME, STEM_NAMES};
use serde_json::json;
use sqlx::{PgPool, Row};
use std::path::PathBuf;

/// A `staged` job nobody committed for this long is abandoned.
const STAGED_MAX_DAYS: f64 = 7.0;

/// Removes the staging file of job `id`; anything else at `path` is left alone.
pub async fn remove_staged(id: i64, path: String) -> bool {
    let p = PathBuf::from(path);
    if !is_staged_of(&p, id) {
        return false;
    }
    match tokio::fs::remove_file(&p).await {
        Ok(()) => true,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        Err(e) => {
            tracing::warn!(job = id, path = %p.display(), "staged file not removed: {e}");
            false
        }
    }
}

/// Staging files of jobs that ended otherwise than `done` or went back to the queue, and of jobs left `staged`
/// for a week (which end `failed`).
pub async fn staged(pool: &PgPool) {
    if let Err(e) = run(pool).await {
        tracing::warn!("staged cleanup failed: {e}");
    }
}

/// `(job, attempt)` of a `<job>-<attempt>-<stem|sprite>.part` upload file, parsed strictly.
fn upload_of(name: &str) -> Option<(i64, i32)> {
    let rest = name.strip_suffix(".part")?;
    let (id, rest) = rest.split_once('-')?;
    let (attempt, stem) = rest.split_once('-')?;
    (STEM_NAMES.contains(&stem) || stem == SPRITE_NAME).then_some(())?;
    Some((id.parse().ok()?, attempt.parse().ok()?))
}

/// Stem and sprite uploads of attempts that no longer hold a lease.
async fn uploads(pool: &PgPool) -> sqlx::Result<()> {
    let Ok(mut dir) = tokio::fs::read_dir(crate::karaoke::store::dir().join(".uploads")).await
    else {
        return Ok(());
    };
    while let Ok(Some(e)) = dir.next_entry().await {
        let Some((id, attempt)) = e.file_name().to_str().and_then(upload_of) else {
            continue;
        };
        let held: bool = sqlx::query_scalar(
            r#"SELECT EXISTS (SELECT 1 FROM tasks t JOIN worker_jobs w ON w."taskId" = t.id
                 WHERE w."jobId" = $1 AND t.attempt = $2 AND t.state = 'running' AND t.phase = 'leased')"#,
        )
        .bind(id)
        .bind(attempt)
        .fetch_one(pool)
        .await?;
        if !held {
            let _ = tokio::fs::remove_file(e.path()).await;
        }
    }
    Ok(())
}

async fn run(pool: &PgPool) -> sqlx::Result<()> {
    uploads(pool).await?;
    // Nobody waits for an analysis still queued by now: its task runs it on the main engine.
    sqlx::query(
        r#"DELETE FROM tasks WHERE kind = 'analysis' AND state = 'queued' AND "updatedAt" < now() - interval '1 minute'"#,
    )
    .execute(pool)
    .await?;
    let stale = sqlx::query_scalar::<_, i64>(
        r#"SELECT w."jobId" FROM tasks t JOIN worker_jobs w ON w."taskId" = t.id
           WHERE t.state = 'running' AND t.phase = 'staged' AND t."updatedAt" < now() - make_interval(days => $1)"#,
    )
    .bind(STAGED_MAX_DAYS as i32)
    .fetch_all(pool)
    .await?;
    for id in stale {
        let mut tx = pool.begin().await?;
        let error = json!({"class": "stale", "message": "staged output never committed"});
        let ended = worker::end_in(&mut tx, id, &Finish::failed(error, None, false)).await?;
        tx.commit().await?;
        worker::defer(ended);
    }
    let rows = sqlx::query(
        r#"SELECT w."jobId" AS id, w."stagedPath" AS path, false AS ended
           FROM tasks t JOIN worker_jobs w ON w."taskId" = t.id
           WHERE w."stagedPath" IS NOT NULL AND t.state IN ('queued', 'done', 'failed', 'skipped', 'cancelled')
           UNION ALL
           SELECT "jobId", "stagedPath", true FROM optimize_encodes WHERE "stagedPath" IS NOT NULL"#,
    )
    .fetch_all(pool)
    .await?;
    for r in rows {
        let (id, path, ended): (i64, String, bool) = (r.get("id"), r.get("path"), r.get("ended"));
        if remove_staged(id, path.clone()).await {
            let table = if ended {
                "optimize_encodes"
            } else {
                "worker_jobs"
            };
            sqlx::query(sqlx::AssertSqlSafe(format!(
                r#"UPDATE {table} SET "stagedPath" = NULL WHERE "jobId" = $1 AND "stagedPath" = $2"#
            )))
            .bind(id)
            .bind(path)
            .execute(pool)
            .await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::upload_of;

    #[test]
    fn only_known_uploads_parse() {
        assert_eq!(upload_of("7-2-vocals.part"), Some((7, 2)));
        assert_eq!(upload_of("7-2-guide.part"), Some((7, 2)));
        assert_eq!(upload_of("7-2-sprite.part"), Some((7, 2)));
        assert_eq!(upload_of("7-2-other.part"), None);
        assert_eq!(upload_of("7-x-vocals.part"), None);
        assert_eq!(upload_of("7-2-vocals.opus"), None);
    }
}
