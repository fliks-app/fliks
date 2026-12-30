//! The retention a rule sets on what it recorded (`livetv-recordings.md`, rule D19).
use crate::{cleanup::retention::delete_files, state::AppState};

/// The recorded files every request lets go: a rule past its `keepLast`, or `deleteWatched` once
/// someone finished it and nobody left it unfinished. A cleanup exclusion keeps one.
async fn expired(st: &AppState) -> sqlx::Result<Vec<(i32, i32)>> {
    sqlx::query_as(
        r#"WITH asked AS (
             SELECT f.file, q.kind, q."ruleId",
               dense_rank() OVER (PARTITION BY q."ruleId" ORDER BY r."startsAt" DESC, r.id DESC) AS rank
             FROM livetv_recordings r
             CROSS JOIN unnest(r."mediaFileIds") AS f(file)
             JOIN media_files m ON m.id = f.file
             JOIN livetv_recording_requests q ON q."recordingId" = r.id AND (NOT q."left" OR q.kind = 'keep'
               OR (r.state = 'done' AND q."userId" IS NOT NULL))
             WHERE r.state IN ('done', 'failed')),
           let_go AS (
             SELECT a.file FROM asked a LEFT JOIN livetv_recording_rules u ON u.id = a."ruleId"
             GROUP BY a.file
             HAVING bool_and(a.kind = 'rule' AND u.id IS NOT NULL AND (
               COALESCE(a.rank > u."keepLast", false)
               OR (u."deleteWatched"
                 AND EXISTS (SELECT 1 FROM item_parts p JOIN playback_states s ON s."itemId" = p."itemId"
                   WHERE p."mediaFileId" = a.file AND s.completed)
                 AND NOT EXISTS (SELECT 1 FROM item_parts p JOIN playback_states s ON s."itemId" = p."itemId"
                   WHERE p."mediaFileId" = a.file AND NOT s.completed)))))
           SELECT f."mediaId", f.id FROM let_go l JOIN media_files f ON f.id = l.file
           WHERE NOT EXISTS (
             SELECT 1 FROM cleanup_exclusions x WHERE x."mediaId" = f."mediaId" AND (
               (x."groupId" IS NULL AND x."itemId" IS NULL)
               OR EXISTS (SELECT 1 FROM item_parts p JOIN items i ON i.id = p."itemId"
                 WHERE p."mediaFileId" = f.id AND (x."itemId" = i.id OR x."groupId" = i."groupId"))))
           ORDER BY f."mediaId", f.id"#,
    )
    .fetch_all(&st.db)
    .await
}

async fn release(st: &AppState, media: i32, files: &[i32]) -> Result<(), String> {
    let _lock = st.ingest.media.lock(media).await;
    // Unmonitored first, so the sweep does not download what the rule let go.
    sqlx::query(
        r#"UPDATE items SET monitored = false WHERE id IN
             (SELECT "itemId" FROM item_parts WHERE "mediaFileId" = ANY($1))
           AND NOT EXISTS (SELECT 1 FROM item_parts p WHERE p."itemId" = items.id AND p."mediaFileId" <> ALL($1))"#,
    )
    .bind(files)
    .execute(&st.db)
    .await
    .map_err(|e| e.to_string())?;
    delete_files(st, media, files).await
}

/// Runs after each import and in `MediaCleanup`; a failing title never stops the others.
pub async fn run(st: &AppState) {
    let gone = match expired(st).await {
        Ok(g) => g,
        Err(e) => return tracing::warn!("recording retention not read: {e}"),
    };
    for title in gone.chunk_by(|a, b| a.0 == b.0) {
        let (media, files): (i32, Vec<i32>) = (title[0].0, title.iter().map(|f| f.1).collect());
        if let Err(e) = release(st, media, &files).await {
            tracing::warn!("recording retention of media #{media} failed: {e}");
        }
    }
}
