//! Book search, preview and sources routes (`docs/spec/book-metadata.md` rules 18-25).
use super::{
    ANCHOR,
    identify::{self, BookMatch},
    link::{attach, stored},
    people, text, work_id,
};
use crate::{
    collections::edit,
    http::{
        AppError,
        auth::Authed,
        validate::{PathParams, ValidJson},
    },
    libraries::{Visibility, assert_media_accessible, visibility},
    media::{
        external_ids::{self, EDITION_NAMESPACES, edition_id},
        service::body::Body,
    },
    metadata::{
        MetaError,
        routes::{Ids, Pairs, Res, fail, lang, unavailable},
        {hit_core, mark_existing},
    },
    state::AppState,
};
use axum::{
    Json, Router,
    extract::{Query, State},
    routing::get,
};
use fliks_domain::{
    acl::{Action, Subject},
    external_id::{Namespace, Namespaces},
    media::{is_audio_format, kind::MediaKind},
    metadata::{
        field::{Field, collection_entries},
        language::Resolved,
        limiter::Priority,
    },
};
use serde_json::{Map, Value, json};
use sqlx::PgPool;

const GO: Priority = Priority::Interactive;

pub fn routes(r: Router<AppState>) -> Router<AppState> {
    r.route(
        "/api/metadata/{provider}/book/{externalId}",
        get(preview_book),
    )
    .route(
        "/api/metadata/{provider}/book/{externalId}/series",
        get(super::series::series_of),
    )
    .route(
        "/api/metadata/{provider}/series/{externalId}",
        get(super::series::series_get),
    )
    .route(
        "/api/media/{id}/sources",
        get(sources_get).put(sources_put).delete(sources_delete),
    )
    .route(
        "/api/media/{id}/series",
        axum::routing::put(series_put).delete(series_delete),
    )
    .route(
        "/api/media/{id}/series/reset",
        axum::routing::post(series_reset),
    )
}

pub(super) fn meta_fail(p: Namespace, e: MetaError) -> AppError {
    match e {
        MetaError::Upstream(e) => fail(p, &e, true),
        MetaError::Db(e) => e.into(),
    }
}

pub(crate) fn unknown_provider(name: &str) -> AppError {
    AppError::bad_request(format!("Unknown provider: {name}"))
}

/// The first collection entry of a record as `{name, position}`.
fn first_series(r: &Map<String, Value>) -> Value {
    let Some(Value::Object(s)) = collection_entries(r).and_then(|a| a.first()) else {
        return Value::Null;
    };
    let Some(name) = text(s, "name") else {
        return Value::Null;
    };
    let position = match s.get("position") {
        Some(Value::String(p)) if !p.trim().is_empty() => json!(p.trim()),
        Some(Value::Number(n)) => json!(n.to_string()),
        _ => Value::Null,
    };
    json!({"name": name, "position": position})
}

fn names(r: &Map<String, Value>, key: &str) -> Vec<String> {
    people(r, key).into_iter().map(|(n, _)| n).collect()
}

fn count(r: &Map<String, Value>, key: &str) -> Value {
    r.get(key)
        .and_then(Value::as_i64)
        .filter(|n| *n > 0)
        .map_or(Value::Null, Value::from)
}

fn opt(v: Option<String>) -> Value {
    v.map_or(Value::Null, Value::from)
}

/// A book hit without its `existingMediaId`; `None` for a hit with no title or no id of its namespace.
pub(crate) fn hit(known: &Namespaces, p: Namespace, v: &Value) -> Option<Value> {
    let r = v.as_object()?;
    let ns = p.id_namespace();
    let mut h = hit_core(
        ns,
        &known.normalize(ns, &text(r, "externalId")?)?,
        MediaKind::Book,
        &text(r, "title")?,
        r.get("year").and_then(Value::as_i64),
        text(r, "posterUrl").as_deref(),
    );
    h.insert("subtitle".into(), opt(text(r, "subtitle")));
    h.insert("authors".into(), names(r, "authors").into());
    h.insert("series".into(), first_series(r));
    h.insert("editionCount".into(), count(r, "editionCount"));
    h.insert(
        "publisher".into(),
        opt(text(r, "publisher").map(|p| p.chars().take(200).collect())),
    );
    h.insert("pageCount".into(), count(r, "pageCount"));
    Some(Value::Object(h))
}

