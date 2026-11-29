//! Series requests (`requests.md` rules 58-63): a parent row and one child book request per volume.
use super::{
    TitleKey, db,
    dto::CreateRequest,
    flow::{self, Res},
    rules, services,
};
use crate::{
    events::DomainEvent,
    http::{AppError, auth::Authed},
    media::service::{add_wants, create_volume},
    metadata::{
        MetaError,
        books::{
            people,
            series::{collection_of, held_listed, held_volume, series_name},
        },
        fail, library_language,
    },
    state::AppState,
};
use fliks_domain::{
    books::provider::Volume,
    external_id::Namespace,
    media::{kind::MediaKind, wants::WantSpec},
    metadata::limiter::Priority,
};
use serde_json::{Value, json};

/// A child that failed its import this many times is declined.
const MAX_ATTEMPTS: i16 = 3;
const HELD_ELSEWHERE: &str = "errors.book_held_elsewhere";
const IMPORT_FAILED: &str = "errors.volume_import_failed";
const NOT_LISTED: &str = "errors.volume_not_listed";

/// A series id asked as a work is refused; a series request lists its volumes.
pub fn not_a_work() -> AppError {
    AppError::bad_request("errors.series_id_not_a_work")
}

fn child_key(plugin: Namespace, id: &str) -> TitleKey {
    TitleKey {
        media_type: MediaKind::Book,
        provider: plugin,
        external_id: id.to_owned(),
    }
}

fn unavailable(plugin: Namespace, e: MetaError) -> AppError {
    match e {
        MetaError::Upstream(u) => fail(plugin, &u, false),
        MetaError::Db(e) => e.into(),
    }
}

/// Whether a volume of the series listing has an active add of any user: on its own title or on the
/// book `held` that holds it.
pub(crate) async fn requested(
    db: &sqlx::PgPool,
    plugin: Namespace,
    id: &str,
    held: Option<i32>,
) -> sqlx::Result<bool> {
    if !db::active_adds(db, &child_key(plugin, id))
        .await?
        .is_empty()
    {
        return Ok(true);
    }
    match held {
        Some(media) => db::active_on_media(db, media).await,
        None => Ok(false),
    }
}

