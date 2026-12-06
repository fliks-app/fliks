//! The `FollowRefresh` job (`docs/spec/wants-follows.md` rules 9-14).
use crate::{
    http::{AppError, auth::Authed},
    libraries::{Visibility, metadata_profile, visibility},
    media::{
        service::{
            Creation,
            album_import::create_album_from,
            book_import::{NewBook, create_book, create_volume, lock_work},
            resolve_target_in,
        },
        wants,
    },
    metadata::books::{ANCHOR, author_works, series::series_volumes, text, work_id},
    state::AppState,
};
use axum::http::StatusCode;
use chrono::NaiveDate;
use fliks_domain::{
    acl::{Action, Subject},
    books::provider::Volume,
    external_id::Namespace,
    media::{
        kind::MediaKind,
        wants::{default_wants, is_new, parse_release_end, parse_wants},
    },
    metadata::limiter::Priority,
};
use serde_json::Value;
use sqlx::{FromRow, types::Json as Jsonb};

const BACKGROUND: Priority = Priority::Background;

pub(super) enum Source {
    /// An artist, by its MusicBrainz id.
    Artist {
        person: i32,
        mbid: String,
    },
    Author {
        person: i32,
        name: String,
        olid: Option<String>,
    },
    Series {
        collection: i32,
    },
}

/// A discovered work: its provider namespace and id, the volume when a series listed it, and whether it is new.
pub(super) struct Found {
    ns: Namespace,
    work: String,
    volume: Option<Volume>,
    new: bool,
}

pub(super) struct Job {
    user: i32,
    /// An `all` artist follow adds the back catalogue, not only what is new.
    all: bool,
    library: i32,
    /// The series request a member's watch is tied to.
    request: Option<i32>,
    since: NaiveDate,
    source: Source,
}

#[cfg(test)]
impl Found {
    pub(super) fn book(work: &str) -> Self {
        Self {
            ns: ANCHOR,
            work: work.into(),
            volume: None,
            new: true,
        }
    }
}

#[cfg(test)]
impl Job {
    pub(super) fn author(user: i32, person: i32, name: &str, since: NaiveDate) -> Self {
        Self {
            user,
            all: false,
            library: 1,
            request: None,
            since,
            source: Source::Author {
                person,
                name: name.into(),
                olid: None,
            },
        }
    }
}

#[derive(FromRow)]
struct AuthorRow {
    #[sqlx(rename = "userId")]
    user: i32,
    #[sqlx(rename = "libraryId")]
    library: i32,
    #[sqlx(rename = "personId")]
    person: i32,
    since: NaiveDate,
    name: String,
    olid: Option<String>,
    all: bool,
}

#[derive(FromRow)]
struct SeriesRow {
    #[sqlx(rename = "userId")]
    user: i32,
    #[sqlx(rename = "libraryId")]
    library: i32,
    #[sqlx(rename = "collectionId")]
    collection: i32,
    #[sqlx(rename = "requestId")]
    request: Option<i32>,
    since: NaiveDate,
}

/// The follows and watches of enabled users, an author only while they are credited or have an Open Library id.
async fn jobs(st: &AppState) -> sqlx::Result<Vec<Job>> {
    let authors: Vec<AuthorRow> = sqlx::query_as(
        r#"SELECT f."userId", f."libraryId", f."personId", f.since, p.name, x.value AS olid, f.scope = 'all' AS "all"
           FROM person_follows f
             JOIN users u ON u.id = f."userId" AND u.enabled
             JOIN persons p ON p.id = f."personId"
             LEFT JOIN person_external_ids x ON x."personId" = p.id AND x.provider = 'openlibrary'
           WHERE f."newReleases" AND f.role = 'author'
             AND (x.value IS NOT NULL
                  OR EXISTS (SELECT 1 FROM media_credits c WHERE c."personId" = p.id AND c.role = 'author'))
           ORDER BY f."userId", f."personId""#,
    )
    .fetch_all(&st.db)
    .await?;
    let artists: Vec<AuthorRow> = sqlx::query_as(
        r#"SELECT f."userId", f."libraryId", f."personId", f.since, p.name, x.value AS olid, f.scope = 'all' AS "all"
           FROM person_follows f
             JOIN users u ON u.id = f."userId" AND u.enabled
             JOIN persons p ON p.id = f."personId"
             JOIN person_external_ids x ON x."personId" = p.id AND x.provider = 'musicbrainz'
           WHERE f."newReleases" AND f.role = 'artist'
           ORDER BY f."userId", f."personId""#,
    )
    .fetch_all(&st.db)
    .await?;
    let series: Vec<SeriesRow> = sqlx::query_as(
        r#"SELECT w."userId", w."libraryId", w."collectionId", w."requestId", w.since
           FROM series_watches w
             JOIN users u ON u.id = w."userId" AND u.enabled
           ORDER BY w."userId", w."collectionId""#,
    )
    .fetch_all(&st.db)
    .await?;
    Ok(authors
        .into_iter()
        .map(|r| Job {
            user: r.user,
            all: false,
            library: r.library,
            request: None,
            since: r.since,
            source: Source::Author {
                person: r.person,
                name: r.name,
                olid: r.olid,
            },
        })
        .chain(artists.into_iter().filter_map(|r| {
            Some(Job {
                user: r.user,
                all: r.all,
                library: r.library,
                request: None,
                since: r.since,
                source: Source::Artist {
                    person: r.person,
                    mbid: r.olid?,
                },
            })
        }))
        .chain(series.into_iter().map(|r| Job {
            user: r.user,
            all: false,
            library: r.library,
            request: r.request,
            since: r.since,
            source: Source::Series {
                collection: r.collection,
            },
        }))
        .collect())
}

