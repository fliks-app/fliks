//! Playback state queries (`docs/spec/playback-state.md` SQL section).
use crate::{
    http::{AppError, json::iso_ms, kinds::Kinds},
    libraries::Visibility,
};
use chrono::{DateTime, Utc};
use fliks_domain::media::kind::MediaKind;
use serde::Serialize;
use sqlx::PgPool;
use std::collections::HashMap;

const RESUME_FROM_START_UNDER_SECONDS: f64 = 10.0;
const CONTINUE_MAX: usize = 20;

/// The `PlaybackState` entity as loaded.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StateRow {
    pub(crate) id: i32,
    #[serde(with = "iso_ms")]
    pub(super) created_at: DateTime<Utc>,
    #[serde(with = "iso_ms")]
    pub(super) updated_at: DateTime<Utc>,
    pub(crate) position_seconds: f64,
    pub(super) duration_seconds: Option<f64>,
    pub(crate) completed: bool,
    pub(super) hidden_from_continue_watching: bool,
    #[serde(with = "iso_ms")]
    pub(super) last_played_at: DateTime<Utc>,
    #[serde(with = "iso_ms::opt")]
    pub(super) played_at: Option<DateTime<Utc>>,
    pub(super) user_id: i32,
    pub(super) media_id: i32,
    pub(super) media_file_id: Option<i32>,
    pub(super) item_id: i32,
    pub(super) episode_id: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) progression: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) locator: Option<serde_json::Value>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumeInfo {
    media_file_id: Option<i32>,
    episode_id: Option<i32>,
    position_seconds: f64,
    duration_seconds: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    season_number: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    episode_number: Option<i32>,
}

/// The episode a series' Play launches (`playback-state.md` rule 30).
#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct NextUp {
    #[serde(skip)]
    media_id: i32,
    episode_id: i32,
    season_number: i32,
    episode_number: i32,
    episode_title: Option<String>,
    still_url: Option<String>,
    media_file_id: i32,
    resuming: bool,
}

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct ContinueItem {
    id: i32,
    media_id: i32,
    media_file_id: Option<i32>,
    item_id: i32,
    episode_id: Option<i32>,
    position_seconds: f64,
    duration_seconds: Option<f64>,
    #[serde(with = "iso_ms")]
    last_played_at: DateTime<Utc>,
    media_title: String,
    media_type: String,
    poster_url: Option<String>,
    fanart_url: Option<String>,
    still_url: Option<String>,
    episode_label: Option<String>,
    release_date: Option<String>,
    progress_percent: f64,
    /// The movie's or series', so a home hero needs no second call.
    overview: Option<String>,
    logo_url: Option<String>,
    rating: Option<f64>,
    genres: sqlx::types::Json<Vec<String>>,
    year: Option<i32>,
    runtime: Option<i32>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryItem {
    id: i32,
    media_id: i32,
    media_file_id: Option<i32>,
    item_id: i32,
    episode_id: Option<i32>,
    position_seconds: f64,
    duration_seconds: Option<f64>,
    completed: bool,
    #[serde(with = "iso_ms")]
    last_played_at: DateTime<Utc>,
    media_title: String,
    media_type: String,
    poster_url: Option<String>,
    fanart_url: Option<String>,
    still_url: Option<String>,
    progress_percent: f64,
    episode_label: Option<String>,
}

#[derive(Serialize)]
pub struct History {
    pub data: Vec<HistoryItem>,
    total: i64,
}

/// An unknown media, episode or file is a 404, never a foreign-key 500.
pub(super) fn fk(e: sqlx::Error) -> AppError {
    match &e {
        sqlx::Error::Database(d) if d.code().as_deref() == Some("23503") => {
            AppError::not_found("not_found")
        }
        _ => e.into(),
    }
}

/// The item a `(mediaId, episodeId?)` pair names; `None` for an unknown or mismatched pair.
pub async fn item_of(db: &PgPool, media: i32, episode: Option<i32>) -> sqlx::Result<Option<i32>> {
    sqlx::query_scalar!(r#"SELECT item_of($1, $2) AS "item""#, media, episode)
        .fetch_one(db)
        .await
}

/// `item_of` for a request: a pair that names several ungrouped items is a 409, not an unknown pair.
pub async fn named_item(
    db: impl sqlx::PgExecutor<'_>,
    media: i32,
    episode: Option<i32>,
) -> Result<Option<i32>, AppError> {
    let row = sqlx::query!(
        r#"SELECT item_of($1, $2) AS "item",
                  (SELECT count(*) FROM items WHERE "mediaId" = $1 AND "groupId" IS NULL) AS "ungrouped!""#,
        media,
        episode
    )
    .fetch_one(db)
    .await?;
    if row.item.is_none() && episode.is_none() && row.ungrouped > 1 {
        return Err(AppError::conflict("errors.ambiguous_item"));
    }
    Ok(row.item)
}

async fn readable_named_item(
    db: &PgPool,
    media: i32,
    episode: Option<i32>,
    vis: &Visibility,
) -> Result<Option<i32>, AppError> {
    let readable: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM media
             WHERE id = $1 AND media_visible("libraryId", type, "ageRating", $2, $3, $4))"#,
    )
    .bind(media)
    .bind(&vis.libs)
    .bind(vis.max_age)
    .bind(vis.unrated)
    .fetch_one(db)
    .await?;
    if readable {
        named_item(db, media, episode).await
    } else {
        Ok(None)
    }
}

