//! Playlist items: list, add, remove and reorder (`docs/spec/playlists.md` rules 13-15, 28-35).
use super::{
    access::{Playlist, Role, assert_role, not_found},
    changed, smart,
};
use crate::{
    http::{
        AppError,
        auth::Authed,
        validate::{PathParams, ValidJson},
    },
    libraries::{Visibility, paths_visible, visibility},
    media::external_ids,
    state::AppState,
};
use axum::{Json, extract::State, http::StatusCode};
use chrono::{DateTime, Utc};
use fliks_domain::media::kind::MediaKind;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, types::Json as Jsonb};
use std::collections::HashSet;

const DUPLICATE: &str = "errors.media_already_in_playlist";

fn writable(p: &Playlist) -> Result<(), AppError> {
    if p.is_smart() {
        return Err(AppError::bad_request("errors.playlist_smart_readonly"));
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AddDto {
    episode_id: Option<i32>,
    season_id: Option<i32>,
    media_id: Option<i32>,
    item_id: Option<i32>,
    collection_id: Option<i32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReorderDto {
    item_ids: Vec<i32>,
}

/// `to_jsonb` renders timestamptz with an offset; the API wants `YYYY-MM-DDTHH:MM:SS.mmmZ`.
fn iso_times(v: &mut Value) {
    let Some(o) = v.as_object_mut() else { return };
    for k in [
        "createdAt",
        "updatedAt",
        "metadataRefreshedAt",
        "markersScannedAt",
    ] {
        let parsed = o
            .get(k)
            .and_then(Value::as_str)
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok());
        if let Some(t) = parsed {
            o.insert(
                k.into(),
                fliks_domain::js::iso(t.with_timezone(&Utc)).into(),
            );
        }
    }
}

/// `path.join(base, rest)` for the `Media.path` getter.
fn node_join(base: &str, rest: &str) -> String {
    let abs = base.starts_with('/');
    let mut parts: Vec<&str> = vec![];
    for seg in base.split('/').chain(rest.split('/')) {
        match seg {
            "" | "." => {}
            ".." if parts.last().is_some_and(|p| *p != "..") => {
                parts.pop();
            }
            ".." if abs => {}
            s => parts.push(s),
        }
    }
    let joined = parts.join("/");
    match (abs, joined.is_empty()) {
        (true, _) => format!("/{joined}"),
        (false, true) => ".".into(),
        _ => joined,
    }
}

struct Joined {
    media: Value,
    library: Value,
    quality: Option<Value>,
    language: Option<Value>,
    metadata: Option<Value>,
}

/// The `Media` entity with its eager relations, absolute paths dropped.
fn media_json(j: Joined, paths: bool) -> Value {
    let (mut media, mut library) = (j.media, j.library);
    iso_times(&mut media);
    iso_times(&mut library);
    let lib_path = library["path"]
        .as_str()
        .filter(|p| !p.is_empty())
        .map(String::from);
    let path = lib_path.map(
        |lp| match media["folderName"].as_str().filter(|f| !f.is_empty()) {
            Some(f) => node_join(&lp, f),
            None => lp,
        },
    );
    if !paths && let Some(l) = library.as_object_mut() {
        l.remove("path");
    }
    let rel = |v: Option<Value>| {
        v.map(|mut v| {
            iso_times(&mut v);
            v
        })
        .unwrap_or(Value::Null)
    };
    let metadata = j.metadata.map(|mut m| {
        iso_times(&mut m);
        for k in ["budget", "revenue"] {
            if let Some(n) = m.get(k).filter(|n| n.is_number()).map(Value::to_string) {
                m[k] = n.into();
            }
        }
        m
    });
    let o = media.as_object_mut().expect("media is an object");
    o.insert("library".into(), library);
    o.insert("qualityProfile".into(), rel(j.quality));
    o.insert("languageProfile".into(), rel(j.language));
    o.insert("metadata".into(), metadata.unwrap_or(Value::Null));
    if paths {
        o.insert("path".into(), path.into());
    }
    media
}

fn progress(completed: Option<bool>, position: Option<f64>, duration: Option<f64>) -> (i64, bool) {
    match (completed, position, duration) {
        (None, ..) => (0, false),
        (Some(true), ..) => (100, true),
        (_, Some(p), Some(d)) if d > 0.0 => ((p / d * 100.0).round().min(100.0) as i64, false),
        _ => (0, false),
    }
}

#[utoipa::path(get, path = "/api/playlists/{id}/items", responses((status = 200)))]
pub async fn items(
    State(st): State<AppState>,
    a: Authed,
    PathParams(id): PathParams<i32>,
) -> Result<Json<Vec<Value>>, AppError> {
    let (playlist, _) = assert_role(&st.db, a.user.id, id, Role::Viewer).await?;
    let vis = visibility(&st.db, &a).await?;
    let paths = paths_visible(&a.perms);
    let smart_ids = match &playlist.rules {
        Some(r) => Some(smart::evaluate(&st.db, playlist.owner_id, &vis, &r.0).await?),
        None => None,
    };
    let rows = sqlx::query!(
        r#"WITH pi AS (
             SELECT id, "itemId", position, "addedById" FROM playlist_items WHERE "playlistId" = $1 AND $7::int[] IS NULL
             UNION ALL
             SELECT t.i, t.i, (t.n - 1)::int, NULL::int FROM unnest($7::int[]) WITH ORDINALITY AS t(i, n)
           )
           SELECT pi.id AS "item_id!", pi."itemId" AS "track_item!", (m.type = 'album') AS "is_track!",
                  pi.position AS "position!", pi."addedById" AS added_by_id,
                  jsonb_build_object(
                    'id', m.id, 'createdAt', m."createdAt", 'updatedAt', m."updatedAt", 'title', m.title,
                    'originalTitle', m."originalTitle", 'year', m.year, 'type', m.type, 'overview', m.overview,
                    'status', m.status, 'monitored', m.monitored, 'preferredProvider', m."preferredProvider",
                    'folderName', m."folderName", 'posterUrl', image_url(m."posterUrl"),
                    'metadataRefreshedAt', m."metadataRefreshedAt", 'fanartUrl', image_url(m."fanartUrl"),
                    'rating', m.rating, 'genres', m.genres, 'runtime', m.runtime,
                    'contentRating', m."contentRating", 'ageRating', m."ageRating", 'libraryId', m."libraryId",
                    'languageProfileId', m."languageProfileId", 'addedById', m."addedById",
                    'alternativeTitles', m."alternativeTitles", 'additionalFanartUrls', image_urls(m."additionalFanartUrls"),
                    'logoUrl', image_url(m."logoUrl")) || jsonb_build_object(
                    'tmdbId', ids.tmdb, 'imdbId', ids.imdb, 'tvdbId', ids.tvdb,
                    'tmdbCollectionId', coll.tmdb_id, 'tmdbCollectionName', coll.name,
                    'releaseDate', dates.release_date, 'inCinemas', dates.cinema_date,
                    'digitalRelease', dates.digital_date, 'physicalRelease', dates.physical_date,
                    'qualityProfileId', w."qualityProfileId", 'minimumAvailability', w."minimumAvailability") AS "media!: Jsonb<Value>",
                  jsonb_build_object('id', l.id, 'createdAt', l."createdAt", 'updatedAt', l."updatedAt",
                    'name', l.name, 'icon', l.icon, 'color', l.color, 'mediaTypes', l."mediaTypes",
                    'preferredProvider', NULL, 'providerOrder', l."providerOrder", 'path', df.path, 'label', NULL,
                    'metadataLanguage', l."metadataLanguage", 'metadataRegion', l."metadataRegion",
                    'defaultQualityProfileId', l."defaultQualityProfileId",
                    'defaultLanguageProfileId', l."defaultLanguageProfileId") AS "library!: Jsonb<Value>",
                  CASE WHEN q.id IS NOT NULL THEN jsonb_build_object(
                    'id', q.id, 'createdAt', q."createdAt", 'updatedAt', q."updatedAt", 'name', q.name,
                    'cutoff', q.cutoff, 'items', q.items, 'upgradeAllowed', q."upgradeAllowed",
                    'resolutionUpgradeOnly', q."resolutionUpgradeOnly",
                    'minCustomFormatScore', q."minCustomFormatScore") END AS "quality: Jsonb<Value>",
                  CASE WHEN lp.id IS NOT NULL THEN jsonb_build_object(
                    'id', lp.id, 'createdAt', lp."createdAt", 'updatedAt', lp."updatedAt", 'name', lp.name,
                    'audioLanguages', lp."audioLanguages", 'subtitleLanguages', lp."subtitleLanguages") END
                    AS "language: Jsonb<Value>",
                  CASE WHEN md.id IS NOT NULL THEN jsonb_build_object(
                    'id', md.id, 'createdAt', md."createdAt", 'updatedAt', md."updatedAt", 'budget', md.budget,
                    'revenue', md.revenue, 'tagline', md.tagline, 'popularity', md.popularity,
                    'voteCount', md."voteCount", 'originalLanguage', md."originalLanguage",
                    'productionCountries', md."productionCountries", 'productionCompanies', md."productionCompanies",
                    'videos', md.videos, 'keywords', md.keywords)
                  WHEN sd.id IS NOT NULL THEN jsonb_build_object(
                    'id', sd.id, 'createdAt', sd."createdAt", 'updatedAt', sd."updatedAt", 'budget', NULL,
                    'revenue', NULL, 'tagline', sd.tagline, 'popularity', sd.popularity,
                    'voteCount', sd."voteCount", 'originalLanguage', sd."originalLanguage",
                    'productionCountries', sd."productionCountries", 'productionCompanies', sd."productionCompanies",
                    'videos', sd.videos, 'keywords', sd.keywords) END AS "metadata: Jsonb<Value>",
                  CASE WHEN e."groupId" IS NOT NULL THEN jsonb_build_object(
                    'id', e.id, 'createdAt', e."createdAt", 'updatedAt', e."updatedAt",
                    'episodeNumber', e."number", 'endEpisodeNumber', e."endNumber", 'title', e.title,
                    'overview', e.overview, 'airDate', e."airDate", 'runtime', e.runtime,
                    'monitored', e.monitored, 'hasFile', EXISTS (SELECT 1 FROM item_parts ip WHERE ip."itemId" = e.id), 'stillUrl', image_url(e."stillUrl"),
                    'markersScannedAt', e."markersScannedAt", 'seasonId', e."groupId") END AS "episode: Jsonb<Value>",
                  CASE WHEN s.id IS NOT NULL THEN jsonb_build_object(
                    'id', s.id, 'createdAt', s."createdAt", 'updatedAt', s."updatedAt",
                    'seasonNumber', s."number", 'monitored', s.monitored,
                    'preferredProvider', s."preferredProvider", 'mediaId', s."mediaId",
                    'posterUrl', image_url(s."posterUrl"), 'overview', s.overview, 'airDate', s."airDate") END AS "season: Jsonb<Value>",
                  ps.completed AS "completed?", ps."positionSeconds" AS "position_seconds?",
                  ps."durationSeconds" AS duration_seconds
           FROM pi
           JOIN items e ON e.id = pi."itemId"
           JOIN media m ON m.id = e."mediaId" AND m.type = ANY($8)
             AND media_visible(m."libraryId", m.type, m."ageRating", $2, $9, $10)
           JOIN libraries l ON l.id = m."libraryId"
           LEFT JOIN library_default_folders df ON df."libraryId" = l.id
           LEFT JOIN LATERAL (SELECT max(value) FILTER (WHERE provider = $4)::int AS tmdb,
             max(value) FILTER (WHERE provider = $5)::int AS tvdb,
             max(value) FILTER (WHERE provider = $6) AS imdb
           FROM media_external_ids WHERE "mediaId" = m.id) ids ON true
           LEFT JOIN LATERAL (SELECT max(date) FILTER (WHERE kind = 'cinema') AS cinema_date,
                        max(date) FILTER (WHERE kind = 'digital') AS digital_date,
                        max(date) FILTER (WHERE kind = 'physical') AS physical_date,
                        max(date) FILTER (WHERE kind = 'release') AS release_date
                      FROM media_release_dates WHERE "mediaId" = m.id AND "editionId" IS NULL) dates ON true
           LEFT JOIN wants w ON w."mediaId" = m.id AND w.family = 'video'
           LEFT JOIN quality_profiles q ON q.id = w."qualityProfileId"
           LEFT JOIN language_profiles lp ON lp.id = m."languageProfileId"
           LEFT JOIN movie_details md ON md."mediaId" = m.id
           LEFT JOIN series_details sd ON sd."mediaId" = m.id
           LEFT JOIN LATERAL (SELECT c.id AS cid, x.value::int AS tmdb_id, NULLIF(c.name, '') AS name
             FROM collection_entries e JOIN collections c ON c.id = e."collectionId"
             JOIN collection_external_ids x ON x."collectionId" = c.id AND x.provider = 'tmdb'
             WHERE e."mediaId" = m.id AND e."itemId" IS NULL ORDER BY c.id LIMIT 1) coll ON true
           LEFT JOIN item_groups s ON s.id = e."groupId"
           LEFT JOIN playback_states ps ON ps."userId" = $3 AND ps."itemId" = pi."itemId"
           ORDER BY pi.position, pi.id"#,
        id,
        &vis.libs,
        a.user.id,
        external_ids::TMDB,
        external_ids::TVDB,
        external_ids::IMDB,
        smart_ids.as_deref() as Option<&[i32]>,
        &a.kinds.names(),
        vis.max_age,
        vis.unrated
    )
    .fetch_all(&st.db)
    .await?;
    let track_items: Vec<i32> = rows
        .iter()
        .filter(|r| r.is_track)
        .map(|r| r.track_item)
        .collect();
    let mut tracks =
        crate::media::music::playlist_tracks(&st.db, Some(a.user.id), &vis, &track_items).await?;
    Ok(Json(
        rows.into_iter()
            .map(|r| {
                let track = tracks.remove(&r.track_item).filter(|_| r.is_track);
                let (percent, watched) =
                    progress(r.completed, r.position_seconds, r.duration_seconds);
                let episode = r.episode.map(|Jsonb(mut e)| {
                    iso_times(&mut e);
                    let mut season = r.season.map(|s| s.0).unwrap_or(Value::Null);
                    iso_times(&mut season);
                    e["season"] = season;
                    e
                });
                let media = media_json(
                    Joined {
                        media: r.media.0,
                        library: r.library.0,
                        quality: r.quality.map(|j| j.0),
                        language: r.language.map(|j| j.0),
                        metadata: r.metadata.map(|j| j.0),
                    },
                    paths,
                );
                let mut out = json!({
                    "itemId": r.item_id, "position": r.position, "addedById": r.added_by_id,
                    "media": media, "episode": episode,
                    "progressPercent": percent, "watched": watched,
                });
                if let Some(t) = track {
                    out["track"] = t;
                }
                out
            })
            .collect(),
    ))
}

async fn assert_series(c: &mut PgConnection, id: i32, vis: &Visibility) -> Result<(), AppError> {
    let ok = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM media WHERE id = $1 AND type = ANY($3)
             AND media_visible("libraryId", type, "ageRating", $2, $4, $5)) AS "e!""#,
        id,
        &vis.libs,
        &MediaKind::seasonal_names() as &[&str],
        vis.max_age,
        vis.unrated
    )
    .fetch_one(c)
    .await?;
    ok.then_some(())
        .ok_or_else(|| AppError::not_found(format!("Series #{id} not found")))
}

