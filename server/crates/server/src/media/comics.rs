//! The `comic` objects of media payloads (`comics.md` rules 9-11).
use crate::libraries::Visibility;
use fliks_domain::media::kind::MediaKind;
use serde_json::Value;
use sqlx::PgPool;
use std::collections::HashMap;

fn comic_ids(data: &[Value]) -> Vec<i32> {
    data.iter()
        .filter(|v| v["type"] == MediaKind::Comic.as_str())
        .filter_map(|v| v["id"].as_i64().and_then(|n| i32::try_from(n).ok()))
        .collect()
}

/// Adds `comic: ComicListInfo` to the comic items of `data`.
pub(crate) async fn attach_list_info(
    db: &PgPool,
    data: &mut [Value],
    uid: Option<i32>,
    vis: &Visibility,
) -> Result<(), sqlx::Error> {
    let ids = comic_ids(data);
    if ids.is_empty() {
        return Ok(());
    }
    let rows = sqlx::query!(
        r#"SELECT m.id AS "id!", jsonb_build_object('publisher', cd.publisher, 'startYear', cd."startYear",
  'issueCount', (SELECT count(*) FROM items i JOIN comic_issues ci ON ci."itemId" = i.id
      JOIN editions e ON e.id = i."editionId"
      WHERE i."mediaId" = m.id AND media_visible(m."libraryId", m.type, m."ageRating", $3, $4, $5)),
  'readCount', (SELECT count(*) FROM items i JOIN comic_issues ci ON ci."itemId" = i.id
      JOIN editions e ON e.id = i."editionId"
      JOIN playback_states ps ON ps."itemId" = i.id AND ps."userId" = $2 AND ps.completed
      WHERE i."mediaId" = m.id AND media_visible(m."libraryId", m.type, m."ageRating", $3, $4, $5))) AS "json!: Value"
FROM media m LEFT JOIN comic_details cd ON cd."mediaId" = m.id WHERE m.id = ANY($1)"#,
        &ids,
        uid,
        &vis.libs,
        vis.max_age,
        vis.unrated
    )
    .fetch_all(db)
    .await?;
    let mut info: HashMap<i32, Value> = rows.into_iter().map(|r| (r.id, r.json)).collect();
    for item in data.iter_mut() {
        let id = item["id"].as_i64().and_then(|n| i32::try_from(n).ok());
        if let (Some(o), Some(comic)) = (item.as_object_mut(), id.and_then(|i| info.remove(&i))) {
            o.insert("comic".into(), comic);
        }
    }
    Ok(())
}

/// `ComicDetail` of a comic; `vis` is what the caller may see, which decides the issues listed.
pub(crate) async fn detail(
    db: &PgPool,
    id: i32,
    uid: Option<i32>,
    vis: &Visibility,
    acq: &crate::acquisition::journal::Status,
) -> Result<Value, sqlx::Error> {
    let detail = sqlx::query_scalar!(
        r#"SELECT jsonb_build_object('publisher', cd.publisher, 'startYear', cd."startYear", 'volume', cd.volume,
  'issues', COALESCE((SELECT jsonb_agg(jsonb_build_object(
      'itemId', i.id,
      'mediaFileId', pf.id,
      'format', CASE WHEN lower(pf.ext) IN ('cbz', 'cb7', 'cbr', 'cbt', 'epub', 'pdf') THEN lower(pf.ext) END,
      'number', ci.label, 'sort', ci."sortNumber"::float8, 'annual', ci.kind <> 'issue', 'kind', ci.kind,
      'title', i.title, 'overview', i.overview, 'releaseDate', i."airDate"::text, 'pageCount', ci."pageCount",
      'coverUrl', image_url(i."stillUrl"),
      'fieldSources', locked_sources(i."lockedFields"),
      'progression', CASE WHEN ps.id IS NULL THEN NULL
          WHEN ps.completed THEN 1.0::float8
          WHEN ps.progression IS NOT NULL THEN ps.progression
          WHEN ps."durationSeconds" > 0 THEN LEAST(1.0, ps."positionSeconds" / ps."durationSeconds")
          ELSE 0.0::float8 END,
      'finished', COALESCE(ps.completed, false))
      ORDER BY ci.kind <> 'issue', ci."sortNumber", ci.kind, i.id)
    FROM items i JOIN comic_issues ci ON ci."itemId" = i.id JOIN editions e ON e.id = i."editionId"
    LEFT JOIN playback_states ps ON ps."itemId" = i.id AND ps."userId" = $2
    LEFT JOIN LATERAL (SELECT f.id, substring(f."relativePath" FROM '\.([A-Za-z0-9]+)$') AS ext
        FROM media_files f WHERE f.id = comic_part(i.id, $2)) pf ON true
    WHERE i."mediaId" = m.id AND media_visible(m."libraryId", m.type, m."ageRating", $3, $4, $5)), '[]'::jsonb)) AS "json!: Value"
FROM media m LEFT JOIN comic_details cd ON cd."mediaId" = m.id WHERE m.id = $1"#,
        id,
        uid,
        &vis.libs,
        vis.max_age,
        vis.unrated
    )
    .fetch_one(db)
    .await?;
    let mut detail = detail;
    crate::acquisition::journal::attach_items(&mut detail["issues"], acq);
    Ok(detail)
}