/// `named_item`, or the item `item` names when it belongs to `media` and its media is visible
/// (`item-delivery.md` rule 15); a hidden item names none.
pub async fn beat_item(
    db: &PgPool,
    media: i32,
    episode: Option<i32>,
    item: Option<i32>,
    vis: &Visibility,
) -> Result<Option<i32>, AppError> {
    let id = match item {
        Some(id) => id,
        None => match readable_named_item(db, media, episode, vis).await? {
            Some(id) => id,
            None => return Ok(None),
        },
    };
    Ok(sqlx::query_scalar!(
        r#"SELECT i.id FROM items i JOIN editions e ON e.id = i."editionId" JOIN media m ON m.id = i."mediaId"
               WHERE i.id = $1 AND i."mediaId" = $2
                 AND media_visible(m."libraryId", m.type, m."ageRating", $3, $4, $5)"#,
        id,
        media,
        &vis.libs,
        vis.max_age,
        vis.unrated
    )
    .fetch_optional(db)
    .await?)
}

pub async fn find_state(db: &PgPool, user: i32, item: i32) -> sqlx::Result<Option<StateRow>> {
    sqlx::query_as!(
        StateRow,
        r#"SELECT ps.id, ps."createdAt" AS created_at, ps."updatedAt" AS updated_at,
                  ps."positionSeconds" AS position_seconds, ps."durationSeconds" AS duration_seconds,
                  ps.completed, ps."hiddenFromContinueWatching" AS hidden_from_continue_watching,
                  ps."lastPlayedAt" AS last_played_at, ps."playedAt" AS played_at,
                  ps."userId" AS user_id, i."mediaId" AS media_id, ps."mediaFileId" AS media_file_id,
                  i.id AS "item_id!",
                  CASE WHEN i."groupId" IS NOT NULL THEN i.id END AS episode_id,
                  ps.progression, ps.locator AS "locator?: serde_json::Value"
           FROM playback_states ps JOIN items i ON i.id = ps."itemId"
           WHERE ps."userId" = $1 AND ps."itemId" = $2"#,
        user,
        item
    )
    .fetch_optional(db)
    .await
}

