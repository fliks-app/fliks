//! The series listing of a plugin, read with what the library holds (`docs/spec/book-metadata.md` rule 32).
use super::{Held, all_isbns, held, isbns, people, text};
use crate::collections::write::position;
use crate::media::external_ids::edition_id;
use crate::{
    http::{
        AppError,
        auth::Authed,
        validate::{PathParams, int_query},
    },
    libraries::visibility,
    metadata::{
        MetaError, library_language,
        routes::{Ids, Pairs, Res, bare, fail},
    },
    state::AppState,
};
use axum::{
    Json,
    extract::{Query, State},
};
use fliks_domain::{
    acl::{Action, Subject},
    books::provider::Volume,
    external_id::Namespace,
    media::{kind::MediaKind, wants::same_name},
    metadata::{field::collection_entries, limiter::Priority},
};
use serde_json::{Value, json};

/// The collection that holds the series `id` of `ns`.
pub(crate) async fn collection_of(
    db: &sqlx::PgPool,
    ns: Namespace,
    id: &str,
) -> sqlx::Result<Option<i32>> {
    sqlx::query_scalar(
        r#"SELECT "collectionId" FROM collection_external_ids WHERE provider = $1 AND value = $2"#,
    )
    .bind(ns.as_str())
    .bind(id)
    .fetch_optional(db)
    .await
}

/// The work namespace and volumes of the first series id of a collection (`collection_external_ids` as
/// JSON) whose plugin answers; `None` when it has none or the listing fails.
pub(crate) async fn collection_of_ids_listing(
    st: &AppState,
    external_ids: &Value,
) -> Option<(Namespace, Vec<Volume>)> {
    let known = st.namespaces();
    let lang = st.metadata.lang.resolve(None).await.ok()?;
    for e in external_ids.as_array()? {
        let ns = known.parse(e["provider"].as_str()?)?;
        let Some(plugin) = st.metadata.plugin_of(ns) else {
            continue;
        };
        let listed = st
            .metadata
            .series_listing(
                &known,
                ns,
                e["value"].as_str()?,
                &lang,
                Priority::Interactive,
            )
            .await
            .ok()?;
        return Some((plugin, listed.kept));
    }
    None
}

/// The book that holds volume `v` of a series whose works are `work_ns` ids: by id, by an ISBN of its
/// snapshot `record`, else by its position in `collection`.
pub(crate) async fn held_volume(
    db: &sqlx::PgPool,
    work_ns: Namespace,
    v: &Volume,
    record: Option<&Value>,
    collection: Option<i32>,
) -> sqlx::Result<Option<Held>> {
    let isbns = record.map(all_isbns).unwrap_or_default();
    held(
        db,
        work_ns,
        &v.external_id,
        &isbns,
        collection.map(|c| (c, v.position.as_str())),
    )
    .await
}

/// The cached record of volume `v` and the book that holds it, read with that record's ISBNs: the one answer
/// to "is this volume held" for the listing route and the collection page.
pub(crate) async fn held_listed(
    st: &AppState,
    plugin: Namespace,
    v: &Volume,
    collection: Option<i32>,
    lang: &fliks_domain::metadata::language::Resolved,
) -> sqlx::Result<(Option<Value>, Option<Held>)> {
    let record = st
        .metadata
        .peek_work(plugin, MediaKind::Book, &v.external_id, lang)
        .await;
    let holder = held_volume(&st.db, plugin, v, record.as_ref(), collection).await?;
    Ok((record, holder))
}

