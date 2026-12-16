//! `GET /api/metadata/search/{movie|tv|book|comic}`: one provider walk and one hit shape
//! (`docs/spec/metadata.md` rules 6-12).
use super::{
    Search, Target, Upstream,
    books::routes::{self as book_hits, unknown_provider},
    comics::routes as comic_hits,
    routes::{Pairs, Res, bare, fail, lang, stamp, unavailable, year},
};
use crate::{
    http::{
        AppError,
        auth::{ApiAuthed, Authed, Caller},
        validate::PathParams,
    },
    libraries::{
        order::{Stored, for_kind},
        visibility,
    },
    state::AppState,
};
use axum::{
    Json,
    extract::{Query, State},
    http::{HeaderMap, HeaderName, HeaderValue},
};
use fliks_domain::{
    acl::{Action, Subject},
    external_id::{ExternalProvider, Namespace, Namespaces},
    media::{
        kind::MediaKind,
        query::{js_number, js_parse_int},
    },
    metadata::{
        book_match::{Candidate, Hints, score},
        limiter::Priority,
    },
};
use serde_json::{Map, Value, json};
use sqlx::PgPool;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

/// How long the route waits for one provider before it walks on (`docs/spec/metadata.md` rule 10).
const PROVIDER_CUT: Duration = Duration::from_secs(3);

/// Names the registry key of the provider that answered a search.
const PROVIDER_HEADER: HeaderName = HeaderName::from_static("x-fliks-provider");
/// `1` on an answer a failed or slow provider degraded: an empty one is then no proof of "no result".
pub(crate) const DEGRADED_HEADER: HeaderName = HeaderName::from_static("x-fliks-degraded");

/// The kind a search segment names.
pub(crate) fn segment_kind(seg: &str) -> Option<MediaKind> {
    match seg {
        "movie" => Some(MediaKind::Movie),
        "tv" => Some(MediaKind::Series),
        "book" => Some(MediaKind::Book),
        "comic" => Some(MediaKind::Comic),
        "album" => Some(MediaKind::Album),
        "podcast" => Some(MediaKind::Podcast),
        _ => None,
    }
}

/// TMDB serves no page past 500.
const MAX_PAGE: u32 = 500;

/// `page`: an integer of at least 1, default 1.
pub(crate) fn page(q: &[(String, String)]) -> Result<u32, AppError> {
    let Some(raw) = bare(q, "page").filter(|p| !p.is_empty()) else {
        return Ok(1);
    };
    let n = js_number(&raw)
        .filter(|n| n.fract() == 0.0 && n.is_finite())
        .ok_or_else(|| AppError::bad_request("page must be an integer number"))?;
    if n < 1.0 {
        return Err(AppError::bad_request("page must not be less than 1"));
    }
    if n > f64::from(MAX_PAGE) {
        return Err(AppError::bad_request(format!(
            "page must not be greater than {MAX_PAGE}"
        )));
    }
    Ok(n as u32)
}

/// Media override, then the library's first provider for `kind` that can serve it, else no preference;
/// a bad id is no preference.
async fn preferred(
    st: &AppState,
    media_id: Option<&str>,
    kind: MediaKind,
) -> Result<Option<Namespace>, sqlx::Error> {
    let Some(id) = media_id
        .and_then(js_parse_int)
        .and_then(|n| i32::try_from(n).ok())
        .filter(|n| *n >= 1)
    else {
        return Ok(None);
    };
    let row = sqlx::query!(
        r#"SELECT m."preferredProvider" AS media_pref,
                  l."providerOrder" AS "library_order: Stored"
           FROM media m LEFT JOIN libraries l ON l.id = m."libraryId" WHERE m.id = $1"#,
        id
    )
    .fetch_optional(&st.db)
    .await?;
    Ok(row.and_then(|r| {
        r.media_pref
            .as_deref()
            .and_then(Namespace::parse)
            .or_else(|| {
                let order = r.library_order?;
                st.metadata.first_serving(for_kind(&order.0, kind), kind)
            })
    }))
}

/// The hit core every kind answers; `existingMediaId` is filled by `mark_existing`.
pub(crate) fn hit_core(
    provider: Namespace,
    external_id: &str,
    kind: MediaKind,
    title: &str,
    year: Option<i64>,
    poster: Option<&str>,
) -> Map<String, Value> {
    let Value::Object(o) = json!({
        "provider": provider.as_str(), "externalId": external_id, "mediaType": kind.as_str(),
        "title": title, "year": year, "posterUrl": poster, "existingMediaId": null,
    }) else {
        unreachable!()
    };
    o
}

/// A video record as a hit: the provider's own fields, the core filled in and `externalId` normalised;
/// `None` for a record that names no id of a namespace.
fn video_hit(known: &Namespaces, mut r: Value) -> Option<Value> {
    let ns = known.parse(r["provider"].as_str()?)?;
    let id = known.normalize(ns, r["externalId"].as_str()?.trim())?;
    let o = r.as_object_mut()?;
    o.insert("externalId".into(), id.into());
    for k in ["title", "year", "posterUrl"] {
        o.entry(k).or_insert(Value::Null);
    }
    o.entry("existingMediaId").or_insert(Value::Null);
    Some(r)
}