pub async fn delete_state(db: &PgPool, user: i32, item: i32) -> sqlx::Result<()> {
    sqlx::query!(
        r#"DELETE FROM playback_states WHERE "userId" = $1 AND "itemId" = $2"#,
        user,
        item
    )
    .execute(db)
    .await
    .map(drop)
}

#[derive(sqlx::FromRow)]
struct ResumeRow {
    media_file_id: Option<i32>,
    episode_id: Option<i32>,
    position_seconds: f64,
    duration_seconds: Option<f64>,
    season_number: Option<i32>,
    episode_number: Option<i32>,
}

pub async fn resume_info(
    db: &PgPool,
    user: i32,
    media: i32,
    vis: &Visibility,
) -> sqlx::Result<Option<ResumeInfo>> {
    let row = sqlx::query_as::<_, ResumeRow>(
        r#"SELECT
             f.id AS media_file_id,
             CASE WHEN e."groupId" IS NOT NULL THEN e.id END AS episode_id,
             ps."positionSeconds" AS position_seconds, ps."durationSeconds" AS duration_seconds,
             s."number" AS season_number, e."number" AS episode_number
           FROM playback_states ps
           JOIN items e ON e.id = ps."itemId"
           JOIN media m ON m.id = e."mediaId"
                AND media_visible(m."libraryId", m.type, m."ageRating", $3, $4, $5)
           LEFT JOIN item_groups s ON s.id = e."groupId"
           LEFT JOIN LATERAL (
             SELECT p."mediaFileId" AS id FROM item_parts p WHERE p."itemId" = e.id
             ORDER BY (p."mediaFileId" = ps."mediaFileId") DESC NULLS LAST,
                      (p."version" = ps."version") DESC NULLS LAST, p."version" DESC, p."position"
             LIMIT 1) f ON true
           WHERE ps."userId" = $1
             AND e."mediaId" = $2
             AND NOT EXISTS (SELECT 1 FROM media am WHERE am.id = e."mediaId" AND am.type = 'album')
             AND ps.completed = false
             AND ps."positionSeconds" > 0
           ORDER BY ps."lastPlayedAt" DESC
           LIMIT 1"#,
    )
    .bind(user)
    .bind(media)
    .bind(&vis.libs)
    .bind(vis.max_age)
    .bind(vis.unrated)
    .fetch_optional(db)
    .await?;
    Ok(row.map(|r| ResumeInfo {
        media_file_id: r.media_file_id,
        episode_id: r.episode_id,
        position_seconds: if r.position_seconds < RESUME_FROM_START_UNDER_SECONDS {
            0.0
        } else {
            r.position_seconds
        },
        duration_seconds: r.duration_seconds.unwrap_or(0.0),
        season_number: r.season_number,
        episode_number: r.episode_number,
    }))
}

