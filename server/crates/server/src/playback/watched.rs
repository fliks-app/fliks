//! The watched toggles and the watch recorded by the heartbeat (`docs/spec/playback-state.md`).
use super::db::{beat_item, find_state, fk};
use crate::playlists::remove_watched_from_auto_playlists;
use crate::{events::Hub, http::AppError, libraries::Visibility};
use chrono::{DateTime, Utc};
use fliks_domain::media::{
    family::Family,
    finish::{self, Standing},
};
use serde_json::{Value, json};
use sqlx::{PgExecutor, PgPool};

/// Appends one `playback_history` row at the instant the state was stamped (`cleanup.md` rule 6a).
async fn log_play(
    db: impl PgExecutor<'_>,
    user: i32,
    item: i32,
    at: DateTime<Utc>,
    source: Option<&str>,
) -> sqlx::Result<()> {
    sqlx::query(
        r#"INSERT INTO playback_history ("userId", "itemId", "playedAt", "source") VALUES ($1, $2, $3, $4)"#,
    )
    .bind(user)
    .bind(item)
    .bind(at)
    .bind(source)
    .execute(db)
    .await
    .map(drop)
}

/// Two plays of one item closer than this are one viewing, stamped by two services.
const SAME_VIEWING: chrono::Duration = chrono::Duration::hours(12);

/// Completes `item` at `at` for a play a plugin synced (`plugins.md` rule 81), logged with `source`: `false` when a
/// history row of the same viewing or a later one exists. A state already played at or after `at` keeps its resume point.
pub async fn complete_synced(
    db: &PgPool,
    hub: &Hub,
    user: i32,
    item: i32,
    at: DateTime<Utc>,
    source: &str,
) -> sqlx::Result<bool> {
    let _one = serialise(user, item).await;
    let seen: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM playback_history
                          WHERE "userId" = $1 AND "itemId" = $2 AND "playedAt" > $3)"#,
    )
    .bind(user)
    .bind(item)
    .bind(at - SAME_VIEWING)
    .fetch_one(db)
    .await?;
    if seen {
        return Ok(false);
    }
    let ahead: bool = sqlx::query_scalar(
        r#"SELECT COALESCE((SELECT "lastPlayedAt" >= $3 FROM playback_states
                            WHERE "userId" = $1 AND "itemId" = $2), false)"#,
    )
    .bind(user)
    .bind(item)
    .bind(at)
    .fetch_one(db)
    .await?;
    if !ahead {
        write_state(db, user, &Watch::synced(item), None, at, true, true).await?;
    }
    log_play(db, user, item, at, Some(source)).await?;
    if !ahead {
        remove_watched_from_auto_playlists(db, hub, user, &[item]).await;
    }
    Ok(true)
}

/// Appends a row per episode with a file the user has not completed: of `season`, else of the
/// series' regular seasons.
async fn log_uncompleted_episodes(
    db: &PgPool,
    user: i32,
    media: i32,
    season: Option<i32>,
    at: DateTime<Utc>,
) -> sqlx::Result<()> {
    sqlx::query(
        r#"INSERT INTO playback_history ("userId", "itemId", "playedAt")
           SELECT $1, e.id, $4 FROM items e JOIN item_groups s ON s.id = e."groupId"
           WHERE EXISTS (SELECT 1 FROM item_parts ip WHERE ip."itemId" = e.id)
             AND CASE WHEN $3::int IS NULL THEN s."mediaId" = $2 AND s."number" > 0
                      ELSE s.id = $3 END
             AND NOT EXISTS (SELECT 1 FROM playback_states ps
                             WHERE ps."userId" = $1 AND ps."itemId" = e.id AND ps.completed)"#,
    )
    .bind(user)
    .bind(media)
    .bind(season)
    .bind(at)
    .execute(db)
    .await
    .map(drop)
}

