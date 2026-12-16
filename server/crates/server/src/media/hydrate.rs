//! `Media` entities as JSON (`media-query.md` rules 30-32): built in SQL, absolute paths added or removed in Rust.
use super::{external_ids, wants::UTC_TODAY};
use fliks_domain::{
    media::{kind::MediaKind, path::media_path},
    track_markers,
};
use serde_json::{Map, Value};
use sqlx::PgPool;
use std::collections::HashMap;

#[derive(sqlx::FromRow)]
struct Row {
    id: i32,
    lib_path: Option<String>,
    folder_name: Option<String>,
    json: sqlx::types::Json<Value>,
}

/// The live tracks of an album as `(id, monitored, has file, missing)`, ending at the media id to compare
/// with: the one definition of an album's track counts (`episodeStats`, discography, album hits).
pub const ALBUM_TRACK_ROWS: &str = r#"SELECT i.id, i.monitored, track_file(i.id) IS NOT NULL, track_missing(i.id)
    FROM items i JOIN track_details td ON td."itemId" = i.id
    WHERE td."orphanedAt" IS NULL AND i."mediaId" ="#;

/// A lateral join counting `ALBUM_TRACK_ROWS` of the `m` media row as `t.n`, `t.owned`, `t.missing`.
pub fn album_tracks_lateral() -> String {
    format!(
        r#"CROSS JOIN LATERAL (SELECT count(*) AS n, count(*) FILTER (WHERE r.owned) AS owned,
    count(*) FILTER (WHERE r.monitored AND r.missing) AS missing
  FROM ({ALBUM_TRACK_ROWS} m.id) r(id, monitored, owned, missing)) t"#
    )
}

/// `MLI` for `ids`, in that order; `sizeOnDisk` and `episodeStats` included, `watched`/`progressPercent` not.
pub async fn items(db: &PgPool, ids: &[i32], see_paths: bool) -> Result<Vec<Value>, sqlx::Error> {
    items_view(db, ids, see_paths, false).await
}

/// The keys of the card shape a card needs to draw its acquisition state (`media-query.md` rule 55a), by media id.
pub async fn card_acquisition(
    db: &PgPool,
    ids: &[i32],
) -> Result<HashMap<i32, Map<String, Value>>, sqlx::Error> {
    const KEYS: [&str; 9] = [
        "type",
        "monitored",
        "acquisition",
        "qualityProfile",
        "episodeStats",
        "releaseDate",
        "inCinemas",
        "digitalRelease",
        "physicalRelease",
    ];
    Ok(items_view(db, ids, false, true)
        .await?
        .into_iter()
        .filter_map(|v| {
            let Value::Object(mut o) = v else { return None };
            let id = i32::try_from(o.get("id")?.as_i64()?).ok()?;
            Some((
                id,
                KEYS.iter()
                    .filter_map(|k| Some(((*k).to_owned(), o.remove(*k)?)))
                    .collect(),
            ))
        })
        .collect())
}

/// Adds `card_acquisition` to each item of `items` (objects with an `id`).
pub async fn with_card_acquisition(db: &PgPool, items: &mut [Value]) -> Result<(), sqlx::Error> {
    let ids: Vec<i32> = items
        .iter()
        .filter_map(|i| i.get("id")?.as_i64()?.try_into().ok())
        .collect();
    let mut cards = card_acquisition(db, &ids).await?;
    for item in items {
        let id = item
            .get("id")
            .and_then(Value::as_i64)
            .and_then(|i| i32::try_from(i).ok());
        if let (Some(obj), Some(card)) = (item.as_object_mut(), id.and_then(|i| cards.remove(&i))) {
            obj.extend(card);
        }
    }
    Ok(())
}