/// The next up of each visible seasonal media of `media`, keyed by media id.
pub async fn next_ups(
    db: &PgPool,
    user: i32,
    media: &[i32],
    vis: &Visibility,
) -> sqlx::Result<HashMap<i32, NextUp>> {
    let rows = sqlx::query_as::<_, NextUp>(
        r#"WITH ms AS (
             SELECT m.id FROM media m
             WHERE m.id = ANY($2) AND m.type = ANY($3)
               AND media_visible(m."libraryId", m.type, m."ageRating", $4, $5, $6)
           ),
           resume AS (
             SELECT DISTINCT ON (e."mediaId") e."mediaId", e.id AS item,
                    ps."mediaFileId" AS file, ps."version"
             FROM playback_states ps JOIN items e ON e.id = ps."itemId"
             WHERE ps."userId" = $1 AND e."mediaId" IN (SELECT id FROM ms)
               AND ps.completed = false AND ps."positionSeconds" > 0
             ORDER BY e."mediaId", ps."lastPlayedAt" DESC
           ),
           cand AS (
             SELECT e."mediaId", e.id AS item, s."number" AS gnum, e."number" AS inum,
                    e.title, image_url(e."stillUrl") AS still, f.id AS file,
                    (r.item IS NOT NULL) AS resuming, COALESCE(ps.completed, false) AS done
             FROM ms
             JOIN items e ON e."mediaId" = ms.id
             JOIN item_groups s ON s.id = e."groupId" AND s."number" > 0
             LEFT JOIN playback_states ps ON ps."userId" = $1 AND ps."itemId" = e.id
             LEFT JOIN resume r ON r.item = e.id
             JOIN LATERAL (
               SELECT p."mediaFileId" AS id FROM item_parts p WHERE p."itemId" = e.id
               ORDER BY (p."mediaFileId" = r.file) DESC NULLS LAST,
                        (p."version" = r."version") DESC NULLS LAST, p."version" DESC, p."position"
               LIMIT 1) f ON true
           )
           SELECT DISTINCT ON ("mediaId") "mediaId" AS media_id, item AS episode_id,
                  gnum AS season_number, inum AS episode_number, title AS episode_title,
                  still AS still_url, file AS media_file_id, resuming
           FROM cand
           ORDER BY "mediaId", resuming DESC, done, gnum, inum"#,
    )
    .bind(user)
    .bind(media)
    .bind(MediaKind::seasonal_names())
    .bind(&vis.libs)
    .bind(vis.max_age)
    .bind(vis.unrated)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(|r| (r.media_id, r)).collect())
}

pub async fn watched_episodes(db: &PgPool, user: i32, media: i32) -> sqlx::Result<Vec<i32>> {
    sqlx::query_scalar!(
        r#"SELECT DISTINCT i.id
           FROM playback_states ps JOIN items i ON i.id = ps."itemId"
           WHERE ps."userId" = $1 AND i."mediaId" = $2
             AND ps.completed = true AND i."groupId" IS NOT NULL"#,
        user,
        media
    )
    .fetch_all(db)
    .await
}

/// `(episodeId, percent)` of in-progress episodes, strictly between 0 and 100.
pub async fn episode_progress(db: &PgPool, user: i32, media: i32) -> sqlx::Result<Vec<(i32, f64)>> {
    Ok(sqlx::query!(
        r#"SELECT i.id AS episode_id,
                  ROUND((ps."positionSeconds" / ps."durationSeconds") * 100) AS percent
           FROM playback_states ps JOIN items i ON i.id = ps."itemId"
           WHERE ps."userId" = $1 AND i."mediaId" = $2
             AND i."groupId" IS NOT NULL
             AND ps.completed = false
             AND ps."durationSeconds" > 0
             AND ps."positionSeconds" > 0"#,
        user,
        media
    )
    .fetch_all(db)
    .await?
    .into_iter()
    .filter_map(|r| Some((r.episode_id, r.percent?)))
    .filter(|(_, p)| *p > 0.0 && *p < 100.0)
    .collect())
}