/// Whether the follower may still add books to `library`: enabled, library readable, then `media.create` or
/// a watch tied to a live series request of theirs. Answers what the follower may see when allowed.
async fn allowed(st: &AppState, job: &Job, library: i32) -> Result<Option<Visibility>, AppError> {
    let Some(a) = Authed::load(&st.db, job.user).await? else {
        return Ok(None);
    };
    let vis = visibility(&st.db, &a).await?;
    if !vis.allows_library(library) {
        return Ok(None);
    }
    if a.perms.can(Action::Create, &Subject::Media) {
        return Ok(Some(vis));
    }
    let Some(request) = job.request else {
        return Ok(None);
    };
    let live: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM requests WHERE id = $1 AND "userId" = $2
           AND status IN ('approved', 'processing', 'available'))"#,
    )
    .bind(request)
    .bind(job.user)
    .fetch_one(&st.db)
    .await?;
    Ok(live.then_some(vis))
}

async fn discover(
    st: &AppState,
    job: &Job,
    lang: &fliks_domain::metadata::language::Resolved,
) -> Result<Vec<Found>, String> {
    let hits = match &job.source {
        Source::Artist { mbid, .. } => return discover_albums(st, job, mbid, lang).await,
        Source::Series { collection } => {
            let lang = crate::metadata::library_language(st, job.library)
                .await
                .map_err(|e| e.text())?;
            let found = series_volumes(st, *collection, job.since, &lang, BACKGROUND)
                .await
                .map_err(|e| e.to_string())?;
            return Ok(found
                .into_iter()
                .map(|c| Found {
                    ns: c.ns,
                    work: c.volume.external_id.clone(),
                    volume: Some(c.volume),
                    new: c.new,
                })
                .collect());
        }
        Source::Author { name, olid, .. } => {
            author_works(st, lang, name, olid.as_deref(), BACKGROUND).await
        }
    }
    .map_err(|e| e.to_string())?;
    Ok(hits
        .iter()
        .filter_map(|r| {
            let work = work_id(&text(r, "externalId")?)?;
            let release = text(r, "releaseDate")
                .or_else(|| r.get("year")?.as_i64().map(|y| y.to_string()))
                .and_then(|d| parse_release_end(&d));
            Some(Found {
                ns: ANCHOR,
                work,
                volume: None,
                new: is_new(release, job.since),
            })
        })
        .collect())
}

/// The release groups of the artist the library's profile wants, with their release dates.
async fn discover_albums(
    st: &AppState,
    job: &Job,
    mbid: &str,
    lang: &fliks_domain::metadata::language::Resolved,
) -> Result<Vec<Found>, String> {
    let profile = metadata_profile(&st.db, job.library)
        .await
        .map_err(|e| e.to_string())?;
    let albums = st
        .metadata
        .albums(Namespace::MUSICBRAINZ, mbid, lang, BACKGROUND)
        .await
        .map_err(|e| format!("{e:?}"))?;
    let mut seen = std::collections::HashSet::new();
    Ok(albums
        .iter()
        .filter_map(|raw| {
            let a = fliks_domain::music::provider::album(raw).ok()?;
            let secondary: Vec<String> =
                a.secondary_types.iter().map(|t| (*t).to_owned()).collect();
            (profile.allows_group(a.primary_type, &secondary) && seen.insert(a.external_id.clone()))
                .then(|| {
                    let release = raw["firstReleaseDate"].as_str().and_then(parse_release_end);
                    Found {
                        ns: Namespace::MUSICBRAINZ,
                        work: a.external_id,
                        volume: None,
                        new: job.all || is_new(release, job.since),
                    }
                })
        })
        .collect())
}