/// `GET /api/metadata/{provider}/series/{externalId}?libraryId=` (rule 32).
#[utoipa::path(get, path = "/api/metadata/{provider}/series/{externalId}", responses((status = 200)))]
pub async fn series_get(State(st): State<AppState>, a: Authed, ids: Ids, Query(q): Pairs) -> Res {
    a.require(Action::Read, Subject::Media)?;
    let PathParams((name, id)) = ids?;
    let known = st.namespaces();
    let (ns, plugin) = known
        .parse(&name)
        .and_then(|ns| Some((ns, st.metadata.plugin_of(ns)?)))
        .ok_or_else(|| AppError::bad_request(format!("Unknown provider: {name}")))?;
    let id = known
        .normalize(ns, &id)
        .ok_or_else(|| AppError::bad_request("externalId is not a series id"))?;
    let library = int_query(bare(&q, "libraryId").as_ref())?
        .and_then(|l| i32::try_from(l).ok())
        .ok_or_else(|| AppError::bad_request("libraryId is required"))?;
    let vis = visibility(&st.db, &a).await?;
    if !vis.allows_library(library) {
        return Err(AppError::not_found("not_found"));
    }
    let global = st.metadata.lang.resolve(None).await?;
    let lang = library_language(&st, library).await?;
    let listed = st
        .metadata
        .series_listing(&known, ns, &id, &global, Priority::Interactive)
        .await
        .map_err(|e| fail(plugin, &e, true))?;
    let collection = collection_of(&st.db, ns, &id).await?;
    let mut series = None;
    let mut authors = Value::Null;
    let mut volumes = vec![];
    for v in &listed.kept {
        let (record, holder) = held_listed(&st, plugin, v, collection, &lang).await?;
        if let Some(r) = record.as_ref().and_then(Value::as_object) {
            series = series.or_else(|| series_name(r, ns, &id));
            if authors.is_null() {
                authors = json!(
                    people(r, "authors")
                        .into_iter()
                        .map(|p| p.0)
                        .collect::<Vec<_>>()
                );
            }
        }
        let raw = holder.as_ref().map(|h| h.media);
        let holder = match holder {
            Some(h) => h.readable_in(&st.db, &vis).await?,
            None => None,
        };
        let field = |k: &str| {
            record
                .as_ref()
                .and_then(Value::as_object)
                .and_then(|r| text(r, k))
        };
        volumes.push(json!({
            "externalId": v.external_id, "position": v.position,
            "title": field("title"), "releaseDate": field("releaseDate"),
            "posterUrl": field("posterUrl"),
            "existingMediaId": holder.map(|h| h.media),
            "requested": crate::requests::series::requested(&st.db, plugin, &v.external_id, raw).await?,
        }));
    }
    Ok(crate::metadata::routes::keyed(
        &st,
        json!({
            "namespace": ns.as_str(), "id": id, "name": series, "authors": authors,
            "collectionId": collection, "volumes": volumes,
        }),
    )
    .await)
}

/// The name of the entry of `ns` and `id` in a work record's `collection`.
pub(crate) fn series_name(
    r: &serde_json::Map<String, Value>,
    ns: Namespace,
    id: &str,
) -> Option<String> {
    collection_entries(r)?.iter().find_map(|e| {
        (e.get("namespace")?.as_str()? == ns.as_str() && e.get("id")?.as_str()? == id)
            .then(|| e.get("name")?.as_str().map(str::to_owned))
            .flatten()
    })
}

/// The first `collection` entry of `record` whose namespace a plugin lists (`known`), as `(ns, id, name)`.
fn listed_entry(
    st: &AppState,
    record: &Value,
    only: Option<&[String]>,
) -> Option<(Namespace, String, String)> {
    let known = st.namespaces();
    collection_entries(record.as_object()?)?
        .iter()
        .find_map(|e| {
            let ns = known.parse(e.get("namespace")?.as_str()?)?;
            st.metadata.plugin_of(ns)?;
            if only.is_some_and(|o| !o.iter().any(|n| n == ns.as_str())) {
                return None;
            }
            let id = known.normalize(ns, e.get("id")?.as_str()?)?;
            Some((ns, id, e.get("name")?.as_str()?.trim().to_owned()))
        })
}

