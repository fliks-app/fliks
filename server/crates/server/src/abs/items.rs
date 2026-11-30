//! Libraries, items, series and authors (`abs.md` rules 7-13): audio editions of books as library items.
use super::{Abs, json, not_found};
use crate::{http::AppError, images::keys::Ring, libraries::Visibility, state::AppState};
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use base64::Engine as _;
use chrono::{DateTime, Utc};
use serde_json::{Value, json as j};
use sqlx::{PgPool, types::Json};
use std::collections::HashMap;

type Params = Query<HashMap<String, String>>;

/// One audio edition of a book, its item, the version played and the caller's progress on it.
#[derive(sqlx::FromRow)]
pub struct Item {
    #[sqlx(skip)]
    pub id: String,
    pub edition: i32,
    pub media: i32,
    pub library: i32,
    pub item: i32,
    pub title: String,
    pub subtitle: Option<String>,
    pub overview: Option<String>,
    pub year: Option<i32>,
    pub language: Option<String>,
    pub publisher: Option<String>,
    pub asin: Option<String>,
    pub created: DateTime<Utc>,
    pub updated: DateTime<Utc>,
    pub version: i32,
    pub size: i64,
    pub duration: f64,
    pub tracks: i64,
    pub has_cover: bool,
    pub authors: Json<Vec<Named>>,
    pub narrators: Json<Vec<String>>,
    pub series: Json<Vec<SeriesRef>>,
    pub position: Option<f64>,
    pub played: Option<DateTime<Utc>>,
    pub started: Option<DateTime<Utc>>,
    pub completed: Option<bool>,
    pub total: i64,
}

#[derive(sqlx::FromRow, serde::Deserialize, Clone)]
pub struct Named {
    pub id: String,
    pub name: String,
}

#[derive(serde::Deserialize, Clone)]
pub struct SeriesRef {
    pub id: String,
    pub name: String,
    pub sequence: Option<String>,
}

pub struct Track {
    pub file: i32,
    pub offset: f64,
    pub duration: f64,
    pub size: i64,
    pub rel_path: String,
    pub mtime: i64,
}

/// What a listing asks for; `None` filters nothing.
#[derive(Default)]
pub struct Listing {
    pub library: Option<i32>,
    pub editions: Option<Vec<i32>>,
    pub author: Option<i32>,
    pub series: Option<i32>,
    pub narrator: Option<String>,
    pub progress: Option<String>,
    pub search: Option<String>,
    pub sort: String,
    pub desc: bool,
    pub limit: i64,
    pub offset: i64,
}

impl Listing {
    /// The listing of a request: `filter=<group>.<base64 value>`, `sort`, `desc`, `limit` and `page`.
    pub fn of(p: &HashMap<String, String>, library: Option<i32>) -> Self {
        let mut q = Self {
            library,
            sort: p.get("sort").cloned().unwrap_or_default(),
            desc: p.get("desc").is_some_and(|d| d == "1"),
            limit: p.get("limit").and_then(|v| v.parse().ok()).unwrap_or(0),
            ..Self::default()
        };
        let page: i64 = p.get("page").and_then(|v| v.parse().ok()).unwrap_or(0);
        q.offset = page.max(0) * q.limit;
        if let Some((group, value)) = p.get("filter").and_then(|f| f.split_once('.')) {
            let value = decode(value);
            match group {
                "authors" => q.author = value.parse().ok().or(Some(0)),
                "series" => q.series = value.parse().ok().or(Some(0)),
                "narrators" => q.narrator = Some(value),
                "progress" => q.progress = Some(value),
                _ => {}
            }
        }
        q
    }
}

fn decode(v: &str) -> String {
    let e = base64::engine::general_purpose::STANDARD;
    e.decode(v)
        .or_else(|_| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(v))
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .unwrap_or_default()
}

fn order(sort: &str, desc: bool) -> String {
    let key = match sort {
        "media.metadata.authorName" => {
            "(SELECT p.name FROM media_credits c JOIN persons p ON p.id = c.\"personId\" WHERE c.\"mediaId\" = m.id AND c.role = 'author' AND c.\"editionId\" IS NULL ORDER BY c.position, c.id LIMIT 1)"
        }
        "addedAt" => "m.\"createdAt\"",
        "media.duration" => "v.dur",
        "progress" => "ps.\"lastPlayedAt\"",
        _ => "lower(COALESCE(e.title, m.title))",
    };
    format!(
        "{key} {} NULLS LAST, e.id",
        if desc { "DESC" } else { "ASC" }
    )
}