/// Rule 58: the parent and children of a series request, then the collection and the requester's watch.
pub async fn create(st: &AppState, a: &Authed, dto: CreateRequest) -> Res<Value> {
    let key = dto.key.clone();
    let plugin = st.metadata.plugin_of(key.provider).ok_or_else(not_a_work)?;
    let known = st.namespaces();
    let wants = dto
        .wants
        .clone()
        .ok_or_else(|| AppError::bad_request("wants must be an array"))?;
    let asked: Vec<String> = dto
        .volumes
        .iter()
        .flatten()
        .map(|v| {
            known
                .normalize(plugin, v)
                .ok_or_else(|| AppError::bad_request(format!("volumes: {v} is not a work id")))
        })
        .collect::<Res<_>>()?;
    let global = st.metadata.lang.resolve(None).await?;
    let listed = st
        .metadata
        .series_listing(
            &known,
            key.provider,
            &key.external_id,
            &global,
            Priority::Interactive,
        )
        .await
        .map_err(|e| fail(plugin, &e, true))?;
    let mut chosen: Vec<Volume> = vec![];
    for id in &asked {
        let v = listed
            .kept
            .iter()
            .find(|v| v.external_id == *id)
            .ok_or_else(|| {
                AppError::bad_request(format!("volumes: {id} is not listed by the series"))
            })?;
        chosen.push(v.clone());
    }
    let library_id = match dto.library_id {
        Some(l) => {
            flow::assert_can_use_library(st, a, l).await?;
            flow::assert_exist(st, None, None, Some(l)).await?;
            if let Some(name) = db::library_refusing(&st.db, l, MediaKind::Book).await? {
                return Err(AppError::bad_request(format!(
                    "Library \"{name}\" does not accept book"
                )));
            }
            l
        }
        None => flow::resolve_sole_library(st, a, MediaKind::Book).await?,
    };
    crate::media::wants::check_profiles(&st.db, &wants).await?;
    let candidates = rules::candidates(st, a, &dto).await?;
    let lang = library_language(st, library_id).await?;
    let collection = collection_of(&st.db, key.provider, &key.external_id).await?;
    let mut titled: Vec<(Volume, String, Option<Value>)> = vec![];
    for v in &chosen {
        let record = st
            .metadata
            .peek_work(plugin, MediaKind::Book, &v.external_id, &lang)
            .await;
        let title = record
            .as_ref()
            .and_then(|r| r.get("title")?.as_str())
            .map_or_else(|| format!("{} {}", dto.title, v.position), str::to_owned);
        titled.push((v.clone(), title, record));
    }

    let limited = flow::quota_limit(a, MediaKind::Book) != 0;
    let turn = match limited {
        true => Some(flow::QUOTA_TURNS.lock(a.user.id).await),
        false => None,
    };
    let mut tx = st.db.begin().await?;
    sqlx::query("SET LOCAL lock_timeout = '10s'")
        .execute(&mut *tx)
        .await?;
    if limited {
        db::lock_user_quota(&mut tx, a.user.id)
            .await
            .map_err(|e| flow::lock_err(e, false))?;
    }
    let mut keys = vec![key.clone()];
    keys.extend(chosen.iter().map(|v| child_key(plugin, &v.external_id)));
    db::lock_titles(&mut tx, &keys)
        .await
        .map_err(|e| flow::lock_err(e, true))?;

    let mut skipped = vec![];
    let mut fresh: Vec<(Volume, String)> = vec![];
    for (v, title, record) in titled {
        let ck = child_key(plugin, &v.external_id);
        let reason = if !db::active_adds(&mut *tx, &ck).await?.is_empty() {
            Some("requested")
        } else {
            match held_volume(&st.db, plugin, &v, record.as_ref(), collection).await? {
                Some(h) if db::active_on_media(&st.db, h.media).await? => Some("requested"),
                Some(h) if db::wants_covered(&st.db, h.media, &wants).await? => Some("held"),
                _ => None,
            }
        };
        match reason {
            Some(r) => skipped.push(json!({"externalId": v.external_id, "reason": r})),
            None => fresh.push((v, title)),
        }
    }
    if fresh.is_empty() {
        return Err(AppError::conflict("errors.series_volumes_all_skipped"));
    }
    let mine: Vec<db::Req> = db::active_adds(&mut *tx, &key)
        .await?
        .into_iter()
        .filter(|r| r.user_id == a.user.id && r.parent_id.is_none())
        .collect();
    let live = mine
        .iter()
        .find(|r| matches!(r.status.as_str(), "approved" | "processing" | "available"));
    let pending = mine.iter().find(|r| r.status == "pending");
    let volumes = db::live_volumes(&mut *tx, a.user.id, &key).await? + fresh.len() as i64;
    let auto = candidates.approves_volumes(a, &dto, library_id, volumes);
    let (parent, approved, grown) = match (auto, live, pending) {
        (true, Some(l), _) => (l.id, true, true),
        (_, _, Some(p)) => (p.id, false, true),
        _ => {
            flow::check_quota(&mut tx, a, MediaKind::Book).await?;
            let id = db::insert(
                &mut *tx,
                new_row(a, &key, &dto.title, &dto, library_id, None, auto),
            )
            .await?;
            (id, auto, false)
        }
    };
    let mut children = vec![];
    for (v, title) in &fresh {
        let ck = child_key(plugin, &v.external_id);
        let id = db::insert(
            &mut *tx,
            new_row(a, &ck, title, &dto, library_id, Some(parent), approved),
        )
        .await
        .map_err(|e| flow::lock_err(e, false))?;
        children.push(id);
    }
    if grown {
        sqlx::query(
            r#"UPDATE requests SET "monitorNewSeasons" = $2, "libraryId" = $3 WHERE id = $1"#,
        )
        .bind(parent)
        .bind(dto.monitor_new_seasons)
        .bind(library_id)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    drop(turn);

    let created = (!grown).then_some(parent);
    let first = fresh[0].0.external_id.clone();
    let row = db::find(&st.db, parent)
        .await?
        .ok_or_else(|| flow::not_found(parent))?;
    if !approved {
        return created_pending(
            st,
            a,
            &row,
            (&key, plugin),
            &first,
            (skipped, &children, grown),
        )
        .await;
    }
    let asked = db::Req {
        monitor_new_seasons: dto.monitor_new_seasons,
        library_id: Some(library_id),
        wants: dto.wants.clone().map(sqlx::types::Json),
        ..row.clone()
    };
    let ready = async {
        let collection = prepare(st, &row, &first).await?;
        watch(st, &asked, collection).await?;
        Res::Ok(collection)
    }
    .await;
    let collection = match ready {
        Ok(c) => c,
        Err(e) => {
            let gone = created.map_or_else(|| children.clone(), |p| vec![p]);
            if let Err(d) = sqlx::query("DELETE FROM requests WHERE id = ANY($1)")
                .bind(&gone)
                .execute(&st.db)
                .await
            {
                tracing::warn!("Request #{parent}: failed series create left its rows: {d}");
            }
            return Err(e);
        }
    };
    if !grown {
        st.hub.emit_domain(DomainEvent::RequestCreated {
            request_id: i64::from(parent),
            media_type: MediaKind::Book,
            external_ids: key.refs(),
            user_id: Some(i64::from(a.user.id)),
            kind: "add".into(),
            seasons: None,
        });
    }
    services::announce(st, &children).await;
    launch(st, &row, collection, a.user.id, None).await;

    let art = if created.is_some() {
        flow::art_wait(st, parent, child_key(plugin, &first), true).await
    } else {
        None
    };
    answer(st, parent, skipped, art).await
}

/// The create answer: the parent row with the fields of a plain create.
async fn answer(
    st: &AppState,
    parent: i32,
    skipped: Vec<Value>,
    art: Option<super::Art>,
) -> Res<Value> {
    let mut out = flow::row_json(st, parent).await?;
    let shown = db::find(&st.db, parent)
        .await?
        .ok_or_else(|| flow::not_found(parent))?;
    flow::put(&mut out, "library", flow::id_obj(shown.library_id));
    flow::put(&mut out, "qualityProfile", flow::id_obj(None));
    flow::put(&mut out, "languageProfile", flow::id_obj(None));
    flow::put(&mut out, "media", Value::Null);
    flow::put(&mut out, "absorbed", json!([]));
    flow::put(&mut out, "skipped", json!(skipped));
    if let Some(art) = art {
        flow::put(&mut out, "posterUrl", json!(art.poster));
    }
    Ok(Value::Object(out))
}

/// A series request that waits for a manager: announced and notified to the approvers, nothing imported.
async fn created_pending(
    st: &AppState,
    a: &Authed,
    row: &db::Req,
    (key, plugin): (&TitleKey, Namespace),
    first: &str,
    (skipped, children, grown): (Vec<Value>, &[i32], bool),
) -> Res<Value> {
    if !grown {
        st.hub.emit_domain(DomainEvent::RequestCreated {
            request_id: i64::from(row.id),
            media_type: MediaKind::Book,
            external_ids: key.refs(),
            user_id: Some(i64::from(a.user.id)),
            kind: "add".into(),
            seasons: None,
        });
        services::notify(
            st,
            "request.created",
            crate::notifications::payload!({"title": row.title, "mediaType": MediaKind::Book}),
            Some(crate::push::ReqRef {
                id: row.id,
                requester: Some(a.user.id),
                media: None,
            }),
        );
    }
    let mut moved = children.to_vec();
    moved.push(row.id);
    services::announce(st, &moved).await;
    let art = flow::art_wait(st, row.id, child_key(plugin, first), true).await;
    answer(st, row.id, skipped, art).await
}

/// The events, the notification and the background import of a parent whose collection is ready.
async fn launch(
    st: &AppState,
    row: &db::Req,
    collection: i32,
    by: i32,
    user: Option<crate::push::ReqRef>,
) {
    let parent = row.id;
    st.hub.emit_domain(DomainEvent::RequestApproved {
        request_id: i64::from(parent),
        media_id: None,
        media_type: MediaKind::Book,
        external_ids: row.key().refs(),
        seasons: None,
        approved_by_user_id: Some(i64::from(by)),
    });
    services::announce(st, &[parent]).await;
    services::notify(
        st,
        "request.approved",
        crate::notifications::payload!({"title": row.title, "mediaType": MediaKind::Book}),
        user,
    );
    let background = st.clone();
    let (provider, external_id) = (row.provider, row.external_id.clone());
    tokio::spawn(async move {
        let Ok(global) = background.metadata.lang.resolve(None).await else {
            return tracing::warn!("Request #{parent}: series import: language not resolved");
        };
        let listed = background
            .metadata
            .series_listing(
                &background.namespaces(),
                provider,
                &external_id,
                &global,
                Priority::Background,
            )
            .await;
        match (listed, db::find(&background.db, parent).await) {
            (Ok(l), Ok(Some(p))) => import_children(&background, &p, collection, &l.kept).await,
            (Err(e), _) => tracing::warn!("Request #{parent}: series listing failed: {e:?}"),
            (_, Err(e)) => tracing::warn!("Request #{parent}: series import failed: {e}"),
            _ => {}
        }
    });
}

fn new_row<'a>(
    a: &Authed,
    key: &'a TitleKey,
    title: &'a str,
    dto: &'a CreateRequest,
    library: i32,
    parent: Option<i32>,
    approved: bool,
) -> db::New<'a> {
    db::New {
        user_id: a.user.id,
        kind: "add",
        title_key: key,
        title,
        seasons: None,
        status: if approved { "approved" } else { "pending" },
        approved_by: approved.then_some(a.user.id),
        quality_profile_id: None,
        language_profile_id: None,
        library_id: Some(library),
        folder_id: dto.folder_id,
        media_id: None,
        poster_url: None,
        fanart_url: None,
        wants: dto.wants.as_deref(),
        recordings: None,
        monitor_new_seasons: parent
            .is_none()
            .then_some(dto.monitor_new_seasons)
            .flatten(),
        parent_id: parent,
    }
}

