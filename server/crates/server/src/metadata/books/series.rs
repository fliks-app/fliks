//! The series listing of a plugin, read with what the library holds (`docs/spec/book-metadata.md` rule 32).
use super::{Held, all_isbns, held, people, text};
use crate::{
    http::{
        AppError,
        auth::Authed,
        validate::{PathParams, int_query},
    },
    libraries::accessible_library_ids,
    metadata::{
        library_language,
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
    media::kind::MediaKind,
    metadata::limiter::Priority,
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
    let readable = accessible_library_ids(&st.db, &a).await?;
    if !readable.contains(&library) {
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
        let record = st
            .metadata
            .peek_work(plugin, MediaKind::Book, &v.external_id, &lang)
            .await;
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
        let holder = held_volume(&st.db, plugin, v, record.as_ref(), collection).await?;
        let holder = match holder {
            Some(h) => h.readable_in(&st.db, &readable).await?,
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
        }));
    }
    Ok(Json(json!({
        "namespace": ns.as_str(), "id": id, "name": series, "authors": authors,
        "collectionId": collection, "volumes": volumes,
    })))
}

/// The name of the entry of `ns` and `id` in a work record's `series`.
fn series_name(r: &serde_json::Map<String, Value>, ns: Namespace, id: &str) -> Option<String> {
    r.get("series")?.as_array()?.iter().find_map(|e| {
        (e.get("namespace")?.as_str()? == ns.as_str() && e.get("id")?.as_str()? == id)
            .then(|| e.get("name")?.as_str().map(str::to_owned))
            .flatten()
    })
}
