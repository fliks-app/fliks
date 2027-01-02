//! The automatic part: source verification (on demand and scheduled) and the hourly review of new files.
use super::{
    enqueue::{self, Queued, Src},
    settings,
};
use crate::{events::SseEvent, state::AppState, tasks::model::Origin};
use fliks_engine_core::api::VerifyPayload;
use serde_json::json;

/// New files are reviewed again for this long (hard-linked ones become ours once the seeding ends).
const REVIEW_DAYS: i32 = 30;

/// Queues a full read and software decode of each file; the worker reports `corrupt` or `damaged`.
pub async fn queue_verify(st: &AppState, ids: &[i32], priority: i32) -> sqlx::Result<Vec<Queued>> {
    let src = Src::of(Origin::manual(None));
    let mut out = Vec::with_capacity(ids.len());
    for &id in ids {
        out.push(verify_one(st, id, priority, &src).await?);
    }
    st.queue.wake.notify_waiters();
    super::emit_managers(st, SseEvent::OptimizeQueueChanged {}).await;
    Ok(out)
}

pub(super) async fn verify_one(
    st: &AppState,
    id: i32,
    priority: i32,
    src: &Src,
) -> sqlx::Result<Queued> {
    Ok(match enqueue::load(st, id, false).await? {
        Ok(l) => {
            let payload = json!(VerifyPayload {
                info: l.info.clone()
            });
            enqueue::insert_job(st, "verify", &l, payload, None, "verify", priority, 0, src).await?
        }
        Err(o) => enqueue::done(id, o),
    })
}

/// The last end of a verification of file `f`: a verified file, or a failed verification.
const LAST_VERIFY: &str = r#"COALESCE(GREATEST(
    (SELECT o."lastVerifiedAt" FROM media_file_optimization o WHERE o."mediaFileId" = f.id),
    (SELECT max(e."finishedAt") FROM optimize_encodes e
      WHERE e."mediaFileId" = f.id AND e.kind = 'verify' AND e.outcome = 'failed')), 'epoch')"#;

/// The files whose last verification is the oldest, or missing, beyond the interval.
async fn due(st: &AppState, days: u32, limit: u32) -> sqlx::Result<Vec<i32>> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT f.id FROM media_files f
           WHERE f."streamInfo" IS NOT NULL AND f."streamInfo"->>'error' IS NULL
             AND jsonb_array_length(COALESCE(f."streamInfo"->'video', '[]'::jsonb)) > 0
             AND NOT EXISTS (SELECT 1 FROM tasks t JOIN worker_jobs w ON w."taskId" = t.id
                              WHERE t."mediaFileId" = f.id AND t.kind <> 'analysis' AND t.state IN ('queued', 'running'))
             AND NOT EXISTS (SELECT 1 FROM optimize_encodes e WHERE e."mediaFileId" = f.id AND e.outcome = 'failed'
                               AND e.error->>'class' IN ('corrupt', 'damaged', 'unsupported')
                               AND e."inSize" = f.size AND e."inMtimeMs" IS NOT DISTINCT FROM f."mtimeMs")
             AND {LAST_VERIFY} < now() - make_interval(days => $1::int)
           ORDER BY {LAST_VERIFY}, f.id
           LIMIT $2"#
    )))
    .bind(days as i32)
    .bind(i64::from(limit))
    .fetch_all(&st.db)
    .await
}

/// Scheduled verification, when the setting is on.
pub async fn schedule_verify(st: &AppState) -> sqlx::Result<usize> {
    let conf = settings::load(&st.db).await?;
    if conf.verify_interval_days == 0 {
        return Ok(0);
    }
    let ids = due(st, conf.verify_interval_days, conf.verify_batch).await?;
    if !ids.is_empty() {
        let band = super::priority::VERIFY;
        let batch = json!({"mode": "verify", "files": ids, "priority": band});
        enqueue::start_batch(st, batch, band, Origin::scheduled())
            .await
            .map_err(|e| sqlx::Error::Protocol(e.to_string()))?;
    }
    Ok(ids.len())
}

/// Files per review pass; the next pass continues after the last one reviewed.
#[cfg(test)]
const REVIEW_BATCH: i64 = 200;

/// Reviewed again for new work: a file of an optimizing library, new or marked `shared`, with no
/// optimize job so far. One batch after `after`.
pub(super) async fn review_ids(st: &AppState, after: i32, limit: i64) -> sqlx::Result<Vec<i32>> {
    sqlx::query_scalar(
        r#"SELECT f.id FROM media_files f JOIN media m ON m.id = f."mediaId"
           JOIN libraries l ON l.id = m."libraryId"
           WHERE f.id > $3 AND l."optimizeNewFiles" AND f."createdAt" >= l."optimizeNewFilesSince"
             AND (f."createdAt" > now() - make_interval(days => $1)
                  OR EXISTS (SELECT 1 FROM media_file_optimization o
                              WHERE o."mediaFileId" = f.id AND o."reviewSharedAt" IS NOT NULL))
             AND NOT EXISTS (SELECT 1 FROM tasks t WHERE t."mediaFileId" = f.id AND t.kind = 'optimize')
             AND NOT EXISTS (SELECT 1 FROM optimize_encodes e WHERE e."mediaFileId" = f.id AND e.kind = 'optimize')
           ORDER BY f.id LIMIT $2"#,
    )
    .bind(REVIEW_DAYS)
    .bind(limit)
    .bind(after)
    .fetch_all(&st.db)
    .await
}

#[cfg(test)]
/// One review batch after `after`, queued directly; returns the last id seen, `None` once the end is reached.
pub async fn review_new(st: &AppState, after: i32) -> sqlx::Result<(usize, Option<i32>)> {
    let ids = review_ids(st, after, REVIEW_BATCH).await?;
    let last = (ids.len() as i64 == REVIEW_BATCH)
        .then(|| ids.last().copied())
        .flatten();
    let src = Src::of(Origin::system());
    let mut cache = enqueue::Cache::new();
    let mut queued = 0;
    for id in ids {
        match enqueue::queue_new_cached(st, id, &mut cache, super::priority::NORMAL, &src).await {
            Ok(r) if r.outcome == enqueue::Outcome::Queued => queued += 1,
            Ok(_) => {}
            Err(e) => tracing::warn!("auto-queue of file #{id}: {e}"),
        }
    }
    Ok((queued, last))
}

/// The hourly sweep: the review of new files as a batch root, then the scheduled verification.
pub async fn hourly(st: &AppState) {
    let band = super::priority::BACKGROUND;
    let batch = json!({"mode": "review", "priority": band});
    if let Err(e) = enqueue::start_batch(st, batch, band, Origin::scheduled()).await {
        tracing::warn!("new files review failed: {e}");
    }
    if let Err(e) = schedule_verify(st).await {
        tracing::warn!("scheduled verification failed: {e}");
    }
}