/// Writes the repaired wants back to the follow, inside the creation's transaction.
/// Compare-and-set on the wants read: committed at once, so no row lock outlives it and a concurrent edit wins.
async fn store_wants(
    db: &sqlx::PgPool,
    source: &Source,
    user: i32,
    read: &Value,
    specs: &[fliks_domain::media::wants::WantSpec],
) -> sqlx::Result<()> {
    let wants = Jsonb(serde_json::json!(specs));
    match source {
        Source::Artist { person, .. } | Source::Author { person, .. } => {
            let role = if matches!(source, Source::Artist { .. }) {
                "artist"
            } else {
                "author"
            };
            sqlx::query(
                r#"UPDATE person_follows SET wants = $4 WHERE "userId" = $1 AND "personId" = $2 AND role = $3 AND wants = $5"#,
            )
            .bind(user)
            .bind(person)
            .bind(role)
            .bind(wants)
            .bind(Jsonb(read))
            .execute(db)
            .await?;
        }
        Source::Series { collection, .. } => {
            sqlx::query(r#"UPDATE series_watches SET wants = $3 WHERE "userId" = $1 AND "collectionId" = $2 AND wants = $4"#)
                .bind(user)
                .bind(collection)
                .bind(wants)
                .bind(Jsonb(read))
                .execute(db)
                .await?;
        }
    }
    Ok(())
}

/// Adds the work for the follow when nobody has; `Ok(false)` when it is known, the follow gone or off,
/// or the follower no longer allowed. Only an advisory lock is held across the creation, never a row lock.
pub(super) async fn add(st: &AppState, job: &Job, found: &Found) -> Result<bool, AppError> {
    let (work, ns) = (found.work.as_str(), found.ns);
    let lock = match job.source {
        Source::Series { .. } => None,
        _ => Some(lock_work(st, ns, work).await?),
    };
    let follow: Option<(i32, Jsonb<Value>)> = match &job.source {
        Source::Artist { person, .. } => {
            sqlx::query_as(
                r#"SELECT "libraryId", wants FROM person_follows
                   WHERE "userId" = $1 AND "personId" = $2 AND role = 'artist' AND "newReleases""#,
            )
            .bind(job.user)
            .bind(person)
            .fetch_optional(&st.db)
            .await?
        }
        Source::Author { person, .. } => {
            sqlx::query_as(
                r#"SELECT "libraryId", wants FROM person_follows
                   WHERE "userId" = $1 AND "personId" = $2 AND role = 'author' AND "newReleases""#,
            )
            .bind(job.user)
            .bind(person)
            .fetch_optional(&st.db)
            .await?
        }
        Source::Series { collection, .. } => {
            sqlx::query_as(
                r#"SELECT "libraryId", wants FROM series_watches
                   WHERE "userId" = $1 AND "collectionId" = $2"#,
            )
            .bind(job.user)
            .bind(collection)
            .fetch_optional(&st.db)
            .await?
        }
    };
    let Some((library, specs)) = follow else {
        return Ok(false);
    };
    let Some(vis) = allowed(st, job, library).await? else {
        return Ok(false);
    };
    let kind = kind_of(&job.source);
    let known: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM media_external_ids WHERE kind = $3 AND provider = $1 AND value = $2)
                OR EXISTS (SELECT 1 FROM media_external_id_aliases WHERE kind = $3 AND provider = $1 AND value = $2)
                OR EXISTS (SELECT 1 FROM discovered_works WHERE provider = $1 AND value = $2)
                OR EXISTS (SELECT 1 FROM album_details WHERE $3 = 'album' AND "releaseGroupMbid" = $4::uuid)"#,
    )
    .bind(ns.as_str())
    .bind(work)
    .bind(kind.as_str())
    .bind(fliks_domain::external_id::ExternalProvider::MusicBrainz.normalize(work))
    .fetch_one(&st.db)
    .await?;
    if known {
        return Ok(false);
    }
    let target = resolve_target_in(st, &[library], kind, Some(library), None).await?;
    let read = specs.0.clone();
    let mut specs = parse_wants(&specs.0, kind).unwrap_or_else(|e| {
        let follow = match &job.source {
            Source::Artist { person, .. } => format!("artist person {person}"),
            Source::Author { person, .. } => format!("author person {person}"),
            Source::Series { collection, .. } => format!("series collection {collection}"),
        };
        tracing::warn!(
            "follow of user {} ({follow}): corrupt wants, using the defaults: {e}",
            job.user
        );
        default_wants(kind)
    });
    if !wants::drop_unknown_profiles(&st.db, &mut specs)
        .await?
        .is_empty()
    {
        store_wants(&st.db, &job.source, job.user, &read, &specs).await?;
    }
    if kind == MediaKind::Album {
        add_album(st, job, &target, work, &specs).await?;
        if let Some(l) = lock {
            l.commit().await?;
        }
        return Ok(true);
    }
    if let (Source::Series { collection }, Some(volume)) = (&job.source, &found.volume) {
        let made = create_volume(
            st,
            *collection,
            ns,
            volume,
            library,
            &vis,
            Some(&specs),
            Some(job.user),
            true,
            None,
        )
        .await;
        return match made {
            Ok(Some((_, created))) => Ok(created),
            Ok(None) => Ok(false),
            Err(e) if e.status() == StatusCode::CONFLICT => Ok(false),
            Err(e) => Err(e),
        };
    }
    create_book(
        st,
        &NewBook {
            target: &target,
            user: Some(job.user),
            work,
            prio: BACKGROUND,
            wants: Some(&specs),
            discovered: true,
            links: &[],
        },
    )
    .await?;
    if let Some(l) = lock {
        l.commit().await?;
    }
    Ok(true)
}