pub(crate) fn hit(known: &Namespaces, kind: MediaKind, ns: Namespace, v: &Value) -> Option<Value> {
    match kind {
        MediaKind::Book => book_hits::hit(known, ns, v),
        MediaKind::Comic => comic_hits::hit(known, ns, v),
        MediaKind::Album => super::music::routes::hit(known, ns, v),
        MediaKind::Podcast => super::podcasts::routes::hit(known, ns, v),
        MediaKind::Movie | MediaKind::Series => {
            let mut one = [v.clone()];
            stamp(&mut one, ns, kind);
            let [r] = one;
            video_hit(known, r)
        }
    }
}

/// The ids a hit is held under, most specific first: a video hit also names its TMDB and TVDB ids.
fn candidates(kind: MediaKind, h: &Value) -> Vec<(String, String)> {
    let numeric = |k: &str, ns: Namespace| {
        let n = h
            .get(k)?
            .as_i64()
            .filter(|n| *n > 0 && i32::try_from(*n).is_ok())?;
        Some((ns.as_str().to_owned(), n.to_string()))
    };
    let named = h["provider"]
        .as_str()
        .zip(h["externalId"].as_str())
        .map(|(p, e)| (p.to_owned(), e.to_owned()));
    match kind {
        MediaKind::Movie | MediaKind::Series => [
            numeric("tmdbId", Namespace::TMDB),
            numeric("tvdbId", Namespace::TVDB),
            named,
        ]
        .into_iter()
        .flatten()
        .collect(),
        _ => named.into_iter().collect(),
    }
}

/// Sets `existingMediaId` and `existingMediaType` of each hit: the lowest media of `kind` in a library
/// the caller can read that holds one of its ids (a book's edition ids count, through a readable edition).
pub(crate) async fn mark_existing(
    db: &PgPool,
    a: &impl Caller,
    kind: MediaKind,
    hits: &mut [Value],
) -> Result<(), AppError> {
    let refs: Vec<Vec<(String, String)>> = hits.iter().map(|h| candidates(kind, h)).collect();
    let (ps, vs): (Vec<&str>, Vec<&str>) = refs
        .iter()
        .flatten()
        .map(|(p, v)| (p.as_str(), v.as_str()))
        .unzip();
    let mut held: Vec<(i32, String, String)> = vec![];
    if !ps.is_empty() {
        let vis = visibility(db, a).await?;
        held = sqlx::query_as(
            r#"SELECT min(m.id), e.provider, e.value FROM media m
               JOIN media_external_ids e ON e."mediaId" = m.id AND e.kind = m.type
               WHERE m.type = $1 AND media_visible(m."libraryId", m.type, m."ageRating", $2, $5, $6)
                 AND (e.provider, e.value) IN (SELECT * FROM unnest($3::text[], $4::text[]))
               GROUP BY e.provider, e.value"#,
        )
        .bind(kind.as_str())
        .bind(&vis.libs)
        .bind(&ps)
        .bind(&vs)
        .bind(vis.max_age)
        .bind(vis.unrated)
        .fetch_all(db)
        .await?;
        if kind == MediaKind::Album {
            // A release group names the lowest album of the library that is one of its releases.
            let groups: Vec<String> = ps
                .iter()
                .zip(&vs)
                .filter(|(p, _)| **p == "musicbrainz")
                .filter_map(|(_, v)| ExternalProvider::MusicBrainz.normalize(v))
                .collect();
            held.extend(
                sqlx::query_as::<_, (i32, String, String)>(
                    r#"SELECT min(m.id), 'musicbrainz', ad."releaseGroupMbid"::text FROM media m
                       JOIN album_details ad ON ad."mediaId" = m.id
                       WHERE m.type = 'album' AND media_visible(m."libraryId", m.type, m."ageRating", $1, $3, $4)
                         AND ad."releaseGroupMbid" = ANY($2::uuid[])
                       GROUP BY ad."releaseGroupMbid""#,
                )
                .bind(&vis.libs)
                .bind(&groups)
                .bind(vis.max_age)
                .bind(vis.unrated)
                .fetch_all(db)
                .await?,
            );
            // A merged id still names the album that absorbed it.
            held.extend(
                sqlx::query_as::<_, (i32, String, String)>(
                    r#"SELECT min(m.id), a.provider, a.value FROM media_external_id_aliases a
                       JOIN media m ON m.id = a."mediaId" AND m.type = 'album'
                       WHERE media_visible(m."libraryId", m.type, m."ageRating", $1, $4, $5)
                         AND (a.provider, a.value) IN (SELECT * FROM unnest($2::text[], $3::text[]))
                       GROUP BY a.provider, a.value"#,
                )
                .bind(&vis.libs)
                .bind(&ps)
                .bind(&vs)
                .bind(vis.max_age)
                .bind(vis.unrated)
                .fetch_all(db)
                .await?,
            );
        }
        if kind == MediaKind::Book {
            held.extend(
                sqlx::query_as::<_, (i32, String, String)>(
                    r#"SELECT min(m.id), x.provider, x.value FROM edition_external_ids x
                       JOIN editions e ON e.id = x."editionId"
                       JOIN media m ON m.id = x."mediaId" AND m.type = 'book'
                       WHERE media_visible(m."libraryId", m.type, m."ageRating", $1, $4, $5)
                         AND (x.provider, x.value) IN (SELECT * FROM unnest($2::text[], $3::text[]))
                       GROUP BY x.provider, x.value"#,
                )
                .bind(&vis.libs)
                .bind(&ps)
                .bind(&vs)
                .bind(vis.max_age)
                .bind(vis.unrated)
                .fetch_all(db)
                .await?,
            );
        }
    }
    for (h, refs) in hits.iter_mut().zip(&refs) {
        let found = refs.iter().find_map(|(p, v)| {
            held.iter()
                .filter(|(_, hp, hv)| hp == p && hv == v)
                .map(|(id, _, _)| *id)
                .min()
        });
        h["existingMediaId"] = found.map_or(Value::Null, Value::from);
        if matches!(kind, MediaKind::Movie | MediaKind::Series) {
            h["existingMediaType"] = found.map_or(Value::Null, |_| kind.as_str().into());
        }
    }
    if kind == MediaKind::Album {
        super::music::catalog::mark_albums_by_title(db, a, hits).await?;
    }
    mark_state(db, a, kind, hits, &refs).await
}