/// `card_acquisition` on recommended media, whose `type` is already a field.
pub async fn recommended_card_acquisition(
    db: &PgPool,
    items: &mut [fliks_domain::recommend::RecommendationItem],
) -> Result<(), sqlx::Error> {
    let ids: Vec<i32> = items
        .iter()
        .filter_map(|i| i32::try_from(i.media.id).ok())
        .collect();
    let mut cards = card_acquisition(db, &ids).await?;
    for item in items {
        if let Some(mut card) = i32::try_from(item.media.id)
            .ok()
            .and_then(|id| cards.remove(&id))
        {
            card.remove("type");
            item.media.acquisition = card;
        }
    }
    Ok(())
}

/// `items`, or with `grid` the card shape (`media-query.md` rule 14a): first file only (five keys, no `streamInfo`)
/// plus `fileCount`, briefer `library` and `qualityProfile`, no `alternativeTitles`.
pub async fn items_view(
    db: &PgPool,
    ids: &[i32],
    see_paths: bool,
    grid: bool,
) -> Result<Vec<Value>, sqlx::Error> {
    let sql = format!(
        r#"SELECT media.id AS id, tf.path AS lib_path, media."folderName" AS folder_name,
  (jsonb_build_object(
    'id', media.id, 'createdAt', iso_ms(media."createdAt"), 'updatedAt', iso_ms(media."updatedAt"),
    'title', media.title, 'originalTitle', media."originalTitle", 'alternativeTitles', media."alternativeTitles",
    'year', media.year, 'type', media.type, 'tmdbId', ids.tmdb,
    'imdbId', ids.imdb, 'tvdbId', ids.tvdb,
    'overview', media.overview, 'status', media.status::text,
    'monitored', media.monitored, 'preferredProvider', media."preferredProvider", 'folderName', media."folderName",
    'monitoring', CASE WHEN media.type = 'series' THEN series_monitoring(media.id, media."monitorNewSeasons")
      WHEN media.type = 'album' THEN album_monitoring(media.id) END,
    'monitorNewSeasons', CASE WHEN media.type = 'series' THEN media."monitorNewSeasons" END,
    'posterUrl', image_url(media."posterUrl"), 'fanartUrl', image_url(media."fanartUrl"), 'logoUrl', image_url(media."logoUrl"))
  || jsonb_build_object(
    'additionalFanartUrls', to_jsonb(image_urls(media."additionalFanartUrls")),
    'metadataRefreshedAt', iso_ms(media."metadataRefreshedAt"), 'rating', media.rating, 'genres', media.genres,
    'contentRating', media."contentRating", 'ageRating', media."ageRating",
    'tmdbCollectionId', coll.tmdb_id, 'tmdbCollectionName', coll.name,
    'runtime', media.runtime, 'releaseDate', dates.release_date, 'inCinemas', dates.cinema_date,
    'digitalRelease', dates.digital_date, 'physicalRelease', dates.physical_date,
    'minimumAvailability', w."minimumAvailability")
  || jsonb_build_object(
    'libraryId', media."libraryId", 'qualityProfileId', w."qualityProfileId",
    'languageProfileId', media."languageProfileId", 'addedById', media."addedById")
  || jsonb_build_object(
    'library', CASE WHEN l.id IS NULL THEN 'null'::jsonb
      WHEN $2 THEN jsonb_build_object('id', l.id, 'name', l.name, 'path', df.path) ELSE
      jsonb_build_object('id', l.id, 'createdAt', iso_ms(l."createdAt"), 'updatedAt', iso_ms(l."updatedAt"),
        'name', l.name, 'icon', l.icon, 'color', l.color, 'mediaTypes', l."mediaTypes",
        'preferredProvider', NULL, 'providerOrder', l."providerOrder", 'path', df.path, 'label', NULL,
        'metadataLanguage', l."metadataLanguage", 'metadataRegion', l."metadataRegion",
        'defaultQualityProfileId', l."defaultQualityProfileId", 'defaultLanguageProfileId', l."defaultLanguageProfileId") END,
    'qualityProfile', CASE WHEN qp.id IS NULL THEN 'null'::jsonb
      WHEN $2 THEN jsonb_build_object('id', qp.id, 'name', qp.name) ELSE
      jsonb_build_object('id', qp.id, 'createdAt', iso_ms(qp."createdAt"), 'updatedAt', iso_ms(qp."updatedAt"),
        'name', qp.name, 'cutoff', qp.cutoff, 'items', qp.items, 'upgradeAllowed', qp."upgradeAllowed",
        'resolutionUpgradeOnly', qp."resolutionUpgradeOnly", 'minCustomFormatScore', qp."minCustomFormatScore") END,
    'languageProfile', CASE WHEN lp.id IS NULL THEN 'null'::jsonb ELSE
      jsonb_build_object('id', lp.id, 'createdAt', iso_ms(lp."createdAt"), 'updatedAt', iso_ms(lp."updatedAt"),
        'name', lp.name, 'audioLanguages', lp."audioLanguages", 'subtitleLanguages', lp."subtitleLanguages") END,
    'files', COALESCE((SELECT jsonb_agg(CASE WHEN $2 THEN
        jsonb_build_object('id', f.id, 'quality', f.quality, 'relativePath', f."relativePath", 'size', f.size,
          'episodeId', (SELECT fi."episodeId" FROM media_file_items fi WHERE fi."mediaFileId" = f.id))
        ELSE jsonb_build_object('id', f.id, 'createdAt', iso_ms(f."createdAt"), 'updatedAt', iso_ms(f."updatedAt"),
          'relativePath', f."relativePath", 'size', f.size, 'quality', f.quality, 'language', f.language,
          'streamInfo', f."streamInfo", 'osdbHash', f."osdbHash", 'osdbBytesize', f."osdbBytesize",
          'mediaId', f."mediaId",
          'episodeId', (SELECT fi."episodeId" FROM media_file_items fi WHERE fi."mediaFileId" = f.id)) END ORDER BY f.id)
      FROM media_files f WHERE f."mediaId" = media.id
        AND (NOT $2 OR f.id = (SELECT MIN(g.id) FROM media_files g WHERE g."mediaId" = media.id))), '[]'::jsonb),
    'sizeOnDisk', COALESCE((SELECT SUM(f.size) FROM media_files f WHERE f."mediaId" = media.id), 0))
  || CASE WHEN $2 THEN jsonb_build_object('fileCount',
       (SELECT COUNT(*) FROM media_files f WHERE f."mediaId" = media.id)) ELSE '{{}}'::jsonb END
  || CASE WHEN (media.type = ANY($6) OR media.type = 'album') AND st.total > 0 THEN
       jsonb_build_object('episodeStats', jsonb_build_object('totalEpisodes', st.total, 'downloadedEpisodes', st.downloaded,
         'missingMonitored', st.missing))
     ELSE '{{}}'::jsonb END
  || COALESCE((SELECT jsonb_build_object('externalIds', jsonb_agg(
       jsonb_build_object('provider', x.provider, 'value', x.value) ORDER BY x.provider))
     FROM media_external_ids x WHERE x."mediaId" = media.id AND x.provider LIKE '%:%'
       AND EXISTS (SELECT 1 FROM provider_namespaces n WHERE n.name = x.provider)
       AND media.type <> 'book' HAVING count(*) > 0), '{{}}'::jsonb)) AS json
FROM media
LEFT JOIN libraries l ON l.id = media."libraryId"
LEFT JOIN library_default_folders df ON df."libraryId" = media."libraryId"
LEFT JOIN media_target_folders tf ON tf."mediaId" = media.id
LEFT JOIN wants w ON w."mediaId" = media.id AND w.family = 'video'
LEFT JOIN quality_profiles qp ON qp.id = w."qualityProfileId"
LEFT JOIN language_profiles lp ON lp.id = media."languageProfileId"
LEFT JOIN LATERAL (SELECT c.id AS cid, x.value::int AS tmdb_id, NULLIF(c.name, '') AS name
  FROM collection_entries e JOIN collections c ON c.id = e."collectionId"
  JOIN collection_external_ids x ON x."collectionId" = c.id AND x.provider = 'tmdb'
  WHERE e."mediaId" = media.id AND e."itemId" IS NULL ORDER BY c.id LIMIT 1) coll ON true
LEFT JOIN LATERAL (SELECT max(value) FILTER (WHERE provider = $3)::int AS tmdb,
             max(value) FILTER (WHERE provider = $4)::int AS tvdb,
             max(value) FILTER (WHERE provider = $5) AS imdb
           FROM media_external_ids WHERE "mediaId" = media.id) ids ON true
LEFT JOIN LATERAL (SELECT max(date) FILTER (WHERE kind = 'cinema') AS cinema_date,
             max(date) FILTER (WHERE kind = 'digital') AS digital_date,
             max(date) FILTER (WHERE kind = 'physical') AS physical_date,
             max(date) FILTER (WHERE kind = 'release') AS release_date
           FROM media_release_dates WHERE "mediaId" = media.id AND "editionId" IS NULL) dates ON true
LEFT JOIN LATERAL (
  SELECT COUNT(x.id) AS total, COUNT(x.id) FILTER (WHERE x.has_file) AS downloaded,
         COUNT(x.id) FILTER (WHERE x.monitored AND x.gap) AS missing FROM (
    SELECT e.id, e.monitored, EXISTS (SELECT 1 FROM item_parts ip WHERE ip."itemId" = e.id) AS has_file,
           e."airDate" <= {UTC_TODAY} AND NOT EXISTS (SELECT 1 FROM item_parts ip WHERE ip."itemId" = e.id) AS gap
    FROM item_groups s JOIN items e ON e."groupId" = s.id
    WHERE media.type = ANY($6) AND s."mediaId" = media.id AND s."number" > 0
    UNION ALL
    {ALBUM_TRACK_ROWS} media.id AND media.type = 'album') x) st ON true
WHERE media.id = ANY($1)"#
    );
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(ids)
        .bind(grid)
        .bind(external_ids::TMDB)
        .bind(external_ids::TVDB)
        .bind(external_ids::IMDB)
        .bind(MediaKind::seasonal_names().to_vec())
        .fetch_all(db)
        .await?;
    let mut by_id: HashMap<i32, _> = rows.into_iter().map(|r| (r.id, r)).collect();
    let mut acquisition = crate::acquisition::journal::acquisition_of(db, ids).await?;
    Ok(ids
        .iter()
        .filter_map(|id| by_id.remove(id))
        .map(|r| {
            let mut v = r.json.0;
            let Some(obj) = v.as_object_mut() else {
                return v;
            };
            obj.insert(
                "acquisition".into(),
                acquisition.remove(&r.id).unwrap_or_default(),
            );
            if grid {
                obj.remove("alternativeTitles");
            } else {
                for f in obj
                    .get_mut("files")
                    .and_then(Value::as_array_mut)
                    .into_iter()
                    .flatten()
                {
                    if let Some(info) = f.get_mut("streamInfo") {
                        track_markers::annotate(info);
                    }
                }
            }
            if see_paths {
                let path = media_path(r.lib_path.as_deref(), r.folder_name.as_deref());
                obj.insert("path".into(), path.into());
            } else if let Some(lib) = obj.get_mut("library").and_then(Value::as_object_mut) {
                lib.remove("path");
            }
            v
        })
        .collect())
}

