//! `POST /api/media/import` for a book (`docs/spec/book-metadata.md` rule 21).
use super::{
    body::Body,
    identified::{
        Creation, Row, TAKEN, announce, create_identified, discard, held_elsewhere, insert_row,
        search_added,
    },
    import::{Target, creation_folder, resolve_target, resolve_target_in},
};
use crate::{
    http::{AppError, auth::Authed},
    libraries::{Visibility, paths_visible, visibility},
    media::{
        books,
        external_ids::{self, edition_id},
        hydrate, wants,
    },
    metadata::{
        Upstream,
        books::{
            ANCHOR, By, held,
            identify::{BookMatch, work_of},
            isbns,
            link::{attach, discovered, position, replace_credits, stored},
            merge, people,
            series::held_volume,
            text, work_id,
        },
        {fail, unavailable},
    },
    state::AppState,
};
use axum::{Json, http::StatusCode};
use fliks_domain::external_id::Namespace;
use fliks_domain::{
    books::provider::Volume,
    media::kind::MediaKind,
    media::{
        family::Family,
        is_audio_format,
        wants::{MAX_WANTS, WantSpec, parse_wants_profiled},
    },
    metadata::{field::Field, limiter::Priority},
};
use serde_json::Value;
use sqlx::PgConnection;

const FIELDS: [&str; 6] = [
    "type",
    "provider",
    "externalId",
    "libraryId",
    "folderId",
    "wants",
];
/// Backstop for the connection that holds a work's advisory lock while the book is created.
const LOCK_IDLE: &str = "10min";
const NOT_SERIES_WORK: &str = "errors.series_id_not_a_work";
const NOT_READABLE: &str = "errors.book_library_not_accessible";

pub(crate) async fn import_book(
    st: &AppState,
    a: &Authed,
    v: Value,
) -> Result<(StatusCode, Json<Value>), AppError> {
    let b = Body::new(v, &FIELDS)?;
    let bad = |m: &str| AppError::bad_request(vec![m.to_owned()]);
    let provider = b.required(b.str("provider")?, "provider", "must be a string")?;
    let known = st.namespaces();
    if known
        .parse(&provider)
        .is_some_and(|n| st.metadata.plugin_of(n).is_some())
    {
        return Err(AppError::bad_request(NOT_SERIES_WORK));
    }
    let ns = known
        .parse(&provider)
        .filter(|n| *n == ANCHOR || st.metadata.serves(*n, MediaKind::Book))
        .ok_or_else(|| {
            let others = st.metadata.serving(MediaKind::Book);
            let mut served = vec![ANCHOR.as_str().to_owned()];
            for n in others.into_iter().map(Namespace::id_namespace) {
                if !served.iter().any(|s| s == n.as_str()) {
                    served.push(n.as_str().to_owned());
                }
            }
            bad(&format!(
                "provider must be one of the following values: {}",
                served.join(", ")
            ))
        })?;
    let external = b.required(b.str("externalId")?, "externalId", "must be a string")?;
    let id = match ns {
        ANCHOR => {
            work_id(&external).ok_or_else(|| bad("externalId must be an Open Library work id"))?
        }
        _ => known
            .normalize(ns, &external)
            .ok_or_else(|| bad(&format!("externalId is not a {provider} id")))?,
    };
    let (library, folder) = (b.id("libraryId")?.flatten(), b.id("folderId")?.flatten());
    let vis = visibility(&st.db, a).await?;
    if let Some(h) = held(&st.db, ns, &id, &[], None).await?
        && h.readable_in(&st.db, &vis).await?.is_some()
    {
        return Err(AppError::conflict(TAKEN));
    }
    let target = resolve_target(st, a, MediaKind::Book, library, folder).await?;

    let wants = match b.0.get("wants") {
        None => return Err(bad("wants must be an array")),
        Some(w) => parse_wants_profiled(w, MediaKind::Book).map_err(|m| bad(&m))?,
    };
    wants::check_profiles(&st.db, &wants).await?;
    let wants = Some(wants);
    let id = create_identified(
        st,
        &Creation {
            kind: MediaKind::Book,
            id: (ns, &id),
            target: &target,
            profiles: (None, None),
            user: Some(a.user.id).filter(|u| *u != 0),
            links: vec![],
            seasons: None,
            follow_new_seasons: None,
            wants: wants.as_deref(),
            prio: Priority::Interactive,
        },
    )
    .await?;
    search_added(st, id).await;
    let vis = visibility(&st.db, a).await?;
    let acq = crate::acquisition::journal::status(&st.db, id).await?;
    let mut media = hydrate::detail(&st.db, id, paths_visible(&a.perms), &acq)
        .await?
        .ok_or_else(|| crate::libraries::media_not_found(id))?;
    media["book"] = books::detail(&st.db, id, a.user.id, &vis, &acq).await?;
    Ok((StatusCode::CREATED, Json(media)))
}

