//! `GET /api/share/content` (`shares.md` rules 27-30): its own shape, never the media detail body.
use crate::{
    access::share::{Share, ShareAuthed},
    http::AppError,
    state::AppState,
};
use axum::{
    Json,
    extract::{Query, State},
};
use fliks_domain::{burn_in::burns_in, track_markers};
use serde_json::{Map, Value, json};
use sqlx::PgPool;
use std::collections::HashMap;

/// What a probe holds that a player reads; nothing else of it leaves.
const STREAM_INFO: [&str; 6] = [
    "video",
    "audio",
    "subtitles",
    "formatBitRate",
    "durationSeconds",
    "chapters",
];

#[utoipa::path(get, path = "/api/share/content", responses((status = 200)))]
pub(super) async fn content(
    State(st): State<AppState>,
    ShareAuthed(v): ShareAuthed,
    Query(q): Query<Vec<(String, String)>>,
) -> Result<Json<Value>, AppError> {
    let wanted = q.iter().find(|(k, _)| k == "mediaId").map(|(_, v)| v);
    let mut media = v.share.media_ids(&st.db).await?;
    if let Some(raw) = wanted {
        media.retain(|id| raw.parse() == Ok(*id));
        if media.is_empty() {
            return Err(AppError::not_found("Media not found"));
        }
    }
    let mut titles = Vec::with_capacity(media.len());
    for (id, kind, mut title) in headers(&st.db, &media).await? {
        if wanted.is_some() {
            detail(&st.db, &v.share, id, &kind, &mut title).await?;
        }
        titles.push(title);
    }
    Ok(Json(json!({
        "share": super::summary(&st, &v.share).await,
        "titles": titles,
    })))
}

/// Each title of `media` in order: its id, kind and own fields.
async fn headers(db: &PgPool, media: &[i32]) -> sqlx::Result<Vec<(i32, String, Value)>> {
    sqlx::query_as(
        r#"SELECT m.id, m.type::text, jsonb_build_object(
             'id', m.id, 'type', m.type, 'title', m.title, 'year', m.year, 'overview', m.overview,
             'runtime', m.runtime, 'posterUrl', image_url(m."posterUrl"),
             'fanartUrl', image_url(m."fanartUrl"), 'logoUrl', image_url(m."logoUrl"))
           || CASE WHEN m.type = 'album' THEN COALESCE(
                (SELECT jsonb_build_object('artist', string_agg(p.name, ', ' ORDER BY c.position))
                   FROM media_credits c JOIN persons p ON p.id = c."personId"
                  WHERE c."mediaId" = m.id AND c.role = 'artist' AND c."editionId" IS NULL
                 HAVING count(*) > 0), '{}'::jsonb)
              WHEN m.type = 'book' THEN jsonb_build_object('authors', COALESCE(
                (SELECT jsonb_agg(p.name ORDER BY c.position, c.id)
                   FROM media_credits c JOIN persons p ON p.id = c."personId"
                  WHERE c."mediaId" = m.id AND c.role = 'author' AND c."editionId" IS NULL), '[]'::jsonb))
              ELSE '{}'::jsonb END
           FROM media m WHERE m.id = ANY($1) ORDER BY array_position($1, m.id)"#,
    )
    .bind(media)
    .fetch_all(db)
    .await
}

/// Adds the covered seasons, tracks, editions, issues or files of `media` to its title.
async fn detail(
    db: &PgPool,
    share: &Share,
    media: i32,
    kind: &str,
    title: &mut Value,
) -> Result<(), AppError> {
    let items = share.items_of(db, media).await?;
    let language: Option<String> =
        sqlx::query_scalar("SELECT media_details_json($1)->>'originalLanguage'")
            .bind(media)
            .fetch_optional(db)
            .await?
            .flatten();
    title["metadata"] = json!({ "originalLanguage": language });
    match kind {
        "movie" => title["files"] = files(db, share, media, &items).await?,
        "series" => {
            title["seasons"] = list(db, SEASONS, &items).await?;
            title["files"] = files(db, share, media, &items).await?;
        }
        "album" => title["tracks"] = list(db, TRACKS, &items).await?,
        "book" => title["editions"] = list(db, EDITIONS, &items).await?,
        "comic" => title["issues"] = list(db, ISSUES, &items).await?,
        _ => {}
    }
    Ok(())
}

/// Runs a query that answers one JSON array over the covered items (`$1`).
async fn list(db: &PgPool, sql: &'static str, items: &[i32]) -> sqlx::Result<Value> {
    sqlx::query_scalar(sql).bind(items).fetch_one(db).await
}