/// The library items `vis` lets `user` read, filtered and ordered by `q`, with the total before the page.
pub async fn list(
    db: &PgPool,
    ring: &Ring,
    vis: &Visibility,
    user: i32,
    q: &Listing,
) -> Result<Vec<Item>, sqlx::Error> {
    let mut rows: Vec<Item> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        r#"SELECT e.id AS edition, m.id AS media, m."libraryId" AS library, i.id AS item,
  COALESCE(e.title, m.title) AS title, bd.subtitle, m.overview, m.year, e.language, e.publisher,
  (SELECT min(x.value) FROM edition_external_ids x WHERE x."editionId" = e.id AND x.provider = 'asin') AS asin,
  m."createdAt" AS created, GREATEST(i."updatedAt", m."updatedAt", e."updatedAt") AS updated,
  v.version, v.size, v.dur AS duration, v.n AS tracks, (m."posterUrl" IS NOT NULL) AS has_cover,
  COALESCE((SELECT jsonb_agg(jsonb_build_object('id', p.id::text, 'name', p.name) ORDER BY c.position, c.id)
     FROM media_credits c JOIN persons p ON p.id = c."personId"
     WHERE c."mediaId" = m.id AND c.role = 'author' AND c."editionId" IS NULL), '[]'::jsonb) AS authors,
  COALESCE((SELECT jsonb_agg(p.name ORDER BY c.position, c.id)
     FROM media_credits c JOIN persons p ON p.id = c."personId"
     WHERE c."editionId" = e.id AND c.role = 'narrator'), '[]'::jsonb) AS narrators,
  COALESCE((SELECT jsonb_agg(jsonb_build_object('id', co.id::text, 'name', co.name,
       'sequence', COALESCE(en."positionLabel", trim_scale(en.position)::text)) ORDER BY co.id)
     FROM collection_entries en JOIN collections co ON co.id = en."collectionId"
     WHERE en."mediaId" = m.id AND en."itemId" IS NULL), '[]'::jsonb) AS series,
  ps."positionSeconds" AS position, ps."lastPlayedAt" AS played, ps."createdAt" AS started, ps.completed,
  count(*) OVER () AS total
FROM editions e
JOIN media m ON m.id = e."mediaId" AND m.type = 'book'
  AND media_visible(m."libraryId", m.type, m."ageRating", $1, $2, $3)
LEFT JOIN book_details bd ON bd."mediaId" = m.id
JOIN LATERAL (SELECT id, "updatedAt" FROM items WHERE "editionId" = e.id AND "groupId" IS NULL ORDER BY id LIMIT 1) i ON true
JOIN LATERAL (
  SELECT ip.version, count(*) AS n, COALESCE(sum(mf.size), 0)::bigint AS size,
         COALESCE(sum(COALESCE((mf."streamInfo"->>'durationSeconds')::float8, 0)), 0) AS dur
  FROM item_parts ip JOIN media_files mf ON mf.id = ip."mediaFileId"
  WHERE ip."itemId" = i.id AND ip.version = (SELECT max(x.version) FROM item_parts x WHERE x."itemId" = i.id)
  GROUP BY ip.version) v ON true
LEFT JOIN playback_states ps ON ps."userId" = $4 AND ps."itemId" = i.id
WHERE e.family = 'audio'
  AND ($5::int[] IS NULL OR e.id = ANY($5))
  AND ($6::int IS NULL OR m."libraryId" = $6)
  AND ($7::int IS NULL OR EXISTS (SELECT 1 FROM media_credits c WHERE c."mediaId" = m.id AND c.role = 'author'
        AND c."editionId" IS NULL AND c."personId" = $7))
  AND ($8::int IS NULL OR EXISTS (SELECT 1 FROM collection_entries en WHERE en."mediaId" = m.id
        AND en."itemId" IS NULL AND en."collectionId" = $8))
  AND ($9::text IS NULL OR EXISTS (SELECT 1 FROM media_credits c JOIN persons p ON p.id = c."personId"
        WHERE c."editionId" = e.id AND c.role = 'narrator' AND p.name = $9))
  AND ($10::text IS NULL OR CASE $10
        WHEN 'started' THEN ps.id IS NOT NULL
        WHEN 'finished' THEN COALESCE(ps.completed, false)
        WHEN 'in-progress' THEN NOT COALESCE(ps.completed, false) AND COALESCE(ps."positionSeconds", 0) > 0
        WHEN 'not-started' THEN NOT COALESCE(ps.completed, false) AND COALESCE(ps."positionSeconds", 0) = 0
        WHEN 'not-finished' THEN NOT COALESCE(ps.completed, false)
        ELSE true END)
  AND ($11::text IS NULL OR position(lower($11) in lower(COALESCE(e.title, m.title))) > 0)
ORDER BY {} LIMIT $12 OFFSET $13"#,
        order(&q.sort, q.desc)
    )))
    .bind(&vis.libs)
    .bind(vis.max_age)
    .bind(vis.unrated)
    .bind(user)
    .bind(q.editions.as_deref())
    .bind(q.library)
    .bind(q.author)
    .bind(q.series)
    .bind(q.narrator.as_deref())
    .bind(q.progress.as_deref())
    .bind(q.search.as_deref())
    .bind(if q.limit > 0 { q.limit } else { i64::MAX })
    .bind(q.offset)
    .fetch_all(db)
    .await?;
    for r in &mut rows {
        r.id = ring.abs_id(r.edition);
    }
    Ok(rows)
}