/// What `create_book` makes: the anchor `work` in `target`, wished with `wants` (default: one per family),
/// added by `user`; `discovered` also writes the `discovered_works` ledger row with the media.
pub(crate) struct NewBook<'a> {
    pub target: &'a Target,
    pub user: Option<i32>,
    pub work: &'a str,
    pub prio: Priority,
    pub wants: Option<&'a [WantSpec]>,
    pub discovered: bool,
    /// Ids of the caller's own namespaces, linked with the media.
    pub links: &'a [(Namespace, String)],
}

/// Creates the book from its provider record; a failure after the row exists deletes it.
pub(crate) async fn create_book(st: &AppState, new: &NewBook<'_>) -> Result<i32, AppError> {
    let NewBook {
        target,
        user,
        work,
        prio,
        wants,
        discovered,
        links,
    } = *new;
    let lang = crate::metadata::library_language(st, target.id).await?;
    if !st.metadata.available(ANCHOR) {
        return Err(unavailable(
            "request",
            ANCHOR,
            &Upstream::new(None, "the work provider is unavailable"),
        ));
    }
    let Value::Object(record) = st
        .metadata
        .work(ANCHOR, MediaKind::Book, work, &lang, prio)
        .await
        .map_err(|e| meta_error(ANCHOR, e))?
    else {
        return Err(unavailable(
            "request",
            ANCHOR,
            &Upstream::new(None, "unexpected work record"),
        ));
    };
    let Some(title) = text(&record, "title") else {
        return Err(unavailable(
            "request",
            ANCHOR,
            &Upstream::new(None, "the work has no title"),
        ));
    };
    let year = record
        .get("year")
        .and_then(Value::as_i64)
        .filter(|y| (1..=9999).contains(y));
    let name = creation_folder(st, MediaKind::Book, &title, year).await?;

    let row = Row {
        kind: MediaKind::Book,
        title: &title,
        year: year.map(|y| y as i32),
        folder: &name,
        overview: None,
        provider: None,
        refreshed: false,
        monitored: true,
    };
    let (id, mut tx) = insert_row(st, &row, target, user, links, wants).await?;
    if discovered {
        sqlx::query(
            r#"INSERT INTO discovered_works (provider, value, "mediaId") VALUES ($1, $2, $3)
               ON CONFLICT DO NOTHING"#,
        )
        .bind(ANCHOR.as_str())
        .bind(work)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;

    let undo = async |e: AppError| {
        if let Err(d) = sqlx::query(r#"DELETE FROM discovered_works WHERE "mediaId" = $1"#)
            .bind(id)
            .execute(&st.db)
            .await
        {
            tracing::warn!("ledger row of book #{id} left behind: {d}");
        }
        discard(st, id, MediaKind::Book).await;
        e
    };
    let m = BookMatch {
        work: work.to_owned(),
        edition: vec![],
        confidence: 100,
    };
    if let Err(e) = attach(st, id, None, &m, prio).await {
        return Err(undo(meta_error(ANCHOR, e)).await);
    }
    match stored(&st.db, id, None).await {
        Ok(Some(m)) if m.work == work => {}
        Ok(_) => return Err(undo(AppError::conflict(TAKEN)).await),
        Err(e) => return Err(undo(e.into()).await),
    }
    announce(st, (id, MediaKind::Book, &title), target.id, (user, None)).await?;
    Ok(id)
}

/// A book from a provider id: an anchor work, an edition under the work its ISBN or ASIN names (else
/// unmatched), or a plugin work with no anchor id.
pub(crate) async fn create_book_from(st: &AppState, c: &Creation<'_>) -> Result<i32, AppError> {
    Ok(book_from(st, c, None).await?.0)
}

/// `create_book_from`, except that an edition whose anchor work a book already holds joins that book;
/// the flag tells whether the book is new. `readable` is what the caller may see.
pub(crate) async fn book_or_held(
    st: &AppState,
    c: &Creation<'_>,
    readable: &Visibility,
) -> Result<(i32, bool), AppError> {
    book_from(st, c, Some(readable)).await
}

async fn book_from(
    st: &AppState,
    c: &Creation<'_>,
    join: Option<&Visibility>,
) -> Result<(i32, bool), AppError> {
    let (ns, value) = c.id;
    if ns == ANCHOR {
        let work = work_id(value)
            .ok_or_else(|| AppError::bad_request("an Open Library work id is needed"))?;
        return Ok((create_book(st, &new_book(c, &work)).await?, true));
    }
    if !st.metadata.answers(ns) {
        return Err(AppError::bad_request("the provider is not available"));
    }
    if matches!(ns, Namespace::Core(_)) {
        return create_from_edition(st, c, join).await;
    }
    let lang = crate::metadata::library_language(st, c.target.id).await?;
    let record = st
        .metadata
        .work(ns, MediaKind::Book, value, &lang, c.prio)
        .await
        .map_err(|e| meta_error(ns, e))?;
    let lock = lock_work(st, ns, value).await?;
    // A copy in another library does not hold the work for this one.
    let scope: &[i32] = join.map_or(&[], |v| &v.libs);
    let mine: Option<i32> = sqlx::query_scalar(
        r#"SELECT m.id FROM media m JOIN media_external_ids e ON e."mediaId" = m.id
           WHERE e.kind = 'book' AND e.provider = $1 AND e.value = $2
             AND (m."libraryId" = $3 OR m."libraryId" = ANY($4))
           ORDER BY (m."libraryId" = $3) DESC, m.id LIMIT 1"#,
    )
    .bind(ns.as_str())
    .bind(value)
    .bind(c.target.id)
    .bind(scope)
    .fetch_optional(&st.db)
    .await?;
    if let Some(media) = mine {
        return match join {
            Some(_) => Ok((media, false)),
            None => Err(AppError::conflict(TAKEN)),
        };
    }
    let media = create_plugin_book(st, c, Some(&record), "", None).await?;
    lock.commit().await?;
    Ok((media, true))
}

/// What the creation core writes with a volume's book, in its transaction: its entry in the series
/// `collection` at `position`, the ledger row when `ledger`, and the link of the series child `request`.
pub(crate) struct Member<'a> {
    pub collection: i32,
    pub position: &'a str,
    pub ledger: bool,
    pub request: Option<i32>,
}

/// The one way a plugin work becomes a book, from its `snapshot` (`title` when it has none), else a record titled `title`.
pub(crate) async fn create_plugin_book(
    st: &AppState,
    c: &Creation<'_>,
    snapshot: Option<&Value>,
    title: &str,
    member: Option<Member<'_>>,
) -> Result<i32, AppError> {
    let (ns, value) = c.id;
    let record = match snapshot {
        Some(Value::Object(r)) => {
            let mut r = r.clone();
            if text(&r, "title").is_none() && !title.is_empty() {
                r.insert("title".to_owned(), Value::from(title));
            }
            r
        }
        Some(_) => {
            return Err(unavailable(
                "request",
                ns,
                &Upstream::new(None, "unexpected work record"),
            ));
        }
        None => serde_json::Map::from_iter([("title".to_owned(), Value::from(title))]),
    };
    let lang = crate::metadata::library_language(st, c.target.id).await?;
    let own = std::iter::once((ns, value.to_owned()))
        .chain(c.links.iter().cloned())
        .collect();
    let linked = isbns(&Value::Object(record.clone()), lang.iso1)
        .into_iter()
        .map(|i| (Namespace::ISBN, i))
        .collect();
    let edition = (family_of(&record), linked);
    Ok(insert_unanchored(st, c, &record, ns, own, edition, member)
        .await?
        .0)
}

/// Takes the advisory lock that serialises the creation of one provider work; it ends with the transaction.
pub(crate) async fn lock_work(
    st: &AppState,
    ns: Namespace,
    work: &str,
) -> Result<sqlx::Transaction<'static, sqlx::Postgres>, AppError> {
    let mut lock = st.db.begin().await?;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "SET LOCAL idle_in_transaction_session_timeout = '{LOCK_IDLE}'"
    )))
    .execute(&mut *lock)
    .await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
        .bind(format!("follows:work:{}:{work}", ns.as_str()))
        .execute(&mut *lock)
        .await?;
    Ok(lock)
}