/// The queue takes films and episodes (rule 60).
fn queue_takes(queue: bool, kind: &str) -> Result<(), AppError> {
    if queue && !crate::db::kind(kind)?.is_video() {
        return Err(AppError::bad_request("errors.playlist_queue_kind"));
    }
    Ok(())
}

/// What a bulk add to the queue keeps: the unfinished playable items, or for a rewatch all of
/// the playable ones.
async fn playable(c: &mut PgConnection, user: i32, targets: Vec<i32>) -> sqlx::Result<Vec<i32>> {
    let rows = sqlx::query!(
        r#"SELECT t.id AS "id!", COALESCE(ps.completed, false) AS "done!"
           FROM unnest($2::int[]) WITH ORDINALITY AS t(id, n)
           LEFT JOIN playback_states ps ON ps."userId" = $1 AND ps."itemId" = t.id
           WHERE item_playable(t.id)
           ORDER BY t.n"#,
        user,
        &targets
    )
    .fetch_all(c)
    .await?;
    let rewatch = rows.iter().all(|r| r.done);
    Ok(rows
        .iter()
        .filter(|r| rewatch || !r.done)
        .map(|r| r.id)
        .collect())
}

/// The visible films of a collection, in the order its page lists them.
async fn films(c: &mut PgConnection, id: i32, vis: &Visibility) -> sqlx::Result<Vec<i32>> {
    sqlx::query_scalar!(
        r#"SELECT item_of(m.id, NULL) AS "id!"
           FROM collection_entries e JOIN media m ON m.id = e."mediaId"
           LEFT JOIN media_release_dates d
             ON d."mediaId" = m.id AND d."editionId" IS NULL AND d.kind = 'release'
           WHERE e."collectionId" = $1 AND e."itemId" IS NULL AND m.type = 'movie'
             AND item_of(m.id, NULL) IS NOT NULL
             AND media_visible(m."libraryId", m.type, m."ageRating", $2, $3, $4)
           ORDER BY e.position ASC NULLS LAST, d.date ASC NULLS LAST, m.year ASC NULLS LAST, m.id"#,
        id,
        &vis.libs,
        vis.max_age,
        vis.unrated
    )
    .fetch_all(c)
    .await
}

