//! `GET /api/media` and `recently-added` (`media-query.md` rules 14-27, 33-34, 67-72).
use super::{
    books, comics,
    facets::{DETAILS, qualities_of},
    hydrate, music,
    params::{Recent, Search},
    wants::video_want_join,
};
use crate::{http::kinds::Kinds, libraries::Visibility};
use chrono::{NaiveDate, Utc};
use fliks_domain::{
    js,
    language::language_aliases,
    media::{
        kind::MediaKind,
        search::{contains_pattern, prefix_tsquery, title_patterns},
    },
    release::parsing::quality::{APP_QUALITIES, rank_from_quality_string},
};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, QueryBuilder};
use std::collections::HashMap;

/// Rule 22's `<ME>`: a monitored season holds a monitored, aired, not-on-disk episode.
const MISSING_EPISODE: &str = r#"EXISTS (
  SELECT 1 FROM item_groups ms JOIN items me ON me."groupId" = ms.id
  WHERE ms."mediaId" = media.id AND ms."number" > 0
    AND ms.monitored = true AND me.monitored = true
    AND me."airDate" <= "#;
const MISSING_EPISODE_TAIL: &str = r#" AND NOT EXISTS (SELECT 1 FROM item_parts ip WHERE ip."itemId" = me.id)
)"#;

/// Distinct stored qualities with their rank, for the cutoff filter in SQL.
struct QualityMap {
    names: Vec<String>,
    ranks: Vec<i32>,
}

