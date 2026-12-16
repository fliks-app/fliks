use crate::{
    http::{AppError, auth::Authed},
    images::{ImageStore, paths::Target},
    libraries::{Visibility, paths_visible, visibility},
    media::{
        books,
        field_sources::{Owner, locked_names},
        hydrate,
        list::{fold, letter_filter},
    },
    metadata::{
        Credits, MetaError, Metadata, PersonDetails, Upstream, artist_details,
        books::{ANCHOR, author_works, routes::hit as book_hit},
        mark_existing,
        music::aliases::Moved,
        unavailable,
    },
    state::AppState,
};
use axum::http::StatusCode;
use fliks_domain::{
    external_id::Namespace,
    media::kind::MediaKind,
    metadata::{language::Resolved, limiter::Priority},
    persons::{Owned, link, needs_refresh, tsquery},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::HashSet;

/// The columns the refresh and the credits need; the JSON shape is read with `person_json`.
#[derive(Debug, Clone)]
pub struct Person {
    pub id: i32,
    pub provider: Option<String>,
    pub tmdb_id: Option<i32>,
    /// The MusicBrainz artist id, held beside (or instead of) a video id.
    pub musicbrainz: Option<String>,
    pub name: String,
    pub refreshed_ms: Option<i64>,
}

pub(super) fn not_found(id: i32) -> AppError {
    AppError::not_found(format!("Person #{id} not found"))
}

pub async fn find(db: &PgPool, id: i32) -> Result<Person, AppError> {
    sqlx::query!(
        r#"SELECT x.provider AS "provider?", x.value::int AS "tmdb_id?", p.name, p."metadataRefreshedAt" AS refreshed,
  (SELECT m.value FROM person_external_ids m WHERE m."personId" = p.id AND m.provider = 'musicbrainz') AS musicbrainz
FROM persons p LEFT JOIN person_ids x ON x."personId" = p.id WHERE p.id = $1"#,
        id
    )
    .fetch_optional(db)
    .await?
    .map(|r| Person {
        id,
        provider: r.provider,
        tmdb_id: r.tmdb_id,
        musicbrainz: r.musicbrainz,
        name: r.name,
        refreshed_ms: r.refreshed.map(|t| t.timestamp_millis()),
    })
    .ok_or_else(|| not_found(id))
}

/// `Person` as the API serialises it (`persons.md` header).
pub(super) async fn person_json(db: &PgPool, id: i32) -> Result<Value, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT jsonb_build_object('id', p.id, 'createdAt', iso_ms(p."createdAt"), 'updatedAt', iso_ms(p."updatedAt"),
    'provider', x.provider, 'tmdbId', x.value::int, 'name', p.name, 'avatarUrl', image_url(p."avatarUrl"), 'biography', p.biography,
    'birthday', p.birthday, 'deathday', p.deathday, 'placeOfBirth', p."placeOfBirth",
    'knownForDepartment', p."knownForDepartment", 'departments', p.departments,
    'metadataRefreshedAt', iso_ms(p."metadataRefreshedAt"),
    'externalIds', (SELECT COALESCE(jsonb_agg(jsonb_build_object('provider', e.provider, 'value', e.value) ORDER BY e.provider), '[]'::jsonb)
       FROM person_external_ids e WHERE e."personId" = p.id),
    'fieldSources', locked_sources(p."lockedFields")) AS "json!: Value"
FROM persons p LEFT JOIN person_ids x ON x."personId" = p.id WHERE p.id = $1"#,
        id
    )
    .fetch_one(db)
    .await
}

/// Rules 2-7: the persons credited on media `vis` shows, by name for a blank `q`, else best rank first;
/// `(limit, offset)` pages them, `letter` keeps one initial (`#` for any other) and `department` one department.
pub async fn search(
    db: &PgPool,
    q: &str,
    vis: &Visibility,
    (limit, offset): (i64, i64),
    letter: Option<&str>,
    department: Option<&str>,
) -> Result<Vec<Value>, sqlx::Error> {
    let tsq = if q.is_empty() {
        None
    } else {
        match tsquery(&fold(db, q).await?) {
            Some(t) => Some(t),
            None => return Ok(vec![]),
        }
    };
    let letter = letter.and_then(letter_filter);
    sqlx::query_scalar!(
        r#"SELECT jsonb_build_object('id', p.id, 'createdAt', iso_ms(p."createdAt"), 'updatedAt', iso_ms(p."updatedAt"),
    'provider', x.provider, 'tmdbId', x.value::int, 'name', p.name, 'avatarUrl', image_url(p."avatarUrl"), 'biography', p.biography,
    'birthday', p.birthday, 'deathday', p.deathday, 'placeOfBirth', p."placeOfBirth",
    'knownForDepartment', p."knownForDepartment", 'departments', p.departments,
    'metadataRefreshedAt', iso_ms(p."metadataRefreshedAt"),
    'externalIds', (SELECT COALESCE(jsonb_agg(jsonb_build_object('provider', e.provider, 'value', e.value) ORDER BY e.provider), '[]'::jsonb)
       FROM person_external_ids e WHERE e."personId" = p.id)) AS "json!: Value"
FROM persons p LEFT JOIN person_ids x ON x."personId" = p.id
WHERE ($1::text IS NULL OR p."searchVector" @@ to_tsquery('simple', $1))
  AND (EXISTS (SELECT 1 FROM media_credits mc JOIN media m ON m.id = mc."mediaId"
                WHERE mc."personId" = p.id AND media_visible(m."libraryId", m.type, m."ageRating", $2, $7, $8))
    OR EXISTS (SELECT 1 FROM item_credits ic JOIN items i ON i.id = ic."itemId" JOIN media m ON m.id = i."mediaId"
                WHERE ic."personId" = p.id AND media_visible(m."libraryId", m.type, m."ageRating", $2, $7, $8)))
  AND ($3::text IS NULL OR ($3 = '#' AND p.name !~ '^[A-Za-z]') OR ($3 <> '#' AND UPPER(LEFT(p.name, 1)) = $3))
  AND ($4::text IS NULL OR p.departments @> jsonb_build_array($4::text))
ORDER BY CASE WHEN $1::text IS NULL THEN 0 ELSE ts_rank(p."searchVector", to_tsquery('simple', $1)) END DESC,
  p.name ASC, p.id ASC
LIMIT $5 OFFSET $6"#,
        tsq,
        &vis.libs,
        letter,
        department,
        limit,
        offset,
        vis.max_age,
        vis.unrated
    )
    .fetch_all(db)
    .await
}