/// The item of one edition when the caller reads it.
pub async fn find(
    db: &PgPool,
    ring: &Ring,
    vis: &Visibility,
    user: i32,
    id: &str,
) -> Result<Option<Item>, sqlx::Error> {
    let Some(id) = ring.abs_edition(id) else {
        return Ok(None);
    };
    let q = Listing {
        editions: Some(vec![id]),
        ..Listing::default()
    };
    Ok(list(db, ring, vis, user, &q).await?.into_iter().next())
}

/// The files of an item's version in play order, with their offsets on the item's timeline.
pub async fn tracks(db: &PgPool, item: i32, version: i32) -> Result<Vec<Track>, sqlx::Error> {
    let rows: Vec<(i32, f64, i64, String, i64)> = sqlx::query_as(
        r#"SELECT mf.id, COALESCE((mf."streamInfo"->>'durationSeconds')::float8, 0), mf.size, mf."relativePath",
                  (extract(epoch FROM mf."updatedAt") * 1000)::bigint
           FROM item_parts ip JOIN media_files mf ON mf.id = ip."mediaFileId"
           WHERE ip."itemId" = $1 AND ip.version = $2 ORDER BY ip.position, mf.id"#,
    )
    .bind(item)
    .bind(version)
    .fetch_all(db)
    .await?;
    let mut offset = 0.0;
    Ok(rows
        .into_iter()
        .map(|(file, duration, size, rel_path, mtime)| {
            let t = Track {
                file,
                offset,
                duration,
                size,
                rel_path,
                mtime,
            };
            offset += duration;
            t
        })
        .collect())
}

pub fn mime(path: &str) -> &'static str {
    match path
        .rsplit('.')
        .next()
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("m4a" | "m4b" | "aac") => "audio/mp4",
        Some("flac") => "audio/flac",
        Some("ogg" | "oga" | "opus") => "audio/ogg",
        Some("wav") => "audio/wav",
        _ => "audio/mpeg",
    }
}