/// `MD`: the `MLI` shape without the derived fields, plus seasons (specials last) and metadata.
pub async fn detail(
    db: &PgPool,
    id: i32,
    see_paths: bool,
    acq: &crate::acquisition::journal::Status,
) -> Result<Option<Value>, sqlx::Error> {
    let Some(mut media) = items_view(db, &[id], see_paths, false).await?.pop() else {
        return Ok(None);
    };
    let metadata = metadata(db, &[id]).await?.remove(&id);
    let extra = sqlx::query!(
        r#"SELECT
  COALESCE((SELECT jsonb_agg(
      jsonb_build_object('id', s.id, 'createdAt', iso_ms(s."createdAt"), 'updatedAt', iso_ms(s."updatedAt"),
        'seasonNumber', s."number", 'monitored', s.monitored, 'preferredProvider', s."preferredProvider",
        'posterUrl', image_url(s."posterUrl"), 'overview', s.overview, 'airDate', s."airDate", 'mediaId', s."mediaId",
        'fieldSources', locked_sources(s."lockedFields"),
        'episodes', COALESCE((SELECT jsonb_agg(
            jsonb_build_object('id', e.id, 'createdAt', iso_ms(e."createdAt"), 'updatedAt', iso_ms(e."updatedAt"),
              'episodeNumber', e."number", 'endEpisodeNumber', e."endNumber", 'title', e.title,
              'overview', e.overview, 'airDate', e."airDate", 'runtime', e.runtime, 'monitored', e.monitored,
              'hasFile', EXISTS (SELECT 1 FROM item_parts ip WHERE ip."itemId" = e.id),
              'stillUrl', image_url(e."stillUrl"), 'markersScannedAt', iso_ms(e."markersScannedAt"), 'seasonId', e."groupId",
              'fieldSources', locked_sources(e."lockedFields"))
            ORDER BY e."number", e.id)
          FROM items e WHERE e."groupId" = s.id), '[]'::jsonb))
      ORDER BY (s."number" = 0), s."number", s.id)
    FROM item_groups s WHERE s."mediaId" = $1), '[]'::jsonb) AS "seasons!: Value""#,
        id
    )
    .fetch_one(db)
    .await?;
    if let Some(obj) = media.as_object_mut() {
        obj.remove("sizeOnDisk");
        if obj.get("type").and_then(Value::as_str) != Some("album") {
            obj.remove("episodeStats");
        }
        let mut seasons = extra.seasons;
        for (scope, at) in crate::cleanup::scoped_delete_at(db, id).await? {
            let season = seasons
                .as_array_mut()
                .and_then(|a| a.iter_mut().find(|s| s["id"] == scope.season.unwrap_or(0)));
            let target = match (season, scope.episode) {
                (Some(s), None) => Some(s),
                (Some(s), Some(e)) => s["episodes"]
                    .as_array_mut()
                    .and_then(|a| a.iter_mut().find(|x| x["id"] == e)),
                _ => None,
            };
            if let Some(t) = target {
                t["deleteAt"] = at.into();
            }
        }
        obj.insert("seasons".into(), seasons);
        obj.insert("metadata".into(), metadata.unwrap_or(Value::Null));
        if let Some(at) = crate::cleanup::delete_at(db, id).await? {
            obj.insert("deleteAt".into(), at.into());
        }
    }
    crate::acquisition::journal::attach_video(&mut media, acq);
    Ok(Some(media))
}