/// The book of the series `collection` that holds `volume`, else a new one; the flag tells whether it is new.
/// `None` when a holder is hidden from `readable`, left untouched.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn create_volume(
    st: &AppState,
    collection: i32,
    ns: Namespace,
    volume: &Volume,
    library: i32,
    readable: &Visibility,
    wants: Option<&[WantSpec]>,
    user: Option<i32>,
    discovered: bool,
    request: Option<i32>,
) -> Result<Option<(i32, bool)>, AppError> {
    let lock = lock_work(st, ns, &volume.external_id).await?;
    let made = volume_in(
        st, collection, ns, volume, library, readable, wants, user, discovered, request,
    )
    .await;
    if made.is_ok() {
        lock.commit().await?;
    }
    made
}

/// The body of `create_volume`, under the work's lock.
#[allow(clippy::too_many_arguments)]
async fn volume_in(
    st: &AppState,
    collection: i32,
    ns: Namespace,
    volume: &Volume,
    library: i32,
    readable: &Visibility,
    wants: Option<&[WantSpec]>,
    user: Option<i32>,
    discovered: bool,
    request: Option<i32>,
) -> Result<Option<(i32, bool)>, AppError> {
    let lang = crate::metadata::library_language(st, library).await?;
    let record = match st
        .metadata
        .work(
            ns,
            MediaKind::Book,
            &volume.external_id,
            &lang,
            Priority::Background,
        )
        .await
    {
        Ok(r) => Some(r),
        Err(crate::metadata::MetaError::Upstream(e)) if !e.is_outage() => None,
        Err(e) => return Err(meta_error(ns, e)),
    };
    if let Some(h) = held_volume(&st.db, ns, volume, record.as_ref(), Some(collection)).await? {
        if h.readable_in(&st.db, readable).await?.is_none() {
            return Ok(None);
        }
        let mut c = st.db.acquire().await?;
        let link = match h.by {
            By::Id => true,
            By::Isbn => !sqlx::query_scalar::<_, bool>(
                r#"SELECT EXISTS (SELECT 1 FROM media_external_ids WHERE "mediaId" = $1 AND provider = $2)"#,
            )
            .bind(h.media)
            .bind(ns.as_str())
            .fetch_one(&mut *c)
            .await?,
            By::Position => false,
        };
        if link {
            external_ids::link(
                &mut c,
                &st.namespaces(),
                h.media,
                MediaKind::Book,
                ns,
                &volume.external_id,
            )
            .await?;
        }
        if !crate::media::field_sources::locked_fields(&mut *c, h.media)
            .await?
            .contains(&Field::Series)
        {
            enter_volume(&mut c, collection, h.media, &volume.position).await?;
        }
        return Ok(Some((h.media, false)));
    }
    if discovered {
        let seen: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM discovered_works WHERE provider = $1 AND value = $2)",
        )
        .bind(ns.as_str())
        .bind(&volume.external_id)
        .fetch_one(&st.db)
        .await?;
        if seen {
            return Err(AppError::conflict(TAKEN));
        }
    }
    let name: String = sqlx::query_scalar("SELECT name FROM collections WHERE id = $1")
        .bind(collection)
        .fetch_one(&st.db)
        .await?;
    let target = resolve_target_in(st, &[library], MediaKind::Book, Some(library), None).await?;
    let id = create_plugin_book(
        st,
        &Creation {
            kind: MediaKind::Book,
            id: (ns, &volume.external_id),
            target: &target,
            profiles: (None, None),
            user,
            links: vec![],
            seasons: None,
            follow_new_seasons: None,
            wants,
            prio: Priority::Background,
        },
        record.as_ref(),
        &format!("{name} {}", volume.position),
        Some(Member {
            collection,
            position: &volume.position,
            ledger: discovered,
            request,
        }),
    )
    .await?;
    Ok(Some((id, true)))
}