/// Step 1: the collection that holds the series, found by id, by name and author, else created; a first
/// volume the plugin cannot read names it after the request.
async fn prepare(st: &AppState, parent: &db::Req, first_volume: &str) -> Res<i32> {
    let plugin = st
        .metadata
        .plugin_of(parent.provider)
        .ok_or_else(not_a_work)?;
    if let Some(held) = collection_of(&st.db, parent.provider, &parent.external_id).await? {
        return Ok(held);
    }
    let lang = library_language(st, parent.library_id.unwrap_or_default()).await?;
    let record = match st
        .metadata
        .work(
            plugin,
            MediaKind::Book,
            first_volume,
            &lang,
            Priority::Interactive,
        )
        .await
    {
        Ok(r) => r,
        Err(MetaError::Upstream(u)) if !u.is_outage() => Value::Null,
        Err(e) => return Err(unavailable(plugin, e)),
    };
    let obj = record.as_object().cloned().unwrap_or_default();
    let name = series_name(&obj, parent.provider, &parent.external_id)
        .unwrap_or_else(|| parent.title.clone());
    let authors: Vec<String> = people(&obj, "authors").into_iter().map(|p| p.0).collect();
    let mut tx = st.db.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('books:link'))")
        .execute(&mut *tx)
        .await?;
    let found: Option<i32> = sqlx::query_scalar(
        r#"SELECT "collectionId" FROM collection_external_ids WHERE provider = $1 AND value = $2"#,
    )
    .bind(parent.provider.as_str())
    .bind(&parent.external_id)
    .fetch_optional(&mut *tx)
    .await?;
    let found = match found {
        Some(id) => Some(id),
        None => {
            sqlx::query_scalar(
                r#"SELECT c.id FROM collections c
                   WHERE name_key(c.name) = name_key($1) AND EXISTS (
                     SELECT 1 FROM collection_entries e
                       JOIN media_credits a ON a."mediaId" = e."mediaId" AND a.role = 'author'
                         AND a."editionId" IS NULL
                       JOIN persons p ON p.id = a."personId"
                      WHERE e."collectionId" = c.id AND e."itemId" IS NULL
                        AND name_key(p.name) IN (SELECT name_key(n) FROM unnest($2::text[]) AS n))
                   ORDER BY c.id LIMIT 1"#,
            )
            .bind(&name)
            .bind(&authors)
            .fetch_optional(&mut *tx)
            .await?
        }
    };
    let id = match found {
        Some(id) => id,
        None => {
            sqlx::query_scalar("INSERT INTO collections (name) VALUES ($1) RETURNING id")
                .bind(&name)
                .fetch_one(&mut *tx)
                .await?
        }
    };
    sqlx::query(
        r#"INSERT INTO collection_external_ids ("collectionId", provider, value) VALUES ($1, $2, $3)
           ON CONFLICT DO NOTHING"#,
    )
    .bind(id)
    .bind(parent.provider.as_str())
    .bind(&parent.external_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(id)
}