/// The `metadata` objects of `ids` (`media-query.md` rule 31), by media id.
pub async fn metadata(db: &PgPool, ids: &[i32]) -> Result<HashMap<i32, Value>, sqlx::Error> {
    let rows = sqlx::query!(
        r#"SELECT d.id AS "media_id!", d.json AS "json!: Value"
FROM (SELECT i AS id, media_details_json(i) AS json FROM UNNEST($1::int[]) AS i) d
WHERE d.json IS NOT NULL"#,
        ids
    )
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(|r| (r.media_id, r.json)).collect())
}

/// `Media` rows of credits (`persons.md` rule 17): the list shape without files, sizes and stats, plus metadata.
pub async fn credit_media(
    db: &PgPool,
    ids: &[i32],
    see_paths: bool,
) -> Result<HashMap<i32, Value>, sqlx::Error> {
    let mut meta = metadata(db, ids).await?;
    let mut out = HashMap::new();
    for mut m in items_view(db, ids, see_paths, true).await? {
        let Some(obj) = m.as_object_mut() else {
            continue;
        };
        for k in ["files", "fileCount", "sizeOnDisk", "episodeStats"] {
            obj.remove(k);
        }
        let id = obj
            .get("id")
            .and_then(Value::as_i64)
            .and_then(|n| i32::try_from(n).ok());
        let Some(id) = id else { continue };
        obj.insert("metadata".into(), meta.remove(&id).unwrap_or(Value::Null));
        out.insert(id, m);
    }
    Ok(out)
}