/// Rule 11: the stored provider (TMDB when its key is missing); a 404 asks the other one and pins the id row to it.
async fn call_provider<T, Fut>(
    md: &Metadata,
    db: &PgPool,
    p: &mut Person,
    call: impl Fn(Namespace) -> Fut,
) -> Result<(T, Namespace), (Namespace, Upstream)>
where
    Fut: std::future::Future<Output = Result<T, Upstream>>,
{
    let primary = md.named(p.provider.as_deref()).unwrap_or(Namespace::TMDB);
    let e = match call(primary).await {
        Ok(v) => return Ok((v, primary)),
        Err(e) => e,
    };
    let Some(other) = md.person_fallback(primary).filter(|_| e.is_not_found()) else {
        return Err((primary, e));
    };
    let v = call(other).await.map_err(|e| (other, e))?;
    tracing::info!("person {} is known to {}, pinning", p.id, other.as_str());
    // Another person may already hold that (provider, value): keep this one's provider.
    match sqlx::query!(
        r#"UPDATE person_external_ids SET provider = $2 WHERE "personId" = $1 AND provider = $3"#,
        p.id,
        other.as_str(),
        p.provider
    )
    .execute(db)
    .await
    {
        Ok(_) => p.provider = Some(other.as_str().to_owned()),
        Err(e) => tracing::warn!("person {} not pinned to {}: {e}", p.id, other.as_str()),
    }
    Ok((v, other))
}

/// The MusicBrainz artist `mbid` as its providers describe it.
pub async fn provider_artist(st: &AppState, mbid: &str) -> Result<PersonDetails, AppError> {
    let lang = st.metadata.lang.resolve(None).await?;
    let first = artist_provider(&st.metadata);
    artist_details(&st.metadata, &lang, mbid, Priority::Interactive)
        .await
        .map_err(|e| AppError::with_message(StatusCode::BAD_GATEWAY, meta_reason(first, e)))
}

/// The provider `artist_details` asks first, the one an artist failure is named after.
fn artist_provider(md: &Metadata) -> Namespace {
    md.person_providers(MediaKind::Album, Namespace::MUSICBRAINZ)
        .into_iter()
        .next()
        .unwrap_or(Namespace::MUSICBRAINZ)
}

fn into_upstream(e: MetaError) -> Upstream {
    match e {
        MetaError::Upstream(u) => u,
        MetaError::Db(e) => Upstream::new(None, e.to_string()),
    }
}

fn meta_reason(pr: Namespace, e: MetaError) -> String {
    format!("{}: {}", pr.as_str(), into_upstream(e))
}