const SEASONS: &str = r#"SELECT COALESCE(jsonb_agg(jsonb_build_object(
    'id', s.id, 'seasonNumber', s."number", 'posterUrl', image_url(s."posterUrl"), 'overview', s.overview,
    'episodes', (SELECT jsonb_agg(jsonb_build_object(
        'id', e.id, 'episodeNumber', e."number", 'endEpisodeNumber', e."endNumber", 'title', e.title,
        'overview', e.overview, 'airDate', e."airDate", 'runtime', e.runtime,
        'stillUrl', image_url(e."stillUrl"),
        'hasFile', EXISTS (SELECT 1 FROM item_parts p WHERE p."itemId" = e.id)) ORDER BY e."number", e.id)
      FROM items e WHERE e."groupId" = s.id AND e.id = ANY($1)))
    ORDER BY (s."number" = 0), s."number", s.id), '[]'::jsonb)
  FROM item_groups s WHERE s.id IN (SELECT "groupId" FROM items WHERE id = ANY($1))"#;

const TRACKS: &str = r#"SELECT COALESCE(jsonb_agg(jsonb_build_object(
    'itemId', i.id, 'discNumber', td."discNumber", 'trackNumber', td."trackNumber",
    'title', COALESCE(i.title, ''),
    'artist', COALESCE(
      (SELECT string_agg(x.name || x.sep, '' ORDER BY x.position) FROM (
         SELECT COALESCE(c."creditedName", p.name) AS name, c.position,
                CASE WHEN c.position = max(c.position) OVER () THEN '' ELSE COALESCE(c."joinPhrase", ', ') END AS sep
           FROM item_credits c JOIN persons p ON p.id = c."personId"
          WHERE c."itemId" = i.id AND c.role = 'artist') x),
      (SELECT string_agg(p.name, ', ' ORDER BY c.position)
         FROM media_credits c JOIN persons p ON p.id = c."personId"
        WHERE c."mediaId" = i."mediaId" AND c.role = 'artist' AND c."editionId" IS NULL), ''),
    'durationSeconds', COALESCE(td."durationMs"::float8 / 1000, f.duration),
    'coverUrl', image_url(COALESCE(e."coverUrl", m."posterUrl")), 'mediaFileId', f.id)
    ORDER BY td."discNumber", td.position, i.id), '[]'::jsonb)
  FROM items i JOIN media m ON m.id = i."mediaId" JOIN editions e ON e.id = i."editionId"
  JOIN track_details td ON td."itemId" = i.id AND td."orphanedAt" IS NULL
  JOIN LATERAL (SELECT mf.id, (mf."streamInfo"->>'durationSeconds')::float8 AS duration
      FROM item_parts p JOIN media_files mf ON mf.id = p."mediaFileId"
     WHERE p."itemId" = i.id ORDER BY p.version DESC, p.position LIMIT 1) f ON true
  WHERE i.id = ANY($1)"#;

/// A text edition lists the files the reader opens, latest version first, and is left out without one.
const EDITIONS: &str = r#"SELECT COALESCE(jsonb_agg(jsonb_build_object(
    'itemId', i.id, 'family', e.family, 'format', e.format, 'language', e.language,
    'narrators', COALESCE((SELECT jsonb_agg(p.name ORDER BY c.position, c.id)
        FROM media_credits c JOIN persons p ON p.id = c."personId"
        WHERE c."editionId" = e.id AND c.role = 'narrator'), '[]'::jsonb),
    'coverUrl', image_url(e."coverUrl"), 'durationSeconds', e."durationSeconds", 'pageCount', e."pageCount",
    'fileIds', f.ids) ORDER BY e.family DESC, e.id), '[]'::jsonb)
  FROM items i JOIN editions e ON e.id = i."editionId" AND e.family IN ('text', 'audio')
  JOIN LATERAL (SELECT jsonb_agg(p."mediaFileId"
        ORDER BY CASE e.family WHEN 'text' THEN -p.version ELSE p.version END, p.position, p."mediaFileId") AS ids
      FROM item_parts p JOIN media_files mf ON mf.id = p."mediaFileId"
     WHERE p."itemId" = i.id
       AND (e.family = 'audio' OR lower(mf."relativePath") ~ '\.(epub|pdf|cbz)$')) f ON f.ids IS NOT NULL
  WHERE i.id = ANY($1)"#;