async fn quality_map(db: &PgPool) -> Result<QualityMap, sqlx::Error> {
    let names = sqlx::query_scalar!(r#"SELECT DISTINCT quality AS "quality!" FROM media_files"#)
        .fetch_all(db)
        .await?;
    let ranks = names
        .iter()
        .map(|q| rank_from_quality_string(Some(q)) as i32)
        .collect();
    Ok(QualityMap { names, ranks })
}

pub(crate) fn letter_filter(raw: &str) -> Option<String> {
    let up = raw.to_uppercase();
    let mut cs = up.chars();
    match (cs.next(), cs.next()) {
        (Some('#'), None) => Some("#".into()),
        (Some(c), None) if c.is_ascii_uppercase() => Some(up),
        _ => None,
    }
}

/// `FROM` and `WHERE` shared by the page and the count; binds restart at `$1` in each builder.
fn push_scope(
    qb: &mut QueryBuilder<Postgres>,
    p: &Search,
    vis: &Visibility,
    kinds: &Kinds,
    uid: Option<i32>,
    cutoff: Option<&QualityMap>,
    today: NaiveDate,
) {
    qb.push(" FROM media");
    if cutoff.is_some() || p.quality_profile_id.is_some_and(|v| v != 0) {
        qb.push(" ").push(video_want_join("media"));
    }
    if cutoff.is_some() {
        qb.push(" JOIN quality_profiles qp ON qp.id = w.\"qualityProfileId\" JOIN LATERAL (SELECT t.rank AS cr FROM unnest(");
        qb.push_bind(
            APP_QUALITIES
                .iter()
                .map(|q| q.id as i32)
                .collect::<Vec<_>>(),
        );
        qb.push("::int4[], ");
        qb.push_bind(
            APP_QUALITIES
                .iter()
                .map(|q| q.rank as i32)
                .collect::<Vec<_>>(),
        );
        qb.push("::int4[]) AS t(id, rank) WHERE t.id = qp.cutoff) c ON true");
    }
    qb.push(" WHERE ");
    vis.push_visible(
        qb,
        "media.\"libraryId\"",
        "media.type",
        "media.\"ageRating\"",
    );
    qb.push(" AND media.type = ANY(")
        .push_bind(kinds.names())
        .push(")");
    if let Some(l) = p.library_id.filter(|l| *l != 0) {
        qb.push(" AND media.\"libraryId\" = ").push_bind(l);
    }
    if !p.media_types.is_empty() {
        let names: Vec<String> = p
            .media_types
            .iter()
            .map(|k| k.as_str().to_owned())
            .collect();
        qb.push(" AND media.type = ANY(").push_bind(names).push(")");
    }
    if let Some(s) = &p.status {
        qb.push(" AND media.status::text = ").push_bind(s.clone());
    }
    if let Some(m) = p.monitored {
        qb.push(" AND media.monitored = ").push_bind(m);
    }
    if let Some(y) = p.year.filter(|y| *y != 0) {
        qb.push(" AND media.year = ").push_bind(y);
    }
    if let Some(y) = p.year_min {
        qb.push(" AND media.year >= ").push_bind(y);
    }
    if let Some(y) = p.year_max {
        qb.push(" AND media.year <= ").push_bind(y);
    }
    if let Some(v) = p.vote_min {
        qb.push(" AND media.rating >= ").push_bind(v);
    }
    if let Some(g) = p.genre.as_deref().filter(|g| !g.is_empty()) {
        qb.push(" AND media.genres @> ").push_bind(json!([g]));
    }
    if !p.genres.is_empty() {
        qb.push(" AND media.genres @> ").push_bind(json!(p.genres));
    }
    if let Some(v) = p.collection_id.filter(|v| *v != 0) {
        qb.push(" AND EXISTS (SELECT 1 FROM collection_entries e JOIN collection_external_ids x ON x.\"collectionId\" = e.\"collectionId\" AND x.provider = 'tmdb' WHERE e.\"mediaId\" = media.id AND e.\"itemId\" IS NULL AND x.value = ")
            .push_bind(v.to_string())
            .push(")");
    }
    push_book_filters(qb, p, uid);
    push_advanced_filters(qb, p);
    for (table, col, v) in [
        ("w", "qualityProfileId", p.quality_profile_id),
        ("media", "languageProfileId", p.language_profile_id),
    ] {
        if let Some(v) = v.filter(|v| *v != 0) {
            qb.push(format!(" AND {table}.\"{col}\" = ")).push_bind(v);
        }
    }
    match p.missing {
        Some(true) => {
            qb.push(
                " AND (NOT EXISTS (SELECT 1 FROM media_files f WHERE f.\"mediaId\" = media.id) OR ",
            );
            qb.push(MISSING_EPISODE)
                .push_bind(today)
                .push(MISSING_EPISODE_TAIL)
                .push(")");
        }
        Some(false) => {
            qb.push(
                " AND (EXISTS (SELECT 1 FROM media_files f WHERE f.\"mediaId\" = media.id) AND NOT ",
            );
            qb.push(MISSING_EPISODE)
                .push_bind(today)
                .push(MISSING_EPISODE_TAIL)
                .push(")");
        }
        None => {}
    }
    if p.unidentified {
        // An album is identified by its MusicBrainz release: one held by another id, or still to review, is not.
        qb.push(
            " AND NOT EXISTS (SELECT 1 FROM media_external_ids x WHERE x.\"mediaId\" = media.id \
             AND (media.type <> 'album' OR x.provider = 'musicbrainz'))",
        );
    }
    match p
        .letter
        .as_deref()
        .filter(|l| !l.is_empty())
        .and_then(letter_filter)
    {
        Some(l) if l == "#" => {
            qb.push(" AND media.title !~ '^[A-Za-z]'");
        }
        Some(l) => {
            qb.push(" AND UPPER(LEFT(media.title, 1)) = ").push_bind(l);
        }
        None => {}
    }
    if p.exclude_watched || p.only_watched {
        let not = if p.only_watched { "" } else { "NOT " };
        qb.push(format!(
            " AND {not}({})",
            super::watched::predicate(super::watched::viewer(uid), "media")
        ));
    }
    if p.requested_by_me {
        qb.push(" AND media.\"addedById\" = ").push_bind(uid);
    }
    if let Some(map) = cutoff {
        push_cutoff(qb, map);
    }
}

/// Rule 19's advanced filters: each list matches any of its values.
fn push_advanced_filters(qb: &mut QueryBuilder<Postgres>, p: &Search) {
    let details = |qb: &mut QueryBuilder<Postgres>, test: &str, v: &Vec<String>| {
        if !v.is_empty() {
            qb.push(format!(
                " AND EXISTS (SELECT 1 FROM {DETAILS} d WHERE d.\"mediaId\" = media.id AND {test}"
            ))
            .push_bind(v.clone())
            .push("))");
        }
    };
    details(
        qb,
        "jsonb_exists_any(d.\"productionCountries\", ",
        &p.countries,
    );
    details(qb, "d.\"originalLanguage\" = ANY(", &p.original_languages);
    details(
        qb,
        "jsonb_exists_any(d.\"productionCompanies\", ",
        &p.studios,
    );
    details(qb, "jsonb_exists_any(d.keywords, ", &p.keywords);
    if let Some(id) = p.person_id {
        qb.push(" AND EXISTS (SELECT 1 FROM media_credits c WHERE c.\"mediaId\" = media.id AND c.\"editionId\" IS NULL AND c.\"personId\" = ")
            .push_bind(id)
            .push(")");
    }
    for (col, op, v) in [
        ("runtime", ">=", p.runtime_min),
        ("runtime", "<=", p.runtime_max),
        ("\"ageRating\"", "<=", p.age_rating_max),
    ] {
        if let Some(v) = v {
            qb.push(format!(" AND media.{col} {op} ")).push_bind(v);
        }
    }
    const FILE: &str =
        " AND EXISTS (SELECT 1 FROM media_files f WHERE f.\"mediaId\" = media.id AND ";
    if !p.resolutions.is_empty() {
        qb.push(FILE)
            .push("f.quality = ANY(")
            .push_bind(qualities_of(&p.resolutions))
            .push("))");
    }
    if !p.hdr_formats.is_empty() {
        let any: Vec<_> = p.hdr_formats.iter().map(|h| h.predicate()).collect();
        qb.push(format!("{FILE}({}))", any.join(" OR ")));
    }
    if !p.audio_languages.is_empty() {
        let tags: Vec<String> = p
            .audio_languages
            .iter()
            .flat_map(|c| language_aliases(c))
            .map(str::to_owned)
            .collect();
        qb.push(" AND EXISTS (SELECT 1 FROM media_files f CROSS JOIN LATERAL jsonb_array_elements(f.\"streamInfo\"->'audio') a WHERE f.\"mediaId\" = media.id AND split_part(translate(lower(a->>'language'), '_', '-'), '-', 1) = ANY(")
            .push_bind(tags)
            .push("))");
    }
    if !p.subtitle_languages.is_empty() {
        qb.push(" AND EXISTS (SELECT 1 FROM subtitle_files s WHERE s.\"mediaId\" = media.id AND s.status NOT IN ('missing', 'failed') AND s.language = ANY(")
            .push_bind(p.subtitle_languages.clone())
            .push("))");
    }
}

/// `books-api.md` A1; `Search::parse` already refused these keys unless the type is exactly book.
fn push_book_filters(qb: &mut QueryBuilder<Postgres>, p: &Search, uid: Option<i32>) {
    if let Some(f) = &p.format {
        qb.push(" AND EXISTS (SELECT 1 FROM editions e JOIN items i ON i.\"editionId\" = e.id JOIN item_parts ip ON ip.\"itemId\" = i.id WHERE e.\"mediaId\" = media.id AND e.family = ")
            .push_bind(f.clone());
        qb.push(")");
    }
    if let Some(l) = &p.language {
        qb.push(" AND EXISTS (SELECT 1 FROM editions e WHERE e.\"mediaId\" = media.id AND lower(e.language) = lower(")
            .push_bind(l.clone())
            .push(")");
        qb.push(")");
    }
    if let Some(a) = p.author_id {
        qb.push(" AND EXISTS (SELECT 1 FROM media_credits c WHERE c.\"mediaId\" = media.id AND c.role = 'author' AND c.\"editionId\" IS NULL AND c.\"personId\" = ")
            .push_bind(a)
            .push(")");
    }
    if let Some(n) = p.narrator_id {
        qb.push(" AND EXISTS (SELECT 1 FROM media_credits c JOIN editions e ON e.id = c.\"editionId\" WHERE c.\"mediaId\" = media.id AND c.role = 'narrator' AND c.\"personId\" = ")
            .push_bind(n);
        qb.push(")");
    }
    if let Some(s) = p.collection {
        qb.push(" AND EXISTS (SELECT 1 FROM collection_entries ce WHERE ce.\"mediaId\" = media.id AND ce.\"itemId\" IS NULL AND ce.\"collectionId\" = ")
            .push_bind(s)
            .push(")");
    }
    if p.in_progress {
        qb.push(format!(
            " AND NOT ({}) AND EXISTS (SELECT 1 FROM playback_states ps JOIN items i ON i.id = ps.\"itemId\" JOIN editions e ON e.id = i.\"editionId\" WHERE ps.\"userId\" = ",
            super::watched::predicate(super::watched::viewer(uid), "media")
        ));
        qb.push_bind(uid).push(
            " AND i.\"mediaId\" = media.id AND ps.completed = false AND (ps.\"positionSeconds\" > 0 OR ps.progression > 0)",
        );
        qb.push(")");
    }
}

/// `q` as `f_unaccent` writes it. Every tsquery builder takes this, never the raw text: folding a built
/// query expands some characters into tsquery syntax (`½` into `1/2`).
pub(crate) async fn fold(db: &PgPool, q: &str) -> Result<String, sqlx::Error> {
    sqlx::query_scalar("SELECT f_unaccent($1)")
        .bind(q)
        .fetch_one(db)
        .await
}

/// `q` is already folded. Titles are indexed unstemmed and the overview stemmed, so a word is tried in both configs.
fn push_tsquery(qb: &mut QueryBuilder<Postgres>, q: &str) {
    let tsq = prefix_tsquery(q);
    if tsq.is_empty() {
        qb.push("(plainto_tsquery('simple', ")
            .push_bind(q.to_owned());
    } else {
        qb.push("(to_tsquery('simple', ").push_bind(tsq);
    }
    // No prefix on a stem: `sens` stems to `sen`, which would match `sentir` or `senior`.
    qb.push(") || plainto_tsquery('french', ")
        .push_bind(q.to_owned())
        .push(")");
    // Each word as a prefix or a stem, for a last word still being typed.
    let words: Vec<_> = q
        .split(js::is_ws)
        .map(|w| (prefix_tsquery(w), w))
        .filter(|(prefix, _)| !prefix.is_empty())
        .collect();
    if words.len() > 1 {
        for (i, (prefix, word)) in words.into_iter().enumerate() {
            qb.push(if i == 0 { " || ((" } else { " && (" });
            qb.push("to_tsquery('simple', ")
                .push_bind(prefix)
                .push(") || plainto_tsquery('french', ")
                .push_bind(word.to_owned())
                .push("))");
        }
        qb.push(")");
    }
    qb.push(")");
}

/// Whether the title or the original title matches; `IS TRUE` as a missing original title is null.
fn push_title_test(qb: &mut QueryBuilder<Postgres>, op: &str, pattern: String) {
    qb.push(format!("(f_unaccent(media.title) {op} f_unaccent("))
        .push_bind(pattern.clone())
        .push(format!(
            ") OR f_unaccent(media.\"originalTitle\") {op} f_unaccent("
        ))
        .push_bind(pattern)
        .push(")) IS TRUE");
}

/// The `q` clause, `q` already folded.
fn push_search(qb: &mut QueryBuilder<Postgres>, q: &str) {
    qb.push(" AND (media.\"searchVector\" @@ ");
    push_tsquery(qb, q);
    qb.push(" OR ");
    push_title_test(qb, "ILIKE", contains_pattern(q));
    // `%` (threshold 0.3) lets the trigram index serve the branch; the 0.8 cut stays exact.
    qb.push(" OR (f_unaccent(media.title) % f_unaccent(")
        .push_bind(q.to_owned())
        .push(") AND similarity(f_unaccent(media.title), f_unaccent(")
        .push_bind(q.to_owned())
        .push(")) > 0.8)");
    // An array, not a subquery, so the media primary key joins the bitmap OR.
    qb.push(
        r#" OR media.id = ANY(ARRAY(SELECT c."mediaId" FROM media_credits c JOIN persons p ON p.id = c."personId"
  WHERE c.role = 'artist' AND c."editionId" IS NULL AND p."searchVector" @@ "#,
    );
    push_tsquery(qb, q);
    qb.push(")))");
}

/// Rule 26 in SQL: a media without a known cutoff never reaches here (inner join); a kind without seasons compares
/// its best file, a seasonal kind each monitored episode of seasons > 0 not shadowed by a range (pooled across seasons).
fn push_cutoff(qb: &mut QueryBuilder<Postgres>, map: &QualityMap) {
    let rank = |qb: &mut QueryBuilder<Postgres>, files_on: &str| {
        qb.push("COALESCE((SELECT MAX(qr.rank) FROM media_files f JOIN unnest(");
        qb.push_bind(map.names.clone())
            .push("::text[], ")
            .push_bind(map.ranks.clone());
        qb.push(format!(
            "::int4[]) AS qr(q, rank) ON qr.q = f.quality WHERE {files_on}), 0)"
        ));
    };
    qb.push(" AND CASE WHEN media.type = ANY(")
        .push_bind(MediaKind::seasonal_names())
        .push(") THEN EXISTS (SELECT 1 FROM item_groups s JOIN items e ON e.\"groupId\" = s.id WHERE s.\"mediaId\" = media.id AND s.\"number\" > 0 AND e.monitored = true AND ");
    rank(
        qb,
        "EXISTS (SELECT 1 FROM item_parts p WHERE p.\"mediaFileId\" = f.id AND p.\"itemId\" = e.id)",
    );
    qb.push(" < c.cr AND NOT EXISTS (SELECT 1 FROM item_groups s2 JOIN items o ON o.\"groupId\" = s2.id WHERE s2.\"mediaId\" = media.id AND s2.\"number\" > 0 AND o.monitored = true AND o.\"endNumber\" IS NOT NULL AND e.\"number\" > o.\"number\" AND e.\"number\" <= o.\"endNumber\")) ELSE ");
    rank(qb, "f.\"mediaId\" = media.id");
    qb.push(" < c.cr END ");
}

/// The first series of a work (lowest collection id), as `books-api.md` A3 reads it.
const FIRST_SERIES: &str = r#"(SELECT {col} FROM collection_entries se JOIN collections sc ON sc.id = se."collectionId"
  WHERE se."mediaId" = media.id AND se."itemId" IS NULL ORDER BY sc.id LIMIT 1)"#;