/// Adds `trackCount` and `ownedTrackCount` to each row whose media id sits under `key`
/// (`docs/spec/metadata.md` rule 53).
pub(crate) async fn attach_track_counts(
    db: &PgPool,
    rows: &mut [Value],
    key: &str,
) -> Result<(), AppError> {
    let id = |r: &Value| r[key].as_i64().and_then(|n| i32::try_from(n).ok());
    let ids: Vec<i32> = rows.iter().filter_map(id).collect();
    if ids.is_empty() {
        return Ok(());
    }
    let counts = crate::persons::service::album_track_counts(db, &ids).await?;
    for r in rows {
        if let Some((n, owned)) = id(r).and_then(|id| counts.get(&id)) {
            r["trackCount"] = (*n).into();
            r["ownedTrackCount"] = (*owned).into();
        }
    }
    Ok(())
}

/// Sets `state` and `requestStatus` of each hit (`docs/spec/metadata.md` rule 53).
async fn mark_state(
    db: &PgPool,
    a: &impl Caller,
    kind: MediaKind,
    hits: &mut [Value],
    refs: &[Vec<(String, String)>],
) -> Result<(), AppError> {
    let ids: Vec<i32> = hits
        .iter()
        .filter_map(|h| {
            h["existingMediaId"]
                .as_i64()
                .and_then(|n| i32::try_from(n).ok())
        })
        .collect();
    let mut media: HashMap<i32, &'static str> = HashMap::new();
    if !ids.is_empty() {
        let rows: Vec<(i32, bool, bool, bool)> = sqlx::query_as(
            r#"SELECT m.id, m.monitored,
                      EXISTS (SELECT 1 FROM media_files f WHERE f."mediaId" = m.id)
                      OR EXISTS (SELECT 1 FROM item_parts ip WHERE ip."mediaId" = m.id),
                      EXISTS (SELECT 1 FROM acquisition_queue q WHERE q."mediaId" = m.id
                              AND q."finishedAt" IS NULL AND q.state = ANY($2))
               FROM media m WHERE m.id = ANY($1)"#,
        )
        .bind(&ids)
        .bind(
            crate::acquisition::queue::IN_FLIGHT
                .map(String::from)
                .to_vec(),
        )
        .fetch_all(db)
        .await?;
        for (id, monitored, owned, transfer) in rows {
            let state = match (owned, monitored, transfer) {
                (true, _, _) => "owned",
                (false, true, true) => "downloading",
                (false, true, false) => "wanted",
                (false, false, _) => "missing",
            };
            media.insert(id, state);
        }
    }
    let (ps, vs): (Vec<&str>, Vec<&str>) = refs
        .iter()
        .flatten()
        .map(|(p, v)| (p.as_str(), v.as_str()))
        .unzip();
    // the caller's newest request of each title, and the newest in-flight one of anyone else
    let mut asked: Vec<(String, String, String, bool)> = vec![];
    // A key owns no request (`mine` is false for it): only the in-flight status of others shows.
    let asks = match a.user_id() {
        Some(0) => false,
        Some(_) | None => true,
    };
    if !ps.is_empty() && asks {
        asked = sqlx::query_as(
            r#"SELECT DISTINCT ON (r.provider, r."externalId", mine) r.provider, r."externalId", r.status::text, mine
               FROM requests r
               LEFT JOIN provider_namespaces pn ON pn.name = r.provider
               CROSS JOIN LATERAL (SELECT COALESCE(r."userId" = $1, false) AS mine) m
               WHERE (mine OR r.status IN ('pending', 'approved', 'processing')
                              AND (r.seasons IS NULL OR jsonb_array_length(r.seasons) = 0))
                 AND r."mediaType" = $2 AND r.kind = 'add' AND r.recordings IS NULL
                 AND r."namespaceGeneration" IS NOT DISTINCT FROM pn.generation
                 AND (r.provider, r."externalId") IN (SELECT * FROM unnest($3::text[], $4::text[]))
               ORDER BY r.provider, r."externalId", mine, r."createdAt" DESC, r.id DESC"#,
        )
        .bind(a.user_id())
        .bind(kind.as_str())
        .bind(&ps)
        .bind(&vs)
        .fetch_all(db)
        .await?;
    }
    for (h, refs) in hits.iter_mut().zip(refs) {
        h["state"] = h["existingMediaId"]
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .and_then(|id| media.get(&id))
            .map_or(Value::Null, |s| (*s).into());
        let status_of = |of_mine: bool| {
            refs.iter()
                .find_map(|(p, v)| {
                    asked
                        .iter()
                        .find(|(rp, rv, _, mine)| rp == p && rv == v && *mine == of_mine)
                })
                .filter(|(_, _, status, _)| status != "removed")
                .map_or(Value::Null, |(_, _, status, _)| status.as_str().into())
        };
        h["requestStatus"] = status_of(true);
        h["othersRequestStatus"] = status_of(false);
    }
    Ok(())
}