/// Step 3: the requester follows the series when they asked to; a watch tied to a parent no longer live moves
/// to this one.
async fn watch(st: &AppState, parent: &db::Req, collection: i32) -> Res<()> {
    if parent.monitor_new_seasons != Some(true) {
        return Ok(());
    }
    let wants = serde_json::to_value(parent.wants.as_ref().map(|w| &w.0))
        .map_err(|e| AppError::internal(e.to_string()))?;
    let adder = Authed::load(&st.db, parent.user_id)
        .await?
        .is_some_and(|u| flow::is_adder(&u));
    sqlx::query(
        r#"INSERT INTO series_watches ("userId", "collectionId", "libraryId", wants, "requestId")
           VALUES ($1, $2, $3, $4, $5)
           ON CONFLICT ("userId", "collectionId") DO UPDATE SET "requestId" = EXCLUDED."requestId",
             "libraryId" = EXCLUDED."libraryId", wants = EXCLUDED.wants, since = CURRENT_DATE,
             "failedAdds" = 0
           WHERE series_watches."requestId" IS NOT NULL AND NOT EXISTS (
             SELECT 1 FROM requests r WHERE r.id = series_watches."requestId"
               AND r.status IN ('approved', 'processing', 'available'))"#,
    )
    .bind(parent.user_id)
    .bind(collection)
    .bind(parent.library_id)
    .bind(wants)
    .bind((!adder).then_some(parent.id))
    .execute(&st.db)
    .await?;
    Ok(())
}