const PUBLISHED: &str = r#"COALESCE((SELECT d.date FROM media_release_dates d
  WHERE d."mediaId" = media.id AND d."editionId" IS NULL AND d.kind = 'release'),
  CASE WHEN media.year BETWEEN 1 AND 9999 THEN make_date(media.year, 1, 1) END)"#;

/// `books-api.md` A2: the book sorts put works without the data last in either direction.
fn order_sql(p: &Search, dir: &str) -> String {
    let nulls_last = |e: &str| format!("{e} {dir} NULLS LAST");
    match p.sort_by.as_deref() {
        Some("year") => format!("media.year {dir}"),
        Some("added") | Some("createdAt") => format!("media.\"createdAt\" {dir}"),
        Some("rating") => format!("media.rating {dir}"),
        Some("author") => format!("{}, media.title ASC", nulls_last("media.\"sortCreator\"")),
        Some("series") => format!(
            "{}, {}, media.title ASC",
            nulls_last(&FIRST_SERIES.replace("{col}", "sc.name")),
            nulls_last(&FIRST_SERIES.replace("{col}", "se.position"))
        ),
        Some("published") => format!("{}, media.title ASC", nulls_last(PUBLISHED)),
        _ => format!("media.title {dir}"),
    }
}

pub struct Page {
    pub data: Vec<Value>,
    pub total: Option<i64>,
}