/// Movies and series "next up" merged, newest first. `vis` is the accessible scope.
pub async fn continue_watching(
    db: &PgPool,
    user: i32,
    vis: &Visibility,
    kinds: &Kinds,
) -> sqlx::Result<Vec<ContinueItem>> {
    if vis.is_empty() {
        return Ok(vec![]);
    }
    let mut items = sqlx::query_as::<_, ContinueItem>(
        r#"WITH st AS (
             SELECT ps.id, ps."itemId", ps."mediaFileId", ps."version", ps."positionSeconds",
                    ps."durationSeconds", ps.completed, ps."hiddenFromContinueWatching" AS hidden, ps."lastPlayedAt",
                    i."mediaId", i."groupId", i."number" AS inum, g."number" AS gnum,
                    ed.family
             FROM playback_states ps
             JOIN items i ON i.id = ps."itemId"
             JOIN editions ed ON ed.id = i."editionId"
             LEFT JOIN item_groups g ON g.id = i."groupId"
             -- Only the rows `picked` can keep: grouped items and ungrouped video.
             WHERE ps."userId" = $1 AND (i."groupId" IS NOT NULL OR ed.family = 'video')
           ),
           user_series AS (
             SELECT "mediaId", max("lastPlayedAt") AS "lastPlayedAt"
             FROM st WHERE "groupId" IS NOT NULL AND NOT hidden GROUP BY "mediaId"
           ),
           last_completed AS (
             -- Highest (group, number) among completed items: lastPlayedAt ties when the user
             -- bulk-marks a season.
             SELECT DISTINCT ON ("mediaId") "mediaId", gnum, inum
             FROM st WHERE completed AND "groupId" IS NOT NULL
             ORDER BY "mediaId", gnum DESC, inum DESC
           ),
           in_progress AS (
             SELECT DISTINCT ON ("mediaId") id, "mediaId", "itemId", "mediaFileId", "version",
                    "positionSeconds", "durationSeconds"
             FROM st
             WHERE NOT completed AND "positionSeconds" >= 5 AND "groupId" IS NOT NULL
             ORDER BY "mediaId", "lastPlayedAt" DESC
           ),
           next_item AS (
             SELECT lc."mediaId",
                    (SELECT e.id FROM items e JOIN item_groups s ON s.id = e."groupId"
                     WHERE s."mediaId" = lc."mediaId" AND s."number" > 0
                       AND (s."number" > lc.gnum OR (s."number" = lc.gnum AND e."number" > lc.inum))
                     ORDER BY s."number", e."number" LIMIT 1) AS "itemId"
             FROM last_completed lc
             WHERE lc."mediaId" NOT IN (SELECT "mediaId" FROM in_progress)
           ),
           picked AS (
             SELECT st.id, st."mediaId", st."itemId", st."mediaFileId", st."version",
                    st."positionSeconds", st."durationSeconds", st."lastPlayedAt"
             FROM st
             WHERE st."groupId" IS NULL AND st.family = 'video' AND NOT st.completed AND NOT st.hidden
               AND st."positionSeconds" >= 5
             UNION ALL
             SELECT ip.id, ip."mediaId", ip."itemId", ip."mediaFileId", ip."version",
                    ip."positionSeconds", ip."durationSeconds", us."lastPlayedAt"
             FROM in_progress ip
             JOIN user_series us ON us."mediaId" = ip."mediaId"
             UNION ALL
             SELECT COALESCE(ps.id, 0), ni."mediaId", ni."itemId", NULL::int, NULL::int,
                    COALESCE(ps."positionSeconds", 0), COALESCE(ps."durationSeconds", 0),
                    us."lastPlayedAt"
             FROM next_item ni
             JOIN user_series us ON us."mediaId" = ni."mediaId"
             LEFT JOIN playback_states ps ON ps."userId" = $1 AND ps."itemId" = ni."itemId"
             WHERE ni."itemId" IS NOT NULL AND COALESCE(NOT ps.completed, true)
           )
           SELECT x.id AS id, x."mediaId" AS media_id, x.file AS media_file_id,
                  x.item AS item_id, x."episodeId" AS episode_id, x.pos AS position_seconds,
                  x.dur AS duration_seconds, x."lastPlayedAt" AS last_played_at,
                  x.title AS media_title, x.poster AS poster_url, x.fanart AS fanart_url,
                  x.kind AS media_type, x.still AS still_url, x.label AS episode_label,
                  x.rdate AS release_date, x.overview, x.logo AS logo_url, x.rating,
                  x.genres, x.year, x.runtime,
                  CASE WHEN COALESCE(x.dur, 0) > 0 THEN ROUND((x.pos / x.dur) * 100)
                       ELSE 0 END AS progress_percent
           FROM (
             SELECT c.id, c."mediaId", e.id AS item, f.id AS file, c.pos, c.dur, c."lastPlayedAt",
                    CASE WHEN e."groupId" IS NOT NULL THEN e.id END AS "episodeId",
                    m.title, image_url(m."posterUrl") AS poster, image_url(m."fanartUrl") AS fanart,
                    m.type AS kind, m.overview, image_url(m."logoUrl") AS logo, m.rating,
                    COALESCE(m.genres, '[]') AS genres, m.year, m.runtime,
                    image_url(e."stillUrl") AS still,
                    to_char(CASE WHEN e."groupId" IS NOT NULL THEN e."airDate"
                                 ELSE (SELECT d.date FROM media_release_dates d
                                       WHERE d."mediaId" = m.id AND d.kind = 'release') END,
                            'YYYY-MM-DD') AS rdate,
                    CASE WHEN e."groupId" IS NOT NULL
                         THEN 'S' || LPAD(s."number"::text, 2, '0') || 'E' || LPAD(e."number"::text, 2, '0')
                              || COALESCE(' - ' || e.title, '') END AS label
             FROM (SELECT id, "mediaId", "itemId", "mediaFileId", "version", "positionSeconds" AS pos,
                          "durationSeconds" AS dur, "lastPlayedAt" FROM picked) c
             JOIN media m ON m.id = c."mediaId" AND m.type = ANY($4)
                  AND media_visible(m."libraryId", m.type, m."ageRating", $2, $5, $6)
             JOIN items e ON e.id = c."itemId"
             LEFT JOIN item_groups s ON s.id = e."groupId"
             LEFT JOIN LATERAL (
               SELECT p."mediaFileId" AS id FROM item_parts p WHERE p."itemId" = e.id
               ORDER BY (p."mediaFileId" = c."mediaFileId") DESC NULLS LAST,
                        (p."version" = c."version") DESC NULLS LAST, p."version" DESC, p."position"
               LIMIT 1) f ON true
             WHERE f.id IS NOT NULL
           ) x
           ORDER BY date_trunc('milliseconds', x."lastPlayedAt") DESC, x.kind, x."mediaId"
           LIMIT $3"#,
    )
    .bind(user)
    .bind(&vis.libs)
    .bind(CONTINUE_MAX as i64)
    .bind(kinds.names())
    .bind(vis.max_age)
    .bind(vis.unrated)
    .fetch_all(db)
    .await?;
    for i in &mut items {
        if i.position_seconds < RESUME_FROM_START_UNDER_SECONDS {
            i.position_seconds = 0.0;
            i.progress_percent = 0.0;
        }
    }
    Ok(items)
}