/// Rule 15. Returns the saved entity in the shape the 4.x clients read.
#[allow(clippy::too_many_arguments)]
pub async fn toggle_watched(
    db: &PgPool,
    hub: &Hub,
    user: i32,
    media: i32,
    file: Option<i32>,
    episode: Option<i32>,
    item: Option<i32>,
    vis: &Visibility,
) -> Result<Value, AppError> {
    let item = beat_item(db, media, episode, item, vis)
        .await?
        .ok_or_else(|| AppError::not_found("not_found"))?;
    let existing = find_state(db, user, item).await?;
    let completing = existing.as_ref().is_none_or(|e| !e.completed);
    let mut file = file.filter(|f| *f != 0);
    if file.is_none() && existing.is_none() {
        file = sqlx::query_scalar!(
            r#"SELECT "mediaFileId" FROM item_parts WHERE "itemId" = $1
               ORDER BY "version" DESC, "position" LIMIT 1"#,
            item
        )
        .fetch_optional(db)
        .await?;
    }
    let prev_file = existing.as_ref().and_then(|e| e.media_file_id);
    let mut position = existing.as_ref().map_or(0.0, |e| e.position_seconds);
    let mut duration = existing.as_ref().and_then(|e| e.duration_seconds);
    if completing {
        position = 0.0;
        if duration.is_none_or(|d| d == 0.0)
            && let Some(id) = file.or(prev_file)
        {
            duration = Some(sqlx::query_scalar!(
                    r#"SELECT ("streamInfo"->>'durationSeconds')::float8 FROM media_files WHERE id = $1"#,
                    id
                )
                .fetch_optional(db)
                .await?
                .flatten()
                .unwrap_or(0.0));
        }
    }
    let at = Utc::now();
    match &existing {
        Some(e) => {
            sqlx::query(
                r#"UPDATE playback_states
                   SET completed = $2, "lastPlayedAt" = $3, "positionSeconds" = $4,
                       "durationSeconds" = $5, "mediaFileId" = COALESCE($6, "mediaFileId")
                   WHERE id = $1"#,
            )
            .bind(e.id)
            .bind(completing)
            .bind(at)
            .bind(position)
            .bind(duration)
            .bind(file)
            .execute(db)
            .await
            .map_err(fk)?;
        }
        None => {
            sqlx::query(
                r#"INSERT INTO playback_states
                     ("userId", "itemId", "mediaFileId", "positionSeconds", "durationSeconds",
                      completed, "lastPlayedAt")
                   VALUES ($1, $2, $3, $4, $5, true, $6)"#,
            )
            .bind(user)
            .bind(item)
            .bind(file)
            .bind(position)
            .bind(duration)
            .bind(at)
            .execute(db)
            .await
            .map_err(fk)?;
        }
    }
    let mut row = find_state(db, user, item)
        .await?
        .ok_or_else(|| AppError::internal("playback state vanished"))?;
    if completing {
        log_play(db, user, item, at, None).await?;
        remove_watched_from_auto_playlists(db, hub, user, &[item]).await;
    }
    if existing.is_some() {
        row.media_file_id = prev_file;
    }
    let mut out = serde_json::to_value(&row).map_err(|e| AppError::internal(e.to_string()))?;
    if existing.is_none() {
        out["user"] = json!({"id": user});
        out["media"] = json!({"id": media, "path": null});
        out["episode"] = episode.map_or(Value::Null, |id| json!({"id": id}));
    }
    if let Some(id) = file {
        out["mediaFile"] = json!({"id": id});
    }
    Ok(out)
}