pub async fn find_all(
    db: &PgPool,
    p: &Search,
    vis: &Visibility,
    kinds: &Kinds,
    uid: Option<i32>,
    see_paths: bool,
) -> Result<Page, sqlx::Error> {
    let (page_ids, total) = select_ids(db, p, vis, kinds, uid, !p.skip_total).await?;
    let mut data = hydrate::items_view(db, &page_ids, see_paths, p.grid).await?;
    attach_watched(db, &mut data, &page_ids, uid).await?;
    books::attach_list_info(db, &mut data, uid, vis).await?;
    comics::attach_list_info(db, &mut data, uid, vis).await?;
    music::attach_list_info(db, &mut data, uid, vis).await?;
    Ok(Page { data, total })
}

/// The ids of one page of `p` in order, and the total, before any hydration.
pub(crate) async fn find_ids(
    db: &PgPool,
    p: &Search,
    vis: &Visibility,
    kinds: &Kinds,
    uid: Option<i32>,
) -> Result<(Vec<i32>, i64), sqlx::Error> {
    let (page_ids, total) = select_ids(db, p, vis, kinds, uid, true).await?;
    Ok((page_ids, total.unwrap_or_default()))
}

/// `find_ids`, the total only `with_total`.
async fn select_ids(
    db: &PgPool,
    p: &Search,
    vis: &Visibility,
    kinds: &Kinds,
    uid: Option<i32>,
    with_total: bool,
) -> Result<(Vec<i32>, Option<i64>), sqlx::Error> {
    if vis.is_empty() {
        return Ok((vec![], with_total.then_some(0)));
    }
    let today = Utc::now().date_naive();
    let map = if p.cutoff_unmet {
        Some(quality_map(db).await?)
    } else {
        None
    };
    let paging = p.paging().ok().flatten();
    let query = match p.q.as_deref().map(js::trim).filter(|q| !q.is_empty()) {
        Some(q) => Some(fold(db, q).await?),
        None => None,
    };
    let query = query.as_deref();

    let mut qb = QueryBuilder::new("SELECT media.id");
    push_scope(&mut qb, p, vis, kinds, uid, map.as_ref(), today);
    if let Some(q) = query {
        push_search(&mut qb, q);
    }
    match (query, p.sort_by.is_some()) {
        (Some(q), false) => {
            let (exact, word_start) = title_patterns(q);
            qb.push(" ORDER BY ");
            push_title_test(&mut qb, "~*", exact);
            qb.push(" DESC, ");
            push_title_test(&mut qb, "~*", word_start);
            qb.push(" DESC, ts_rank(media.\"searchVector\", ");
            push_tsquery(&mut qb, q);
            qb.push(") DESC NULLS LAST, media.title ASC, media.id ASC");
        }
        _ => {
            let dir = if p.sort_order.as_deref() == Some("DESC") {
                "DESC"
            } else {
                "ASC"
            };
            qb.push(format!(" ORDER BY {}, media.id ASC", order_sql(p, dir)));
        }
    }
    if let Some((limit, offset)) = paging {
        qb.push(" LIMIT ")
            .push_bind(limit)
            .push(" OFFSET ")
            .push_bind(offset);
    }
    let page_ids: Vec<i32> = qb.build_query_scalar().fetch_all(db).await?;

    let total = if !with_total {
        None
    } else if paging.is_none() {
        Some(page_ids.len() as i64)
    } else {
        let mut qb = QueryBuilder::new("SELECT COUNT(*)");
        push_scope(&mut qb, p, vis, kinds, uid, map.as_ref(), today);
        if let Some(q) = query {
            push_search(&mut qb, q);
        }
        Some(qb.build_query_scalar().fetch_one(db).await?)
    };

    Ok((page_ids, total))
}