/// The `approved` children of a parent that have no media yet and attempts left, oldest first.
async fn open_children(st: &AppState, parent: i32) -> sqlx::Result<Vec<db::Req>> {
    let ids: Vec<i32> = sqlx::query_scalar(
        r#"SELECT id FROM requests WHERE "parentId" = $1 AND status = 'approved'
           AND "mediaId" IS NULL AND attempts < $2 ORDER BY id"#,
    )
    .bind(parent)
    .bind(MAX_ATTEMPTS)
    .fetch_all(&st.db)
    .await?;
    let mut out = vec![];
    for id in ids {
        out.extend(db::find(&st.db, id).await?);
    }
    Ok(out)
}

/// Step 2: each open child becomes (or joins) a book of the collection.
async fn import_children(st: &AppState, parent: &db::Req, collection: i32, listed: &[Volume]) {
    let Some(plugin) = st.metadata.plugin_of(parent.provider) else {
        return;
    };
    // one import per parent at a time: a concurrent one would count the same failure twice
    let Some(_turn) = st.series_imports.try_lock(parent.id) else {
        return;
    };
    // children added during the pass are picked up by the next read, each id once
    let mut seen = std::collections::HashSet::new();
    loop {
        let children = match open_children(st, parent.id).await {
            Ok(c) => c
                .into_iter()
                .filter(|c| seen.insert(c.id))
                .collect::<Vec<_>>(),
            Err(e) => return tracing::warn!("Request #{}: children not read: {e}", parent.id),
        };
        if children.is_empty() {
            return;
        }
        for child in children {
            let Some(v) = listed.iter().find(|v| v.external_id == child.external_id) else {
                if let Err(e) = decline_child(st, child.id, NOT_LISTED).await {
                    tracing::warn!("Request #{}: unlisted volume not declined: {e:?}", child.id);
                }
                continue;
            };
            let wants = child.wants.as_ref().map(|w| w.0.clone());
            if let Err(e) = import_child(st, &child, plugin, collection, v, wants.as_deref()).await
            {
                tracing::warn!(
                    "Request #{}: volume {} not imported: {e:?}",
                    child.id,
                    v.external_id
                );
                // an outage ends the pass without counting: the next one retries every open child
                if e.status().is_server_error() {
                    return;
                }
                fail_child(st, child.id).await;
            }
        }
    }
}