/// `GET /api/metadata/search/{kind}` with `kind` one of `movie`, `tv`, `book`, `comic`.
#[utoipa::path(get, path = "/api/metadata/search/{kind}", responses((status = 200)), security(("bearerKey" = []), ("headerKey" = [])))]
pub async fn search_hits(
    State(st): State<AppState>,
    a: ApiAuthed,
    seg: Result<PathParams<String>, AppError>,
    Query(q): Pairs,
) -> Result<(HeaderMap, Json<Value>), AppError> {
    let none = || Ok((HeaderMap::new(), Json(json!([]))));
    a.require(Action::Read, Subject::Media)?;
    let PathParams(seg) = seg?;
    let kind = segment_kind(&seg)
        .ok_or_else(|| AppError::bad_request(format!("Unknown media type: {seg}")))?;
    let mut qs = q.iter().filter(|(k, _)| k == "q");
    let given = match (qs.next(), qs.next()) {
        (_, Some(_)) => return Err(AppError::bad_request(vec!["q must be a string"])),
        (Some((_, v)), None) => v.trim().to_owned(),
        _ => String::new(),
    };
    let field = |k: &str| {
        bare(&q, k)
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
    };
    if matches!(kind, MediaKind::Movie | MediaKind::Series) && a.age_limited() {
        return none();
    }
    let book = kind == MediaKind::Book;
    let album = kind == MediaKind::Album;
    let (title, isbn, language) = if book {
        (field("title"), field("isbn"), field("language"))
    } else {
        (None, None, None)
    };
    let author = field("author").filter(|_| book || album);
    let query = Some(given)
        .filter(|g| !g.is_empty())
        .or_else(|| {
            let t = [title.as_deref(), author.as_deref()]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" ");
            (!t.is_empty()).then_some(t)
        })
        .or_else(|| isbn.clone());
    let Some(query) = query else {
        return none();
    };
    let page = page(&q)?;
    let target = target(kind, bare(&q, "target").as_deref())?;
    let md = &st.metadata;
    let named = field("provider")
        .map(|n| {
            st.namespaces()
                .parse(&n)
                .filter(|p| md.get(*p).is_some_and(|x| x.supports(kind)))
                .ok_or_else(|| unknown_provider(&n))
        })
        .transpose()?;
    let pinned = preferred(&st, bare(&q, "mediaId").as_deref(), kind).await?;
    let wanted_year = year(bare(&q, "year").as_deref());
    let search = Search {
        kind,
        query: &query,
        // An album is ranked by its year below, never filtered by it at the provider.
        year: wanted_year.filter(|_| !album),
        title: title.as_deref(),
        author: author.as_deref(),
        author_id: None,
        isbn: isbn.as_deref(),
        language: language.as_deref(),
        page,
    };
    let lang = lang(&st, &a).await?;
    let alone = page > 1 && named.is_some();
    let pinned = pinned.filter(|_| !alone);
    let key = cache_key(&search, target, (named, pinned), &lang.tmdb_locale);
    let walk = Walk::search(target, PROVIDER_CUT, a.lang(), alone);
    let order = named.into_iter().chain(pinned);
    let rank = |hits: &mut Vec<Value>| {
        if book {
            let wanted = title.as_deref().unwrap_or(&query);
            rank_books(hits, wanted, author.as_deref(), wanted_year);
        }
    };
    let (mut hits, answered_by, degraded) =
        walk_cached(&st, order, &search, &walk, key, rank).await?;
    if album && target.is_none() {
        rank_albums(&mut hits, &query, author.as_deref(), wanted_year);
    }
    mark_target(&st.db, &a, kind, target, &mut hits).await?;
    let mut headers = HeaderMap::new();
    if degraded {
        headers.insert(DEGRADED_HEADER, HeaderValue::from_static("1"));
    }
    if let Some(p) = answered_by.and_then(|p| HeaderValue::from_str(p.as_str()).ok()) {
        headers.insert(PROVIDER_HEADER, p);
    }
    Ok((headers, super::routes::keyed(&st, Value::Array(hits)).await))
}