/// The items to insert and whether the add is a bulk expansion (rule 29).
async fn resolve(
    c: &mut PgConnection,
    dto: &AddDto,
    vis: &Visibility,
    queue: bool,
) -> Result<(Vec<i32>, bool), AppError> {
    if let Some(item) = dto.item_id {
        let kind = sqlx::query_scalar!(
            r#"SELECT m.type AS "kind!" FROM items i JOIN media m ON m.id = i."mediaId"
                 JOIN editions e ON e.id = i."editionId"
                 WHERE i.id = $1
                   AND media_visible(m."libraryId", m.type, m."ageRating", $2, $3, $4)"#,
            item,
            &vis.libs,
            vis.max_age,
            vis.unrated
        )
        .fetch_optional(&mut *c)
        .await?
        .ok_or_else(|| AppError::not_found(format!("Item #{item} not found")))?;
        queue_takes(queue, &kind)?;
        return Ok((vec![item], false));
    }
    if let Some(episode) = dto.episode_id {
        let series = sqlx::query_scalar!(
            r#"SELECT s."mediaId" AS "media_id!" FROM items e JOIN item_groups s ON s.id = e."groupId"
           WHERE e.id = $1 AND s."mediaId" IS NOT NULL"#,
            episode
        )
        .fetch_optional(&mut *c)
        .await?
        .ok_or_else(|| AppError::not_found(format!("Episode #{episode} not found")))?;
        assert_series(c, series, vis).await?;
        return Ok((vec![episode], false));
    }
    if let Some(season) = dto.season_id {
        let eps = sqlx::query!(
            r#"SELECT e.id, s."mediaId" AS "media_id!" FROM items e JOIN item_groups s ON s.id = e."groupId"
               WHERE s.id = $1 AND s."mediaId" IS NOT NULL ORDER BY e."number", e.id"#,
            season
        )
        .fetch_all(&mut *c)
        .await?;
        let Some(first) = eps.first() else {
            return Ok((vec![], true));
        };
        assert_series(c, first.media_id, vis).await?;
        return Ok((eps.iter().map(|e| e.id).collect(), true));
    }
    let Some(media) = dto.media_id else {
        return match dto.collection_id {
            Some(id) => Ok((films(c, id, vis).await?, true)),
            None => Err(AppError::bad_request("errors.playlist_add_target_required")),
        };
    };
    let kind = sqlx::query_scalar!(
        r#"SELECT type AS "kind!" FROM media
           WHERE id = $1 AND media_visible("libraryId", type, "ageRating", $2, $3, $4)"#,
        media,
        &vis.libs,
        vis.max_age,
        vis.unrated
    )
    .fetch_optional(&mut *c)
    .await?
    .ok_or_else(|| AppError::not_found(format!("Media #{media} not found")))?;
    queue_takes(queue, &kind)?;
    if !crate::db::kind(&kind)?.has_seasons() {
        let listed = match kind.as_str() {
            "album" => sqlx::query_scalar!(
                r#"SELECT i.id AS "id!" FROM items i
                   JOIN track_details td ON td."itemId" = i.id
                   JOIN editions e ON e.id = i."editionId"
                   JOIN media m ON m.id = i."mediaId"
                   WHERE i."mediaId" = $1
                     AND media_visible(m."libraryId", m.type, m."ageRating", $2, $3, $4)
                     AND CASE WHEN EXISTS (SELECT 1 FROM items o JOIN editions oe ON oe.id = o."editionId"
                                           WHERE o."mediaId" = m.id AND track_file(o.id) IS NOT NULL)
                              THEN track_file(i.id) IS NOT NULL
                              ELSE true END
                   ORDER BY td."discNumber", td.position, i.id"#,
                media,
                &vis.libs,
                vis.max_age,
                vis.unrated
            )
            .fetch_all(&mut *c)
            .await?,
            "comic" => sqlx::query_scalar!(
                r#"SELECT i.id AS "id!" FROM items i
                   JOIN comic_issues ci ON ci."itemId" = i.id
                   JOIN editions e ON e.id = i."editionId"
                   JOIN media m ON m.id = i."mediaId"
                   WHERE i."mediaId" = $1
                     AND media_visible(m."libraryId", m.type, m."ageRating", $2, $3, $4)
                     AND (EXISTS (SELECT 1 FROM item_parts ip WHERE ip."itemId" = i.id)
                          OR NOT EXISTS (SELECT 1 FROM items o JOIN item_parts op ON op."itemId" = o.id
                                         JOIN editions oe ON oe.id = o."editionId"
                                         WHERE o."mediaId" = m.id))
                   ORDER BY ci.kind <> 'issue', ci."sortNumber", ci.kind, i.id"#,
                media,
                &vis.libs,
                vis.max_age,
                vis.unrated
            )
            .fetch_all(&mut *c)
            .await?,
            _ => vec![],
        };
        if !listed.is_empty() {
            let bulk = listed.len() > 1;
            return Ok((listed, bulk));
        }
        let item = crate::playback::named_item(&mut *c, media, None)
            .await?
            .ok_or_else(|| AppError::not_found(format!("Media #{media} not found")))?;
        return Ok((vec![item], false));
    }
    let eps = sqlx::query_scalar!(
        r#"SELECT e.id FROM items e JOIN item_groups s ON s.id = e."groupId"
           WHERE s."mediaId" = $1 AND (NOT $2 OR s."number" > 0)
           ORDER BY s."number", e."number", e.id"#,
        media,
        queue
    )
    .fetch_all(&mut *c)
    .await?;
    Ok((eps, true))
}