async fn import_child(
    st: &AppState,
    child: &db::Req,
    plugin: Namespace,
    collection: i32,
    v: &Volume,
    wants: Option<&[WantSpec]>,
) -> Res<()> {
    let library = child.library_id.unwrap_or_default();
    let readable = services::libraries_of(st, child.user_id).await?;
    let lang = library_language(st, library).await?;
    if let (_, Some(h)) = held_listed(st, plugin, v, Some(collection), &lang).await?
        && !readable_home(st, h.media, &readable).await?
    {
        return decline_child(st, child.id, HELD_ELSEWHERE).await;
    }
    let (media, new) = create_volume(
        st,
        collection,
        plugin,
        v,
        library,
        wants,
        Some(child.user_id),
        false,
    )
    .await?;
    if !readable_home(st, media, &readable).await? {
        return decline_child(st, child.id, HELD_ELSEWHERE).await;
    }
    if let (false, Some(w)) = (new, wants) {
        add_wants(st, media, w, &readable).await?;
    }
    db::link_if_unlinked(&st.db, child.id, media).await?;
    super::Lifecycle::of(st).on_import_complete(media).await?;
    Ok(())
}

/// Whether the book sits in a library of `readable`.
async fn readable_home(st: &AppState, media: i32, readable: &[i32]) -> sqlx::Result<bool> {
    let home: Option<i32> = sqlx::query_scalar(r#"SELECT "libraryId" FROM media WHERE id = $1"#)
        .bind(media)
        .fetch_one(&st.db)
        .await?;
    Ok(home.is_some_and(|l| readable.contains(&l)))
}

async fn decline_child(st: &AppState, id: i32, reason: &str) -> Res<()> {
    sqlx::query(
        r#"UPDATE requests SET status = 'declined', "declinedReason" = $2 WHERE id = $1 AND status = 'approved'"#,
    )
    .bind(id)
    .bind(reason)
    .execute(&st.db)
    .await?;
    services::announce(st, &[id]).await;
    Ok(())
}

/// Counts a failed attempt; the last one declines the child.
pub(super) async fn fail_child(st: &AppState, id: i32) {
    let tries: sqlx::Result<i16> = sqlx::query_scalar(
        "UPDATE requests SET attempts = attempts + 1 WHERE id = $1 RETURNING attempts",
    )
    .bind(id)
    .fetch_one(&st.db)
    .await;
    if tries.is_ok_and(|t| t >= MAX_ATTEMPTS)
        && let Err(e) = decline_child(st, id, IMPORT_FAILED).await
    {
        tracing::warn!("Request #{id}: failed volume not declined: {e:?}");
    }
}

/// Rule 60: the parents with a child still to import, resumed by `reconcile`.
pub async fn resume_all(st: &AppState) {
    let parents: Vec<i32> = match sqlx::query_scalar(
        r#"SELECT DISTINCT p.id FROM requests p JOIN requests c ON c."parentId" = p.id
           WHERE p.status IN ('approved', 'processing', 'available') AND c.status = 'approved'
             AND c."mediaId" IS NULL AND c.attempts < $1 ORDER BY p.id"#,
    )
    .bind(MAX_ATTEMPTS)
    .fetch_all(&st.db)
    .await
    {
        Ok(p) => p,
        Err(e) => return tracing::warn!("request reconcile: series parents not read: {e}"),
    };
    for id in parents {
        if let Err(e) = resume(st, id).await {
            tracing::warn!("request reconcile: series #{id} not resumed: {e:?}");
        }
    }
}

/// Rule 59: `series_import` of a parent again, from the start.
pub async fn resume(st: &AppState, id: i32) -> Res<()> {
    let Some(parent) = db::find(&st.db, id).await? else {
        return Ok(());
    };
    let Some(first) = open_children(st, id).await?.into_iter().next() else {
        return Ok(());
    };
    let collection = prepare(st, &parent, &first.external_id).await?;
    let known = st.namespaces();
    let global = st.metadata.lang.resolve(None).await?;
    let plugin = st
        .metadata
        .plugin_of(parent.provider)
        .ok_or_else(not_a_work)?;
    let listed = st
        .metadata
        .series_listing(
            &known,
            parent.provider,
            &parent.external_id,
            &global,
            Priority::Background,
        )
        .await
        .map_err(|e| fail(plugin, &e, false))?;
    import_children(st, &parent, collection, &listed.kept).await;
    Ok(())
}

/// Rule 61: recomputes the parents of the children among `ids`, announcing and notifying a change once.
pub async fn settle(st: &AppState, ids: &[i32]) {
    let changed = settle_rows(st, ids).await;
    let changed = match changed {
        Ok(c) => c,
        Err(e) => return tracing::warn!("series parents not recomputed: {e}"),
    };
    notify_settled(st, changed).await;
}

/// Locks the parents of `ids`, then recomputes them from their children, so two settles never interleave.
async fn settle_rows(st: &AppState, ids: &[i32]) -> sqlx::Result<Vec<(i32, String)>> {
    let mut tx = st.db.begin().await?;
    sqlx::query(
        r#"SELECT id FROM requests WHERE id IN (
             SELECT "parentId" FROM requests WHERE id = ANY($1) AND "parentId" IS NOT NULL)
           ORDER BY id FOR UPDATE"#,
    )
    .bind(ids)
    .execute(&mut *tx)
    .await?;
    let changed: Vec<(i32, String)> = sqlx::query_as(
        r#"WITH parents AS (
             SELECT DISTINCT "parentId" AS id FROM requests WHERE id = ANY($1) AND "parentId" IS NOT NULL),
           next AS (
             SELECT p.id, CASE
               WHEN count(*) FILTER (WHERE c.status NOT IN ('declined', 'removed', 'failed')) = 0 THEN 'declined'
               WHEN count(*) FILTER (WHERE c.status NOT IN ('declined', 'removed', 'failed'))
                  = count(*) FILTER (WHERE c.status = 'available') THEN 'available'
               WHEN count(*) FILTER (WHERE c.status = 'processing') > 0 THEN 'processing'
               ELSE 'approved' END AS status
             FROM requests p JOIN parents ON parents.id = p.id JOIN requests c ON c."parentId" = p.id
             WHERE p.status NOT IN ('pending', 'failed', 'declined') GROUP BY p.id)
           UPDATE requests r SET status = next.status::requests_status_enum FROM next
            WHERE r.id = next.id AND r.status::text <> next.status RETURNING r.id, next.status"#,
    )
    .bind(ids)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(changed)
}

