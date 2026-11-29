//! The ids a media has in outside systems (`docs/spec/external-ids.md`).
use crate::events::ExternalId;
use fliks_domain::{
    external_id::{ExternalProvider, Namespace, Namespaces},
    media::kind::MediaKind,
};
use sqlx::{Connection, PgConnection, PgExecutor};

/// Provider names as the queries bind them.
pub const TMDB: &str = ExternalProvider::Tmdb.as_str();
pub const TVDB: &str = ExternalProvider::Tvdb.as_str();
pub const IMDB: &str = ExternalProvider::Imdb.as_str();

/// A `preferredProvider` value: a namespace a provider serves, so not `imdb`, `isbn`, `asin`, `isrc`, `spotify`, `deezer` or `file`.
pub fn preferred(known: &Namespaces, name: &str) -> Option<Namespace> {
    known.parse(name).filter(|n| {
        !matches!(
            n.core(),
            Some(
                ExternalProvider::Imdb
                    | ExternalProvider::Isbn
                    | ExternalProvider::Asin
                    | ExternalProvider::Isrc
                    | ExternalProvider::Spotify
                    | ExternalProvider::Deezer
                    | ExternalProvider::File
            )
        )
    })
}

/// The join giving a query the `ids.tmdb`, `ids.tvdb` and `ids.imdb` of media `alias`, for queries
/// built at run time (the checked ones inline the same text with bound provider names).
pub fn ids_join(alias: &str) -> String {
    format!(
        r#"LEFT JOIN LATERAL (SELECT max(value) FILTER (WHERE provider = '{TMDB}')::int AS tmdb,
             max(value) FILTER (WHERE provider = '{TVDB}')::int AS tvdb,
             max(value) FILTER (WHERE provider = '{IMDB}') AS imdb
           FROM media_external_ids WHERE "mediaId" = {alias}.id) ids ON true"#
    )
}

/// The media of `kind` holding `value` for `provider`, as its id first, else as the alias of a merged id
/// (`music.md` rule 15); the lowest id when the provider is not unique.
pub async fn find(
    db: impl PgExecutor<'_>,
    kind: MediaKind,
    provider: Namespace,
    value: &str,
) -> sqlx::Result<Option<i32>> {
    sqlx::query_scalar(
        r#"SELECT "mediaId" FROM (
             SELECT "mediaId", 0 AS alias FROM media_external_ids WHERE kind = $1 AND provider = $2 AND value = $3
             UNION ALL
             SELECT "mediaId", 1 FROM media_external_id_aliases WHERE kind = $1 AND provider = $2 AND value = $3
           ) x ORDER BY alias, "mediaId" LIMIT 1"#,
    )
    .bind(kind.as_str())
    .bind(provider.as_str())
    .bind(value)
    .fetch_optional(db)
    .await
}

/// Every media of `kind` visible to `vis` holding `value` for `provider`, as its id or as the alias of a merged id.
pub async fn all_in_libraries(
    db: impl PgExecutor<'_>,
    kind: MediaKind,
    provider: Namespace,
    value: &str,
    vis: &crate::libraries::Visibility,
) -> sqlx::Result<Vec<i32>> {
    sqlx::query_scalar(
        r#"SELECT m.id FROM media m
           WHERE media_visible(m."libraryId", m.type, m."ageRating", $4, $5, $6) AND m.id IN (
             SELECT "mediaId" FROM media_external_ids WHERE kind = $1 AND provider = $2 AND value = $3
             UNION SELECT "mediaId" FROM media_external_id_aliases WHERE kind = $1 AND provider = $2 AND value = $3)
           ORDER BY m.id"#,
    )
    .bind(kind.as_str())
    .bind(provider.as_str())
    .bind(value)
    .bind(&vis.libs)
    .bind(vis.max_age)
    .bind(vis.unrated)
    .fetch_all(db)
    .await
}