async fn try_refresh(
    db: &PgPool,
    md: &Metadata,
    images: &ImageStore,
    lang: &Resolved,
    p: &mut Person,
    prio: Priority,
) -> Result<(), String> {
    let d = if let Some(ext) = p.tmdb_id.map(|id| id.to_string()) {
        let ext = &ext;
        call_provider(md, db, p, |pr| async move {
            md.person(pr, MediaKind::Movie, ext, lang, prio)
                .await
                .map_err(into_upstream)
        })
        .await
        .map_err(|(pr, e)| format!("{}: {e}", pr.as_str()))?
        .0
    } else if let Some(mbid) = &p.musicbrainz {
        artist_details(md, lang, mbid, prio)
            .await
            .map_err(|e| meta_reason(artist_provider(md), e))?
    } else {
        return Ok(());
    };
    // A folded person is gone: the details and the avatar belong to the survivor.
    if let (Some(asked), Some(now)) = (&p.musicbrainz, &d.canonical_id)
        && asked != now
    {
        let moved = crate::metadata::music::aliases::redirect_person(db, p.id, asked, now)
            .await
            .map_err(|e| e.to_string())?;
        tracing::info!("person {} merged upstream: {moved:?}", p.id);
        if let Moved::Folded(into) = moved {
            p.id = into;
        }
        if matches!(moved, Moved::Folded(_) | Moved::Renamed) {
            p.musicbrainz = Some(now.clone());
        }
    }
    let locked = locked_names(db, Owner::Person, p.id)
        .await
        .map_err(|e| e.to_string())?;
    let avatar = match d
        .avatar_url
        .as_deref()
        .filter(|u| !u.is_empty() && !locked.iter().any(|l| l == "avatarUrl"))
    {
        Some(url) => images.download_and_store(url, &Target::person(p.id)).await,
        None => None,
    };
    sqlx::query(
        r#"UPDATE persons SET name = CASE WHEN 'name' = ANY("lockedFields") THEN name ELSE COALESCE($2, name) END,
  "avatarUrl" = CASE WHEN 'avatarUrl' = ANY("lockedFields") THEN "avatarUrl" ELSE COALESCE($3, "avatarUrl") END,
  biography = CASE WHEN 'biography' = ANY("lockedFields") THEN biography ELSE COALESCE($4, biography) END, birthday = COALESCE($5::text::date, birthday),
  deathday = COALESCE($6::text::date, deathday), "placeOfBirth" = COALESCE($7, "placeOfBirth"),
  "knownForDepartment" = COALESCE($8, "knownForDepartment"), "sortName" = CASE WHEN 'sortName' = ANY("lockedFields") THEN "sortName" ELSE COALESCE($9, "sortName") END,
  disambiguation = COALESCE($10, disambiguation), "artistType" = COALESCE($11, "artistType"),
  "metadataRefreshedAt" = now()
WHERE id = $1"#,
    )
    .bind(p.id)
    .bind(&d.name)
    .bind(&avatar)
    .bind(&d.biography)
    .bind(&d.birthday)
    .bind(&d.deathday)
    .bind(&d.place_of_birth)
    .bind(&d.known_for_department)
    .bind(&d.sort_name)
    .bind(&d.disambiguation)
    .bind(&d.artist_type)
    .execute(db)
    .await
    .map_err(|e| e.to_string())?;
    store_external_ids(db, p.id, &d.external_ids).await?;
    Ok(())
}

/// Stores the ids other providers hold the person under. An id another person already holds, or one the
/// table refuses, is skipped (never a failed refresh); only a database outage is an error.
async fn store_external_ids(
    db: &PgPool,
    person: i32,
    ids: &[(String, String)],
) -> Result<(), String> {
    for (provider, value) in ids {
        let stored = sqlx::query(
            r#"INSERT INTO person_external_ids ("personId", provider, value)
               SELECT $1, $2, $3 WHERE NOT EXISTS (
                 SELECT 1 FROM person_external_ids WHERE provider = $2 AND value = $3 AND "personId" <> $1)
               ON CONFLICT ("personId", provider) DO UPDATE SET value = EXCLUDED.value"#,
        )
        .bind(person)
        .bind(provider)
        .bind(value)
        .execute(db)
        .await;
        match stored {
            Err(sqlx::Error::Database(e)) if e.is_unique_violation() || e.is_check_violation() => {
                tracing::warn!("person {person}: id {provider} skipped: {e}");
            }
            Err(e) => return Err(e.to_string()),
            Ok(_) => {}
        }
    }
    Ok(())
}

/// Rules 10-14: the `RefreshPerson` task; a person gone or not due is left as it is, and a failed
/// attempt counts as one so the persons behind it are not starved.
pub async fn refresh(st: &AppState, id: i32) -> Result<(), String> {
    let mut p = match find(&st.db, id).await {
        Ok(p) => p,
        Err(e) if e.status() == StatusCode::NOT_FOUND => return Ok(()),
        Err(e) => return Err(e.to_string()),
    };
    if !needs_refresh(p.refreshed_ms, chrono::Utc::now().timestamp_millis()) {
        return Ok(());
    }
    let lang = st
        .metadata
        .lang
        .resolve(None)
        .await
        .map_err(|e| e.to_string())?;
    let done = try_refresh(
        &st.db,
        &st.metadata,
        &st.images,
        &lang,
        &mut p,
        Priority::Background,
    )
    .await;
    if done.is_err()
        && let Err(e) =
            sqlx::query(r#"UPDATE persons SET "metadataRefreshedAt" = now() WHERE id = $1"#)
                .bind(id)
                .execute(&st.db)
                .await
    {
        tracing::warn!("person {id}: attempt not recorded: {e}");
    }
    done
}

/// The cast (or crew) rows of a person for media in libraries the caller can read.
async fn credit_rows(
    st: &AppState,
    a: &Authed,
    person: i32,
    person_json: &Value,
    crew: bool,
) -> Result<Vec<Value>, AppError> {
    let rows: Vec<(i32, Value)> = if crew {
        sqlx::query!(
            r#"SELECT mc."mediaId" AS media_id, jsonb_build_object('id', mc.id, 'createdAt', iso_ms(mc."createdAt"),
  'updatedAt', iso_ms(mc."updatedAt"), 'job', mc.job, 'department', mc.department) AS "json!: Value"
FROM media_credits mc WHERE mc."personId" = $1 AND mc.role = 'crew' ORDER BY mc.position ASC, mc.id ASC"#,
            person
        )
        .fetch_all(&st.db)
        .await?
        .into_iter()
        .map(|r| (r.media_id, r.json))
        .collect()
    } else {
        sqlx::query!(
            r#"SELECT mc."mediaId" AS media_id, jsonb_build_object('id', mc.id, 'createdAt', iso_ms(mc."createdAt"),
  'updatedAt', iso_ms(mc."updatedAt"), 'character', mc.character, 'order', mc.position) AS "json!: Value"
FROM media_credits mc WHERE mc."personId" = $1 AND mc.role = 'cast' ORDER BY mc.position ASC, mc.id ASC"#,
            person
        )
        .fetch_all(&st.db)
        .await?
        .into_iter()
        .map(|r| (r.media_id, r.json))
        .collect()
    };
    let wanted: Vec<i32> = rows
        .iter()
        .map(|r| r.0)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let vis = visibility(&st.db, a).await?;
    let readable = sqlx::query_scalar!(
        r#"SELECT id AS "id!" FROM media WHERE id = ANY($1) AND media_visible("libraryId", type, "ageRating", $2, $4, $5) AND type = ANY($3)"#,
        &wanted,
        &vis.libs,
        &a.kinds.names(),
        vis.max_age,
        vis.unrated
    )
    .fetch_all(&st.db)
    .await?;
    let media = hydrate::credit_media(&st.db, &readable, paths_visible(&a.perms)).await?;
    // A media can appear on several rows: serialise it once per row.
    let mut out = vec![];
    for (media_id, mut row) in rows {
        let Some(m) = media.get(&media_id) else {
            continue;
        };
        row["media"] = m.clone();
        row["person"] = person_json.clone();
        out.push(row);
    }
    Ok(out)
}