/// Rule 16.
pub async fn toggle_series_watched(
    db: &PgPool,
    hub: &Hub,
    user: i32,
    media: i32,
    watched: bool,
) -> sqlx::Result<()> {
    if !watched {
        return sqlx::query!(
            r#"UPDATE playback_states
               SET completed = false,
                   "positionSeconds" = 0,
                   "lastPlayedAt" = NOW()
               WHERE "userId" = $1
                 AND "itemId" IN (SELECT id FROM items WHERE "mediaId" = $2 AND "groupId" IS NOT NULL)"#,
            user,
            media
        )
        .execute(db)
        .await
        .map(drop);
    }
    let at = Utc::now();
    log_uncompleted_episodes(db, user, media, None, at).await?;
    sqlx::query(
        r#"INSERT INTO playback_states
             ("userId", "itemId", "mediaFileId",
              "positionSeconds", "durationSeconds", completed, "lastPlayedAt")
           SELECT $1::int4, e.id,
                  (SELECT p."mediaFileId" FROM item_parts p
                    WHERE p."itemId" = e.id
                    ORDER BY p."version" DESC, p."position" LIMIT 1),
                  0,
                  COALESCE(
                    (SELECT (mf2."streamInfo"->>'durationSeconds')::float
                       FROM media_files mf2 JOIN item_parts p2 ON p2."mediaFileId" = mf2.id
                      WHERE p2."itemId" = e.id
                      ORDER BY p2."version" DESC, p2."position" LIMIT 1),
                    0
                  ),
                  true,
                  $3
           FROM items e
           JOIN item_groups s ON s.id = e."groupId"
           WHERE s."mediaId" = $2
             AND s."number" > 0
             AND EXISTS (SELECT 1 FROM item_parts ip WHERE ip."itemId" = e.id)
           ON CONFLICT ("userId", "itemId")
           DO UPDATE SET
             completed = true,
             "positionSeconds" = 0,
             "lastPlayedAt" = $3"#,
    )
    .bind(user)
    .bind(media)
    .bind(at)
    .execute(db)
    .await?;
    let done: Vec<i32> = sqlx::query_scalar!(
        r#"SELECT i.id FROM playback_states ps JOIN items i ON i.id = ps."itemId"
           WHERE ps."userId" = $1 AND i."mediaId" = $2 AND i."groupId" IS NOT NULL
             AND ps.completed = true"#,
        user,
        media
    )
    .fetch_all(db)
    .await?;
    remove_watched_from_auto_playlists(db, hub, user, &done).await;
    Ok(())
}

/// Rule 17; the caller checked that the season belongs to `media`.
pub async fn toggle_season_watched(
    db: &PgPool,
    hub: &Hub,
    user: i32,
    media: i32,
    season: i32,
    watched: bool,
) -> sqlx::Result<()> {
    if !watched {
        return sqlx::query!(
            r#"UPDATE playback_states
               SET completed = false, "positionSeconds" = 0, "lastPlayedAt" = now()
               WHERE "userId" = $1 AND "itemId" IN (SELECT id FROM items WHERE "groupId" = $2)"#,
            user,
            season
        )
        .execute(db)
        .await
        .map(drop);
    }
    let at = Utc::now();
    log_uncompleted_episodes(db, user, media, Some(season), at).await?;
    let inserted: Vec<i32> = sqlx::query_scalar(
        r#"INSERT INTO playback_states
             ("userId", "itemId", "mediaFileId", "positionSeconds",
              "durationSeconds", completed, "lastPlayedAt")
           SELECT $1::int4, e.id, f.id, 0,
                  COALESCE((f."streamInfo"->>'durationSeconds')::float8, 0), true, $3
           FROM items e
           CROSS JOIN LATERAL (SELECT mf.id, mf."streamInfo" FROM media_files mf
                               JOIN item_parts p ON p."mediaFileId" = mf.id
                               WHERE p."itemId" = e.id ORDER BY p."version" DESC, p."position" LIMIT 1) f
           WHERE e."groupId" = $2
           ON CONFLICT ("userId", "itemId") DO UPDATE SET
             "mediaFileId" = EXCLUDED."mediaFileId", "positionSeconds" = 0,
             "durationSeconds" = EXCLUDED."durationSeconds", completed = true,
             "hiddenFromContinueWatching" = false, "lastPlayedAt" = $3
           RETURNING "itemId""#,
    )
    .bind(user)
    .bind(season)
    .bind(at)
    .fetch_all(db)
    .await?;
    remove_watched_from_auto_playlists(db, hub, user, &inserted).await;
    Ok(())
}