/// The media of `kind` holding `value` when exactly one does: an id held twice (non-unique namespaces)
/// names no single title.
pub async fn holder(
    db: impl PgExecutor<'_>,
    kind: MediaKind,
    provider: Namespace,
    value: &str,
) -> sqlx::Result<Option<i32>> {
    let held: Vec<i32> = sqlx::query_scalar(
        r#"SELECT "mediaId" FROM (
             SELECT "mediaId" FROM media_external_ids WHERE kind = $1 AND provider = $2 AND value = $3
             UNION SELECT "mediaId" FROM media_external_id_aliases WHERE kind = $1 AND provider = $2 AND value = $3
           ) x ORDER BY "mediaId" LIMIT 2"#,
    )
    .bind(kind.as_str())
    .bind(provider.as_str())
    .bind(value)
    .fetch_all(db)
    .await?;
    Ok(match held.as_slice() {
        [id] => Some(*id),
        _ => None,
    })
}

/// `find` among the media of `library` (a non-unique id can sit in several libraries).
pub async fn find_in_library(
    db: impl PgExecutor<'_>,
    kind: MediaKind,
    provider: Namespace,
    value: &str,
    library: i32,
) -> sqlx::Result<Option<i32>> {
    sqlx::query_scalar(
        r#"SELECT e."mediaId" FROM media_external_ids e JOIN media m ON m.id = e."mediaId"
           WHERE e.kind = $1 AND e.provider = $2 AND e.value = $3 AND m."libraryId" = $4
           ORDER BY e."mediaId" LIMIT 1"#,
    )
    .bind(kind.as_str())
    .bind(provider.as_str())
    .bind(value)
    .bind(library)
    .fetch_optional(db)
    .await
}

/// Whether the media holds an id of a plugin namespace.
pub async fn has_plugin_id(db: impl PgExecutor<'_>, media_id: i32) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM media_external_ids WHERE "mediaId" = $1 AND provider LIKE '%:%')"#,
    )
    .bind(media_id)
    .fetch_one(db)
    .await
}

/// Whether the media holds any id.
pub async fn any(db: impl PgExecutor<'_>, media_id: i32) -> sqlx::Result<bool> {
    sqlx::query_scalar(r#"SELECT EXISTS (SELECT 1 FROM media_external_ids WHERE "mediaId" = $1)"#)
        .bind(media_id)
        .fetch_one(db)
        .await
}

/// Every id the media holds, by provider, as the domain events name them.
pub async fn refs(db: impl PgExecutor<'_>, media_id: i32) -> sqlx::Result<Vec<ExternalId>> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        r#"SELECT provider, value FROM media_external_ids WHERE "mediaId" = $1 ORDER BY provider"#,
    )
    .bind(media_id)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(provider, value)| ExternalId { provider, value })
        .collect())
}

/// `find` for an integer id.
pub async fn find_numeric(
    db: impl PgExecutor<'_>,
    kind: MediaKind,
    provider: Namespace,
    id: i32,
) -> sqlx::Result<Option<i32>> {
    find(db, kind, provider, &id.to_string()).await
}

/// What a write of one id came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    Linked,
    /// A unique provider's id is held by another media of the kind: nothing was written.
    Taken,
    /// The media does not exist (any more): the foreign key refused the row.
    Gone,
}

fn db_code(e: &sqlx::Error) -> Option<String> {
    e.as_database_error()
        .and_then(|d| d.code())
        .map(|c| c.into_owned())
}