fn target_hit(
    known: &Namespaces,
    kind: MediaKind,
    p: Namespace,
    target: Option<Target>,
    v: &Value,
) -> Option<Value> {
    match target {
        None => hit(known, kind, p, v),
        Some(Target::Artist) => super::music::routes::artist_hit(known, p, v),
        Some(Target::Recording) => super::music::routes::recording_hit(known, p, v),
        Some(Target::All) => {
            let ty = v["hitType"].as_str()?;
            let mut h = match ty {
                "album" => hit(known, MediaKind::Album, p, v),
                "artist" => super::music::routes::artist_hit(known, p, v),
                "recording" => super::music::routes::recording_hit(known, p, v),
                _ => None,
            }?;
            h["hitType"] = ty.into();
            Some(h)
        }
    }
}

async fn mark_target(
    db: &PgPool,
    a: &impl Caller,
    kind: MediaKind,
    target: Option<Target>,
    hits: &mut [Value],
) -> Result<(), AppError> {
    match target {
        None => {
            mark_existing(db, a, kind, hits).await?;
            if kind == MediaKind::Album {
                attach_track_counts(db, hits, "existingMediaId").await?;
            }
            Ok(())
        }
        Some(Target::Artist) => mark_artists(db, hits).await,
        Some(Target::Recording) => mark_recordings(db, a, hits).await,
        // Marked per kind by the music search, which splits the hits first.
        Some(Target::All) => Ok(()),
    }
}

/// The week's most listened albums, artists or recordings (`target`), as search hits; empty when
/// no provider declares `trending` (`docs/spec/metadata.md` rule 56).
#[utoipa::path(get, path = "/api/metadata/trending/album", responses((status = 200)))]
pub async fn trending_album(State(st): State<AppState>, a: Authed, Query(q): Pairs) -> Res {
    a.require(Action::Read, Subject::Media)?;
    let kind = MediaKind::Album;
    let target = target(kind, bare(&q, "target").as_deref())?;
    let lang = lang(&st, &a).await?;
    let asked = target.map_or("album", Target::as_str);
    let Some((p, records)) =
        super::music::discovery::trending(&st, asked, &lang, Priority::Interactive)
            .await
            .map_err(|(p, e)| fail(p, &e, false))?
    else {
        return Ok(Json(json!([])));
    };
    let mut hits = provider_hits(&st, kind, p, target, &records);
    mark_target(&st.db, &a, kind, target, &mut hits).await?;
    Ok(super::routes::keyed(&st, Value::Array(hits)).await)
}

/// `target` of an album search: `album` or none is the albums themselves.
fn target(kind: MediaKind, raw: Option<&str>) -> Result<Option<Target>, AppError> {
    match (kind, raw.map(str::trim)) {
        (_, None) => Ok(None),
        (MediaKind::Album, Some("album")) => Ok(None),
        (MediaKind::Album, Some("artist")) => Ok(Some(Target::Artist)),
        (MediaKind::Album, Some("recording")) => Ok(Some(Target::Recording)),
        _ => Err(AppError::bad_request(
            "target must be one of the following values: album, artist, recording",
        )),
    }
}

/// A walk through the search cache under `key`: a degraded answer is not stored; `rank` orders the hits first.
pub(crate) async fn walk_cached(
    st: &AppState,
    order: impl Iterator<Item = Namespace>,
    search: &Search<'_>,
    walk: &Walk,
    key: String,
    rank: impl FnOnce(&mut Vec<Value>),
) -> Result<(Vec<Value>, Option<Namespace>, bool), AppError> {
    let cache = &st.metadata.search_cache;
    let enabled = super::search_cache::enabled();
    if let Some((hits, provider)) = enabled.then(|| cache.get(&key, Instant::now())).flatten() {
        return Ok((hits, provider, false));
    }
    let mut found = walk_with(st, order, search, Priority::Interactive, walk).await?;
    rank(&mut found.hits);
    let answer = (found.hits, found.provider);
    if enabled && !found.degraded {
        cache.put(key, answer.clone(), Instant::now());
    }
    Ok((answer.0, answer.1, found.degraded))
}

/// The cache key of `docs/spec/metadata.md` rule 11.
pub(crate) fn cache_key(
    s: &Search<'_>,
    target: Option<Target>,
    (named, pinned): (Option<Namespace>, Option<Namespace>),
    locale: &str,
) -> String {
    let norm = |t: &str| {
        t.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    let opt = |v: Option<&str>| v.map(norm).unwrap_or_default();
    let ns = |n: Option<Namespace>| n.map_or_else(String::new, |n| n.as_str().to_owned());
    [
        s.kind.as_str().to_owned(),
        target.map_or("album", Target::as_str).to_owned(),
        ns(named),
        ns(pinned),
        norm(s.query),
        opt(s.title),
        opt(s.author),
        opt(s.isbn),
        opt(s.language),
        s.year.map(|y| y.to_string()).unwrap_or_default(),
        s.page.to_string(),
        locale.to_owned(),
    ]
    .join("\u{1f}")
}

/// Sets `personId` of each artist hit: the person holding its id, or an alias of it.
pub(crate) async fn mark_artists(db: &PgPool, hits: &mut [Value]) -> Result<(), AppError> {
    let ids: Vec<(String, String)> = hits
        .iter()
        .filter_map(|h| {
            Some((
                h["provider"].as_str()?.to_owned(),
                h["externalId"].as_str()?.to_owned(),
            ))
        })
        .collect();
    let (ps, vs): (Vec<String>, Vec<String>) = ids.into_iter().unzip();
    let held: Vec<(i32, String, String)> = sqlx::query_as(
        r#"SELECT min("personId"), provider, value FROM (
             SELECT "personId", provider, value FROM person_external_ids
             UNION ALL SELECT "personId", provider, value FROM person_external_id_aliases) x
           WHERE (provider, value) IN (SELECT * FROM unnest($1::text[], $2::text[]))
           GROUP BY provider, value"#,
    )
    .bind(&ps)
    .bind(&vs)
    .fetch_all(db)
    .await?;
    for h in hits.iter_mut() {
        let (p, v) = (h["provider"].as_str(), h["externalId"].as_str());
        h["personId"] = held
            .iter()
            .find(|(_, hp, hv)| Some(hp.as_str()) == p && Some(hv.as_str()) == v)
            .map_or(Value::Null, |(id, _, _)| (*id).into());
    }
    super::music::catalog::mark_artists_by_name(db, hits).await
}