async fn lock(c: &mut PgConnection, id: i32) -> Result<(), AppError> {
    sqlx::query!("SELECT id FROM playlists WHERE id = $1 FOR UPDATE", id)
        .fetch_optional(c)
        .await?
        .map(drop)
        .ok_or_else(|| not_found(id))
}

async fn touch(c: &mut PgConnection, id: i32) -> sqlx::Result<()> {
    sqlx::query!(
        r#"UPDATE playlists SET "updatedAt" = now() WHERE id = $1"#,
        id
    )
    .execute(c)
    .await
    .map(drop)
}

#[utoipa::path(post, path = "/api/playlists/{id}/items", responses((status = 201)))]
pub async fn add_item(
    State(st): State<AppState>,
    a: Authed,
    PathParams(id): PathParams<i32>,
    ValidJson(dto): ValidJson<AddDto>,
) -> Result<(StatusCode, Json<Value>), AppError> {
    let (playlist, _) = assert_role(&st.db, a.user.id, id, Role::Editor).await?;
    writable(&playlist)?;
    let vis = visibility(&st.db, &a).await?;
    let mut tx = st.db.begin().await?;
    lock(&mut tx, id).await?;
    let (mut targets, bulk) = resolve(&mut tx, &dto, &vis, playlist.is_queue()).await?;
    if playlist.is_queue() && bulk {
        targets = playable(&mut tx, a.user.id, targets).await?;
    }
    let playable = targets.len();
    let added = |n: usize| {
        let body = json!({"added": n, "playable": playable});
        Ok((StatusCode::CREATED, Json(body)))
    };
    if targets.is_empty() {
        return added(0);
    }
    let present: HashSet<i32> = sqlx::query_scalar!(
        r#"SELECT "itemId" FROM playlist_items WHERE "playlistId" = $1"#,
        id
    )
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .collect();
    let fresh: Vec<i32> = targets
        .into_iter()
        .filter(|t| !present.contains(t))
        .collect();
    if fresh.is_empty() {
        return if bulk {
            added(0)
        } else {
            Err(AppError::bad_request(DUPLICATE))
        };
    }
    sqlx::query!(
        r#"INSERT INTO playlist_items ("playlistId", "itemId", "addedById", position)
           SELECT $1, t.i, $2,
                  (COALESCE((SELECT MAX(position) + 1 FROM playlist_items WHERE "playlistId" = $1), 0) + t.n - 1)::int
           FROM unnest($3::int[]) WITH ORDINALITY AS t(i, n)"#,
        id,
        a.user.id,
        &fresh
    )
    .execute(&mut *tx)
    .await?;
    touch(&mut tx, id).await?;
    tx.commit().await?;
    changed(&st.hub, playlist.owner_id, id);
    added(fresh.len())
}