pub async fn history(
    db: &PgPool,
    user: i32,
    page: i64,
    limit: i64,
    vis: &Visibility,
    kinds: &Kinds,
) -> sqlx::Result<History> {
    if vis.is_empty() {
        return Ok(History {
            data: vec![],
            total: 0,
        });
    }
    let total = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "cnt!"
           FROM playback_states ps JOIN items i ON i.id = ps."itemId"
           WHERE ps."userId" = $1 AND ps."playedAt" IS NOT NULL
             AND EXISTS (SELECT 1 FROM media mAcl WHERE mAcl.id = i."mediaId"
                         AND media_visible(mAcl."libraryId", mAcl.type, mAcl."ageRating", $2, $4, $5)
                         AND mAcl.type = ANY($3))"#,
        user,
        &vis.libs,
        &kinds.names(),
        vis.max_age,
        vis.unrated
    )
    .fetch_one(db)
    .await?;
    let data = sqlx::query_as!(
        HistoryItem,
        r#"SELECT
             ps.id, e."mediaId" AS "media_id!", ps."mediaFileId" AS media_file_id,
             e.id AS "item_id!",
             CASE WHEN e."groupId" IS NOT NULL THEN e.id END AS episode_id,
             ps."positionSeconds" AS position_seconds, ps."durationSeconds" AS duration_seconds,
             ps.completed,
             ps."lastPlayedAt" AS last_played_at,
             m.title AS media_title, m.type AS "media_type!",
             image_url(m."posterUrl") AS poster_url, image_url(m."fanartUrl") AS fanart_url, image_url(e."stillUrl") AS still_url,
             CASE WHEN ps."durationSeconds" > 0
                  THEN ROUND((ps."positionSeconds" / ps."durationSeconds") * 100)
                  ELSE 0 END AS "progress_percent!",
             CASE WHEN e."groupId" IS NOT NULL
                  THEN 'S' || LPAD(s."number"::text, 2, '0') || 'E' || LPAD(e."number"::text, 2, '0')
                       || COALESCE(' - ' || e.title, '')
                  ELSE NULL END AS episode_label
           FROM playback_states ps
           JOIN items e ON e.id = ps."itemId"
           JOIN media m ON m.id = e."mediaId"
           LEFT JOIN item_groups s ON s.id = e."groupId"
           WHERE ps."userId" = $1 AND ps."playedAt" IS NOT NULL
             AND media_visible(m."libraryId", m.type, m."ageRating", $4, $6, $7)
             AND m.type = ANY($5)
           ORDER BY ps."playedAt" DESC
           LIMIT $2 OFFSET $3"#,
        user,
        limit,
        (page - 1).saturating_mul(limit),
        &vis.libs,
        &kinds.names(),
        vis.max_age,
        vis.unrated
    )
    .fetch_all(db)
    .await?;
    Ok(History { data, total })
}