fn ext(path: &str) -> String {
    path.rsplit_once('.')
        .map_or(String::new(), |(_, e)| format!(".{e}"))
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// One track as an audio file and as a playable track; `path` is relative, no server path leaves.
pub fn track_json(i: usize, t: &Track, sid: &str) -> (Value, Value) {
    let meta = j!({
        "filename": file_name(&t.rel_path), "ext": ext(&t.rel_path), "path": t.rel_path,
        "relPath": t.rel_path, "size": t.size, "mtimeMs": t.mtime, "ctimeMs": t.mtime, "birthtimeMs": t.mtime,
    });
    let index = i + 1;
    let file = j!({
        "index": index, "ino": t.file.to_string(), "metadata": meta, "addedAt": t.mtime, "updatedAt": t.mtime,
        "trackNumFromMeta": index, "discNumFromMeta": null, "duration": t.duration, "mimeType": mime(&t.rel_path),
        "format": ext(&t.rel_path).trim_start_matches('.'), "invalid": false, "exclude": false,
        "error": null, "timeBase": "1/1000", "channels": 2, "channelLayout": "stereo",
    });
    let track = j!({
        "index": index, "startOffset": t.offset, "duration": t.duration, "title": file_name(&t.rel_path),
        "contentUrl": format!("/public/session/{sid}/track/{index}"), "mimeType": mime(&t.rel_path), "metadata": meta,
    });
    (file, track)
}

fn ignore_prefix(t: &str) -> String {
    for p in ["the ", "an ", "a "] {
        if t.len() > p.len() && t[..p.len()].eq_ignore_ascii_case(p) {
            return format!("{}, {}", &t[p.len()..], &t[..p.len() - 1]);
        }
    }
    t.to_owned()
}

fn ms(t: DateTime<Utc>) -> i64 {
    t.timestamp_millis()
}

fn names(a: &[Named]) -> String {
    a.iter()
        .map(|n| n.name.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

/// The metadata of a book, as `toJSONMinified` plus the `toJSONExpanded` lists.
pub fn metadata_json(it: &Item) -> Value {
    let series_name = it
        .series
        .0
        .iter()
        .map(|s| {
            s.sequence
                .as_ref()
                .map_or(s.name.clone(), |q| format!("{} #{q}", s.name))
        })
        .collect::<Vec<_>>()
        .join(", ");
    j!({
        "title": it.title, "titleIgnorePrefix": ignore_prefix(&it.title), "subtitle": it.subtitle,
        "authorName": names(&it.authors.0), "authorNameLF": names(&it.authors.0),
        "narratorName": it.narrators.0.join(", "), "seriesName": series_name, "genres": [],
        "publishedYear": it.year.map(|y| y.to_string()), "publishedDate": null, "publisher": it.publisher,
        "description": it.overview, "isbn": null, "asin": it.asin, "language": it.language, "explicit": false,
        "authors": it.authors.0.iter().map(|a| j!({"id": a.id, "name": a.name})).collect::<Vec<_>>(),
        "narrators": it.narrators.0,
        "series": it.series.0.iter().map(|s| j!({"id": s.id, "name": s.name, "sequence": s.sequence})).collect::<Vec<_>>(),
    })
}

pub fn cover_path(it: &Item) -> Value {
    it.has_cover
        .then(|| format!("/metadata/items/{}/cover.jpg", it.id))
        .map_or(Value::Null, Value::String)
}

/// The library item: minified, or expanded when the files and chapters are given.
pub fn item_json(it: &Item, files: Option<(&[Track], &[Value], &str)>) -> Value {
    let mut media = j!({
        "metadata": metadata_json(it), "coverPath": cover_path(it), "tags": [], "numTracks": it.tracks,
        "numAudioFiles": it.tracks, "numChapters": 0, "duration": it.duration, "size": it.size, "ebookFormat": null,
    });
    if let Some((tracks, chapters, sid)) = files {
        let (audio, play): (Vec<_>, Vec<_>) = tracks
            .iter()
            .enumerate()
            .map(|(i, t)| track_json(i, t, sid))
            .unzip();
        let o = media.as_object_mut().expect("object");
        o.insert("audioFiles".into(), audio.into());
        o.insert("tracks".into(), play.into());
        o.insert("numChapters".into(), chapters.len().into());
        o.insert("chapters".into(), chapters.to_vec().into());
        o.insert("ebookFile".into(), Value::Null);
    }
    let id = &it.id;
    let mut out = j!({
        "id": id, "ino": id, "libraryId": it.library.to_string(), "folderId": it.library.to_string(),
        "path": format!("/{}", it.title), "relPath": it.title, "isFile": false,
        "mtimeMs": ms(it.updated), "ctimeMs": ms(it.updated), "birthtimeMs": ms(it.created),
        "addedAt": ms(it.created), "updatedAt": ms(it.updated), "lastScan": null, "scanVersion": null,
        "isMissing": false, "isInvalid": false, "mediaType": "book", "media": media,
        "numFiles": it.tracks, "size": it.size,
    });
    if files.is_some() {
        out["libraryFiles"] = j!([]);
    }
    out
}

pub async fn library_ids(db: &PgPool, vis: &Visibility) -> Result<Vec<i32>, sqlx::Error> {
    sqlx::query_scalar(
        r#"SELECT id FROM libraries WHERE id = ANY($1) AND "mediaTypes" ? 'book' ORDER BY id"#,
    )
    .bind(&vis.libs)
    .fetch_all(db)
    .await
}

async fn library_json(db: &PgPool, vis: &Visibility) -> Result<Vec<Value>, sqlx::Error> {
    let rows: Vec<(i32, String, DateTime<Utc>, DateTime<Utc>)> = sqlx::query_as(
        r#"SELECT id, name, "createdAt", "updatedAt" FROM libraries
           WHERE id = ANY($1) AND "mediaTypes" ? 'book' ORDER BY id"#,
    )
    .bind(&vis.libs)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .enumerate()
        .map(|(n, (id, name, created, updated))| {
            j!({
                "id": id.to_string(), "name": name,
                "folders": [{"id": id.to_string(), "fullPath": "/audiobooks", "libraryId": id.to_string(), "addedAt": ms(created)}],
                "displayOrder": n + 1, "icon": "audiobookshelf", "mediaType": "book", "provider": "audible",
                "settings": {"coverAspectRatio": 1, "disableWatcher": false, "skipMatchingMediaWithAsin": false,
                    "skipMatchingMediaWithIsbn": false, "autoScanCronExpression": null,
                    "epubsAllowScriptedContent": false, "hideSingleBookSeries": false,
                    "onlyShowLaterBooksInContinueSeries": false},
                "createdAt": ms(created), "lastUpdate": ms(updated),
            })
        })
        .collect())
}

pub async fn libraries(State(st): State<AppState>, c: Abs) -> Result<Response, AppError> {
    Ok(json(j!({"libraries": library_json(&st.db, &c.vis).await?})))
}

pub async fn library(
    State(st): State<AppState>,
    c: Abs,
    Path(id): Path<i32>,
    Query(p): Params,
) -> Result<Response, AppError> {
    let ring = st.image_keys.ring().await;
    let want = id.to_string();
    let Some(lib) = library_json(&st.db, &c.vis)
        .await?
        .into_iter()
        .find(|l| l["id"].as_str() == Some(want.as_str()))
    else {
        return Ok(not_found());
    };
    if !p.get("include").is_some_and(|i| i.contains("filterdata")) {
        return Ok(json(lib));
    }
    let authors = authors(&st.db, &c.vis, Some(id), None).await?;
    let series = series_of(&st.db, &ring, &c.vis, c.user(), Some(id), None).await?;
    Ok(json(j!({
        "filterdata": {
            "authors": authors.iter().map(|a| j!({"id": a["id"], "name": a["name"]})).collect::<Vec<_>>(),
            "genres": [], "tags": [], "languages": [], "narrators": [],
            "series": series.iter().map(|s| j!({"id": s["id"], "name": s["name"]})).collect::<Vec<_>>(),
        },
        "issues": 0, "numUserPlaylists": 0, "library": lib,
    })))
}

fn in_library(c: &Abs, id: i32) -> bool {
    c.vis.allows_library(id)
}

/// The page of a library's items, with the fields the apps list by.
pub async fn library_items(
    State(st): State<AppState>,
    c: Abs,
    Path(id): Path<i32>,
    Query(p): Params,
) -> Result<Response, AppError> {
    let ring = st.image_keys.ring().await;
    if !in_library(&c, id) {
        return Ok(not_found());
    }
    let q = Listing::of(&p, Some(id));
    let rows = list(&st.db, &ring, &c.vis, c.user(), &q).await?;
    let total = rows.first().map_or(0, |r| r.total);
    let results: Vec<Value> = rows
        .iter()
        .map(|r| with_progress(r, c.user(), item_json(r, None)))
        .collect();
    Ok(json(j!({
        "results": results, "total": total, "limit": q.limit, "page": p.get("page").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0),
        "sortBy": q.sort, "sortDesc": q.desc, "filterBy": p.get("filter"), "mediaType": "book",
        "minified": true, "collapseseries": false, "include": p.get("include").cloned().unwrap_or_default(),
    })))
}

/// The caller's progress rides along on `userMediaProgress`, as the apps read it for downloads.
fn with_progress(r: &Item, user: i32, mut v: Value) -> Value {
    if let Some(p) = super::progress::of_item(r, user) {
        v["userMediaProgress"] = p;
    }
    v
}

/// The book an item is, with its files and chapters, for the detail page and the play session.
pub async fn expanded(st: &AppState, c: &Abs, it: &Item, sid: &str) -> Result<Value, AppError> {
    let tracks = tracks(&st.db, it.item, it.version).await?;
    let chapters = crate::media::books::chapters(&st.db, c.user(), it.media, it.edition, Some(it.version), &c.vis)
        .await?
        .iter()
        .enumerate()
        .map(|(i, ch)| j!({"id": i, "start": ch["startSeconds"], "end": ch["endSeconds"], "title": ch["title"]}))
        .collect::<Vec<_>>();
    Ok(with_progress(
        it,
        c.user(),
        item_json(it, Some((&tracks, &chapters, sid))),
    ))
}

pub async fn item(
    State(st): State<AppState>,
    c: Abs,
    Path(id): Path<String>,
) -> Result<Response, AppError> {
    let ring = st.image_keys.ring().await;
    let Some(it) = find(&st.db, &ring, &c.vis, c.user(), &id).await? else {
        return Ok(not_found());
    };
    Ok(json(expanded(&st, &c, &it, "").await?))
}

pub async fn empty_page(_c: Abs) -> Response {
    json(j!({"results": [], "total": 0, "limit": 0, "page": 0}))
}

#[derive(sqlx::FromRow)]
struct SeriesRow {
    id: i32,
    name: String,
    added: DateTime<Utc>,
    updated: DateTime<Utc>,
    editions: Vec<i32>,
}

#[derive(sqlx::FromRow)]
struct AuthorRow {
    id: i32,
    name: String,
    added: DateTime<Utc>,
    updated: DateTime<Utc>,
    books: i64,
    library: i32,
}

/// The series with a book the caller reads, each with those books in order.
async fn series_of(
    db: &PgPool,
    ring: &Ring,
    vis: &Visibility,
    user: i32,
    library: Option<i32>,
    only: Option<i32>,
) -> Result<Vec<Value>, sqlx::Error> {
    let rows: Vec<SeriesRow> = sqlx::query_as(
        r#"SELECT co.id, co.name, min(m."createdAt") AS added, max(co."updatedAt") AS updated,
                  array_agg(e.id ORDER BY en.position NULLS LAST, e.id) AS editions
           FROM collections co
           JOIN collection_entries en ON en."collectionId" = co.id AND en."itemId" IS NULL
           JOIN media m ON m.id = en."mediaId" AND m.type = 'book'
             AND media_visible(m."libraryId", m.type, m."ageRating", $1, $2, $3)
           JOIN editions e ON e."mediaId" = m.id AND e.family = 'audio'
             AND EXISTS (SELECT 1 FROM item_parts ip JOIN items i ON i.id = ip."itemId" WHERE i."editionId" = e.id)
           WHERE ($4::int IS NULL OR m."libraryId" = $4) AND ($5::int IS NULL OR co.id = $5)
           GROUP BY co.id ORDER BY lower(co.name), co.id"#,
    )
    .bind(&vis.libs)
    .bind(vis.max_age)
    .bind(vis.unrated)
    .bind(library)
    .bind(only)
    .fetch_all(db)
    .await?;
    let all: Vec<i32> = rows
        .iter()
        .flat_map(|r| r.editions.iter().copied())
        .collect();
    let items = list(
        db,
        ring,
        vis,
        user,
        &Listing {
            editions: Some(all),
            ..Listing::default()
        },
    )
    .await?;
    let by_id: HashMap<i32, &Item> = items.iter().map(|i| (i.edition, i)).collect();
    Ok(rows
        .into_iter()
        .map(|SeriesRow { id, name, added, updated, editions }| {
            let books: Vec<&Item> = editions.iter().filter_map(|e| by_id.get(e).copied()).collect();
            j!({
                "id": id.to_string(), "name": name, "nameIgnorePrefix": ignore_prefix(&name),
                "nameIgnorePrefixSort": ignore_prefix(&name).to_lowercase(), "type": "series",
                "books": books.iter().map(|b| item_json(b, None)).collect::<Vec<_>>(),
                "addedAt": ms(added), "updatedAt": ms(updated), "totalDuration": books.iter().map(|b| b.duration).sum::<f64>(),
                "libraryId": books.first().map(|b| b.library.to_string()),
            })
        })
        .collect())
}

pub async fn library_series(
    State(st): State<AppState>,
    c: Abs,
    Path(id): Path<i32>,
    Query(p): Params,
) -> Result<Response, AppError> {
    let ring = st.image_keys.ring().await;
    if !in_library(&c, id) {
        return Ok(not_found());
    }
    let mut results = series_of(&st.db, &ring, &c.vis, c.user(), Some(id), None).await?;
    if p.get("desc").is_some_and(|d| d == "1") {
        results.reverse();
    }
    Ok(json(j!({
        "results": results, "total": results.len(), "limit": 0, "page": 0, "sortBy": p.get("sort"),
        "sortDesc": p.get("desc").is_some_and(|d| d == "1"), "filterBy": null, "minified": true, "include": "",
    })))
}

pub async fn series(
    State(st): State<AppState>,
    c: Abs,
    Path(id): Path<i32>,
) -> Result<Response, AppError> {
    let ring = st.image_keys.ring().await;
    Ok(
        match series_of(&st.db, &ring, &c.vis, c.user(), None, Some(id))
            .await?
            .pop()
        {
            Some(s) => json(s),
            None => not_found(),
        },
    )
}

/// The persons credited as author on a book the caller reads.
async fn authors(
    db: &PgPool,
    vis: &Visibility,
    library: Option<i32>,
    only: Option<i32>,
) -> Result<Vec<Value>, sqlx::Error> {
    let rows: Vec<AuthorRow> = sqlx::query_as(
        r#"SELECT p.id, p.name, min(m."createdAt") AS added, max(m."updatedAt") AS updated,
                  count(DISTINCT e.id) AS books, min(m."libraryId") AS library
           FROM persons p
           JOIN media_credits c ON c."personId" = p.id AND c.role = 'author' AND c."editionId" IS NULL
           JOIN media m ON m.id = c."mediaId" AND m.type = 'book'
             AND media_visible(m."libraryId", m.type, m."ageRating", $1, $2, $3)
           JOIN editions e ON e."mediaId" = m.id AND e.family = 'audio'
             AND EXISTS (SELECT 1 FROM item_parts ip JOIN items i ON i.id = ip."itemId" WHERE i."editionId" = e.id)
           WHERE ($4::int IS NULL OR m."libraryId" = $4) AND ($5::int IS NULL OR p.id = $5)
           GROUP BY p.id ORDER BY lower(p.name), p.id"#,
    )
    .bind(&vis.libs)
    .bind(vis.max_age)
    .bind(vis.unrated)
    .bind(library)
    .bind(only)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|AuthorRow { id, name, added, updated, books, library: lib }| {
            j!({"id": id.to_string(), "asin": null, "name": name, "description": null, "imagePath": null,
                "addedAt": ms(added), "updatedAt": ms(updated), "numBooks": books, "libraryId": lib.to_string()})
        })
        .collect())
}

