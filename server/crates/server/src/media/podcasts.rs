//! The `podcast` object of a show's payload and the episodes merged onto it (`docs/spec/podcasts.md`).
use crate::{acquisition::journal::Status, libraries::Visibility};
use chrono::{DateTime, Utc};
use fliks_domain::podcasts::provider::Episode;
use serde_json::Value;
use sqlx::{PgConnection, PgPool};
use std::collections::{HashMap, HashSet};

/// The show's audio edition, made when it has none.
pub(crate) async fn audio_edition(c: &mut PgConnection, media: i32) -> sqlx::Result<i32> {
    if let Some(id) = sqlx::query_scalar(
        r#"SELECT id FROM editions WHERE "mediaId" = $1 AND family = 'audio' ORDER BY id LIMIT 1"#,
    )
    .bind(media)
    .fetch_optional(&mut *c)
    .await?
    {
        return Ok(id);
    }
    sqlx::query_scalar(
        r#"INSERT INTO editions ("mediaId", family) VALUES ($1, 'audio') RETURNING id"#,
    )
    .bind(media)
    .fetch_one(c)
    .await
}

/// Merges `episodes` onto the show by guid: a known one is refreshed, a new one is adopted by the local
/// file of the same flattened title or becomes an item. A new episode is monitored when the show is and
/// it is newer than every feed episode known; on a show with none (its first read) the newest
/// `keepLast` (else one) are. Returns the number of new episodes.
pub(crate) async fn merge_episodes(
    c: &mut PgConnection,
    media: i32,
    episodes: &[Episode],
) -> sqlx::Result<usize> {
    if episodes.is_empty() {
        return Ok(0);
    }
    let guids: Vec<&str> = episodes.iter().map(|e| e.guid.as_str()).collect();
    let titles: Vec<&str> = episodes.iter().map(|e| e.title.as_str()).collect();
    let dates: Vec<DateTime<Utc>> = episodes.iter().map(|e| e.published_at).collect();
    let durations: Vec<Option<i32>> = episodes.iter().map(|e| e.duration_seconds).collect();
    let enclosures: Vec<Option<&str>> = episodes
        .iter()
        .map(|e| e.enclosure_url.as_deref())
        .collect();
    let numbers: Vec<Option<i32>> = episodes.iter().map(|e| e.number).collect();
    let (cutoff, monitored, keep): (Option<DateTime<Utc>>, bool, Option<i32>) = sqlx::query_as(
        r#"SELECT (SELECT max("publishedAt") FROM podcast_episodes WHERE "mediaId" = m.id AND guid IS NOT NULL), m.monitored,
                  (SELECT "keepLast" FROM podcast_details WHERE "mediaId" = m.id)
           FROM media m WHERE m.id = $1"#,
    )
    .bind(media)
    .fetch_one(&mut *c)
    .await?;
    let known: HashSet<String> = sqlx::query_scalar(
        r#"SELECT guid FROM podcast_episodes WHERE "mediaId" = $1 AND guid = ANY($2)"#,
    )
    .bind(media)
    .bind(&guids)
    .fetch_all(&mut *c)
    .await?
    .into_iter()
    .collect();
    sqlx::query(
        r#"UPDATE podcast_episodes e SET number = u.number, "publishedAt" = u.at,
             "durationSeconds" = COALESCE(u.dur, e."durationSeconds"), "enclosureUrl" = COALESCE(u.url, e."enclosureUrl")
           FROM UNNEST($2::text[], $3::int[], $4::timestamptz[], $5::int[], $6::text[]) AS u(guid, number, at, dur, url)
           WHERE e."mediaId" = $1 AND e.guid = u.guid
             AND (e.number, e."publishedAt", e."durationSeconds", e."enclosureUrl")
               IS DISTINCT FROM (u.number, u.at, COALESCE(u.dur, e."durationSeconds"), COALESCE(u.url, e."enclosureUrl"))"#,
    )
    .bind(media)
    .bind(&guids)
    .bind(&numbers)
    .bind(&dates)
    .bind(&durations)
    .bind(&enclosures)
    .execute(&mut *c)
    .await?;
    sqlx::query(
        r#"UPDATE items i SET title = n.title, "airDate" = n.air, number = n.number
           FROM (SELECT i.id,
                   CASE WHEN 'title' = ANY(i."lockedFields") THEN i.title ELSE u.title END AS title,
                   CASE WHEN 'airDate' = ANY(i."lockedFields") THEN i."airDate" ELSE u.at::date END AS air,
                   u.number
                 FROM UNNEST($2::text[], $3::text[], $4::timestamptz[], $5::int[]) AS u(guid, title, at, number)
                 JOIN podcast_episodes e ON e."mediaId" = $1 AND e.guid = u.guid
                 JOIN items i ON i.id = e."itemId") n
           WHERE i.id = n.id AND (i.title, i."airDate", i.number) IS DISTINCT FROM (n.title, n.air, n.number)"#,
    )
    .bind(media)
    .bind(&guids)
    .bind(&titles)
    .bind(&dates)
    .bind(&numbers)
    .execute(&mut *c)
    .await?;
    let mut fresh: Vec<&Episode> = episodes
        .iter()
        .filter(|e| !known.contains(&e.guid))
        .collect();
    adopt_local(&mut *c, media, &mut fresh).await?;
    if fresh.is_empty() {
        return Ok(0);
    }
    fresh.sort_by_key(|e| std::cmp::Reverse(e.published_at));
    let top = usize::try_from(keep.unwrap_or(1)).unwrap_or(1);
    let flags: Vec<bool> = fresh
        .iter()
        .enumerate()
        .map(|(rank, e)| monitored && cutoff.map_or(rank < top, |c| e.published_at > c))
        .collect();
    let edition = audio_edition(&mut *c, media).await?;
    let ids: Vec<i32> = sqlx::query_scalar(
        r#"SELECT nextval(pg_get_serial_sequence('items', 'id'))::int FROM generate_series(1, $1::int)"#,
    )
    .bind(fresh.len() as i32)
    .fetch_all(&mut *c)
    .await?;
    let f_titles: Vec<&str> = fresh.iter().map(|e| e.title.as_str()).collect();
    let f_dates: Vec<DateTime<Utc>> = fresh.iter().map(|e| e.published_at).collect();
    let f_numbers: Vec<Option<i32>> = fresh.iter().map(|e| e.number).collect();
    sqlx::query(
        r#"INSERT INTO items (id, "mediaId", "editionId", monitored, title, "airDate", number)
           SELECT u.id, $1, $2, u.mon, u.title, u.at::date, u.number
           FROM UNNEST($3::int[], $4::text[], $5::timestamptz[], $6::bool[], $7::int[]) AS u(id, title, at, mon, number)"#,
    )
    .bind(media)
    .bind(edition)
    .bind(&ids)
    .bind(&f_titles)
    .bind(&f_dates)
    .bind(&flags)
    .bind(&f_numbers)
    .execute(&mut *c)
    .await?;
    let f_guids: Vec<&str> = fresh.iter().map(|e| e.guid.as_str()).collect();
    let f_durations: Vec<Option<i32>> = fresh.iter().map(|e| e.duration_seconds).collect();
    let f_urls: Vec<Option<&str>> = fresh.iter().map(|e| e.enclosure_url.as_deref()).collect();
    sqlx::query(
        r#"INSERT INTO podcast_episodes ("itemId", "mediaId", guid, number, "publishedAt", "durationSeconds", "enclosureUrl")
           SELECT u.id, $1, u.guid, u.number, u.at, u.dur, u.url
           FROM UNNEST($2::int[], $3::text[], $4::int[], $5::timestamptz[], $6::int[], $7::text[])
             AS u(id, guid, number, at, dur, url)"#,
    )
    .bind(media)
    .bind(&ids)
    .bind(&f_guids)
    .bind(&f_numbers)
    .bind(&f_dates)
    .bind(&f_durations)
    .bind(&f_urls)
    .execute(&mut *c)
    .await?;
    Ok(fresh.len())
}