/// The kind a follow adds and the namespace its titles are known by.
fn kind_of(s: &Source) -> MediaKind {
    match s {
        Source::Artist { .. } => MediaKind::Album,
        _ => MediaKind::Book,
    }
}

/// Creates the release group's picked release as a monitored album and remembers it was discovered.
async fn add_album(
    st: &AppState,
    job: &Job,
    target_library: &crate::media::service::Target,
    work: &str,
    specs: &[fliks_domain::media::wants::WantSpec],
) -> Result<(), AppError> {
    let id = create_album_from(
        st,
        &Creation {
            kind: MediaKind::Album,
            id: (Namespace::MUSICBRAINZ, work),
            target: target_library,
            profiles: (None, None),
            user: Some(job.user),
            links: vec![],
            seasons: None,
            follow_new_seasons: None,
            wants: Some(specs),
            prio: BACKGROUND,
        },
    )
    .await?;
    sqlx::query(
        r#"INSERT INTO discovered_works (provider, value, "mediaId") VALUES ('musicbrainz', $1, $2)
           ON CONFLICT DO NOTHING"#,
    )
    .bind(work)
    .bind(id)
    .execute(&st.db)
    .await?;
    crate::media::service::search_added(st, id).await;
    Ok(())
}

async fn stamp(st: &AppState, job: &Job, failed: i32) -> sqlx::Result<()> {
    match &job.source {
        Source::Artist { person, .. } => {
            sqlx::query(
                r#"UPDATE person_follows SET "refreshedAt" = now(), "failedAdds" = $3
                   WHERE "userId" = $1 AND "personId" = $2 AND role = 'artist'"#,
            )
            .bind(job.user)
            .bind(person)
            .bind(failed)
            .execute(&st.db)
            .await
        }
        Source::Author { person, .. } => {
            sqlx::query(
                r#"UPDATE person_follows SET "refreshedAt" = now(), "failedAdds" = $3
                   WHERE "userId" = $1 AND "personId" = $2 AND role = 'author'"#,
            )
            .bind(job.user)
            .bind(person)
            .bind(failed)
            .execute(&st.db)
            .await
        }
        Source::Series { collection, .. } => {
            sqlx::query(
                r#"UPDATE series_watches SET "refreshedAt" = now(), "failedAdds" = $3
                   WHERE "userId" = $1 AND "collectionId" = $2"#,
            )
            .bind(job.user)
            .bind(collection)
            .bind(failed)
            .execute(&st.db)
            .await
        }
    }
    .map(drop)
}