/// `GET /api/persons/:id`.
pub async fn detail(st: &AppState, a: &Authed, id: i32) -> Result<Value, AppError> {
    find(&st.db, id).await?;
    let person = person_json(&st.db, id).await?;
    let (cast, crew) = tokio::try_join!(
        credit_rows(st, a, id, &person, false),
        credit_rows(st, a, id, &person, true)
    )?;
    Ok(json!({"person": person, "cast": cast, "crew": crew}))
}

/// Rule 20: each credit gets the owned media of its `(type, id)` the caller can read, else `null`.
pub(crate) async fn link_credits(
    st: &AppState,
    a: &Authed,
    served: Namespace,
    credits: Credits,
) -> Result<(Vec<Value>, Vec<Value>), AppError> {
    let ids: Vec<i32> = credits
        .cast
        .iter()
        .chain(&credits.crew)
        .filter_map(|c| c.get("externalId").and_then(Value::as_i64))
        .filter(|n| *n != 0)
        .filter_map(|n| i32::try_from(n).ok())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let mut owned = vec![];
    if !ids.is_empty() {
        let vis = visibility(&st.db, a).await?;
        let wanted: Vec<String> = ids.iter().map(i32::to_string).collect();
        let rows: Vec<(i32, String, i32)> = sqlx::query!(
            r#"SELECT m.id AS "id!", m.type AS "kind!", e.value::int AS "ext!"
               FROM media_external_ids e JOIN media m ON m.id = e."mediaId"
               WHERE e.provider = $3 AND e.value = ANY($1) AND media_visible(m."libraryId", m.type, m."ageRating", $2, $5, $6)
                 AND m.type = ANY($4)
               ORDER BY m.id ASC"#,
            &wanted,
            &vis.libs,
            served.as_str(),
            &a.kinds.names(),
            vis.max_age,
            vis.unrated
        )
        .fetch_all(&st.db)
        .await?
        .into_iter()
        .map(|r| (r.id, r.kind, r.ext))
        .collect();
        owned = rows
            .into_iter()
            .map(|(id, kind, ext)| {
                Ok(Owned {
                    id,
                    kind: crate::db::kind(&kind)?,
                    external_id: i64::from(ext),
                })
            })
            .collect::<sqlx::Result<_>>()?;
    }
    let attach = |items: Vec<Value>| -> Vec<Value> {
        items
            .into_iter()
            .map(|mut c| {
                let ext = c
                    .get("externalId")
                    .and_then(Value::as_i64)
                    .unwrap_or_default();
                let kind = c
                    .get("mediaType")
                    .and_then(Value::as_str)
                    .and_then(MediaKind::parse);
                c["mediaId"] = kind
                    .and_then(|k| link(&owned, ext, k))
                    .map_or(Value::Null, Value::from);
                c
            })
            .collect()
    };
    Ok((attach(credits.cast), attach(credits.crew)))
}

/// `GET /api/persons/:id/provider-credits`.
pub async fn provider_credits(st: &AppState, a: &Authed, id: i32) -> Result<Value, AppError> {
    let mut p = find(&st.db, id).await?;
    let lang = st.metadata.lang.resolve(None).await?;
    let Some(ext) = p.tmdb_id.map(|id| id.to_string()) else {
        return Ok(json!({"provider": null, "cast": [], "crew": []}));
    };
    let md = &*st.metadata;
    let (ext, lang) = (&ext, &lang);
    let (credits, served) = call_provider(md, &st.db, &mut p, |pr| async move {
        md.of(pr)
            .person_credits(ext, lang, Priority::Interactive)
            .await
    })
    .await
    .map_err(|(pr, e)| {
        AppError::with_message(
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            format!("Metadata request failed on {}: {}", pr.as_str(), e.reason()),
        )
    })?;
    let (mut cast, mut crew) = link_credits(st, a, served, credits).await?;
    if a.age_limited() {
        // External rows carry no rating: only the owned, visible titles remain.
        for list in [&mut cast, &mut crew] {
            list.retain(|c| !c["mediaId"].is_null());
        }
    }
    Ok(json!({"provider": p.provider, "cast": cast, "crew": crew}))
}