/// Marks the release group of each recording hit like an album hit, and the track a readable library holds
/// of it: `existingMediaId` (its album), `state` and, once it has a part, `trackId`.
pub(crate) async fn mark_recordings(
    db: &PgPool,
    a: &impl Caller,
    hits: &mut [Value],
) -> Result<(), AppError> {
    let mut albums: Vec<Value> = hits.iter_mut().map(|h| h["album"].take()).collect();
    for (a, h) in albums.iter_mut().zip(hits.iter()) {
        if h["resolve"] == true {
            a["resolve"] = true.into();
        }
    }
    mark_existing(db, a, MediaKind::Album, &mut albums).await?;
    for (h, album) in hits.iter_mut().zip(albums) {
        h["album"] = album;
    }
    let ids: Vec<&str> = hits
        .iter()
        .filter(|h| h["provider"] == Namespace::MUSICBRAINZ.as_str())
        .filter_map(|h| h["externalId"].as_str())
        .filter(|id| ExternalProvider::MusicBrainz.normalize(id).is_some())
        .collect();
    let mut held: Vec<(i32, i32, String, bool, bool, bool)> = if ids.is_empty() {
        vec![]
    } else {
        let vis = visibility(db, a).await?;
        sqlx::query_as(
            r#"SELECT DISTINCT ON (td."recordingMbid") i.id, i."mediaId", td."recordingMbid"::text,
                      track_file(i.id) IS NOT NULL, i.monitored AND m.monitored,
                      EXISTS (SELECT 1 FROM acquisition_queue q WHERE q."mediaId" = i."mediaId"
                              AND q."finishedAt" IS NULL AND q.state = ANY($3)
                              AND (q."itemIds" IS NULL OR i.id = ANY(q."itemIds")))
               FROM track_details td
               JOIN items i ON i.id = td."itemId" JOIN editions e ON e.id = i."editionId"
               JOIN media m ON m.id = i."mediaId"
               WHERE td."recordingMbid" = ANY($1::text[]::uuid[]) AND media_visible(m."libraryId", m.type, m."ageRating", $2, $4, $5)
               ORDER BY td."recordingMbid",
                        EXISTS (SELECT 1 FROM item_parts ip WHERE ip."itemId" = i.id) DESC,
                        track_file(i.id) IS NOT NULL DESC, i.id"#,
        )
        .bind(&ids)
        .bind(&vis.libs)
        .bind(crate::acquisition::queue::IN_FLIGHT.map(String::from).to_vec())
        .bind(vis.max_age)
        .bind(vis.unrated)
        .fetch_all(db)
        .await?
    };
    held.extend(super::music::catalog::tracks_by_title(db, a, hits).await?);
    let asked = recording_requests(db, a, hits).await?;
    for h in hits.iter_mut() {
        let id = h["externalId"].as_str().map(str::to_owned);
        let id = id.as_deref();
        let row = held.iter().find(|r| Some(r.2.as_str()) == id);
        h["existingMediaId"] = row.map_or(Value::Null, |r| r.1.into());
        h["trackId"] = row.filter(|r| r.3).map_or(Value::Null, |r| r.0.into());
        h["state"] = row.map_or(Value::Null, |r| {
            match (r.3, r.4, r.5) {
                (true, _, _) => "owned",
                (false, true, true) => "downloading",
                (false, true, false) => "wanted",
                (false, false, _) => "missing",
            }
            .into()
        });
        h["requestStatus"] = id
            .and_then(|id| asked.get(id))
            .filter(|s| *s != "removed")
            .map_or(Value::Null, |s| s.as_str().into());
    }
    Ok(())
}

