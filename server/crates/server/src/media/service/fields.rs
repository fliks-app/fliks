//! The one writer of the `media` columns every kind shares (`metadata-orchestrator.md` rule 41).
use super::map_status;
use crate::{
    http::AppError,
    images::paths::{Target, Variant},
    ingest::record::file_records,
    media::{details::set_release_dates, field_sources, items::lock_versions},
    state::AppState,
};
use fliks_domain::{
    external_id::Namespace,
    media::{kind::MediaKind, release::ReleaseKind},
    metadata::{
        field::Field,
        merge::{FieldOrder, merge},
    },
};
use serde_json::{Map, Value};
use sqlx::{PgConnection, Postgres, Transaction};

/// The values of a merged record; a field the merge left out (locked or absent) stays `None`.
#[derive(Default)]
pub struct Fields {
    pub title: Option<String>,
    pub original_title: Option<String>,
    pub english_title: Option<String>,
    pub alternative_titles: Option<Value>,
    pub year: Option<i32>,
    pub overview: Option<String>,
    pub status: Option<String>,
    pub poster_url: Option<String>,
    pub fanart_url: Option<String>,
    pub logo_url: Option<String>,
    pub rating: Option<f64>,
    pub genres: Option<Value>,
    pub runtime: Option<i32>,
    /// The picked certification label and its minimum age; the age is `NULL` for a label no scheme knows.
    pub content_rating: Option<(String, Option<i16>)>,
}

impl Fields {
    /// A certification is picked with no region (the US one, else any); a provider read sets the region's.
    pub fn from_map(kind: MediaKind, m: &Map<String, Value>) -> Self {
        let text = |k: &str| {
            m.get(k)
                .and_then(Value::as_str)
                .filter(|t| !t.trim().is_empty())
                .map(str::to_owned)
        };
        let list = |k: &str| m.get(k).filter(|v| v.is_array()).cloned();
        let int = |k: &str| {
            m.get(k)
                .and_then(Value::as_f64)
                .filter(|n| n.is_finite())
                .map(|n| n as i32)
        };
        Self {
            title: text("title"),
            original_title: text("originalTitle"),
            english_title: text("englishTitle"),
            alternative_titles: list("alternativeTitles"),
            year: int("year").filter(|y| (1..=9999).contains(y)),
            overview: text("overview"),
            status: m
                .get("status")
                .and_then(Value::as_str)
                .map(|s| map_status(kind, s).to_owned()),
            poster_url: text("posterUrl"),
            fanart_url: text("fanartUrl"),
            logo_url: text("logoUrl"),
            rating: m
                .get("rating")
                .and_then(Value::as_f64)
                .filter(|r| r.is_finite()),
            genres: list("genres"),
            runtime: int("runtime"),
            content_rating: m
                .get("certifications")
                .and_then(|v| fliks_domain::rating::resolve(v, "")),
        }
    }
}

/// Writes the given fields of `media` and stamps `metadataRefreshedAt`; a `None` leaves its column.
pub async fn apply(c: &mut PgConnection, media: i32, f: &Fields) -> sqlx::Result<()> {
    sqlx::query!(
        r#"UPDATE media SET title = COALESCE($2, title), "originalTitle" = COALESCE($3, "originalTitle"),
             "englishTitle" = COALESCE($16, "englishTitle"), "alternativeTitles" = COALESCE($4, "alternativeTitles"),
             year = COALESCE($5, year), overview = COALESCE($6, overview),
             status = COALESCE($7::text::media_status_enum, status), "posterUrl" = COALESCE($8, "posterUrl"),
             "fanartUrl" = COALESCE($9, "fanartUrl"), "logoUrl" = COALESCE($10, "logoUrl"),
             rating = COALESCE($11, rating), genres = COALESCE($12, genres), runtime = COALESCE($13, runtime),
             "contentRating" = COALESCE($14, "contentRating"),
             "ageRating" = CASE WHEN $14::text IS NULL THEN "ageRating" ELSE $15 END,
             "metadataRefreshedAt" = now()
           WHERE id = $1"#,
        media,
        f.title,
        f.original_title,
        f.alternative_titles,
        f.year,
        f.overview,
        f.status,
        f.poster_url,
        f.fanart_url,
        f.logo_url,
        f.rating,
        f.genres,
        f.runtime,
        f.content_rating.as_ref().map(|r| r.0.as_str()),
        f.content_rating.as_ref().and_then(|r| r.1),
        f.english_title
    )
    .execute(c)
    .await?;
    Ok(())
}