/// `GET /api/persons/:id/bibliography` (`persons.md` rule 23).
pub async fn bibliography(st: &AppState, a: &Authed, id: i32) -> Result<Value, AppError> {
    let p = find(&st.db, id).await?;
    if !a.kinds.has(MediaKind::Book) {
        return Ok(json!([]));
    }
    let olid: Option<String> = sqlx::query_scalar(
        r#"SELECT value FROM person_external_ids WHERE "personId" = $1 AND provider = 'openlibrary'"#,
    )
    .bind(id)
    .fetch_optional(&st.db)
    .await?;
    let Some(olid) = olid.filter(|_| can_search_books(&st.metadata)) else {
        return Ok(json!([]));
    };
    Ok(Value::Array(author_hits(st, a, &p.name, &olid).await?))
}

fn can_search_books(md: &Metadata) -> bool {
    md.available(ANCHOR) && md.of(ANCHOR).has_search(MediaKind::Book)
}

/// The books of the author `olid` the anchor provider lists, marked held; a 503 when it cannot search.
pub(crate) async fn author_hits(
    st: &AppState,
    a: &Authed,
    name: &str,
    olid: &str,
) -> Result<Vec<Value>, AppError> {
    let md = &st.metadata;
    if !can_search_books(md) {
        return Err(unavailable(
            "search",
            ANCHOR,
            &Upstream::new(None, "provider not available"),
        ));
    }
    let lang = md.lang.resolve(None).await?;
    let works = author_works(st, &lang, name, Some(olid), Priority::Interactive)
        .await
        .map_err(|e| unavailable("search", ANCHOR, &e))?;
    let known = st.namespaces();
    let mut hits: Vec<Value> = works
        .into_iter()
        .filter_map(|r| book_hit(&known, ANCHOR, &Value::Object(r)))
        .collect();
    mark_existing(&st.db, a, MediaKind::Book, &mut hits).await?;
    Ok(hits)
}

/// `books-api.md` A9: the people credited in `role` (`author` or `narrator`) on readable books.
pub async fn people(
    db: &PgPool,
    role: &str,
    scope: &[i32],
    vis: &Visibility,
    tsq: Option<&str>,
    by_works: bool,
    paging: Option<(i64, i64)>,
) -> Result<Vec<Value>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT jsonb_build_object('id', p.id, 'name', p.name, 'sortName', p."sortName", 'avatarUrl', image_url(p."avatarUrl"),
  'workCount', COUNT(DISTINCT m.id)::int) AS "json!: Value"
FROM persons p JOIN media_credits mc ON mc."personId" = p.id JOIN media m ON m.id = mc."mediaId"
WHERE m.type = 'book' AND m."libraryId" = ANY($1) AND media_visible(m."libraryId", m.type, m."ageRating", $2, $8, $9) AND mc.role = $3
  AND (($3 = 'author' AND mc."editionId" IS NULL)
    OR ($3 = 'narrator' AND EXISTS (SELECT 1 FROM editions e
          WHERE e.id = mc."editionId")))
  AND ($4::text IS NULL OR p."searchVector" @@ to_tsquery('simple', $4))
GROUP BY p.id
ORDER BY CASE WHEN $5 THEN -COUNT(DISTINCT m.id) ELSE 0 END, COALESCE(p."sortName", p.name), p.id
LIMIT $6 OFFSET $7"#,
        scope,
        &vis.libs,
        role,
        tsq,
        by_works,
        paging.map(|p| p.0),
        paging.map(|p| p.1),
        vis.max_age,
        vis.unrated
    )
    .fetch_all(db)
    .await
}