/// Runs every follow and watch once; a failing one is logged and the rest go on.
pub async fn run(st: &AppState) -> Result<(), String> {
    let jobs = jobs(st).await.map_err(|e| e.to_string())?;
    run_jobs(st, &jobs).await
}

/// Runs the artist follow of `user` on `person` once, as the job does.
pub async fn run_artist(st: &AppState, user: i32, person_id: i32) -> Result<(), String> {
    let jobs: Vec<Job> = jobs(st)
        .await
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|j| {
            j.user == user
                && matches!(j.source, Source::Artist { person, .. } if person == person_id)
        })
        .collect();
    run_jobs(st, &jobs).await
}

async fn run_jobs(st: &AppState, jobs: &[Job]) -> Result<(), String> {
    if jobs.is_empty() {
        return Ok(());
    }
    let lang = st
        .metadata
        .lang
        .resolve(None)
        .await
        .map_err(|e| e.to_string())?;
    let (mut added, mut failed, mut ran) = (0, 0, 0);
    for job in jobs {
        match allowed(st, job, job.library).await {
            Ok(Some(_)) => {}
            Ok(None) => continue,
            Err(e) => {
                tracing::warn!(
                    "FollowRefresh: cannot check user #{}: {}",
                    job.user,
                    e.text()
                );
                continue;
            }
        }
        ran += 1;
        let source_ns = match job.source {
            Source::Artist { .. } => Some(Namespace::MUSICBRAINZ),
            Source::Author { .. } => Some(ANCHOR),
            Source::Series { .. } => None,
        };
        if source_ns.is_some_and(|ns| !st.metadata.available(ns)) {
            failed += 1;
            continue;
        }
        let hits = match discover(st, job, &lang).await {
            Ok(h) => h,
            Err(e) => {
                tracing::warn!("FollowRefresh: discovery failed: {e}");
                failed += 1;
                continue;
            }
        };
        let mut failed_adds = 0;
        for found in hits.iter().filter(|f| f.new) {
            let work = &found.work;
            match add(st, job, found).await {
                Ok(true) => {
                    added += 1;
                    tracing::info!("FollowRefresh: added {work} for user #{}", job.user);
                }
                Ok(false) => {}
                Err(e) => {
                    failed_adds += 1;
                    tracing::warn!("FollowRefresh: {work} not added: {}", e.text());
                }
            }
        }
        if let Err(e) = stamp(st, job, failed_adds).await {
            tracing::warn!("FollowRefresh: cannot stamp a follow: {e}");
        }
    }
    tracing::info!("FollowRefresh: {added} title(s) added, {failed} failed of {ran} follow(s)");
    if ran > 0 && failed == ran {
        return Err("every follow failed".into());
    }
    Ok(())
}

#[cfg(test)]
mod artist_tests {
    use super::*;
    use crate::metadata::music::tests::{ARTIST, GROUP, MusicFake, RELEASE};
    use crate::sync::MutexExt;
    use serde_json::json;
    use sqlx::PgPool;
    use std::sync::Arc;

    const SINGLE: &str = "6c1e4f20-b4a2-4a53-9d0e-5a1c1f7a2b01";

    fn fake() -> Arc<MusicFake> {
        let f = Arc::new(MusicFake::default());
        *f.albums.lock_clean() = vec![
            json!({"externalId": GROUP, "title": "Alpha", "primaryType": "album", "firstReleaseDate": "1999-05-01"}),
            json!({"externalId": SINGLE, "title": "Beta", "primaryType": "single", "firstReleaseDate": "2001"}),
        ];
        f.works.lock_clean().insert(
            GROUP.into(),
            json!({"externalId": GROUP, "title": "Alpha", "primaryType": "album", "year": 1999,
                   "firstReleaseDate": "1999-05-01", "mediaType": "album",
                   "artists": [{"name": "Ana", "id": ARTIST}]}),
        );
        f.children.lock_clean().insert(
            GROUP.into(),
            vec![json!({"externalId": RELEASE, "title": "Alpha", "country": "FR", "status": "official", "trackCount": 2})],
        );
        f.editions.lock_clean().insert(
            RELEASE.into(),
            json!({"externalId": RELEASE, "title": "Alpha", "country": "FR", "status": "official", "media": "cd",
                   "trackCount": 2, "tracks": [
                {"title": "One", "discNumber": 1, "position": 1, "number": 1, "durationMs": 100000,
                 "recordingId": "11111111-1111-4111-8111-111111111111"},
                {"title": "Two", "discNumber": 1, "position": 2, "number": 2, "durationMs": 100000,
                 "recordingId": "11111111-1111-4111-8111-111111111112"}]}),
        );
        f
    }