#[utoipa::path(delete, path = "/api/playlists/{id}/items/{itemId}", responses((status = 200)))]
pub async fn remove_item(
    State(st): State<AppState>,
    a: Authed,
    PathParams((id, item)): PathParams<(i32, i32)>,
) -> Result<(), AppError> {
    let (playlist, _) = assert_role(&st.db, a.user.id, id, Role::Editor).await?;
    writable(&playlist)?;
    let mut tx = st.db.begin().await?;
    let gone = sqlx::query!(
        r#"DELETE FROM playlist_items WHERE id = $2 AND "playlistId" = $1"#,
        id,
        item
    )
    .execute(&mut *tx)
    .await?;
    if gone.rows_affected() == 0 {
        return Err(AppError::not_found(format!(
            "Playlist item #{item} not found"
        )));
    }
    touch(&mut tx, id).await?;
    tx.commit().await?;
    changed(&st.hub, playlist.owner_id, id);
    Ok(())
}

#[utoipa::path(delete, path = "/api/playlists/{id}/items/by-media/{mediaId}", responses((status = 200)))]
pub async fn remove_by_media(
    State(st): State<AppState>,
    a: Authed,
    PathParams((id, media)): PathParams<(i32, i32)>,
) -> Result<Json<Value>, AppError> {
    let (playlist, _) = assert_role(&st.db, a.user.id, id, Role::Editor).await?;
    writable(&playlist)?;
    let mut tx = st.db.begin().await?;
    let removed = sqlx::query!(
        r#"DELETE FROM playlist_items
           WHERE "playlistId" = $1 AND "itemId" IN (SELECT id FROM items WHERE "mediaId" = $2)"#,
        id,
        media
    )
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if removed > 0 {
        touch(&mut tx, id).await?;
    }
    tx.commit().await?;
    if removed > 0 {
        changed(&st.hub, playlist.owner_id, id);
    }
    Ok(Json(json!({"removed": removed})))
}