fn edition_entry(p: Namespace, r: &Value) -> Option<Value> {
    let r = r.as_object()?;
    let duration = r
        .get("durationSeconds")
        .and_then(Value::as_i64)
        .filter(|n| *n > 0);
    let format = text(r, "format").map(|f| f.to_lowercase());
    let audio = duration.is_some() || format.as_deref().is_some_and(is_audio_format);
    let isbns = match r.get("isbn13") {
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).collect(),
        _ => vec![],
    };
    Some(json!({
        "provider": p.as_str(),
        "externalId": text(r, "externalId")?,
        "family": if audio { "audio" } else { "text" },
        "format": opt(format),
        "language": opt(text(r, "language")),
        "title": opt(text(r, "title")),
        "publisher": opt(text(r, "publisher")),
        "published": opt(text(r, "releaseDate")),
        "isbn13": isbns,
        "asin": opt(text(r, "asin")),
        "coverUrl": opt(text(r, "posterUrl")),
        "narrators": names(r, "narrators"),
        "durationSeconds": duration.map_or(Value::Null, Value::from),
        "pageCount": count(r, "pageCount"),
    }))
}

/// `GET /api/metadata/{provider}/book/{externalId}` (rule 20).
#[utoipa::path(get, path = "/api/metadata/{provider}/book/{externalId}", responses((status = 200)))]
pub async fn preview_book(State(st): State<AppState>, a: Authed, ids: Ids) -> Res {
    a.require(Action::Read, Subject::Media)?;
    let PathParams((name, id)) = ids?;
    let known = st.namespaces();
    let ns = known
        .parse(&name)
        .filter(|n| previewable(&st, *n))
        .ok_or_else(|| unknown_provider(&name))?;
    let not_id = || AppError::bad_request(format!("externalId is not a {ns} id"));
    let lang = lang(&st, &a).await?;
    let (own, out) = match ns {
        ANCHOR => {
            let work = work_id(&id).ok_or_else(|| {
                AppError::bad_request("externalId must be an Open Library work id")
            })?;
            (work.clone(), work_preview(&st, ANCHOR, &work, &lang).await?)
        }
        Namespace::Plugin(_) => {
            let work = known.normalize(ns, &id).ok_or_else(not_id)?;
            (work.clone(), work_preview(&st, ns, &work, &lang).await?)
        }
        Namespace::Core(_) => {
            let v = edition_id(&known, ns, &id).ok_or_else(not_id)?;
            (v.clone(), edition_preview(&st, ns, v, &lang).await?)
        }
    };
    let mut both = [
        Value::Object(out),
        json!({"provider": ns.as_str(), "externalId": own}),
    ];
    mark_existing(&st.db, &a, MediaKind::Book, &mut both).await?;
    let [mut out, own] = both;
    if out["existingMediaId"].is_null() {
        out["existingMediaId"] = own["existingMediaId"].clone();
        out["existingMediaType"] = own["existingMediaType"].clone();
    }
    Ok(Json(out))
}

/// The anchor, an available core edition provider a search hit can name, or a plugin serving books.
fn previewable(st: &AppState, n: Namespace) -> bool {
    let md = &st.metadata;
    match n {
        ANCHOR => md.get(ANCHOR).is_some(),
        Namespace::ISBN => false,
        Namespace::Core(_) => EDITION_NAMESPACES.contains(&n) && md.answers(n),
        Namespace::Plugin(_) => {
            md.plugin_of(n).is_none() && md.serves(n, MediaKind::Book) && md.answers(n)
        }
    }
}

/// The preview of a work of `p` (the anchor or a plugin) and its editions.
async fn work_preview(
    st: &AppState,
    p: Namespace,
    work: &str,
    lang: &Resolved,
) -> Result<Map<String, Value>, AppError> {
    let md = &st.metadata;
    let Value::Object(record) = md
        .work(p, MediaKind::Book, work, lang, GO)
        .await
        .map_err(|e| meta_fail(p, e))?
    else {
        return Err(unavailable(
            "request",
            p,
            &crate::metadata::Upstream::new(None, "unexpected work record"),
        ));
    };
    let children = match md.children(p, MediaKind::Book, work, None, lang, GO).await {
        Ok(c) => c,
        Err(MetaError::Upstream(u)) if p != ANCHOR && !u.is_outage() => vec![],
        Err(e) => return Err(meta_fail(p, e)),
    };
    let editions: Vec<Value> = children
        .iter()
        .filter_map(|c| edition_entry(p, c))
        .collect();
    preview_of(st, p, work, &record, editions, false)
}