/// The `podcast` object: the show's facts, its retention and its episodes, newest first, with the
/// caller's progress; `vis` decides what is listed.
pub(crate) async fn detail(
    db: &PgPool,
    id: i32,
    uid: Option<i32>,
    vis: &Visibility,
    acq: &Status,
) -> Result<Value, sqlx::Error> {
    let mut out: Value = sqlx::query_scalar(
        r#"SELECT jsonb_build_object('author', d.author, 'feedUrl', d."feedUrl", 'language', d."originalLanguage",
             'refreshedAt', iso_ms(d."refreshedAt"), 'keepLast', d."keepLast",
             'deletePlayed', COALESCE(d."deletePlayed", false),
             'episodeCount', (SELECT count(*) FROM podcast_episodes e WHERE e."mediaId" = m.id))
           FROM media m LEFT JOIN podcast_details d ON d."mediaId" = m.id WHERE m.id = $1"#,
    )
    .bind(id)
    .fetch_one(db)
    .await?;
    let episodes: Value = sqlx::query_scalar(
        r#"SELECT COALESCE(jsonb_agg(j ORDER BY at DESC NULLS LAST, iid DESC), '[]'::jsonb) FROM (
  SELECT i.id AS iid, COALESCE(e."publishedAt", i."airDate"::timestamptz) AS at, jsonb_build_object(
    'itemId', i.id, 'guid', e.guid, 'title', COALESCE(i.title, ''), 'number', e.number,
    'publishedAt', iso_ms(COALESCE(e."publishedAt", i."airDate"::timestamptz)),
    'durationSeconds', COALESCE(e."durationSeconds"::float8, pf.dur),
    'hasFile', pf.id IS NOT NULL, 'mediaFileId', pf.id, 'monitored', i.monitored,
    'positionSeconds', COALESCE(ps."positionSeconds", 0), 'played', COALESCE(ps.completed, false),
    'lastPlayedAt', iso_ms(ps."lastPlayedAt")) AS j
  FROM items i JOIN media m ON m.id = i."mediaId"
  LEFT JOIN podcast_episodes e ON e."itemId" = i.id
  LEFT JOIN LATERAL (SELECT f.id, (f."streamInfo"->>'durationSeconds')::float8 AS dur
      FROM item_parts p JOIN media_files f ON f.id = p."mediaFileId"
      WHERE p."itemId" = i.id ORDER BY p.version LIMIT 1) pf ON true
  LEFT JOIN LATERAL (SELECT s."positionSeconds", s.completed, s."lastPlayedAt" FROM playback_states s
      WHERE s."userId" = $2 AND s."itemId" = i.id ORDER BY s."lastPlayedAt" DESC LIMIT 1) ps ON true
  WHERE i."mediaId" = $1 AND media_visible(m."libraryId", m.type, m."ageRating", $3, $4, $5)) x"#,
    )
    .bind(id)
    .bind(uid)
    .bind(&vis.libs)
    .bind(vis.max_age)
    .bind(vis.unrated)
    .fetch_one(db)
    .await?;
    out["episodes"] = episodes;
    crate::acquisition::journal::attach_items(&mut out["episodes"], acq);
    Ok(out)
}