/// Rule 27 verbatim: the percentage stays in SQL (`round(float8)` is half-to-even).
async fn attach_watched(
    db: &PgPool,
    data: &mut [Value],
    ids: &[i32],
    uid: Option<i32>,
) -> Result<(), sqlx::Error> {
    let by_id = watched_map(db, ids, uid).await?;
    for item in data.iter_mut() {
        let id = item
            .get("id")
            .and_then(Value::as_i64)
            .and_then(|i| i32::try_from(i).ok());
        let (watched, progress) = id
            .and_then(|i| by_id.get(&i).copied())
            .unwrap_or((false, 0));
        if let Some(o) = item.as_object_mut() {
            o.insert("watched".into(), watched.into());
            o.insert("progressPercent".into(), progress.into());
        }
    }
    Ok(())
}

/// `(watched, progressPercent)` of `ids` for `uid` (rule 27).
pub(crate) async fn watched_map(
    db: &PgPool,
    ids: &[i32],
    uid: Option<i32>,
) -> Result<HashMap<i32, (bool, i32)>, sqlx::Error> {
    let rows: Vec<(i32, bool, i32)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT m.id::int, ({}), ({}) FROM media m WHERE m.id = ANY($2::int[])",
        super::watched::predicate("$1", "m"),
        super::watched::progress("$1", "m")
    )))
    .bind(uid)
    .bind(ids)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, watched, progress)| (id, (watched, progress)))
        .collect())
}