pub async fn library_authors(
    State(st): State<AppState>,
    c: Abs,
    Path(id): Path<i32>,
) -> Result<Response, AppError> {
    if !in_library(&c, id) {
        return Ok(not_found());
    }
    Ok(json(
        j!({"authors": authors(&st.db, &c.vis, Some(id), None).await?}),
    ))
}

pub async fn author(
    State(st): State<AppState>,
    c: Abs,
    Path(id): Path<i32>,
    Query(p): Params,
) -> Result<Response, AppError> {
    let ring = st.image_keys.ring().await;
    let Some(mut a) = authors(&st.db, &c.vis, None, Some(id)).await?.pop() else {
        return Ok(not_found());
    };
    let include = p.get("include").cloned().unwrap_or_default();
    if include.contains("items") {
        let q = Listing {
            author: Some(id),
            sort: "media.metadata.title".into(),
            ..Listing::default()
        };
        let rows = list(&st.db, &ring, &c.vis, c.user(), &q).await?;
        a["libraryItems"] = rows
            .iter()
            .map(|r| item_json(r, None))
            .collect::<Vec<_>>()
            .into();
    }
    Ok(json(a))
}

pub async fn search(
    State(st): State<AppState>,
    c: Abs,
    Path(id): Path<i32>,
    Query(p): Params,
) -> Result<Response, AppError> {
    let ring = st.image_keys.ring().await;
    if !in_library(&c, id) {
        return Ok(not_found());
    }
    let needle = p
        .get("q")
        .map(|q| q.trim().to_lowercase())
        .filter(|q| !q.is_empty());
    let Some(needle) = needle else {
        return Ok((StatusCode::BAD_REQUEST, "Query q is required").into_response());
    };
    let q = Listing {
        search: Some(needle.clone()),
        limit: 12,
        sort: "media.metadata.title".into(),
        ..Listing::of(&HashMap::new(), Some(id))
    };
    let books = list(&st.db, &ring, &c.vis, c.user(), &q).await?;
    let series: Vec<Value> = series_of(&st.db, &ring, &c.vis, c.user(), Some(id), None)
        .await?
        .into_iter()
        .filter(|s| s["name"].as_str().is_some_and(|n| n.to_lowercase().contains(&needle)))
        .map(|s| j!({"series": {"id": s["id"], "name": s["name"], "nameIgnorePrefix": s["nameIgnorePrefix"]}, "books": s["books"]}))
        .collect();
    let authors: Vec<Value> = authors(&st.db, &c.vis, Some(id), None)
        .await?
        .into_iter()
        .filter(|a| {
            a["name"]
                .as_str()
                .is_some_and(|n| n.to_lowercase().contains(&needle))
        })
        .collect();
    Ok(json(j!({
        "book": books.iter().map(|b| j!({"libraryItem": item_json(b, None), "matchKey": "title", "matchText": b.title})).collect::<Vec<_>>(),
        "narrators": [], "tags": [], "genres": [], "podcast": [], "series": series, "authors": authors,
    })))
}