const STRIPES: usize = 64;

/// One write per `(user, book)` at a time, holding no connection while it waits.
// ponytail: per process; an advisory lock if the server ever runs as several instances.
pub async fn serialise(user: i32, item: i32) -> tokio::sync::MutexGuard<'static, ()> {
    static LOCKS: std::sync::OnceLock<Vec<tokio::sync::Mutex<()>>> = std::sync::OnceLock::new();
    let locks = LOCKS.get_or_init(|| (0..STRIPES).map(|_| tokio::sync::Mutex::new(())).collect());
    locks[(user as usize).wrapping_mul(31).wrapping_add(item as usize) % STRIPES]
        .lock()
        .await
}

/// What a heartbeat flush records (`heartbeat.md` rule 15).
#[derive(Clone)]
pub struct Watch {
    pub position: f64,
    pub duration: f64,
    pub file: i32,
    /// The item the beat names, resolved from `(mediaId, episodeId)`.
    pub item: i32,
    pub episode: Option<i32>,
    /// When the client played it, for an offline replay; `None` for a live beat.
    pub client_played_at: Option<DateTime<Utc>>,
    /// The family of the item's edition, which decides when it is finished.
    pub family: Family,
    pub last_chapter_start: Option<f64>,
    pub progression: Option<f64>,
    pub locator: Option<Value>,
    /// Stores a NULL locator: the position came from a source that cannot express one.
    pub clear_locator: bool,
    /// The state a device kept on its own: a later one replaces `completed`, an offline replay keeps it.
    pub external: bool,
}

impl Watch {
    /// A completion a plugin synced: no position, no file, nothing of the playback surface.
    fn synced(item: i32) -> Self {
        Self {
            position: 0.0,
            duration: 0.0,
            file: 0,
            item,
            episode: None,
            client_played_at: None,
            family: Family::Video,
            last_chapter_start: None,
            progression: None,
            locator: None,
            clear_locator: false,
            external: true,
        }
    }
}

/// The video rule: also the zone in which every beat of any family is written.
pub fn completes(pos: f64, dur: f64) -> bool {
    finish::video(pos, dur)
}

/// The family of an item and, for an audio item, the start of its last chapter on the timeline of the
/// version holding `file` (only with two chapters or more).
pub async fn finish_context(
    db: &PgPool,
    item: i32,
    file: i32,
) -> sqlx::Result<(Family, Option<f64>)> {
    let family = sqlx::query_scalar!(
        r#"SELECT e.family FROM items i JOIN editions e ON e.id = i."editionId" WHERE i.id = $1"#,
        item
    )
    .fetch_optional(db)
    .await?
    .and_then(|f| Family::parse(&f))
    .unwrap_or(Family::Video);
    if family != Family::Audio {
        return Ok((family, None));
    }
    let last = sqlx::query_scalar!(
        r#"WITH v AS (SELECT version FROM item_parts WHERE "itemId" = $1 AND "mediaFileId" = $2),
parts AS (SELECT ip."mediaFileId" AS fid,
    COALESCE(sum(COALESCE((f."streamInfo"->>'durationSeconds')::float8, 0))
      OVER (ORDER BY ip.position ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING), 0) AS off
  FROM item_parts ip JOIN media_files f ON f.id = ip."mediaFileId", v
  WHERE ip."itemId" = $1 AND ip.version = v.version),
ch AS (SELECT parts.off + mk."startSeconds" AS s FROM parts
  JOIN item_markers mk ON mk."itemId" = $1 AND mk."mediaFileId" = parts.fid AND mk.kind = 'chapter')
SELECT CASE WHEN count(*) >= 2 THEN max(s) END::float8 AS last FROM ch"#,
        item,
        file
    )
    .fetch_one(db)
    .await?;
    Ok((family, last))
}