/// `GET /api/metadata/{provider}/book/{externalId}/series` (rule 36): the series a book belongs to, from its
/// record, else from the work a series plugin names for at most 2 of its ISBNs.
#[utoipa::path(get, path = "/api/metadata/{provider}/book/{externalId}/series", responses((status = 200)))]
pub async fn series_of(State(st): State<AppState>, a: Authed, ids: Ids) -> Res {
    a.require(Action::Read, Subject::Media)?;
    let PathParams((name, id)) = ids?;
    let known = st.namespaces();
    let ns = known
        .parse(&name)
        .filter(|n| *n == super::ANCHOR || st.metadata.serves(*n, MediaKind::Book))
        .filter(|n| st.metadata.plugin_of(*n).is_none())
        .ok_or_else(|| super::routes::unknown_provider(&name))?;
    let lang = st.metadata.lang.resolve(None).await?;
    let read = |p: Namespace, id: String| {
        let (st, lang) = (&st, &lang);
        async move {
            let record = st
                .metadata
                .work(p, MediaKind::Book, &id, lang, Priority::Interactive)
                .await
                .map_err(|e| super::routes::meta_fail(p, e))?;
            Ok::<_, AppError>((record, Some((p, id))))
        }
    };
    let (record, work, mut all) = match ns {
        super::ANCHOR | Namespace::Plugin(_) => {
            let id = match ns {
                super::ANCHOR => super::work_id(&id),
                _ => known.normalize(ns, &id),
            }
            .ok_or_else(|| AppError::bad_request("externalId is not a work id"))?;
            let (record, work) = read(ns, id).await?;
            (record.clone(), work, vec![record])
        }
        Namespace::Core(_) => {
            let v = edition_id(&known, ns, &id)
                .ok_or_else(|| AppError::bad_request("externalId is not a work or edition id"))?;
            let found = super::identify::edition_work(&st, (ns, v), &lang, Priority::Interactive)
                .await
                .map_err(|e| super::routes::meta_fail(ns, e))?;
            let editions: Vec<Value> = found
                .records
                .into_iter()
                .map(|(_, r)| Value::Object(r))
                .collect();
            match found
                .work
                .map_err(|e| super::routes::meta_fail(super::ANCHOR, e))?
            {
                Some(w) => {
                    let (record, work) = read(super::ANCHOR, w).await?;
                    (record.clone(), work, [vec![record], editions].concat())
                }
                None => match editions.first() {
                    Some(first) => (first.clone(), None, editions),
                    None => return Err(AppError::not_found("not_found")),
                },
            }
        }
    };
    let mut found = listed_entry(&st, &record, None);
    if found.is_none() {
        // A work record carries no ISBN: they live on its editions.
        if let Some((p, id)) = &work
            && let Ok(editions) = st
                .metadata
                .children(*p, MediaKind::Book, id, None, &lang, Priority::Interactive)
                .await
        {
            all.extend(editions);
        }
        let candidates = isbns(
            &json!({"isbn13": all.iter().flat_map(all_isbns).collect::<Vec<_>>()}),
            lang.iso1,
        );
        for (plugin, own) in st.metadata.series_plugins() {
            if let Some(rec) = series_work_by_isbns(&st, plugin, &candidates, &lang).await? {
                found = listed_entry(&st, &rec, Some(&own));
                if found.is_some() {
                    break;
                }
            }
        }
    }
    Ok(Json(json!({
        "series": found.map(|(ns, id, name)| json!({"namespace": ns.as_str(), "id": id, "name": name})),
    })))
}