/// Sets the media's id for `provider`. A value that is not an id of the provider is not stored.
/// The write runs under a savepoint: a `Taken` or `Gone` lost to a race leaves the caller's transaction usable.
pub async fn link(
    c: &mut PgConnection,
    known: &Namespaces,
    media_id: i32,
    kind: MediaKind,
    provider: Namespace,
    value: &str,
) -> sqlx::Result<Link> {
    let Some(value) = known.normalize(provider, value) else {
        return Ok(Link::Linked);
    };
    // `CK_media_external_ids_openlibrary` takes work ids only
    if provider == Namespace::OPENLIBRARY && !value.ends_with('W') {
        return Ok(Link::Linked);
    }
    let mut sp = c.begin().await?;
    // The key share holds `delete_data` (which locks the rows first) off until this commits.
    let done = sqlx::query_scalar!(
        r#"WITH declared AS (SELECT 1 FROM provider_namespaces WHERE name = $3 FOR KEY SHARE),
           ns AS (SELECT $3::text NOT LIKE '%:%' OR EXISTS (SELECT 1 FROM declared) AS live),
           ins AS (
             INSERT INTO media_external_ids ("mediaId", kind, provider, value)
             SELECT $1::int4, $2::text, $3::text, $4::text FROM ns
             WHERE ns.live AND NOT ($5 AND EXISTS (SELECT 1 FROM media_external_ids
                                     WHERE kind = $2 AND provider = $3 AND value = $4 AND "mediaId" <> $1))
             ON CONFLICT ("mediaId", provider) DO UPDATE SET value = EXCLUDED.value
             RETURNING 1)
           SELECT CASE WHEN (SELECT live FROM ns) THEN EXISTS (SELECT 1 FROM ins) END AS "linked""#,
        media_id,
        kind.as_str(),
        provider.as_str(),
        value,
        provider.is_unique()
    )
    .fetch_one(&mut *sp)
    .await;
    if done.is_ok() {
        sp.commit().await?;
    } else {
        sp.rollback().await?;
    }
    match done {
        // `None`: the plugin namespace was deleted meanwhile, nothing is stored.
        Ok(None) | Ok(Some(true)) => Ok(Link::Linked),
        Ok(Some(false)) => Ok(Link::Taken),
        // The foreign key: the media is gone. The tmdb unique index: a concurrent writer took the id.
        Err(e) if db_code(&e).as_deref() == Some("23503") => Ok(Link::Gone),
        Err(e) if db_code(&e).as_deref() == Some("23505") => Ok(Link::Taken),
        Err(e) => Err(e),
    }
}

pub async fn unlink(c: &mut PgConnection, media_id: i32, provider: Namespace) -> sqlx::Result<()> {
    sqlx::query!(
        r#"DELETE FROM media_external_ids WHERE "mediaId" = $1 AND provider = $2"#,
        media_id,
        provider.as_str()
    )
    .execute(c)
    .await?;
    Ok(())
}

/// The id namespaces an edition holds (`edition_external_ids` checks them).
pub const EDITION_NAMESPACES: [Namespace; 5] = [
    Namespace::ISBN,
    Namespace::ASIN,
    Namespace::OPENLIBRARY,
    Namespace::GOOGLEBOOKS,
    Namespace::BNF,
];

/// `value` as an edition id of `provider`, or `None` when the provider names no edition by it
/// (an OpenLibrary work or author id is not one).
pub fn edition_id(known: &Namespaces, provider: Namespace, value: &str) -> Option<String> {
    let v = known.normalize(provider, value)?;
    let edition = match provider {
        Namespace::Core(_) => {
            EDITION_NAMESPACES.contains(&provider)
                && (provider != Namespace::OPENLIBRARY || v.ends_with('M'))
        }
        Namespace::Plugin(_) => true,
    };
    edition.then_some(v)
}

/// Adds an id to an edition (it keeps the ones it has); `false` when the value is no edition id of the
/// provider or the edition is gone.
pub async fn link_edition(
    c: &mut PgConnection,
    known: &Namespaces,
    edition: i32,
    media: i32,
    provider: Namespace,
    value: &str,
) -> sqlx::Result<bool> {
    let Some(value) = edition_id(known, provider, value) else {
        return Ok(false);
    };
    let done = sqlx::query!(
        r#"INSERT INTO edition_external_ids ("editionId", "mediaId", provider, value)
           VALUES ($1, $2, $3, $4) ON CONFLICT DO NOTHING"#,
        edition,
        media,
        provider.as_str(),
        value
    )
    .execute(c)
    .await;
    match done {
        Ok(_) => Ok(true),
        Err(e) if db_code(&e).as_deref() == Some("23503") => Ok(false),
        Err(e) => Err(e),
    }
}

/// Removes one id of an edition, or every id of `provider` when `value` is `None`.
pub async fn unlink_edition(
    c: &mut PgConnection,
    edition: i32,
    provider: Namespace,
    value: Option<&str>,
) -> sqlx::Result<()> {
    sqlx::query!(
        r#"DELETE FROM edition_external_ids
           WHERE "editionId" = $1 AND provider = $2 AND ($3::text IS NULL OR value = $3)"#,
        edition,
        provider.as_str(),
        value
    )
    .execute(c)
    .await?;
    Ok(())
}