/// `books-api.md` A9: the readable books of a person in `role`, by series and standalone.
pub async fn works(
    db: &PgPool,
    id: i32,
    role: &str,
    uid: i32,
    vis: &Visibility,
) -> Result<Value, AppError> {
    find(db, id).await?;
    let works = sqlx::query_scalar!(
        r#"SELECT m.id AS "id!" FROM media m
WHERE m.type = 'book' AND media_visible(m."libraryId", m.type, m."ageRating", $1, $4, $5) AND EXISTS (
  SELECT 1 FROM media_credits mc WHERE mc."mediaId" = m.id AND mc."personId" = $2 AND mc.role = $3
    AND (($3 = 'author' AND mc."editionId" IS NULL)
      OR ($3 = 'narrator' AND EXISTS (SELECT 1 FROM editions e
            WHERE e.id = mc."editionId"))))
ORDER BY m.title, m.id"#,
        &vis.libs,
        id,
        role,
        vis.max_age,
        vis.unrated
    )
    .fetch_all(db)
    .await?;
    let entries = sqlx::query!(
        r#"SELECT c.id AS "cid!", c.name AS "cname!", e."mediaId" AS "media_id!", e.position::float8 AS position,
  e."positionEnd"::float8 AS position_end, e."positionLabel" AS position_label
FROM collection_entries e JOIN collections c ON c.id = e."collectionId"
WHERE e."itemId" IS NULL AND e."mediaId" = ANY($1)
ORDER BY c.name, c.id, e.position NULLS LAST, e."mediaId""#,
        &works
    )
    .fetch_all(db)
    .await?;
    let media = books::summaries(db, &works, Some(uid), vis).await?;
    let num = crate::collections::service::num;
    let mut series: Vec<Value> = vec![];
    let mut last = None;
    for e in &entries {
        if last != Some(e.cid) {
            series.push(json!({"collection": {"id": e.cid, "name": e.cname}, "works": []}));
            last = Some(e.cid);
        }
        let Some(m) = media.get(&e.media_id) else {
            continue;
        };
        if let Some(w) = series.last_mut().and_then(|s| s["works"].as_array_mut()) {
            w.push(json!({
                "position": e.position.map(num), "positionEnd": e.position_end.map(num),
                "positionLabel": e.position_label, "media": m,
            }));
        }
    }
    let standalone: Vec<&Value> = works
        .iter()
        .filter(|w| !entries.iter().any(|e| e.media_id == **w))
        .filter_map(|w| media.get(w))
        .collect();
    Ok(json!({"series": series, "standalone": standalone}))
}

/// The artists (album or track credits) or composers of readable, owned music, with their counts.
pub async fn music_people(
    db: &PgPool,
    role: &str,
    scope: &[i32],
    vis: &Visibility,
    tsq: Option<&str>,
    by_works: bool,
    paging: Option<(i64, i64)>,
) -> Result<Vec<Value>, sqlx::Error> {
    sqlx::query_scalar(
        r#"WITH rel AS (
  SELECT c."personId" AS pid, m.id AS mid, NULL::int AS iid FROM media_credits c JOIN media m ON m.id = c."mediaId"
   WHERE $3 = 'artist' AND c.role = 'artist' AND c."editionId" IS NULL AND m.type = 'album'
     AND m."libraryId" = ANY($1) AND media_visible(m."libraryId", m.type, m."ageRating", $2, $8, $9)
     AND EXISTS (SELECT 1 FROM item_parts ip WHERE ip."mediaId" = m.id)
  UNION ALL
  SELECT c."personId", i."mediaId", i.id FROM item_credits c JOIN items i ON i.id = c."itemId"
   JOIN media m ON m.id = i."mediaId" JOIN editions e ON e.id = i."editionId"
   WHERE c.role = $3 AND m.type = 'album' AND m."libraryId" = ANY($1)
     AND media_visible(m."libraryId", m.type, m."ageRating", $2, $8, $9)
     AND EXISTS (SELECT 1 FROM item_parts ip WHERE ip."itemId" = i.id)
  UNION ALL
  SELECT c."personId", i."mediaId", i.id FROM media_credits c JOIN items i ON i."mediaId" = c."mediaId"
   JOIN media m ON m.id = i."mediaId" JOIN editions e ON e.id = i."editionId"
   WHERE $3 = 'artist' AND c.role = 'artist' AND c."editionId" IS NULL AND m.type = 'album'
     AND m."libraryId" = ANY($1) AND media_visible(m."libraryId", m.type, m."ageRating", $2, $8, $9)
     AND EXISTS (SELECT 1 FROM item_parts ip WHERE ip."itemId" = i.id)
     AND NOT EXISTS (SELECT 1 FROM item_credits t WHERE t."itemId" = i.id AND t.role = 'artist'))
SELECT jsonb_build_object('id', p.id, 'name', p.name, 'sortName', p."sortName", 'avatarUrl', image_url(p."avatarUrl"),
  'workCount', count(DISTINCT rel.mid)::int, 'albumCount', count(DISTINCT rel.mid)::int,
  'trackCount', count(DISTINCT rel.iid)::int)
FROM rel JOIN persons p ON p.id = rel.pid
WHERE ($4::text IS NULL OR p."searchVector" @@ to_tsquery('simple', $4))
GROUP BY p.id
ORDER BY CASE WHEN $5 THEN -count(DISTINCT rel.mid) ELSE 0 END, COALESCE(p."sortName", p.name), p.id
LIMIT $6 OFFSET $7"#,
    )
    .bind(scope)
    .bind(&vis.libs)
    .bind(role)
    .bind(tsq)
    .bind(by_works)
    .bind(paging.map(|p| p.0))
    .bind(paging.map(|p| p.1))
    .bind(vis.max_age)
    .bind(vis.unrated)
    .fetch_all(db)
    .await
}

/// `GET /api/persons/:id/discography`: the owned albums credited to the artist (`persons.md` rule 29).
/// Spliced into SQL (constants only). Per album: its tracks (`t.n`, `t.owned`, `t.missing`), joined next to `editions te`.
pub const ALBUM_TRACKS_LATERAL: &str = r#"CROSS JOIN LATERAL (SELECT count(*) AS n,
    count(*) FILTER (WHERE track_file(i.id) IS NOT NULL) AS owned,
    count(*) FILTER (WHERE i.monitored AND track_missing(i.id)) AS missing
  FROM items i JOIN editions e ON e.id = i."editionId" JOIN track_details td ON td."itemId" = i.id
  WHERE i."mediaId" = m.id AND td."orphanedAt" IS NULL) t"#;