/// The work record that `plugin` names for the first of at most 2 `candidates` it knows, a miss trying the next;
/// an outage is the error, a work it cannot read is a miss.
async fn series_work_by_isbns(
    st: &AppState,
    plugin: Namespace,
    candidates: &[String],
    lang: &fliks_domain::metadata::language::Resolved,
) -> Result<Option<Value>, AppError> {
    for isbn in candidates.iter().take(2) {
        let Some((work, _)) = (match st
            .metadata
            .find_by(plugin, Namespace::ISBN, isbn, lang, Priority::Interactive)
            .await
        {
            Ok(found) => found,
            Err(MetaError::Upstream(u)) if !u.is_outage() => continue,
            Err(MetaError::Upstream(u)) => return Err(fail(plugin, &u, false)),
            Err(e) => return Err(super::routes::meta_fail(plugin, e)),
        }) else {
            continue;
        };
        return match st
            .metadata
            .work(plugin, MediaKind::Book, &work, lang, Priority::Interactive)
            .await
        {
            Ok(rec) => Ok(Some(rec)),
            Err(MetaError::Upstream(u)) if !u.is_outage() => Ok(None),
            Err(e) => Err(super::routes::meta_fail(plugin, e)),
        };
    }
    Ok(None)
}

/// A volume of a followed series that is neither held nor in the ledger, and whether it is new.
pub(crate) struct Candidate {
    pub ns: Namespace,
    pub volume: Volume,
    pub new: bool,
}

pub(crate) fn number(label: &str) -> Option<f64> {
    position(label).0?.parse().ok()
}

/// The volumes the plugins list for the series ids of `collection`, minus the held and the discovered, and
/// whether each is new (released on or after `since`, else above the highest dated or held position).
pub(crate) async fn series_volumes(
    st: &AppState,
    collection: i32,
    since: chrono::NaiveDate,
    lang: &fliks_domain::metadata::language::Resolved,
    prio: Priority,
) -> Result<Vec<Candidate>, super::Upstream> {
    use fliks_domain::media::wants::{is_new, parse_release_end};
    let db = &st.db;
    let known = st.namespaces();
    let ids: Vec<(String, String)> = sqlx::query_as(
        r#"SELECT provider, value FROM collection_external_ids WHERE "collectionId" = $1 ORDER BY provider, value"#,
    )
    .bind(collection)
    .fetch_all(db)
    .await
    .map_err(|e| super::Upstream::new(None, e.to_string()))?;
    let db_err = |e: sqlx::Error| super::Upstream::new(None, e.to_string());
    let global = st
        .metadata
        .lang
        .resolve(None)
        .await
        .map_err(|e| super::Upstream::new(None, format!("{e:?}")))?;
    let mut seen = std::collections::HashSet::new();
    let mut out = vec![];
    for (provider, value) in ids {
        let Some(ns) = known.parse(&provider) else {
            continue;
        };
        let Some(plugin) = st
            .metadata
            .plugin_of(ns)
            .filter(|p| st.metadata.available(*p))
        else {
            continue;
        };
        let listed = st
            .metadata
            .series_listing(&known, ns, &value, &global, prio)
            .await?;
        let volumes: Vec<Volume> = listed
            .kept
            .into_iter()
            .filter(|v| seen.insert(v.external_id.clone()))
            .collect();
        let ledger: Vec<String> = sqlx::query_scalar(
            "SELECT value FROM discovered_works WHERE provider = $1 AND value = ANY($2)",
        )
        .bind(plugin.as_str())
        .bind(
            volumes
                .iter()
                .map(|v| v.external_id.clone())
                .collect::<Vec<_>>(),
        )
        .fetch_all(db)
        .await
        .map_err(db_err)?;
        let mut highest: Option<f64> = None;
        let mut rest = vec![];
        for v in volumes {
            let mut held = held_volume(db, plugin, &v, None, Some(collection))
                .await
                .map_err(db_err)?;
            let discovered = ledger.contains(&v.external_id);
            let mut release = None;
            if held.is_none() && !discovered {
                let record = match st
                    .metadata
                    .work(plugin, MediaKind::Book, &v.external_id, lang, prio)
                    .await
                {
                    Ok(r) => Some(r),
                    Err(crate::metadata::MetaError::Upstream(u)) if !u.is_outage() => None,
                    Err(crate::metadata::MetaError::Upstream(u)) => return Err(u),
                    Err(crate::metadata::MetaError::Db(e)) => return Err(db_err(e)),
                };
                held = held_volume(db, plugin, &v, record.as_ref(), Some(collection))
                    .await
                    .map_err(db_err)?;
                release = record
                    .as_ref()
                    .and_then(Value::as_object)
                    .and_then(|r| text(r, "releaseDate"))
                    .and_then(|d| parse_release_end(&d));
            }
            if release.is_some() || held.is_some() || discovered {
                highest = match (highest, number(&v.position)) {
                    (Some(a), Some(b)) => Some(a.max(b)),
                    (a, b) => a.or(b),
                };
            }
            if held.is_none() && !discovered {
                rest.push((v, release));
            }
        }
        for (volume, release) in rest {
            let new = match release {
                Some(_) => is_new(release, since),
                None => matches!((number(&volume.position), highest), (Some(p), Some(h)) if p > h),
            };
            out.push(Candidate {
                ns: plugin,
                volume,
                new,
            });
        }
    }
    Ok(out)
}