/// The edition holding `value` for `provider`; the lowest id when several do.
pub async fn find_edition(
    db: impl PgExecutor<'_>,
    provider: Namespace,
    value: &str,
) -> sqlx::Result<Option<i32>> {
    sqlx::query_scalar!(
        r#"SELECT "editionId" FROM edition_external_ids
           WHERE provider = $1 AND value = $2 ORDER BY "editionId" LIMIT 1"#,
        provider.as_str(),
        value
    )
    .fetch_optional(db)
    .await
}

/// Every id of an edition, by provider then value.
pub async fn edition_ids(
    db: impl PgExecutor<'_>,
    edition: i32,
) -> sqlx::Result<Vec<(Namespace, String)>> {
    let rows = sqlx::query!(
        r#"SELECT provider, value FROM edition_external_ids WHERE "editionId" = $1 ORDER BY provider, value"#,
        edition
    )
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|r| Some((Namespace::parse(&r.provider)?, r.value)))
        .collect())
}

/// `link`, or `unlink` when there is no id to set.
pub async fn set(
    c: &mut PgConnection,
    known: &Namespaces,
    media_id: i32,
    kind: MediaKind,
    provider: Namespace,
    value: Option<&str>,
) -> sqlx::Result<Link> {
    match value.and_then(|v| known.normalize(provider, v)) {
        Some(v) => link(c, known, media_id, kind, provider, &v).await,
        None => unlink(c, media_id, provider).await.map(|()| Link::Linked),
    }
}

/// The three ids the payloads carry, as providers report them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ids {
    pub tmdb: Option<i32>,
    pub tvdb: Option<i32>,
    pub imdb: Option<String>,
}

/// What writing several ids came to.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Written {
    /// The unique providers whose id another media of the kind holds.
    pub taken: Vec<Namespace>,
    /// The media no longer exists; the remaining ids were not written.
    pub gone: bool,
}

impl Ids {
    pub fn entries(&self) -> [(Namespace, Option<String>); 3] {
        [
            (Namespace::TMDB, self.tmdb.map(|v| v.to_string())),
            (Namespace::TVDB, self.tvdb.map(|v| v.to_string())),
            (Namespace::IMDB, self.imdb.clone()),
        ]
    }

    /// Links every id present and leaves the others.
    pub async fn fill(
        &self,
        c: &mut PgConnection,
        media_id: i32,
        kind: MediaKind,
    ) -> sqlx::Result<Written> {
        let mut out = Written::default();
        for (p, v) in self.entries() {
            let Some(v) = v else { continue };
            match link(c, &Namespaces::default(), media_id, kind, p, &v).await? {
                Link::Linked => {}
                Link::Taken => out.taken.push(p),
                Link::Gone => {
                    out.gone = true;
                    break;
                }
            }
        }
        Ok(out)
    }