/// The common half of a provider write to a `kind` media linked to `(ns, ...)`: stores the poster
/// unless locked, takes the locks, merges `provided` (and the file records when `with_files`) under
/// the locked fields, and writes the shared columns and sources. `None` when the media is gone or
/// of another kind; else the open transaction, for the caller's kind-specific rows, and the merged record.
pub(crate) async fn write_provider_fields(
    st: &AppState,
    (media, kind, ns): (i32, MediaKind, Namespace),
    poster_url: Option<&str>,
    provided: Vec<(&str, Option<Value>)>,
    with_files: bool,
) -> Result<Option<(Transaction<'static, Postgres>, Map<String, Value>)>, AppError> {
    // Only a stored local copy is ever written as the poster.
    let stored = match poster_url {
        Some(url)
            if !field_sources::locked_fields(&st.db, media)
                .await?
                .contains(&Field::PosterUrl) =>
        {
            st.images
                .download_and_store(url, &Target::media(media, Variant::Poster))
                .await
        }
        _ => None,
    };
    let mut tx = st.db.begin().await?;
    lock_versions(&mut tx, media).await?;
    let alive: Option<String> =
        sqlx::query_scalar(r#"SELECT type FROM media WHERE id = $1 FOR UPDATE"#)
            .bind(media)
            .fetch_optional(&mut *tx)
            .await?;
    if alive.as_deref() != Some(kind.as_str()) {
        return Ok(None);
    }
    let locked = field_sources::locked_fields(&mut *tx, media).await?;
    let mut map = Map::new();
    for (k, v) in provided
        .into_iter()
        .chain([("posterUrl", stored.map(Value::from))])
    {
        if let Some(v) = v {
            map.insert(k.into(), v);
        }
    }
    let mut records = vec![(ns, map)];
    if with_files {
        let files = file_records(st, media).await;
        records.extend(files.into_iter().map(|r| (Namespace::FILE, r)));
    }
    let (merged, provenance) = merge(&records, &FieldOrder::new(kind, &[ns]), &locked);
    apply(&mut tx, media, &Fields::from_map(kind, &merged)).await?;
    field_sources::merge_field_sources(&mut tx, media, &provenance).await?;
    Ok(Some((tx, merged)))
}

/// The shared columns of `media` a merge or an edit reasons about, as `jsonb_build_object` arguments.
pub(crate) const SHARED_COLUMNS: &str = r#"'title', title, 'originalTitle', "originalTitle", 'year', year,
    'overview', overview, 'posterUrl', "posterUrl", 'fanartUrl', "fanartUrl", 'logoUrl', "logoUrl",
    'rating', rating, 'genres', genres, 'runtime', runtime, 'alternativeTitles', "alternativeTitles",
    'contentRating', "contentRating""#;

/// The shared columns that hold a value no source row accounts for: a hand edit, a creation guess.
pub(crate) async fn unsourced(c: &mut PgConnection, media: i32) -> sqlx::Result<Vec<Field>> {
    let current: Option<Value> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT jsonb_build_object({SHARED_COLUMNS}) FROM media WHERE id = $1"
    )))
    .bind(media)
    .fetch_optional(&mut *c)
    .await?;
    let sourced: Vec<String> =
        sqlx::query_scalar(r#"SELECT field FROM media_field_sources WHERE "mediaId" = $1"#)
            .bind(media)
            .fetch_all(&mut *c)
            .await?;
    let filled = |v: &Value| match v {
        Value::Null => false,
        Value::String(s) => !s.trim().is_empty(),
        Value::Array(a) => !a.is_empty(),
        _ => true,
    };
    Ok(current
        .and_then(|v| v.as_object().cloned())
        .into_iter()
        .flatten()
        .filter(|(k, v)| filled(v) && !sourced.contains(k))
        .filter_map(|(k, _)| Field::parse(&k))
        .collect())
}

/// The fields a `file` source may not write: locked, set by hand or by a provider, or unsourced.
pub(crate) async fn held_from_file(c: &mut PgConnection, media: i32) -> sqlx::Result<Vec<Field>> {
    let mut held = field_sources::not_from_file(&mut *c, media).await?;
    held.extend(unsourced(c, media).await?);
    Ok(held)
}

/// Merges the file records into `media` and writes the result: the shared columns, the kind's own,
/// and the sources. A file only fills a field that is empty or already attributed to `file`.
pub async fn merge_files(
    c: &mut PgConnection,
    media: i32,
    kind: MediaKind,
    records: &[Map<String, Value>],
) -> sqlx::Result<()> {
    let held = held_from_file(c, media).await?;
    let records: Vec<_> = records
        .iter()
        .map(|r| (Namespace::FILE, r.clone()))
        .collect();
    let (m, provenance) = merge(&records, &FieldOrder::new(kind, &[]), &held);
    apply(c, media, &Fields::from_map(kind, &m)).await?;
    let date = m
        .get("releaseDate")
        .and_then(Value::as_str)
        .map(|d| d.chars().take(10).collect::<String>());
    if kind.is_video() && !held.contains(&Field::ReleaseDates) {
        set_release_dates(c, media, &[(ReleaseKind::Release, date)], true).await?;
    }
    if kind == MediaKind::Comic {
        crate::metadata::comics::set_details(c, media, &m).await?;
    }
    field_sources::merge_field_sources(c, media, &provenance).await
}

/// Reads the files of a media and merges them; nothing is written when a video holds an id (the
/// provider's refresh merges the files with its record) or when no file could be read.
pub async fn merge_unmatched(st: &AppState, media: i32) -> sqlx::Result<bool> {
    let kind = sqlx::query_scalar!(r#"SELECT type FROM media WHERE id = $1"#, media)
        .fetch_optional(&st.db)
        .await?
        .and_then(|t| MediaKind::parse(&t));
    let Some(kind) = kind.filter(|k| {
        matches!(
            k,
            MediaKind::Movie | MediaKind::Series | MediaKind::Comic | MediaKind::Album
        )
    }) else {
        return Ok(false);
    };
    let records = file_records(st, media).await;
    if records.is_empty() {
        return Ok(false);
    }
    let mut tx = st.db.begin().await?;
    // An identify that links an id meanwhile waits here, then its refresh merges the files.
    let live = sqlx::query_scalar!("SELECT id FROM media WHERE id = $1 FOR UPDATE", media)
        .fetch_optional(&mut *tx)
        .await?;
    // A comic that holds an id still takes what its new files fill; the merge spares provider fields.
    let held_id =
        kind != MediaKind::Comic && crate::media::external_ids::any(&mut *tx, media).await?;
    if live.is_none() || held_id {
        return Ok(false);
    }
    merge_files(&mut tx, media, kind, &records).await?;
    tx.commit().await?;
    Ok(true)
}