/// The preview of a core edition id: that of the anchor work it names, led by the edition, else its own.
async fn edition_preview(
    st: &AppState,
    ns: Namespace,
    v: String,
    lang: &Resolved,
) -> Result<Map<String, Value>, AppError> {
    let found = identify::edition_work(st, (ns, v.clone()), lang, GO)
        .await
        .map_err(|e| meta_fail(ns, e))?;
    let records = &found.records;
    let Some((from, record)) = records
        .iter()
        .find(|(p, _)| p.id_namespace() == ns)
        .or(records.first())
    else {
        return Err(AppError::not_found("not_found"));
    };
    let mut own = record.clone();
    own.entry("externalId").or_insert_with(|| v.clone().into());
    let entry = edition_entry(*from, &Value::Object(own)).into_iter();
    let unofficial = records
        .iter()
        .any(|(p, _)| matches!(*p, Namespace::AUDIBLE | Namespace::AUDNEXUS));
    let Some(work) = found.work.map_err(|e| meta_fail(ANCHOR, e))? else {
        return preview_of(st, ns, &v, record, entry.collect(), unofficial);
    };
    let mut out = work_preview(st, ANCHOR, &work, lang).await?;
    let mut editions: Vec<Value> = entry.collect();
    if let Some(Value::Array(rest)) = out.remove("editions") {
        editions.extend(rest);
    }
    for (key, field) in [("description", "overview"), ("posterUrl", "posterUrl")] {
        if out[key].is_null() {
            out.insert(key.into(), opt(text(record, field)));
        }
    }
    out.insert("editionCount".into(), editions.len().into());
    out.insert("editions".into(), editions.into());
    out.insert("unofficial".into(), unofficial.into());
    Ok(out)
}

/// A `BookPreview` (without `existingMediaId`) of `record`, the work or edition `id` of `p`.
fn preview_of(
    st: &AppState,
    p: Namespace,
    id: &str,
    record: &Map<String, Value>,
    editions: Vec<Value>,
    unofficial: bool,
) -> Result<Map<String, Value>, AppError> {
    let mut head = record.clone();
    head.insert("externalId".into(), id.into());
    let Some(Value::Object(mut out)) = hit(&st.namespaces(), p, &Value::Object(head)) else {
        return Err(unavailable(
            "request",
            p,
            &crate::metadata::Upstream::new(None, "the work has no title"),
        ));
    };
    if let Some(n) = i64::try_from(editions.len()).ok().filter(|n| *n > 0) {
        out.insert("editionCount".into(), n.into());
    }
    out.insert("description".into(), opt(text(record, "overview")));
    let subjects: Vec<Value> = match record.get("subjects") {
        Some(Value::Array(s)) => s.iter().filter(|v| v.is_string()).cloned().collect(),
        _ => vec![],
    };
    out.insert("subjects".into(), subjects.into());
    if out["posterUrl"].is_null() {
        // The work merge falls back to its editions' covers too (rule 8).
        if let Some(cover) = editions.iter().find(|e| e["coverUrl"].is_string()) {
            out.insert("posterUrl".into(), cover["coverUrl"].clone());
        }
    }
    out.insert("published".into(), opt(text(record, "releaseDate")));
    out.insert("language".into(), opt(text(record, "language")));
    out.insert("editions".into(), editions.into());
    out.insert("unofficial".into(), unofficial.into());
    Ok(out)
}

struct Gate {
    media: i32,
    vis: Visibility,
}