#[utoipa::path(put, path = "/api/playlists/{id}/items/order", responses((status = 200)))]
pub async fn reorder(
    State(st): State<AppState>,
    a: Authed,
    PathParams(id): PathParams<i32>,
    ValidJson(dto): ValidJson<ReorderDto>,
) -> Result<(), AppError> {
    let (playlist, _) = assert_role(&st.db, a.user.id, id, Role::Editor).await?;
    writable(&playlist)?;
    let mut tx = st.db.begin().await?;
    lock(&mut tx, id).await?;
    let vis = visibility(&st.db, &a).await?;
    // Every row in order, flagged when the caller's list shows it; hidden rows keep their slot.
    let rows: Vec<(i32, bool)> = sqlx::query_as(
        r#"SELECT pi.id, (m.id IS NOT NULL AND m.type = ANY($3)
                  AND media_visible(m."libraryId", m.type, m."ageRating", $2, $4, $5))
           FROM playlist_items pi JOIN items it ON it.id = pi."itemId" LEFT JOIN media m ON m.id = it."mediaId"
           WHERE pi."playlistId" = $1 ORDER BY pi.position, pi.id"#,
    )
    .bind(id)
    .bind(&vis.libs)
    .bind(a.kinds.names())
    .bind(vis.max_age)
    .bind(vis.unrated)
    .fetch_all(&mut *tx)
    .await?;
    let visible: HashSet<i32> = rows.iter().filter(|r| r.1).map(|r| r.0).collect();
    let wanted: HashSet<i32> = dto.item_ids.iter().copied().collect();
    if wanted.len() != dto.item_ids.len() || wanted != visible {
        return Err(AppError::bad_request(
            "itemIds must list each item shown to the caller exactly once",
        ));
    }
    let mut next = dto.item_ids.iter();
    let order: Vec<i32> = rows
        .iter()
        .map(|&(row, shown)| {
            if shown {
                *next.next().unwrap_or(&row)
            } else {
                row
            }
        })
        .collect();
    sqlx::query!(
        r#"UPDATE playlist_items pi SET position = (t.n - 1)::int
           FROM unnest($1::int[]) WITH ORDINALITY AS t(id, n) WHERE pi.id = t.id"#,
        &order
    )
    .execute(&mut *tx)
    .await?;
    touch(&mut tx, id).await?;
    tx.commit().await?;
    changed(&st.hub, playlist.owner_id, id);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_rounds_half_up_and_caps() {
        assert_eq!(progress(None, None, None), (0, false));
        assert_eq!(progress(Some(true), Some(1.0), Some(100.0)), (100, true));
        assert_eq!(progress(Some(false), Some(1.0), Some(8.0)), (13, false));
        assert_eq!(
            progress(Some(false), Some(500.0), Some(100.0)),
            (100, false)
        );
        assert_eq!(progress(Some(false), Some(5.0), Some(0.0)), (0, false));
    }

    #[test]
    fn node_join_normalises_like_path_join() {
        assert_eq!(node_join("/a/b", "c (2020)"), "/a/b/c (2020)");
        assert_eq!(node_join("/a/b/", "../c"), "/a/c");
        assert_eq!(node_join("/a", "../../c"), "/c");
    }
}