/// The status of the caller's newest `add` request covering each recording hit, by recording id: a request of
/// the hit's release or release group, whole or naming the recording.
async fn recording_requests(
    db: &PgPool,
    a: &impl Caller,
    hits: &[Value],
) -> Result<HashMap<String, String>, AppError> {
    let mut asked = HashMap::new();
    let Some(uid) = a.user_id().filter(|u| *u != 0) else {
        return Ok(asked);
    };
    let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    let cols = |f: &dyn Fn(&Value) -> String| hits.iter().map(f).collect::<Vec<_>>();
    let rows: Vec<(String, String)> = sqlx::query_as(
        r#"SELECT DISTINCT ON (h.rec) h.rec, r.status::text
           FROM unnest($2::text[], $3::text[], $4::text[], $5::text[]) AS h(rec, provider, grp, rel)
           JOIN requests r ON r.provider = h.provider AND r."externalId" IN (h.grp, h.rel)
           LEFT JOIN provider_namespaces pn ON pn.name = r.provider
           WHERE r."userId" = $1 AND r."mediaType" = 'album' AND r.kind = 'add'
             AND r."namespaceGeneration" IS NOT DISTINCT FROM pn.generation
             AND (r.recordings IS NULL OR h.rec = ANY(r.recordings))
           ORDER BY h.rec, r."createdAt" DESC, r.id DESC"#,
    )
    .bind(uid)
    .bind(cols(&|h| text(&h["externalId"])))
    .bind(cols(&|h| text(&h["provider"])))
    .bind(cols(&|h| text(&h["album"]["externalId"])))
    .bind(cols(&|h| text(&h["release"]["externalId"])))
    .fetch_all(db)
    .await?;
    asked.extend(rows);
    Ok(asked)
}

/// How a walk asks: the album target (`None` is the albums themselves) and the time each provider gets.
pub(crate) struct Walk {
    pub target: Option<Target>,
    pub cut: Option<Duration>,
    /// The viewer's language; `None` is the global setting.
    pub lang: Option<&'static str>,
    /// Asks `first` only, never the providers serving the kind (a page of one provider's list).
    pub alone: bool,
    /// Asks the next provider on an empty answer too (identification); a search stops at the first answer.
    pub on_empty: bool,
}

impl Walk {
    /// A search: the first answer is final, empty or not.
    pub fn search(
        target: Option<Target>,
        cut: Duration,
        lang: Option<&'static str>,
        alone: bool,
    ) -> Self {
        Self {
            target,
            cut: Some(cut),
            lang,
            alone,
            on_empty: false,
        }
    }
}

/// What a walk found: the hits, the provider that gave them (none for an empty answer) and whether a
/// provider tried before it failed or ran past the cut.
pub(crate) struct Found {
    pub hits: Vec<Value>,
    pub provider: Option<Namespace>,
    pub degraded: bool,
}

/// Identification walk: the hits of the first provider that answers non-empty (`Walk::on_empty`).
pub async fn walk(
    st: &AppState,
    first: impl Iterator<Item = Namespace>,
    search: &Search<'_>,
    prio: Priority,
) -> Result<Vec<Value>, AppError> {
    Ok(walk_with(
        st,
        first,
        search,
        prio,
        &Walk {
            target: None,
            cut: None,
            lang: None,
            alone: false,
            on_empty: true,
        },
    )
    .await?
    .hits)
}

/// The hits of a provider's records; an album provider with no work page of its own marks them `resolve`.
fn provider_hits(
    st: &AppState,
    kind: MediaKind,
    p: Namespace,
    target: Option<Target>,
    records: &[Value],
) -> Vec<Value> {
    let known = st.namespaces();
    let resolve = kind == MediaKind::Album && !st.metadata.of(p).has_work(kind);
    records
        .iter()
        .filter_map(|v| target_hit(&known, kind, p, target, v))
        .map(|mut h| {
            if resolve {
                h["resolve"] = true.into();
            }
            h
        })
        .collect()
}

/// The answer of the first usable provider (`first`, then those serving the kind); an error when none answered.
pub(crate) async fn walk_with(
    st: &AppState,
    first: impl Iterator<Item = Namespace>,
    search: &Search<'_>,
    prio: Priority,
    how: &Walk,
) -> Result<Found, AppError> {
    let (md, kind) = (&st.metadata, search.kind);
    let mut order: Vec<Namespace> = vec![];
    let serving = if how.alone { vec![] } else { md.serving(kind) };
    for p in first.chain(serving) {
        let usable = md.available(p)
            && (how.target == Some(Target::All) || md.of(p).supports(kind))
            && how.target.map_or_else(
                || md.of(p).has_search(kind),
                |t| md.of(p).has_target_search(t),
            );
        if usable && !order.contains(&p) {
            order.push(p);
        }
    }
    let lang = st.metadata.lang.for_viewer(how.lang).await?;
    let (mut answered, mut failed) = (false, None);
    for p in order {
        let provider = md.of(p);
        let call = async {
            match how.target {
                None => provider.search(search, &lang, prio).await,
                Some(t) => provider.search_target(t, search, &lang, prio).await,
            }
        };
        let r = match how.cut {
            Some(cut) => crate::plugins::outbound::cut_past_rate_wait(cut, call)
                .await
                .unwrap_or_else(|| Err(Upstream::new(Some(504), "timed out"))),
            None => call.await,
        };
        match r {
            Ok(r) => {
                let hits = provider_hits(st, kind, p, how.target, &r);
                if !hits.is_empty() || !how.on_empty {
                    return Ok(Found {
                        provider: (!hits.is_empty()).then_some(p),
                        hits,
                        degraded: failed.is_some(),
                    });
                }
                answered = true;
            }
            Err(e) => {
                tracing::warn!("{p} {kind} search skipped: {e}");
                failed.get_or_insert((p, e));
            }
        }
    }
    match (answered, failed) {
        (false, Some((p, e))) => Err(unavailable("search", p, &e)),
        (_, failed) => Ok(Found {
            hits: vec![],
            provider: None,
            degraded: failed.is_some(),
        }),
    }
}