    /// Makes these ids the media's own: an absent one is removed.
    pub async fn replace(
        &self,
        c: &mut PgConnection,
        media_id: i32,
        kind: MediaKind,
    ) -> sqlx::Result<Written> {
        let mut out = Written::default();
        for (p, v) in self.entries() {
            match set(c, &Namespaces::default(), media_id, kind, p, v.as_deref()).await? {
                Link::Linked => {}
                Link::Taken => out.taken.push(p),
                Link::Gone => {
                    out.gone = true;
                    break;
                }
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferred_is_a_namespace_a_provider_serves() {
        let mut known = Namespaces::default();
        for ok in ["tmdb", "tvdb", "openlibrary", "audible"] {
            assert!(preferred(&known, ok).is_some(), "{ok}");
        }
        for no in ["imdb", "isbn", "asin", "file", "nope", "org.x:aid"] {
            assert!(preferred(&known, no).is_none(), "{no}");
        }
        known.declare("org.x:aid", "Aid", "^[0-9]+$", "preserve");
        assert!(preferred(&known, "org.x:aid").is_some());
    }

    async fn media(db: &sqlx::PgPool, kind: MediaKind) -> i32 {
        sqlx::query_scalar(r#"INSERT INTO media (title, type) VALUES ('t', $1) RETURNING id"#)
            .bind(kind.as_str())
            .fetch_one(db)
            .await
            .unwrap()
    }

    #[test]
    fn the_join_names_the_registry_providers() {
        let j = ids_join("m");
        for p in [
            ExternalProvider::Tmdb,
            ExternalProvider::Tvdb,
            ExternalProvider::Imdb,
        ] {
            assert!(j.contains(&format!("'{p}'")), "{p}");
        }
    }

    #[sqlx::test(migrations = false)]
    async fn a_tmdb_id_is_unique_per_kind_the_others_are_not(db: sqlx::PgPool) {
        crate::db::migrate(&db).await.unwrap();
        let mut c = db.acquire().await.unwrap();
        let (movie, other, show) = (
            media(&db, MediaKind::Movie).await,
            media(&db, MediaKind::Movie).await,
            media(&db, MediaKind::Series).await,
        );
        let (tmdb, tvdb) = (Namespace::TMDB, Namespace::TVDB);
        let link = async |c: &mut PgConnection, m, k, p, v: &str| {
            link(c, &Namespaces::default(), m, k, p, v).await.unwrap()
        };
        assert_eq!(
            link(&mut c, movie, MediaKind::Movie, tmdb, "603").await,
            Link::Linked
        );
        assert_eq!(
            link(&mut c, other, MediaKind::Movie, tmdb, "603").await,
            Link::Taken
        );
        assert_eq!(
            link(&mut c, show, MediaKind::Series, tmdb, "603").await,
            Link::Linked
        );
        assert_eq!(
            find_numeric(&mut *c, MediaKind::Movie, tmdb, 603)
                .await
                .unwrap(),
            Some(movie)
        );
        assert_eq!(
            find_numeric(&mut *c, MediaKind::Series, tmdb, 603)
                .await
                .unwrap(),
            Some(show)
        );

        assert_eq!(
            link(&mut c, movie, MediaKind::Movie, tvdb, "7").await,
            Link::Linked
        );
        assert_eq!(
            link(&mut c, other, MediaKind::Movie, tvdb, "7").await,
            Link::Linked
        );
        assert_eq!(
            find_numeric(&mut *c, MediaKind::Movie, tvdb, 7)
                .await
                .unwrap(),
            Some(movie)
        );

        assert_eq!(
            link(&mut c, movie, MediaKind::Movie, tmdb, "604").await,
            Link::Linked
        );
        assert_eq!(
            find_numeric(&mut *c, MediaKind::Movie, tmdb, 603)
                .await
                .unwrap(),
            None
        );

        sqlx::query("DELETE FROM media WHERE id = $1")
            .bind(movie)
            .execute(&mut *c)
            .await
            .unwrap();
        assert_eq!(
            find_numeric(&mut *c, MediaKind::Movie, tmdb, 604)
                .await
                .unwrap(),
            None
        );
        assert_eq!(
            link(&mut c, movie, MediaKind::Movie, tmdb, "604").await,
            Link::Gone
        );
    }

    #[sqlx::test(migrations = false)]
    async fn a_link_stores_nothing_for_a_namespace_deleted_meanwhile(db: sqlx::PgPool) {
        crate::db::migrate(&db).await.unwrap();
        let mut c = db.acquire().await.unwrap();
        let movie = media(&db, MediaKind::Movie).await;
        // a snapshot taken before `delete_data` removed the row
        let mut stale = Namespaces::default();
        let ns = stale
            .declare("org.del:a", "A", "^[0-9]+$", "preserve")
            .unwrap();
        let l = link(&mut c, &stale, movie, MediaKind::Movie, ns, "7").await;
        assert_eq!(l.unwrap(), Link::Linked);
        let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM media_external_ids")
            .fetch_one(&db)
            .await
            .unwrap();
        assert_eq!(n, 0);
        sqlx::query(
            r#"INSERT INTO provider_namespaces (name, "pluginId", "idPattern", "case", label)
               VALUES ('org.del:a', 'org.del', '^[0-9]+$', 'preserve', 'A')"#,
        )
        .execute(&db)
        .await
        .unwrap();
        let l = link(&mut c, &stale, movie, MediaKind::Movie, ns, "7").await;
        assert_eq!(l.unwrap(), Link::Linked);
        let held: Vec<(String, String)> =
            sqlx::query_as("SELECT provider::text, value FROM media_external_ids")
                .fetch_all(&db)
                .await
                .unwrap();
        assert_eq!(held, [("org.del:a".to_owned(), "7".to_owned())]);
    }

    #[sqlx::test(migrations = false)]
    async fn a_type_change_moves_the_ids_and_can_clash(db: sqlx::PgPool) {
        crate::db::migrate(&db).await.unwrap();
        let mut c = db.acquire().await.unwrap();
        let (movie, show) = (
            media(&db, MediaKind::Movie).await,
            media(&db, MediaKind::Series).await,
        );
        let tmdb = Namespace::TMDB;
        link(
            &mut c,
            &Namespaces::default(),
            movie,
            MediaKind::Movie,
            tmdb,
            "5",
        )
        .await
        .unwrap();
        link(
            &mut c,
            &Namespaces::default(),
            show,
            MediaKind::Series,
            tmdb,
            "5",
        )
        .await
        .unwrap();
        let retype = sqlx::query("UPDATE media SET type = 'series' WHERE id = $1")
            .bind(movie)
            .execute(&mut *c)
            .await;
        assert!(retype.is_err());
        unlink(&mut c, show, tmdb).await.unwrap();
        sqlx::query("UPDATE media SET type = 'series' WHERE id = $1")
            .bind(movie)
            .execute(&mut *c)
            .await
            .unwrap();
        assert_eq!(
            find_numeric(&mut *c, MediaKind::Series, tmdb, 5)
                .await
                .unwrap(),
            Some(movie)
        );
    }

    #[sqlx::test(migrations = false)]
    async fn replace_clears_absent_ids_and_fill_keeps_them(db: sqlx::PgPool) {
        crate::db::migrate(&db).await.unwrap();
        let mut c = db.acquire().await.unwrap();
        let m = media(&db, MediaKind::Series).await;
        let all = Ids {
            tmdb: Some(1),
            tvdb: Some(2),
            imdb: Some("tt3".into()),
        };
        assert_eq!(
            all.fill(&mut c, m, MediaKind::Series).await.unwrap(),
            Written::default()
        );
        let only_imdb = Ids {
            imdb: Some("tt4".into()),
            ..Ids::default()
        };
        only_imdb.fill(&mut c, m, MediaKind::Series).await.unwrap();
        let read = |p: &str| {
            sqlx::query_scalar::<_, String>(
                r#"SELECT value FROM media_external_ids WHERE "mediaId" = $1 AND provider = $2"#,
            )
            .bind(m)
            .bind(p.to_owned())
        };
        assert_eq!(read("tmdb").fetch_one(&db).await.unwrap(), "1");
        assert_eq!(read("imdb").fetch_one(&db).await.unwrap(), "tt4");
        only_imdb
            .replace(&mut c, m, MediaKind::Series)
            .await
            .unwrap();
        assert!(read("tmdb").fetch_optional(&db).await.unwrap().is_none());
        sqlx::query("DELETE FROM media WHERE id = $1")
            .bind(m)
            .execute(&mut *c)
            .await
            .unwrap();
        assert!(all.fill(&mut c, m, MediaKind::Series).await.unwrap().gone);
    }

    #[sqlx::test(migrations = false)]
    async fn an_edition_keeps_several_ids_and_a_lookup_takes_the_lowest(db: sqlx::PgPool) {
        let (isbn, openlibrary) = (Namespace::ISBN, Namespace::OPENLIBRARY);
        crate::db::migrate(&db).await.unwrap();
        let mut c = db.acquire().await.unwrap();
        let m = media(&db, MediaKind::Book).await;
        let mut ids = vec![];
        for _ in 0..2 {
            let e = sqlx::query_scalar(
                r#"INSERT INTO editions ("mediaId", family) VALUES ($1, 'text') RETURNING id"#,
            )
            .bind(m)
            .fetch_one(&mut *c)
            .await
            .unwrap();
            ids.push(e);
        }
        let (a, b) = (ids[0], ids[1]);
        assert!(
            link_edition(&mut c, &Namespaces::default(), a, m, isbn, "0-306-40615-2")
                .await
                .unwrap()
        );
        assert!(
            link_edition(&mut c, &Namespaces::default(), a, m, isbn, "9780306406157")
                .await
                .unwrap()
        );
        assert!(
            link_edition(&mut c, &Namespaces::default(), b, m, isbn, "9780306406157")
                .await
                .unwrap()
        );
        assert!(
            link_edition(&mut c, &Namespaces::default(), a, m, openlibrary, "OL5M")
                .await
                .unwrap()
        );
        assert!(
            !link_edition(&mut c, &Namespaces::default(), a, m, openlibrary, "OL1W")
                .await
                .unwrap()
        );
        assert!(
            !link_edition(&mut c, &Namespaces::default(), a, m, Namespace::TMDB, "5")
                .await
                .unwrap()
        );
        assert_eq!(
            find_edition(&mut *c, isbn, "9780306406157").await.unwrap(),
            Some(a)
        );
        assert_eq!(
            edition_ids(&mut *c, a).await.unwrap(),
            [
                (isbn, "9780306406157".to_owned()),
                (openlibrary, "OL5M".to_owned())
            ]
        );
        unlink_edition(&mut c, a, isbn, None).await.unwrap();
        assert_eq!(
            find_edition(&mut *c, isbn, "9780306406157").await.unwrap(),
            Some(b)
        );
        assert_eq!(edition_ids(&mut *c, a).await.unwrap().len(), 1);
    }

    #[sqlx::test(migrations = false)]
    async fn the_event_refs_list_every_stored_id_by_provider(db: sqlx::PgPool) {
        crate::db::migrate(&db).await.unwrap();
        let mut c = db.acquire().await.unwrap();
        let m = media(&db, MediaKind::Movie).await;
        let ids = Ids {
            tmdb: Some(603),
            tvdb: None,
            imdb: Some("tt1".into()),
        };
        ids.fill(&mut c, m, MediaKind::Movie).await.unwrap();
        let want = vec![
            ExternalId {
                provider: "imdb".into(),
                value: "tt1".into(),
            },
            ExternalId {
                provider: "tmdb".into(),
                value: "603".into(),
            },
        ];
        assert_eq!(refs(&db, m).await.unwrap(), want);
    }
}

/// Sets the ids (`tmdb`, `tvdb`, `imdb`) of the episodes `items` (by item id), dropping the ones an item no
/// longer lists and the ones another item of the same media held for the same value; other namespaces and
/// malformed values are skipped.
pub async fn set_item_ids(
    c: &mut PgConnection,
    items: &[(i32, &[(String, String)])],
) -> sqlx::Result<()> {
    let mut rows = std::collections::BTreeMap::new();
    for (item, list) in items {
        for (p, v) in *list {
            let Some(
                core @ (ExternalProvider::Tmdb | ExternalProvider::Tvdb | ExternalProvider::Imdb),
            ) = ExternalProvider::parse(p)
            else {
                continue;
            };
            let Some(v) = core.normalize(v) else { continue };
            rows.insert((*item, core.as_str()), v);
        }
    }
    let ids: Vec<i32> = rows.keys().map(|k| k.0).collect();
    let provs: Vec<&str> = rows.keys().map(|k| k.1).collect();
    let vals: Vec<&String> = rows.values().collect();
    sqlx::query!(
        r#"INSERT INTO item_external_ids ("itemId", provider, value)
           SELECT * FROM UNNEST($1::int[], $2::text[], $3::text[])
           ON CONFLICT ("itemId", provider) DO UPDATE SET value = EXCLUDED.value
           WHERE item_external_ids.value IS DISTINCT FROM EXCLUDED.value"#,
        &ids,
        &provs as &[&str],
        &vals as &[&String]
    )
    .execute(&mut *c)
    .await?;
    let all: Vec<i32> = items.iter().map(|i| i.0).collect();
    sqlx::query(
        r#"DELETE FROM item_external_ids e WHERE e."itemId" = ANY($1)
             AND NOT EXISTS (SELECT 1 FROM UNNEST($2::int[], $3::text[]) v(i, p)
                             WHERE v.i = e."itemId" AND v.p = e.provider)"#,
    )
    .bind(&all)
    .bind(&ids)
    .bind(&provs)
    .execute(&mut *c)
    .await?;
    sqlx::query(
        r#"DELETE FROM item_external_ids e USING items o, UNNEST($1::int[], $2::text[], $3::text[]) v(i, p, val)
           WHERE e.provider = v.p AND e.value = v.val AND e."itemId" <> v.i
             AND o.id = e."itemId" AND o."mediaId" = (SELECT "mediaId" FROM items WHERE id = v.i)"#,
    )
    .bind(&ids)
    .bind(&provs)
    .bind(&vals)
    .execute(&mut *c)
    .await?;
    Ok(())
}