/// Upserts the state row at `at`: a concurrent first write of one `(user, item)` updates instead of failing.
async fn write_state(
    db: &PgPool,
    user: i32,
    w: &Watch,
    file: Option<i32>,
    at: DateTime<Utc>,
    completed: bool,
    watched: bool,
) -> sqlx::Result<DateTime<Utc>> {
    sqlx::query_scalar(
        r#"INSERT INTO playback_states
             ("userId", "itemId", "mediaFileId", "positionSeconds", "durationSeconds", completed,
              "lastPlayedAt", "playedAt", progression, locator)
           VALUES ($1, $2, $3, $4, $5, $6, $7, CASE WHEN $8 THEN $7 END, $9,
                   CASE WHEN $11 THEN NULL ELSE $10 END)
           ON CONFLICT ("userId", "itemId") DO UPDATE SET
             "positionSeconds" = EXCLUDED."positionSeconds",
             "durationSeconds" = CASE WHEN $5::float8 > 0 THEN $5 ELSE playback_states."durationSeconds" END,
             completed = EXCLUDED.completed, "hiddenFromContinueWatching" = false,
             "lastPlayedAt" = EXCLUDED."lastPlayedAt",
             "playedAt" = CASE WHEN $8 THEN $7 ELSE playback_states."playedAt" END,
             "mediaFileId" = COALESCE(EXCLUDED."mediaFileId", playback_states."mediaFileId"),
             progression = COALESCE($9, playback_states.progression),
             locator = CASE WHEN $11 THEN NULL ELSE COALESCE($10, playback_states.locator) END
           RETURNING "updatedAt""#,
    )
    .bind(user)
    .bind(w.item)
    .bind(file)
    .bind(w.position)
    .bind(w.duration)
    .bind(completed)
    .bind(at)
    .bind(watched)
    .bind(w.progression)
    .bind(&w.locator)
    .bind(w.clear_locator)
    .fetch_one(db)
    .await
}

/// Completes the other items the file plays, and returns those that were not completed yet.
async fn complete_covered(
    db: &PgPool,
    user: i32,
    w: &Watch,
    at: DateTime<Utc>,
) -> sqlx::Result<Vec<i32>> {
    sqlx::query_scalar(
        r#"WITH cov AS (
             SELECT p."itemId" AS id FROM item_parts p JOIN items i ON i.id = p."itemId"
             WHERE p."mediaFileId" = $2 AND p."itemId" <> $3 AND i."groupId" IS NOT NULL),
           fresh AS (
             SELECT cov.id FROM cov WHERE NOT EXISTS (SELECT 1 FROM playback_states ps
               WHERE ps."userId" = $1 AND ps."itemId" = cov.id AND ps.completed)),
           done AS (
             INSERT INTO playback_states ("userId", "itemId", "mediaFileId",
               "positionSeconds", "durationSeconds", completed, "lastPlayedAt")
             SELECT $1, cov.id, $2, 0, $4, true, $5 FROM cov
             ON CONFLICT ("userId", "itemId")
             DO UPDATE SET completed = true, "positionSeconds" = 0, "lastPlayedAt" = $5
             RETURNING 1)
           SELECT id FROM fresh"#,
    )
    .bind(user)
    .bind(w.file)
    .bind(w.item)
    .bind(w.duration)
    .bind(at)
    .fetch_all(db)
    .await
}