/// Book hits best first by `book_match::score` (`book-metadata.md` rule 18); ties keep the provider's order.
fn rank_books(hits: &mut [Value], title: &str, author: Option<&str>, year: Option<i64>) {
    let authors: Vec<String> = author.map(str::to_owned).into_iter().collect();
    let h = Hints {
        title,
        authors: &authors,
        year: year.and_then(|y| i32::try_from(y).ok()),
    };
    hits.sort_by_cached_key(|v| {
        let listed: Vec<String> = v["authors"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|n| n.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        let c = Candidate {
            title: v["title"].as_str().unwrap_or_default(),
            subtitle: v["subtitle"].as_str(),
            authors: &listed,
            year: v["year"].as_i64().and_then(|y| i32::try_from(y).ok()),
        };
        std::cmp::Reverse(score(&h, &c))
    });
}

/// Album hits closest first by title, artist and year, as the identification ranks them; ties keep the
/// provider's order.
fn rank_albums(hits: &mut [Value], title: &str, artist: Option<&str>, year: Option<i64>) {
    let year = year.and_then(|y| i32::try_from(y).ok());
    hits.sort_by_cached_key(|v| {
        let artists = v["artists"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        let hit_year = v["year"].as_i64().and_then(|y| i32::try_from(y).ok());
        let d = fliks_domain::music::matcher::album_distance(
            title,
            artist.unwrap_or_default(),
            (year, None),
            (v["title"].as_str().unwrap_or_default(), &artists, hit_year),
        );
        // Fixed point: `f64` is no `Ord`.
        (d * 1e6) as i64
    });
}

#[cfg(test)]
mod tests {
    use super::{Target, rank_albums, rank_books, target_hit};
    use fliks_domain::{external_id::Namespace, external_id::Namespaces, media::kind::MediaKind};
    use serde_json::json;

    #[test]
    fn albums_are_ranked_by_title_artist_and_year() {
        let mut hits = vec![
            json!({"title": "Alpha", "artists": ["Zed"], "year": 1999}),
            json!({"title": "Alpha", "artists": ["Ana"], "year": 2010}),
            json!({"title": "Alpha", "artists": ["Ana"], "year": 1999}),
        ];
        rank_albums(&mut hits, "Alpha", Some("Ana"), Some(1999));
        let order: Vec<_> = hits
            .iter()
            .map(|h| {
                (
                    h["artists"][0].as_str().unwrap(),
                    h["year"].as_i64().unwrap(),
                )
            })
            .collect();
        assert_eq!(order, [("Ana", 1999), ("Ana", 2010), ("Zed", 1999)]);
    }

    #[test]
    fn a_music_search_record_takes_the_shape_of_its_hit_type_and_keeps_it() {
        let known = Namespaces::default();
        let one = |v| {
            target_hit(
                &known,
                MediaKind::Album,
                Namespace::MUSICBRAINZ,
                Some(Target::All),
                &v,
            )
        };
        let id = "5b11f4ce-a62d-471e-81fc-a69a8278c7da";
        let album =
            one(json!({"hitType": "album", "externalId": id, "title": "Sample Album"})).unwrap();
        assert_eq!(
            (album["hitType"].as_str(), album["mediaType"].as_str()),
            (Some("album"), Some("album"))
        );
        let artist = one(json!({"hitType": "artist", "externalId": id, "name": "Sample Artist", "imageUrl": "https://img.example/a.jpg"})).unwrap();
        assert_eq!(
            (artist["hitType"].as_str(), artist["imageUrl"].as_str()),
            (Some("artist"), Some("https://img.example/a.jpg"))
        );
        let rec = one(json!({"hitType": "recording", "externalId": id, "title": "Sample Track", "artists": ["Sample Artist"],
                             "album": {"externalId": id, "title": "Sample Album"}})).unwrap();
        assert_eq!(
            (rec["hitType"].as_str(), rec["album"]["title"].as_str()),
            (Some("recording"), Some("Sample Album"))
        );
        assert!(one(json!({"hitType": "playlist", "externalId": id, "title": "x"})).is_none());
        assert!(one(json!({"externalId": id, "title": "x"})).is_none());
    }

    #[test]
    fn book_hits_rank_by_title_author_and_year_ties_in_provider_order() {
        let hit = |t: &str, y: i64| json!({"title": t, "authors": ["Ana Placeholder"], "year": y});
        let mut hits = vec![
            hit("Other Story", 2024),
            hit("Second Story", 2021),
            hit("Wanted Place", 2023),
            hit("Third Story", 2021),
        ];
        rank_books(
            &mut hits,
            "det_11Wanted Place",
            Some("Ana Placeholder"),
            Some(2024),
        );
        let order: Vec<_> = hits.iter().map(|h| h["title"].as_str().unwrap()).collect();
        assert_eq!(
            order,
            ["Wanted Place", "Other Story", "Second Story", "Third Story"]
        );
    }
}