async fn notify_settled(st: &AppState, changed: Vec<(i32, String)>) {
    if changed.is_empty() {
        return;
    }
    let parents: Vec<i32> = changed.iter().map(|c| c.0).collect();
    services::announce_rows(st, &parents).await;
    for (id, status) in changed {
        let event = match status.as_str() {
            "available" => "request.available",
            "processing" => "request.processing",
            _ => continue,
        };
        let Ok(Some(p)) = db::find(&st.db, id).await else {
            continue;
        };
        let user = (event == "request.available").then_some(crate::push::ReqRef {
            id,
            requester: Some(p.user_id),
            media: None,
        });
        services::notify(
            st,
            event,
            crate::notifications::payload!({"title": p.title, "mediaType": MediaKind::Book}),
            user,
        );
    }
}

/// Rule 63: a volume request is acted on through its series request.
pub fn assert_not_child(row: &db::Req) -> Res<()> {
    match row.parent_id {
        Some(_) => Err(AppError::conflict("errors.request_acts_on_series")),
        None => Ok(()),
    }
}

/// Whether `row` is a series request: a row with volume requests.
pub async fn is_parent(st: &AppState, row: &db::Req) -> sqlx::Result<bool> {
    sqlx::query_scalar(r#"SELECT EXISTS (SELECT 1 FROM requests WHERE "parentId" = $1)"#)
        .bind(row.id)
        .fetch_one(&st.db)
        .await
}

/// Rule 59: the approval of a `pending` parent takes its `pending` children with it, then runs the import.
pub async fn approve(st: AppState, by: i32, row: db::Req, edits: db::Edits) -> Res<Value> {
    let st = &st;
    let children: Vec<db::Req> = {
        let ids: Vec<i32> = sqlx::query_scalar(
            r#"SELECT id FROM requests WHERE "parentId" = $1 AND status = 'pending' ORDER BY id"#,
        )
        .bind(row.id)
        .fetch_all(&st.db)
        .await?;
        let mut rows = vec![];
        for id in ids {
            rows.extend(db::find(&st.db, id).await?);
        }
        rows
    };
    let library = edits.library_id.or(row.library_id);
    services::assert_import_target(st, MediaKind::Book, library).await?;
    let mut tx = st.db.begin().await?;
    sqlx::query("SET LOCAL lock_timeout = '10s'")
        .execute(&mut *tx)
        .await?;
    let mut keys = vec![row.key()];
    keys.extend(children.iter().map(db::Req::key));
    db::lock_titles(&mut tx, &keys)
        .await
        .map_err(|e| flow::lock_err(e, true))?;
    if !db::claim_edited(&mut *tx, row.id, by, &edits).await? {
        return Err(AppError::conflict("Request is not pending"));
    }
    let mut ids: Vec<i32> = sqlx::query_scalar(
        r#"UPDATE requests SET status = 'approved', "approvedById" = $2, "decidedAt" = now(),
           "libraryId" = COALESCE($3, "libraryId"),
           "folderId" = CASE WHEN $4::int IS NOT NULL THEN $4 WHEN $3::int IS NOT NULL THEN NULL ELSE "folderId" END
           WHERE "parentId" = $1 AND status = 'pending' RETURNING id"#,
    )
    .bind(row.id)
    .bind(by)
    .bind(edits.library_id)
    .bind(edits.folder_id)
    .fetch_all(&mut *tx)
    .await?;
    ids.sort_unstable();
    tx.commit().await?;
    let mut moved = ids.clone();
    moved.push(row.id);
    services::announce(st, &moved).await;
    let parent = db::find(&st.db, row.id)
        .await?
        .ok_or_else(|| flow::not_found(row.id))?;
    let ready = async {
        let first = match ids.first() {
            Some(id) => db::find(&st.db, *id).await?,
            None => None,
        }
        .ok_or_else(|| flow::not_found(row.id))?;
        let collection = prepare(st, &parent, &first.external_id).await?;
        watch(st, &parent, collection).await?;
        Res::Ok(collection)
    }
    .await;
    let collection = match ready {
        Ok(c) => c,
        Err(e) => {
            if let Err(d) = give_back(st, row.id, &ids, by).await {
                tracing::warn!("Request #{}: failed approval left its rows: {d}", row.id);
            }
            services::announce(st, &moved).await;
            return Err(e);
        }
    };
    let user = crate::push::ReqRef {
        id: row.id,
        requester: Some(row.user_id),
        media: None,
    };
    launch(st, &parent, collection, by, Some(user)).await;
    Ok(Value::Object(flow::row_json(st, row.id).await?))
}

/// Puts a parent and its children that `by` approved back to `pending`.
async fn give_back(st: &AppState, parent: i32, children: &[i32], by: i32) -> sqlx::Result<()> {
    db::rollback_to_pending(&st.db, parent, by).await?;
    sqlx::query(
        r#"UPDATE requests SET status = 'pending', "approvedById" = NULL, "decidedAt" = NULL
           WHERE id = ANY($1) AND status = 'approved' AND "approvedById" = $2"#,
    )
    .bind(children)
    .bind(by)
    .execute(&st.db)
    .await?;
    Ok(())
}

/// Rule 61: a declined parent declines its `pending` children with the same reason.
pub async fn decline_children(
    st: &AppState,
    parent: i32,
    by: i32,
    reason: Option<&str>,
) -> sqlx::Result<()> {
    let ids: Vec<i32> = sqlx::query_scalar(
        r#"UPDATE requests SET status = 'declined', "approvedById" = $2, "decidedAt" = now(),
           "declinedReason" = $3 WHERE "parentId" = $1 AND status = 'pending' RETURNING id"#,
    )
    .bind(parent)
    .bind(by)
    .bind(reason)
    .fetch_all(&st.db)
    .await?;
    services::announce(st, &ids).await;
    Ok(())
}