/// Whether a merge replaced files of the item.
async fn replaced(db: &PgPool, item: i32) -> sqlx::Result<bool> {
    sqlx::query_scalar(r#"SELECT EXISTS (SELECT 1 FROM item_version_aliases WHERE "itemId" = $1)"#)
        .bind(item)
        .fetch_one(db)
        .await
}

/// What `record_watch` stored: the row as `repo.save` returned it, and the `updatedAt` this call
/// wrote (`None` when the replay guard dropped it).
pub struct Saved {
    pub row: Value,
    pub written: Option<DateTime<Utc>>,
    /// The write completed the item and logged a play.
    pub played: bool,
}

/// Upserts the viewer's row for the item the beat names; `None` after an FK violation (file gone
/// mid-session).
pub async fn record_watch(
    db: &PgPool,
    hub: &Hub,
    user: i32,
    media: i32,
    w: &Watch,
) -> Result<Option<Saved>, AppError> {
    let existing = find_state(db, user, w.item).await?;
    let replay = w.client_played_at;
    let stale = replay
        .zip(existing.as_ref())
        .is_some_and(|(at, e)| e.last_played_at > at);
    let was_completed = existing.as_ref().is_some_and(|e| e.completed);
    let music: bool = sqlx::query_scalar(
        r#"SELECT m.type = 'album' FROM items i JOIN media m ON m.id = i."mediaId" WHERE i.id = $1"#,
    )
    .bind(w.item)
    .fetch_optional(db)
    .await?
    .unwrap_or(false);
    let standing = Standing {
        position: w.position,
        duration: w.duration,
        progression: w.progression,
        last_chapter_start: w.last_chapter_start,
        music,
    };
    let finished = finish::finished(w.family, &standing);
    let completed = finished || (replay.is_some() && !w.external && was_completed);
    let watched = w.position >= 5.0 || w.progression.is_some_and(|p| p > 0.0);
    // A track keeps no resume position: the next play starts over.
    let tracked;
    let w = if music {
        tracked = Watch {
            position: 0.0,
            ..w.clone()
        };
        &tracked
    } else {
        w
    };
    let at = replay.unwrap_or_else(Utc::now);
    let write = |file: Option<i32>| async move {
        if stale {
            return Ok(None);
        }
        write_state(db, user, w, file, at, completed, watched)
            .await
            .map(Some)
    };
    let is_fk = |r: &sqlx::Result<Option<DateTime<Utc>>>| matches!(r, Err(sqlx::Error::Database(d)) if d.is_foreign_key_violation());
    let mut saved = write(Some(w.file)).await;
    // A merge replaced the item's files meanwhile: keep the progress, name no file.
    if is_fk(&saved) && replaced(db, w.item).await? {
        saved = write(None).await;
    }
    if is_fk(&saved) {
        return Ok(None);
    }
    let written = saved?;
    let played = completed && !was_completed && !stale;
    // An offline rewatch arrives as one write on a completed row: it consumes its queue row too.
    // Strictly newer: a resent write must not remove a title queued again since.
    let newer = replay
        .zip(existing.as_ref())
        .is_some_and(|(at, e)| at > e.last_played_at);
    let rewatched = newer && !w.external && was_completed && finished;
    if played {
        log_play(db, user, w.item, at, None).await?;
        let mut done = vec![w.item];
        if w.episode.is_some() {
            for id in complete_covered(db, user, w, at).await? {
                log_play(db, user, id, at, None).await?;
                done.push(id);
            }
        }
        remove_watched_from_auto_playlists(db, hub, user, &done).await;
    } else if rewatched {
        remove_watched_from_auto_playlists(db, hub, user, &[w.item]).await;
    }
    let mut row = find_state(db, user, w.item)
        .await?
        .ok_or_else(|| AppError::internal("playback state vanished"))?;
    if let Some(e) = &existing {
        row.media_file_id = e.media_file_id;
    }
    let mut out = serde_json::to_value(&row).map_err(|e| AppError::internal(e.to_string()))?;
    if existing.is_none() {
        out["user"] = json!({"id": user});
        out["media"] = json!({"id": media, "path": null});
        out["episode"] = w.episode.map_or(Value::Null, |id| json!({"id": id}));
    }
    out["mediaFile"] = json!({"id": w.file});
    Ok(Some(Saved {
        row: out,
        written,
        played,
    }))
}