/// Gives the feed identity to the local file whose flattened title an episode of `fresh` has, and drops
/// that episode from `fresh`: the file is the episode, not a second one.
async fn adopt_local(
    c: &mut PgConnection,
    media: i32,
    fresh: &mut Vec<&Episode>,
) -> sqlx::Result<()> {
    let rows: Vec<(i32, Option<String>)> = sqlx::query_as(
        r#"SELECT i.id, i.title FROM podcast_episodes e JOIN items i ON i.id = e."itemId"
           WHERE e."mediaId" = $1 AND e.guid IS NULL ORDER BY i.id"#,
    )
    .bind(media)
    .fetch_all(&mut *c)
    .await?;
    let mut local: HashMap<String, i32> = HashMap::new();
    for (id, title) in rows {
        let key = crate::ingest::podcasts::flat(&title.unwrap_or_default());
        if !key.is_empty() {
            local.entry(key).or_insert(id);
        }
    }
    if local.is_empty() {
        return Ok(());
    }
    let mut adopted = vec![];
    for (n, e) in fresh.iter().enumerate() {
        let Some(item) = local.remove(&crate::ingest::podcasts::flat(&e.title)) else {
            continue;
        };
        sqlx::query(
            r#"UPDATE podcast_episodes SET guid = $2, number = $3, "publishedAt" = $4,
                 "durationSeconds" = COALESCE("durationSeconds", $5), "enclosureUrl" = $6 WHERE "itemId" = $1"#,
        )
        .bind(item)
        .bind(&e.guid)
        .bind(e.number)
        .bind(e.published_at)
        .bind(e.duration_seconds)
        .bind(&e.enclosure_url)
        .execute(&mut *c)
        .await?;
        sqlx::query(
            r#"UPDATE items SET "airDate" = $2::timestamptz::date, number = $3 WHERE id = $1"#,
        )
        .bind(item)
        .bind(e.published_at)
        .bind(e.number)
        .execute(&mut *c)
        .await?;
        adopted.push(n);
    }
    for n in adopted.into_iter().rev() {
        fresh.remove(n);
    }
    Ok(())
}