/// The series ids of `collections`: their `collection_external_ids` whose namespace a plugin lists
/// (`plugin_of`), as `(collection, namespace, id)`.
pub(crate) async fn series_ids(
    st: &AppState,
    db: impl sqlx::PgExecutor<'_>,
    collections: &[i32],
) -> sqlx::Result<Vec<(i32, Namespace, String)>> {
    let known = st.namespaces();
    let rows: Vec<(i32, String, String)> = sqlx::query_as(
        r#"SELECT "collectionId", provider, value FROM collection_external_ids
           WHERE "collectionId" = ANY($1) ORDER BY "collectionId", provider, value"#,
    )
    .bind(collections)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|(c, p, v)| {
            let ns = known
                .parse(&p)
                .filter(|n| st.metadata.plugin_of(*n).is_some())?;
            Some((c, ns, v))
        })
        .collect())
}

/// Gives the collection the series id of a plugin that lists it, from the work its member book's ISBN names.
pub(crate) async fn link_listing(st: &AppState, collection: i32) -> Result<bool, AppError> {
    if !series_ids(st, &st.db, &[collection]).await?.is_empty() {
        return Ok(true);
    }
    let (name, isbn): (String, Option<String>) = sqlx::query_as(
        r#"SELECT c.name, (SELECT x.value FROM collection_entries e
                             JOIN edition_external_ids x ON x."mediaId" = e."mediaId" AND x.provider = 'isbn'
                           WHERE e."collectionId" = c.id AND e."itemId" IS NULL ORDER BY x.value LIMIT 1)
           FROM collections c WHERE c.id = $1"#,
    )
    .bind(collection)
    .fetch_one(&st.db)
    .await?;
    let Some(isbn) = isbn else {
        return Ok(false);
    };
    let lang = st.metadata.lang.resolve(None).await?;
    let known = st.namespaces();
    for (plugin, series_ns) in st.metadata.series_plugins() {
        let Some(Value::Object(record)) =
            series_work_by_isbns(st, plugin, std::slice::from_ref(&isbn), &lang).await?
        else {
            continue;
        };
        for e in collection_entries(&record).into_iter().flatten() {
            let entry = (|| {
                let ns = known.parse(e.get("namespace")?.as_str()?)?;
                let named = e.get("name")?.as_str()?;
                let id = known.normalize(ns, e.get("id")?.as_str()?)?;
                (series_ns.iter().any(|n| n == ns.as_str()) && same_name(named, &name))
                    .then_some((ns, id))
            })();
            if let Some((ns, id)) = entry {
                sqlx::query(
                    r#"INSERT INTO collection_external_ids ("collectionId", provider, value)
                       VALUES ($1, $2, $3) ON CONFLICT DO NOTHING"#,
                )
                .bind(collection)
                .bind(ns.as_str())
                .bind(id)
                .execute(&st.db)
                .await?;
                return Ok(true);
            }
        }
    }
    Ok(false)
}