    #[sqlx::test(migrations = false)]
    async fn an_artist_follow_adds_the_new_albums_its_profile_wants_once(db: PgPool) {
        crate::db::migrate(&db).await.unwrap();
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            r#"INSERT INTO users (id, username, "isAdmin") VALUES (1, 'admin', true);
               INSERT INTO libraries (id, name, "mediaTypes") VALUES (1, 'Music', '["album"]');
               INSERT INTO library_folders ("libraryId", path) VALUES (1, '/m');
               INSERT INTO persons (id, name) VALUES (1, 'Ana');
               INSERT INTO person_external_ids ("personId", provider, value) VALUES (1, 'musicbrainz', '{ARTIST}');
               INSERT INTO person_follows ("userId", "personId", role, "newReleases", "libraryId", wants, since)
                 VALUES (1, 1, 'artist', true, 1, '[{{"family": "audio"}}]', '1990-01-01')"#
        )))
        .execute(&db)
        .await
        .unwrap();
        let st = AppState::new(
            db.clone(),
            crate::config::Config::from_lookup(|_| None),
            "0123456789abcdef0123456789abcdef",
        );
        st.metadata.add_plugin(fake());
        run(&st).await.unwrap();
        let albums: Vec<(String, bool)> =
            sqlx::query_as("SELECT title, monitored FROM media WHERE type = 'album'")
                .fetch_all(&db)
                .await
                .unwrap();
        assert_eq!(
            albums,
            [("Alpha".to_owned(), true)],
            "the single is not wanted by the default profile"
        );
        let ledger: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM discovered_works WHERE provider = 'musicbrainz'",
        )
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(ledger, 1);
        let wanted: i64 = sqlx::query_scalar(
            r#"SELECT count(*) FROM items i JOIN track_details td ON td."itemId" = i.id WHERE i.monitored"#,
        )
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(wanted, 2, "the release's tracks are wanted");
        let stamped: Option<i32> = sqlx::query_scalar(
            r#"SELECT "failedAdds" FROM person_follows WHERE "refreshedAt" IS NOT NULL"#,
        )
        .fetch_optional(&db)
        .await
        .unwrap();
        assert_eq!(stamped, Some(0));
        run(&st).await.unwrap();
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM media WHERE type = 'album'")
                .fetch_one(&db)
                .await
                .unwrap(),
            1,
            "a known album is not added again"
        );
    }

    #[sqlx::test(migrations = false)]
    async fn an_all_scope_follow_adds_the_back_catalogue(db: PgPool) {
        crate::db::migrate(&db).await.unwrap();
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            r#"INSERT INTO users (id, username, "isAdmin") VALUES (1, 'admin', true);
               INSERT INTO libraries (id, name, "mediaTypes") VALUES (1, 'Music', '["album"]');
               INSERT INTO library_folders ("libraryId", path) VALUES (1, '/m');
               INSERT INTO persons (id, name) VALUES (1, 'Ana');
               INSERT INTO person_external_ids ("personId", provider, value) VALUES (1, 'musicbrainz', '{ARTIST}');
               INSERT INTO person_follows ("userId", "personId", role, "newReleases", "libraryId", wants, since, scope)
                 VALUES (1, 1, 'artist', true, 1, '[{{"family": "audio"}}]', '2100-01-01', 'new')"#
        )))
        .execute(&db)
        .await
        .unwrap();
        let st = AppState::new(
            db.clone(),
            crate::config::Config::from_lookup(|_| None),
            "0123456789abcdef0123456789abcdef",
        );
        st.metadata.add_plugin(fake());
        let count = || async {
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM media WHERE type = 'album'")
                .fetch_one(&db)
                .await
                .unwrap()
        };
        run_artist(&st, 1, 1).await.unwrap();
        assert_eq!(count().await, 0, "nothing is new after a future since");
        sqlx::query("UPDATE person_follows SET scope = 'all'")
            .execute(&db)
            .await
            .unwrap();
        run_artist(&st, 1, 1).await.unwrap();
        assert_eq!(count().await, 1, "the back catalogue the profile wants");
        let date: Option<chrono::NaiveDate> =
            sqlx::query_scalar("SELECT album_first_release(id) FROM media WHERE type = 'album'")
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!(date, NaiveDate::from_ymd_opt(1999, 5, 1));
    }
}