pub async fn watched_media_ids(db: &PgPool, user: i32, vis: &Visibility) -> sqlx::Result<Vec<i32>> {
    if vis.is_empty() {
        return Ok(vec![]);
    }
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT m.id FROM media m
           WHERE media_visible(m."libraryId", m.type, m."ageRating", $2, $3, $4) AND ({})"#,
        crate::media::watched::predicate("$1", "m")
    )))
    .bind(user)
    .bind(&vis.libs)
    .bind(vis.max_age)
    .bind(vis.unrated)
    .fetch_all(db)
    .await
}

pub async fn hide(db: &PgPool, user: i32, media: i32) -> sqlx::Result<()> {
    sqlx::query!(
        r#"UPDATE playback_states SET "hiddenFromContinueWatching" = true
           WHERE "userId" = $1 AND "itemId" IN (SELECT id FROM items WHERE "mediaId" = $2)"#,
        user,
        media
    )
    .execute(db)
    .await
    .map(drop)
}

pub async fn dismiss(db: &PgPool, user: i32, media: i32) -> sqlx::Result<()> {
    sqlx::query!(
        r#"INSERT INTO recommendation_dismissals ("userId", "mediaId") VALUES ($1, $2)
           ON CONFLICT DO NOTHING"#,
        user,
        media
    )
    .execute(db)
    .await
    .map(drop)
}

pub async fn count_dismissals(db: &PgPool, user: i32) -> sqlx::Result<i64> {
    sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!" FROM recommendation_dismissals WHERE "userId" = $1"#,
        user
    )
    .fetch_one(db)
    .await
}

pub async fn reset_dismissals(db: &PgPool, user: i32) -> sqlx::Result<u64> {
    sqlx::query!(
        r#"DELETE FROM recommendation_dismissals WHERE "userId" = $1"#,
        user
    )
    .execute(db)
    .await
    .map(|r| r.rows_affected())
}

pub async fn media_exists(db: &PgPool, media: i32) -> sqlx::Result<bool> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS(SELECT 1 FROM media WHERE id = $1) AS "e!""#,
        media
    )
    .fetch_one(db)
    .await
}

/// `Some(mediaId)` of an existing season.
pub async fn season_media(db: &PgPool, season: i32) -> sqlx::Result<Option<i32>> {
    sqlx::query_scalar!(r#"SELECT "mediaId" FROM item_groups WHERE id = $1"#, season)
        .fetch_optional(db)
        .await
}