/// The track count of an album: what it holds or what its edition lists, the larger.
pub const ALBUM_TRACK_COUNT: &str = r#"GREATEST(t.n, COALESCE(te."trackCount", 0))"#;

/// `(trackCount, ownedTrackCount)` of each album of `ids`, as the discography counts them.
pub async fn album_track_counts(
    db: &PgPool,
    ids: &[i32],
) -> Result<std::collections::HashMap<i32, (i64, i64)>, sqlx::Error> {
    let sql = format!(
        r#"SELECT m.id, ({ALBUM_TRACK_COUNT})::bigint, t.owned FROM media m
LEFT JOIN editions te ON te."mediaId" = m.id AND te.family = 'audio'
{ALBUM_TRACKS_LATERAL}
WHERE m.id = ANY($1) AND m.type = 'album'"#
    );
    let rows: Vec<(i32, i64, i64)> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(ids)
        .fetch_all(db)
        .await?;
    Ok(rows.into_iter().map(|(id, n, o)| (id, (n, o))).collect())
}

pub async fn discography(st: &AppState, a: &Authed, id: i32) -> Result<Value, AppError> {
    find(&st.db, id).await?;
    let vis = if a.kinds.has(MediaKind::Album) {
        visibility(&st.db, a).await?
    } else {
        Visibility::default()
    };
    let artist: Value = sqlx::query_scalar(
        r#"SELECT jsonb_build_object('id', p.id, 'name', p.name, 'sortName', p."sortName",
  'disambiguation', p.disambiguation, 'artistType', p."artistType", 'biography', p.biography,
  'imageUrl', p."avatarUrl", 'avatarUrl', p."avatarUrl",
  'externalIds', (SELECT COALESCE(jsonb_agg(jsonb_build_object('provider', e.provider, 'value', e.value) ORDER BY e.provider), '[]'::jsonb)
       FROM person_external_ids e WHERE e."personId" = p.id),
  'following', EXISTS (SELECT 1 FROM person_follows f WHERE f."userId" = $2 AND f."personId" = p.id
                        AND f.role = 'artist'))
FROM persons p WHERE p.id = $1"#,
    )
    .bind(id)
    .bind(a.user.id)
    .fetch_one(&st.db)
    .await?;
    let sql = format!(
        r#"SELECT jsonb_build_object('mediaId', m.id, 'externalId', x.value, 'title', m.title, 'year', m.year,
  'primaryType', ad."primaryType", 'secondaryTypes', COALESCE(to_jsonb(ad."secondaryTypes"), '[]'::jsonb),
  'releaseGroupId', ad."releaseGroupMbid", 'disambiguation', te.disambiguation,
  'posterUrl', m."posterUrl", 'owned', true, 'monitored', m.monitored,
  'monitoring', album_monitoring(m.id), 'releaseDate', album_first_release(m.id),
  'trackCount', {COUNT}, 'ownedTrackCount', t.owned,
  'missingMonitored', t.missing)
FROM media m
LEFT JOIN album_details ad ON ad."mediaId" = m.id
LEFT JOIN editions te ON te."mediaId" = m.id AND te.family = 'audio'
LEFT JOIN media_external_ids x ON x."mediaId" = m.id AND x.kind = 'album' AND x.provider = 'musicbrainz'
{TRACKS}
WHERE m.type = 'album' AND media_visible(m."libraryId", m.type, m."ageRating", $2, $3, $4)
  AND (EXISTS (SELECT 1 FROM media_credits c WHERE c."mediaId" = m.id AND c."personId" = $1
                AND c.role = 'artist' AND c."editionId" IS NULL) <> $5)
  AND (NOT $5 OR EXISTS (SELECT 1 FROM item_credits c JOIN items i ON i.id = c."itemId"
        WHERE i."mediaId" = m.id AND c."personId" = $1 AND c.role = 'artist'
          AND EXISTS (SELECT 1 FROM item_parts ip WHERE ip."itemId" = i.id)))
ORDER BY m.year DESC NULLS LAST, m.title, m.id"#,
        TRACKS = ALBUM_TRACKS_LATERAL,
        COUNT = ALBUM_TRACK_COUNT,
    );
    let album_rows = |appears: bool| {
        sqlx::query_scalar::<_, Value>(sqlx::AssertSqlSafe(sql.clone()))
            .bind(id)
            .bind(&vis.libs)
            .bind(vis.max_age)
            .bind(vis.unrated)
            .bind(appears)
            .fetch_all(&st.db)
    };
    let (owned, appears_on) = (album_rows(false).await?, album_rows(true).await?);
    let stats = stats(st, id, &vis).await?;
    let popular = popular(st, a, id, &vis).await?;
    Ok(
        json!({"artist": artist, "albums": owned, "partial": false, "popular": popular,
        "appearsOn": appears_on, "stats": stats}),
    )
}