/// Rule 33, Q-R: newest additions by media, by file, or both; `id ASC` breaks ties.
pub async fn recently_added(
    db: &PgPool,
    p: &Recent,
    vis: &Visibility,
    kinds: &Kinds,
    uid: Option<i32>,
    see_paths: bool,
) -> Result<Vec<Value>, sqlx::Error> {
    let page_ids = recent_ids(db, p, vis, kinds, uid).await?;
    let mut data = hydrate::items_view(db, &page_ids, see_paths, true).await?;
    books::attach_list_info(db, &mut data, uid, vis).await?;
    comics::attach_list_info(db, &mut data, uid, vis).await?;
    music::attach_list_info(db, &mut data, uid, vis).await?;
    Ok(data)
}

/// The ids behind `recently_added`, in order.
pub(crate) async fn recent_ids(
    db: &PgPool,
    p: &Recent,
    vis: &Visibility,
    kinds: &Kinds,
    uid: Option<i32>,
) -> Result<Vec<i32>, sqlx::Error> {
    if vis.is_empty() || p.limit == 0 {
        return Ok(vec![]);
    }
    let mut qb = QueryBuilder::new("SELECT media.id FROM media");
    qb.push(" WHERE ");
    vis.push_visible(
        &mut qb,
        "media.\"libraryId\"",
        "media.type",
        "media.\"ageRating\"",
    );
    qb.push(" AND media.type = ANY(")
        .push_bind(kinds.names())
        .push(")");
    if let Some(l) = p.library_id.filter(|l| *l != 0) {
        qb.push(" AND media.\"libraryId\" = ").push_bind(l);
    }
    if p.exclude_watched {
        qb.push(format!(
            " AND NOT ({})",
            super::watched::predicate(super::watched::viewer(uid), "media")
        ));
    }
    if p.requested_by_me {
        qb.push(" AND media.\"addedById\" = ").push_bind(uid);
    }
    if p.fanart_only {
        qb.push(" AND COALESCE(media.\"fanartUrl\", '') <> ''");
    }
    if p.exclude_dismissed {
        qb.push(
            " AND NOT EXISTS (SELECT 1 FROM recommendation_dismissals d WHERE d.\"mediaId\" = media.id AND d.\"userId\" = ",
        )
        .push_bind(uid)
        .push(")");
    }
    if !p.exclude.is_empty() {
        qb.push(" AND media.id <> ALL(")
            .push_bind(p.exclude.clone())
            .push(")");
    }
    qb.push(match p.mode.as_str() {
        "file" => {
            " AND media.\"lastFileAddedAt\" IS NOT NULL ORDER BY media.\"lastFileAddedAt\" DESC"
        }
        "media" => " ORDER BY media.\"createdAt\" DESC",
        _ => {
            " ORDER BY GREATEST(media.\"createdAt\", COALESCE(media.\"lastFileAddedAt\", media.\"createdAt\")) DESC"
        }
    });
    qb.push(", media.id ASC LIMIT ").push_bind(p.limit);
    qb.build_query_scalar().fetch_all(db).await
}