const ISSUES: &str = r#"SELECT COALESCE(jsonb_agg(jsonb_build_object(
    'itemId', i.id, 'mediaFileId', f.id,
    'format', lower(substring(f."relativePath" FROM '\.([A-Za-z0-9]+)$')),
    'number', ci.label, 'title', i.title, 'coverUrl', image_url(i."stillUrl"), 'pageCount', ci."pageCount")
    ORDER BY ci.kind <> 'issue', ci."sortNumber", ci.kind, i.id), '[]'::jsonb)
  FROM items i JOIN comic_issues ci ON ci."itemId" = i.id
  JOIN media_files f ON f.id = comic_part(i.id, NULL)
  WHERE i.id = ANY($1)"#;

#[derive(sqlx::FromRow)]
struct File {
    id: i32,
    quality: String,
    info: Option<Value>,
    episode_id: Option<i32>,
}

#[derive(sqlx::FromRow)]
struct Subtitle {
    file: i32,
    id: i32,
    language: String,
    forced: bool,
    hearing_impaired: bool,
    codec: Option<String>,
    stream_index: Option<i32>,
    path: Option<String>,
}

/// The video files a covered item plays.
async fn files(db: &PgPool, share: &Share, media: i32, items: &[i32]) -> Result<Value, AppError> {
    let rows: Vec<File> = sqlx::query_as(
        r#"SELECT f.id, f.quality, f."streamInfo" AS info,
             (SELECT i.id FROM item_parts p JOIN items i ON i.id = p."itemId"
               WHERE p."mediaFileId" = f.id AND i.id = ANY($1) AND i."groupId" IS NOT NULL
               ORDER BY i."number", i.id LIMIT 1) AS episode_id
           FROM media_files f
           WHERE EXISTS (SELECT 1 FROM item_parts p WHERE p."mediaFileId" = f.id AND p."itemId" = ANY($1))
           ORDER BY f.id"#,
    )
    .bind(items)
    .fetch_all(db)
    .await?;
    let whole = share.covers_whole_media(db, media).await?;
    let styled = crate::stream::styled_enabled(db).await?;
    let ids: Vec<i32> = rows.iter().map(|f| f.id).collect();
    let mut subtitles = subtitles(db, &ids, media, whole, styled).await?;
    let mut out = Vec::with_capacity(rows.len());
    for f in rows {
        out.push(json!({
            "id": f.id,
            "episodeId": f.episode_id,
            "quality": f.quality,
            "streamInfo": stream_info(f.info),
            "subtitles": subtitles.remove(&f.id).unwrap_or_default(),
        }));
    }
    Ok(out.into())
}

fn stream_info(stored: Option<Value>) -> Value {
    let Some(mut info) = stored else {
        return Value::Null;
    };
    track_markers::annotate(&mut info);
    let mut all = match info {
        Value::Object(o) => o,
        _ => Map::new(),
    };
    STREAM_INFO
        .iter()
        .filter_map(|k| Some(((*k).to_owned(), all.remove(*k)?)))
        .collect::<Map<_, _>>()
        .into()
}

/// By file of `files`: its rows, and those with no file when the whole media is shared. A sidecar's path never
/// leaves: `external` says what the account player reads from it.
async fn subtitles(
    db: &PgPool,
    files: &[i32],
    media: i32,
    whole: bool,
    styled: bool,
) -> sqlx::Result<HashMap<i32, Vec<Value>>> {
    let rows: Vec<Subtitle> = sqlx::query_as(
        r#"SELECT f.id AS file, s.id, s.language, s.forced, s."hearingImpaired" AS hearing_impaired, s.codec,
             s."streamIndex" AS stream_index, NULLIF(s."filePath", '') AS path
           FROM unnest($1::int[]) f(id) CROSS JOIN subtitle_files s
           WHERE s.status::text IN ('downloaded', 'upgraded', 'synced', 'embedded')
             AND (s."mediaFileId" = f.id OR ($3 AND s."mediaFileId" IS NULL AND s."mediaId" = $2
               AND (s."itemId" IS NULL OR EXISTS (
                 SELECT 1 FROM item_parts p WHERE p."mediaFileId" = f.id AND p."itemId" = s."itemId"))))
           ORDER BY f.id, s.id"#,
    )
    .bind(files)
    .bind(media)
    .bind(whole)
    .fetch_all(db)
    .await?;
    let mut by_file: HashMap<i32, Vec<Value>> = HashMap::new();
    for s in rows {
        by_file.entry(s.file).or_default().push(json!({
            "id": s.id,
            "language": s.language,
            "forced": s.forced,
            "hearingImpaired": s.hearing_impaired,
            "codec": s.codec,
            "streamIndex": s.stream_index.filter(|_| s.path.is_none()),
            "external": s.path.is_some(),
            "burnIn": burns_in(s.codec.as_deref(), s.path.as_deref(), styled),
        }));
    }
    Ok(by_file)
}