async fn gate(
    st: &AppState,
    a: &Authed,
    action: Action,
    id: Result<PathParams<i32>, AppError>,
) -> Result<Gate, AppError> {
    a.require(action, Subject::Media)?;
    let PathParams(media) = id?;
    let vis = visibility(&st.db, a).await?;
    assert_media_accessible(&st.db, media, &vis).await?;
    let kind = sqlx::query_scalar!("SELECT type FROM media WHERE id = $1", media)
        .fetch_one(&st.db)
        .await?;
    if MediaKind::parse(&kind) != Some(MediaKind::Book) {
        return Err(AppError::bad_request(format!(
            "Media #{media} is not a book"
        )));
    }
    Ok(Gate { media, vis })
}

/// `BookSources` of a media (rule 22).
async fn sources(db: &PgPool, g: &Gate) -> Result<Value, sqlx::Error> {
    let work = sqlx::query_scalar!(
        r#"SELECT value FROM media_external_ids WHERE "mediaId" = $1 AND provider = $2"#,
        g.media,
        ANCHOR.as_str()
    )
    .fetch_optional(db)
    .await?;
    let editions = sqlx::query!(
        r#"SELECT e.id,
             COALESCE(jsonb_agg(jsonb_build_object('provider', x.provider, 'value', x.value)
               ORDER BY x.provider, x.value) FILTER (WHERE x.provider IS NOT NULL), '[]'::jsonb) AS "ids!: Value"
           FROM editions e JOIN media m ON m.id = e."mediaId"
           LEFT JOIN edition_external_ids x ON x."editionId" = e.id
           WHERE e."mediaId" = $1 AND media_visible(m."libraryId", m.type, m."ageRating", $2, $3, $4)
           GROUP BY e.id
           ORDER BY CASE e.family WHEN 'text' THEN 0 ELSE 1 END, e.id"#,
        g.media,
        &g.vis.libs,
        g.vis.max_age,
        g.vis.unrated
    )
    .fetch_all(db)
    .await?;
    Ok(json!({
        "work": work.map(|v| json!({"provider": ANCHOR.as_str(), "value": v})),
        "editions": editions.into_iter().map(|r| json!({"editionId": r.id, "ids": r.ids})).collect::<Vec<_>>(),
    }))
}

/// `GET /api/media/{id}/sources` (rule 22).
#[utoipa::path(get, path = "/api/media/{id}/sources", responses((status = 200)))]
pub async fn sources_get(
    State(st): State<AppState>,
    a: Authed,
    id: Result<PathParams<i32>, AppError>,
) -> Res {
    let g = gate(&st, &a, Action::Read, id).await?;
    Ok(Json(sources(&st.db, &g).await?))
}

enum Level {
    Work,
    Edition(i32),
}