#[cfg(test)]
mod tests {
    use sqlx::PgPool;

    async fn added(pool: &PgPool) -> Vec<(i32, Option<String>)> {
        sqlx::query_as(
            r#"SELECT id, to_char("lastFileAddedAt" AT TIME ZONE 'UTC', 'YYYY-MM-DD') FROM media ORDER BY id"#,
        )
        .fetch_all(pool)
        .await
        .unwrap()
    }

    #[sqlx::test(migrations = false)]
    async fn last_file_added_follows_the_files_and_leaves_updated_at(pool: PgPool) {
        crate::db::migrate(&pool).await.unwrap();
        sqlx::raw_sql(
            r#"
            INSERT INTO libraries (id, name, "mediaTypes") VALUES (1, 'L1', '["movie"]');
            INSERT INTO library_folders ("libraryId", path) VALUES (1, '/m');
            INSERT INTO media (id, title, type, "libraryId", "folderName", "updatedAt")
              VALUES (1, 'One', 'movie', 1, 'one', '2020-01-01Z'), (2, 'Two', 'movie', 1, 'two', '2020-01-01Z');
            INSERT INTO media_files (id, "mediaId", "folderId", "relativePath", size, quality, "createdAt") VALUES
              (1, 1, 1, 'one/a.mkv', 1, 'WEBDL-1080p', '2024-01-01Z'), (2, 1, 1, 'one/b.mkv', 1, 'WEBDL-1080p', '2024-03-01Z');
            "#,
        )
        .execute(&pool)
        .await
        .unwrap();
        let day = |s: &str| Some(s.to_owned());
        assert_eq!(added(&pool).await, [(1, day("2024-03-01")), (2, None)]);
        sqlx::query("DELETE FROM media_files WHERE id = 2")
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(added(&pool).await, [(1, day("2024-01-01")), (2, None)]);
        sqlx::query(r#"UPDATE media_files SET "mediaId" = 2 WHERE id = 1"#)
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(added(&pool).await, [(1, None), (2, day("2024-01-01"))]);
        let bumped: i64 =
            sqlx::query_scalar(r#"SELECT count(*) FROM media WHERE "updatedAt" <> '2020-01-01Z'"#)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(bumped, 0);
    }

    #[sqlx::test(migrations = false)]
    async fn without_total_the_page_stays_and_the_count_is_skipped(pool: PgPool) {
        crate::db::migrate(&pool).await.unwrap();
        sqlx::raw_sql(
            r#"
            INSERT INTO libraries (id, name, "mediaTypes") VALUES (1, 'L1', '["movie"]');
            INSERT INTO media (id, title, type, "libraryId", "folderName")
              VALUES (1, 'One', 'movie', 1, 'one'), (2, 'Two', 'movie', 1, 'two');
            "#,
        )
        .execute(&pool)
        .await
        .unwrap();
        let page = |skip_total| {
            let pool = pool.clone();
            async move {
                let p = super::Search {
                    limit: Some(1.0),
                    skip_total,
                    ..Default::default()
                };
                let vis = super::Visibility::in_libs(vec![1]);
                let page = super::find_all(&pool, &p, &vis, &super::Kinds::all(), Some(1), false)
                    .await
                    .unwrap();
                (page.data.len(), page.total)
            }
        };
        assert_eq!(page(false).await, (1, Some(2)));
        assert_eq!(page(true).await, (1, None));
    }
}