/// The tracks the person is credited on (own credit, or the album's when it is an album artist).
pub fn push_artist_tracks(qb: &mut sqlx::QueryBuilder<sqlx::Postgres>, person: i32) {
    qb.push(r#"(EXISTS (SELECT 1 FROM item_credits c WHERE c."itemId" = i.id AND c.role = 'artist' AND c."personId" = "#)
        .push_bind(person)
        .push(r#") OR EXISTS (SELECT 1 FROM media_credits c WHERE c."mediaId" = m.id AND c.role = 'artist' AND c."editionId" IS NULL AND c."personId" = "#)
        .push_bind(person)
        .push("))");
}

async fn stats(st: &AppState, person: i32, vis: &Visibility) -> Result<Value, sqlx::Error> {
    let mut qb = sqlx::QueryBuilder::new(
        r#"SELECT count(*)::int, COALESCE(sum((f."streamInfo"->>'durationSeconds')::float8), 0)::float8
FROM items i JOIN media m ON m.id = i."mediaId" AND m.type = 'album'
JOIN track_details td ON td."itemId" = i.id
LEFT JOIN media_files f ON f.id = track_file(i.id)
WHERE td."orphanedAt" IS NULL AND EXISTS (SELECT 1 FROM item_parts ip WHERE ip."itemId" = i.id) AND "#,
    );
    vis.push_visible(&mut qb, r#"m."libraryId""#, "m.type", r#"m."ageRating""#);
    qb.push(" AND ");
    push_artist_tracks(&mut qb, person);
    let (n, secs): (i32, f64) = qb.build_query_as().fetch_one(&st.db).await?;
    Ok(json!({"trackCount": n, "durationSeconds": secs.round() as i64}))
}

/// The artist's owned tracks by stored popularity.
async fn popular(
    st: &AppState,
    a: &Authed,
    person: i32,
    vis: &Visibility,
) -> Result<Vec<Value>, AppError> {
    let owned: Vec<(String, i32)> = sqlx::query_as(
        r#"SELECT td."recordingMbid"::text, i.id FROM track_details td
           JOIN items i ON i.id = td."itemId" JOIN media m ON m.id = i."mediaId"
           JOIN editions e ON e.id = i."editionId"
           WHERE td.popularity IS NOT NULL AND td."recordingMbid" IS NOT NULL
             AND media_visible(m."libraryId", m.type, m."ageRating", $2, $3, $4)
             AND EXISTS (SELECT 1 FROM item_parts ip WHERE ip."itemId" = i.id)
             AND (EXISTS (SELECT 1 FROM item_credits c WHERE c."itemId" = i.id AND c.role = 'artist'
                           AND c."personId" = $1)
                  OR EXISTS (SELECT 1 FROM media_credits c WHERE c."mediaId" = m.id AND c.role = 'artist'
                              AND c."editionId" IS NULL AND c."personId" = $1))
           ORDER BY td.popularity DESC, i.id LIMIT 10"#,
    )
    .bind(person)
    .bind(&vis.libs)
    .bind(vis.max_age)
    .bind(vis.unrated)
    .fetch_all(&st.db)
    .await?;
    let items: Vec<i32> = owned.iter().map(|(_, i)| *i).collect();
    let rows = crate::media::music::track_rows(&st.db, Some(a.user.id), vis, &items).await?;
    Ok(owned
        .iter()
        .filter_map(|(recording, item)| {
            let t = rows.iter().find(|r| r["itemId"] == *item)?.clone();
            Some(json!({
                "recordingId": recording, "title": t["title"],
                "durationMs": t["durationSeconds"].as_f64().map(|s| (s * 1000.0).round() as i64),
                "listenCount": null, "albumExternalId": null, "albumTitle": t["albumTitle"],
                "coverUrl": t["posterUrl"], "track": t,
            }))
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn seed(pool: &PgPool) {
        crate::db::migrate(pool).await.unwrap();
        sqlx::raw_sql("INSERT INTO persons (id, name) VALUES (1, 'A'), (2, 'B')")
            .execute(pool)
            .await
            .unwrap();
    }

    fn ids(v: &[(&str, &str)]) -> Vec<(String, String)> {
        v.iter().map(|(p, v)| ((*p).into(), (*v).into())).collect()
    }

    #[sqlx::test(migrations = false)]
    async fn a_refused_id_skips_that_entry_only(pool: PgPool) {
        seed(&pool).await;
        let bad = ids(&[("tmdb", "not-a-number"), ("deezer", "27")]);
        store_external_ids(&pool, 1, &bad).await.unwrap();
        let held: Vec<(String,)> =
            sqlx::query_as(r#"SELECT provider FROM person_external_ids WHERE "personId" = 1"#)
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(held, [("deezer".to_owned(),)]);
    }

    #[sqlx::test(migrations = false)]
    async fn two_persons_racing_for_one_id_never_fail(pool: PgPool) {
        seed(&pool).await;
        for n in 0..30 {
            let one = ids(&[("deezer", &format!("{}", 100 + n))]);
            let (a, b) = tokio::join!(
                store_external_ids(&pool, 1, &one),
                store_external_ids(&pool, 2, &one)
            );
            assert_eq!((a, b), (Ok(()), Ok(())));
        }
        let (n,): (i64,) = sqlx::query_as(
            r#"SELECT count(*) FROM (SELECT provider, value FROM person_external_ids
               GROUP BY 1, 2 HAVING count(*) > 1) d"#,
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(n, 0);
    }
}