/// The home shelves: what the caller is listening to, what was added, and what they finished.
pub async fn personalized(
    State(st): State<AppState>,
    c: Abs,
    Path(id): Path<i32>,
) -> Result<Response, AppError> {
    let ring = st.image_keys.ring().await;
    if !in_library(&c, id) {
        return Ok(not_found());
    }
    let user = c.user();
    let shelf = |id: &str, label: &str, key: &str, rows: &[Item]| {
        j!({"id": id, "label": label, "labelStringKey": key, "type": "book", "category": "book",
            "entities": rows.iter().map(|r| with_progress(r, user, item_json(r, None))).collect::<Vec<_>>(), "total": rows.len()})
    };
    let mut shelves = vec![];
    for (sid, label, key, progress, sort, desc) in [
        (
            "continue-listening",
            "Continue Listening",
            "LabelContinueListening",
            Some("in-progress"),
            "progress",
            true,
        ),
        (
            "recently-added",
            "Recently Added",
            "LabelRecentlyAdded",
            None,
            "addedAt",
            true,
        ),
        (
            "listen-again",
            "Listen Again",
            "LabelListenAgain",
            Some("finished"),
            "progress",
            true,
        ),
    ] {
        let q = Listing {
            library: Some(id),
            progress: progress.map(str::to_owned),
            sort: sort.into(),
            desc,
            limit: 10,
            ..Listing::default()
        };
        let rows = list(&st.db, &ring, &c.vis, c.user(), &q).await?;
        if !rows.is_empty() {
            shelves.push(shelf(sid, label, key, &rows));
        }
    }
    Ok(json(Value::Array(shelves)))
}