/// The level, provider and normalised value of a PUT body or DELETE query (rules 23-25).
fn parse(b: &Body, known: &Namespaces) -> Result<(Level, Namespace, String), AppError> {
    let bad = |m: String| AppError::bad_request(vec![m]);
    let level = b.required(
        b.one_of("level", &["work", "edition"])?,
        "level",
        "must be one of the following values: work, edition",
    )?;
    let edition = b.id("editionId")?.flatten();
    let provider = b.required(b.str("provider")?, "provider", "must be a string")?;
    let value = b.required(b.str("value")?, "value", "must be a string")?;
    if level == "work" {
        if edition.is_some() {
            return Err(bad("editionId is only valid with level=edition".into()));
        }
        if provider != ANCHOR.as_str() {
            return Err(bad(format!(
                "provider must be one of the following values: {}",
                ANCHOR.as_str()
            )));
        }
        let work =
            work_id(&value).ok_or_else(|| bad("value must be an Open Library work id".into()))?;
        return Ok((Level::Work, ANCHOR, work));
    }
    let edition = edition.ok_or_else(|| bad("editionId must be an integer number".into()))?;
    let allowed = EDITION_NAMESPACES
        .iter()
        .map(Namespace::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    let provider = Namespace::parse(&provider)
        .filter(|p| EDITION_NAMESPACES.contains(p))
        .ok_or_else(|| {
            bad(format!(
                "provider must be one of the following values: {allowed}"
            ))
        })?;
    let value = edition_id(known, provider, &value)
        .ok_or_else(|| bad(format!("value is not a {provider} edition id")))?;
    Ok((Level::Edition(edition), provider, value))
}

/// 404 `Edition #<id> not found` unless the caller can read an edition of the media.
async fn visible_edition(db: &PgPool, g: &Gate, edition: i32) -> Result<(), AppError> {
    let found = sqlx::query_scalar!(
        r#"SELECT e.id FROM editions e JOIN media m ON m.id = e."mediaId"
           WHERE e.id = $1 AND e."mediaId" = $2 AND media_visible(m."libraryId", m.type, m."ageRating", $3, $4, $5)"#,
        edition,
        g.media,
        &g.vis.libs,
        g.vis.max_age,
        g.vis.unrated
    )
    .fetch_optional(db)
    .await?;
    found
        .map(|_| ())
        .ok_or_else(|| AppError::not_found(format!("Edition #{edition} not found")))
}

fn taken() -> AppError {
    AppError::conflict("taken")
}

/// `PUT /api/media/{id}/sources` (rules 23-24): an edition level only, the work is identified.
#[utoipa::path(put, path = "/api/media/{id}/sources", responses((status = 200)))]
pub async fn sources_put(
    State(st): State<AppState>,
    a: Authed,
    id: Result<PathParams<i32>, AppError>,
    ValidJson(v): ValidJson<Value>,
) -> Res {
    let g = gate(&st, &a, Action::Update, id).await?;
    let b = Body::new(v, &["level", "editionId", "provider", "value"])?;
    let (level, provider, value) = parse(&b, &st.namespaces())?;
    let Level::Edition(edition) = level else {
        return Err(AppError::bad_request(vec![
            "level must be one of the following values: edition".to_owned(),
        ]));
    };
    visible_edition(&st.db, &g, edition).await?;
    put_edition(&st, g.media, edition, provider, value).await?;
    Ok(Json(sources(&st.db, &g).await?))
}

async fn put_edition(
    st: &AppState,
    media: i32,
    edition: i32,
    provider: Namespace,
    value: String,
) -> Result<(), AppError> {
    let replace = provider != Namespace::ISBN;
    let Some(mut m) = stored(&st.db, media, Some(edition)).await? else {
        let mut tx = st.db.begin().await?;
        if replace {
            external_ids::unlink_edition(&mut tx, edition, provider, None).await?;
        }
        external_ids::link_edition(&mut tx, &st.namespaces(), edition, media, provider, &value)
            .await?;
        tx.commit().await?;
        return Ok(());
    };
    let replaced: Vec<String> = m
        .edition
        .iter()
        .filter(|(p, v)| replace && *p == provider && *v != value)
        .map(|(_, v)| v.clone())
        .collect();
    m.edition.retain(|(p, _)| !(replace && *p == provider));
    m.edition.push((provider, value));
    attach(st, media, Some(edition), &m, GO)
        .await
        .map_err(|e| meta_fail(ANCHOR, e))?;
    let mut tx = st.db.begin().await?;
    for old in replaced {
        external_ids::unlink_edition(&mut tx, edition, provider, Some(&old)).await?;
    }
    tx.commit().await?;
    Ok(())
}

/// `POST /api/media/:id/identify` of a book: links the work the id names (an edition id is looked up on
/// the providers) and keeps an edition id on the edition of the id's family; the caller refreshes afterwards.
pub(crate) async fn identify_to(
    st: &AppState,
    media: i32,
    provider: Namespace,
    value: &str,
    vis: &Visibility,
) -> Result<(), AppError> {
    let library: Option<i32> = sqlx::query_scalar(r#"SELECT "libraryId" FROM media WHERE id = $1"#)
        .bind(media)
        .fetch_optional(&st.db)
        .await?
        .flatten();
    let lang = match library {
        Some(l) => crate::metadata::library_language(st, l).await?,
        None => st.metadata.lang.resolve(None).await?,
    };
    let (work, edition) = if provider == ANCHOR {
        let w = work_id(value)
            .ok_or_else(|| AppError::bad_request("value must be an Open Library work id"))?;
        (Some(w), None)
    } else {
        let v = edition_id(&st.namespaces(), provider, value).ok_or_else(|| {
            AppError::bad_request(format!("value is not a {provider} edition id"))
        })?;
        let work = identify::edition_work(st, (provider, v.clone()), &lang, GO)
            .await
            .ok()
            .and_then(|f| f.work.ok().flatten());
        (work, Some((provider, v)))
    };
    if let Some(work) = work.as_deref() {
        if external_ids::find(&st.db, MediaKind::Book, ANCHOR, work)
            .await?
            .is_some_and(|m| m != media)
        {
            return Err(taken());
        }
        let m = BookMatch {
            work: work.to_owned(),
            edition: vec![],
            confidence: 100,
        };
        attach(st, media, None, &m, GO)
            .await
            .map_err(|e| meta_fail(ANCHOR, e))?;
        // A concurrent identify may have linked the work first: attach then wrote nothing.
        if stored(&st.db, media, None)
            .await?
            .is_none_or(|s| s.work != work)
        {
            return Err(taken());
        }
    }
    if let Some((ns, v)) = edition {
        let family = if ns == Namespace::ASIN {
            "audio"
        } else {
            "text"
        };
        let first = sqlx::query_scalar!(
            r#"SELECT e.id FROM editions e JOIN media m ON m.id = e."mediaId"
               WHERE e."mediaId" = $1 AND media_visible(m."libraryId", m.type, m."ageRating", $2, $4, $5)
               ORDER BY e.family <> $3, e.id LIMIT 1"#,
            media,
            &vis.libs,
            family,
            vis.max_age,
            vis.unrated
        )
        .fetch_optional(&st.db)
        .await?;
        if let Some(e) = first {
            put_edition(st, media, e, ns, v).await?;
        }
    }
    Ok(())
}

/// `DELETE /api/media/{id}/sources` (rule 25).
#[utoipa::path(delete, path = "/api/media/{id}/sources", responses((status = 200)))]
pub async fn sources_delete(
    State(st): State<AppState>,
    a: Authed,
    id: Result<PathParams<i32>, AppError>,
    Query(q): Pairs,
) -> Res {
    let g = gate(&st, &a, Action::Update, id).await?;
    let map = q
        .into_iter()
        .map(|(k, v)| (k, Value::String(v)))
        .collect::<Map<_, _>>();
    let b = Body::new(
        Value::Object(map),
        &["level", "editionId", "provider", "value"],
    )?;
    let (level, provider, value) = parse(&b, &st.namespaces())?;
    let mut c = st.db.acquire().await?;
    match level {
        Level::Work => {
            let linked = stored(&st.db, g.media, None).await?.map(|m| m.work);
            if linked.as_deref() == Some(&value) {
                external_ids::unlink(&mut c, g.media, ANCHOR).await?;
            }
        }
        Level::Edition(edition) => {
            visible_edition(&st.db, &g, edition).await?;
            external_ids::unlink_edition(&mut c, edition, provider, Some(&value)).await?;
        }
    }
    Ok(Json(sources(&st.db, &g).await?))
}

/// `PUT /api/media/:id/series` (rule 26): the alias of `PUT /api/media/:id/collection` for a book.
#[utoipa::path(put, path = "/api/media/{id}/series", responses((status = 200)))]
pub async fn series_put(
    State(st): State<AppState>,
    a: Authed,
    id: Result<PathParams<i32>, AppError>,
    ValidJson(v): ValidJson<Value>,
) -> Res {
    let g = edit::gate(&st, &a, id, true).await?;
    Ok(Json(json!({ "series": edit::put(&st, &g, v).await? })))
}

/// `DELETE /api/media/:id/series` (rule 26).
#[utoipa::path(delete, path = "/api/media/{id}/series", responses((status = 200)))]
pub async fn series_delete(
    State(st): State<AppState>,
    a: Authed,
    id: Result<PathParams<i32>, AppError>,
) -> Res {
    let g = edit::gate(&st, &a, id, true).await?;
    Ok(Json(json!({ "series": edit::delete(&st, &g).await? })))
}

/// `POST /api/media/:id/series/reset` (rule 26): the alias of `.../collection/reset`.
#[utoipa::path(post, path = "/api/media/{id}/series/reset", responses((status = 200)))]
pub async fn series_reset(
    State(st): State<AppState>,
    a: Authed,
    id: Result<PathParams<i32>, AppError>,
) -> Res {
    let g = edit::gate(&st, &a, id, true).await?;
    Ok(Json(json!({ "series": edit::reset(&st, &g).await? })))
}