/// Puts the book in the series at the volume's position, leaving an entry it already has.
async fn enter_volume(
    c: &mut PgConnection,
    collection: i32,
    media: i32,
    label: &str,
) -> sqlx::Result<()> {
    let (number, label) = position(label);
    sqlx::query(
        r#"INSERT INTO collection_entries ("collectionId", "mediaId", position, "positionLabel")
           VALUES ($1, $2, $3::text::numeric, $4) ON CONFLICT ON CONSTRAINT "UQ_collection_entries" DO NOTHING"#,
    )
    .bind(collection)
    .bind(media)
    .bind(number)
    .bind(label)
    .execute(c)
    .await?;
    Ok(())
}

fn new_book<'a>(c: &'a Creation<'a>, work: &'a str) -> NewBook<'a> {
    NewBook {
        target: c.target,
        user: c.user,
        work,
        prio: c.prio,
        wants: c.wants,
        discovered: false,
        links: &c.links,
    }
}

fn meta_error(ns: Namespace, e: crate::metadata::MetaError) -> AppError {
    match e {
        crate::metadata::MetaError::Upstream(e) => fail(ns, &e, true),
        crate::metadata::MetaError::Db(e) => e.into(),
    }
}

/// An edition of a core provider (Google Books, BnF, ...): the book of the anchor work its ISBN or ASIN
/// names, else an unmatched book that settle identifies from the files; the edition keeps its ids.
async fn create_from_edition(
    st: &AppState,
    c: &Creation<'_>,
    join: Option<&Visibility>,
) -> Result<(i32, bool), AppError> {
    let (ns, value) = c.id;
    let known = st.namespaces();
    let pick = edition_id(&known, ns, value)
        .ok_or_else(|| AppError::bad_request(format!("{ns} names no book edition")))?;
    let lang = crate::metadata::library_language(st, c.target.id).await?;
    let mut ids = vec![(ns, pick)];
    let records = merge::edition_records(st, &ids, &lang, c.prio)
        .await
        .map_err(|e| meta_error(ns, e))?;
    let Some((from, record)) = records.iter().find(|(p, _)| *p == ns).or(records.first()) else {
        return Err(AppError::not_found(
            "the provider does not know this edition",
        ));
    };
    for id in discovered(&known, &records) {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    let hinted: Vec<_> = ids
        .iter()
        .filter(|(n, _)| *n == Namespace::ISBN || *n == Namespace::ASIN)
        .cloned()
        .collect();
    let family = family_of(record);
    let work = work_of(st, &hinted, &lang, c.prio).await.unwrap_or(None);
    let held = match (&work, join) {
        (Some(work), Some(_)) => external_ids::find(&st.db, MediaKind::Book, ANCHOR, work).await?,
        _ => None,
    };
    let (id, made) = match (&work, held) {
        (_, Some(held)) => (
            same_library(
                &st.db,
                held,
                c.target.id,
                join.unwrap_or(&Visibility::default()),
            )
            .await
            .map(|_| held)?,
            None,
        ),
        (Some(work), None) => (create_book(st, &new_book(c, work)).await?, None),
        (None, None) => {
            let (id, e) = insert_unanchored(
                st,
                c,
                record,
                *from,
                c.links.clone(),
                (family, ids.clone()),
                None,
            )
            .await?;
            (id, Some(e))
        }
    };
    let edition = match made {
        Some(e) => e,
        None => match add_edition(st, id, family, &ids).await {
            Ok(e) => e,
            Err(e) => {
                if held.is_none() {
                    let guard = st.ingest.media.lock(id).await;
                    if let Err(d) = super::remove::remove_media(st, &guard, id).await {
                        tracing::warn!(
                            "book #{id} left behind after a failed import: {}",
                            d.text()
                        );
                    }
                }
                return Err(e);
            }
        },
    };
    if let Some(work) = work {
        let m = BookMatch {
            work,
            edition: ids,
            confidence: 100,
        };
        if let Err(e) = attach(st, id, Some(edition), &m, c.prio).await {
            tracing::warn!("edition #{edition} of book #{id} not merged: {e:?}");
        }
    }
    Ok((id, held.is_none()))
}

/// An edition never lands on a book of another library: 400 when the caller can read that library, else 409.
async fn same_library(
    db: &sqlx::PgPool,
    media: i32,
    library: i32,
    readable: &Visibility,
) -> Result<(), AppError> {
    let held: Option<i32> = sqlx::query_scalar(r#"SELECT "libraryId" FROM media WHERE id = $1"#)
        .bind(media)
        .fetch_one(db)
        .await?;
    match held == Some(library) {
        true => Ok(()),
        false => Err(held_elsewhere(held, readable)),
    }
}

/// The edition an import makes before any file exists, holding the ids the provider gave.
async fn add_edition(
    st: &AppState,
    media: i32,
    family: Family,
    ids: &[(Namespace, String)],
) -> Result<i32, AppError> {
    let known = st.namespaces();
    let mut tx = st.db.begin().await?;
    let edition: i32 = sqlx::query_scalar(
        r#"INSERT INTO editions ("mediaId", family) VALUES ($1, $2) RETURNING id"#,
    )
    .bind(media)
    .bind(family.as_str())
    .fetch_one(&mut *tx)
    .await?;
    for (ns, value) in ids {
        external_ids::link_edition(&mut tx, &known, edition, media, *ns, value).await?;
    }
    tx.commit().await?;
    Ok(edition)
}

/// The family of a provider record: audio when it carries a duration or an audio format.
fn family_of(record: &serde_json::Map<String, Value>) -> Family {
    let audio = record
        .get("durationSeconds")
        .and_then(Value::as_i64)
        .is_some_and(|d| d > 0)
        || text(record, "format").is_some_and(|f| is_audio_format(&f));
    if audio { Family::Audio } else { Family::Text }
}

/// The book of a provider record with no anchor id and its edition, left unstamped for the drainer.
async fn insert_unanchored(
    st: &AppState,
    c: &Creation<'_>,
    record: &serde_json::Map<String, Value>,
    pref: Namespace,
    own: Vec<(Namespace, String)>,
    edition: (Family, Vec<(Namespace, String)>),
    member: Option<Member<'_>>,
) -> Result<(i32, i32), AppError> {
    let target = c.target;
    let title = text(record, "title").ok_or_else(|| {
        unavailable(
            "request",
            pref,
            &Upstream::new(None, "the work has no title"),
        )
    })?;
    let year = record
        .get("year")
        .and_then(Value::as_i64)
        .or_else(|| text(record, "releaseDate")?.get(..4)?.parse().ok())
        .filter(|y| (1..=9999).contains(y))
        .map(|y| y as i32);
    let name = creation_folder(st, MediaKind::Book, &title, year.map(i64::from)).await?;
    let overview = text(record, "overview");
    let row = Row {
        kind: MediaKind::Book,
        title: &title,
        year,
        folder: &name,
        overview: overview.as_deref(),
        provider: Some(pref),
        refreshed: false,
        monitored: true,
    };
    let (id, mut tx) = insert_row(st, &row, target, c.user, &own, c.wants).await?;
    sqlx::query(r#"INSERT INTO book_details ("mediaId") VALUES ($1) ON CONFLICT DO NOTHING"#)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    let authors = people(record, "authors");
    sqlx::query!("SELECT pg_advisory_xact_lock(hashtext('books:link'))")
        .execute(&mut *tx)
        .await?;
    super::orphans::hold(&mut tx).await?;
    replace_credits(&mut tx, id, None, "author", None, &authors).await?;
    let (family, ids) = edition;
    let known = st.namespaces();
    let edition: i32 = sqlx::query_scalar(
        r#"INSERT INTO editions ("mediaId", family) VALUES ($1, $2) RETURNING id"#,
    )
    .bind(id)
    .bind(family.as_str())
    .fetch_one(&mut *tx)
    .await?;
    for (ns, value) in &ids {
        external_ids::link_edition(&mut tx, &known, edition, id, *ns, value).await?;
    }
    if let Some(m) = member {
        enter_volume(&mut tx, m.collection, id, m.position).await?;
        // linked before the commit wakes the drain, so an unmonitoring finds the child
        if let Some(r) = m.request {
            crate::requests::link_if_unlinked(&mut *tx, r, id).await?;
        }
        if m.ledger {
            sqlx::query(
                r#"INSERT INTO discovered_works (provider, value, "mediaId") VALUES ($1, $2, $3)
                   ON CONFLICT DO NOTHING"#,
            )
            .bind(c.id.0.as_str())
            .bind(c.id.1)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    announce(
        st,
        (id, MediaKind::Book, &title),
        target.id,
        (c.user, Some(pref)),
    )
    .await?;
    crate::ingest::books::wake_drain(st);
    Ok((id, edition))
}

/// A book request approval: the work in the request's library with the requested editions wished; a work
/// already in the library gets the missing ones added to its wants. `readable` is the requester's library
/// scope: an existing work outside it is refused.
pub async fn import_book_for_request(
    st: &AppState,
    (ns, work): (Namespace, &str),
    wants: &[WantSpec],
    (library, folder): (Option<i32>, Option<i32>),
    (added_by, readable): (Option<i32>, &Visibility),
) -> Result<i32, AppError> {
    if let Some(id) = add_to_existing(st, (ns, work), wants, readable).await? {
        return Ok(id);
    }
    let all = super::all_library_ids(&st.db).await?;
    let target = super::resolve_target_in(st, &all, MediaKind::Book, library, folder).await?;
    let created = create_book_from(
        st,
        &Creation {
            kind: MediaKind::Book,
            id: (ns, work),
            target: &target,
            profiles: (None, None),
            user: added_by.filter(|u| *u != 0),
            links: vec![],
            seasons: None,
            follow_new_seasons: None,
            wants: Some(wants),
            prio: Priority::Interactive,
        },
    )
    .await;
    match created {
        // lost a race with another import of the work: it is there now
        Err(e) if e.status() == StatusCode::CONFLICT => {
            add_to_existing(st, (ns, work), wants, readable)
                .await?
                .ok_or(e)
        }
        r => r,
    }
}

/// The book holding the work, given the wants it lacks (`add_wants`); `None` when no book holds it.
async fn add_to_existing(
    st: &AppState,
    (ns, work): (Namespace, &str),
    wants: &[WantSpec],
    readable: &Visibility,
) -> Result<Option<i32>, AppError> {
    let Some(h) = held(&st.db, ns, work, &[], None).await? else {
        return Ok(None);
    };
    add_wants(st, h.media, wants, readable).await
}

/// Adds the wants book `id` lacks, under its row lock; the union stays within `MAX_WANTS`. A book in a library
/// outside `readable` is 403; `None` when the book is gone.
pub(crate) async fn add_wants(
    st: &AppState,
    id: i32,
    wants: &[WantSpec],
    readable: &Visibility,
) -> Result<Option<i32>, AppError> {
    let mut tx = st.db.begin().await?;
    let library: Option<Option<i32>> =
        sqlx::query_scalar(r#"SELECT "libraryId" FROM media WHERE id = $1 FOR UPDATE"#)
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(library) = library else {
        return Ok(None);
    };
    if !library.is_some_and(|l| readable.allows_library(l)) {
        return Err(AppError::forbidden(NOT_READABLE));
    }
    let held: Vec<(String, Option<String>)> =
        sqlx::query_as(r#"SELECT family, language FROM wants WHERE "mediaId" = $1"#)
            .bind(id)
            .fetch_all(&mut *tx)
            .await?;
    let missing: Vec<WantSpec> = wants
        .iter()
        .filter(|w| {
            !held
                .iter()
                .any(|(f, l)| *f == w.family.as_str() && *l == w.language)
        })
        .cloned()
        .collect();
    if held.len() + missing.len() > MAX_WANTS {
        return Err(AppError::bad_request(format!(
            "the book would hold more than {MAX_WANTS} wants"
        )));
    }
    if !missing.is_empty() {
        wants::add(&mut tx, id, &missing)
            .await
            .map_err(|e| wants::write_error(e, id))?;
    }
    tx.commit().await?;
    Ok(Some(id))
}
