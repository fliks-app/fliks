//! Wants, follows, the wanted list and the follow refresh (`docs/spec/wants-follows.md`).
use super::{refresh, refresh_follows};
use crate::auth::testing as session;
use crate::{
    media,
    metadata::books::{
        route_tests::{declare, sample},
        tests::{Fake, ISBN, anchor, state},
    },
    state::AppState,
};
use axum::{Router, body::Body, http::Request};
use fliks_domain::external_id::Namespace;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

struct Ctx {
    app: Router,
    admin: String,
    reader: String,
    pool: PgPool,
    st: AppState,
}

fn hit(id: &str, date: &str, author: (&str, &str)) -> Value {
    json!({"externalId": id, "title": format!("Title {id}"), "releaseDate": date,
           "authors": [{"name": author.0, "id": author.1}]})
}

/// An anchor whose search lists a new work, a backlist work and a work of another author.
fn provider() -> Fake {
    let mut ol = anchor();
    ol.found = vec![
        hit("OL9W", "2999-01-01", ("Una Roe", "OL7A")),
        hit("OL8W", "2001-05-01", ("Una Roe", "OL7A")),
        hit("OL10W", "2999-02-01", ("Else Where", "OL99A")),
        hit("OL11W", "2999-03-01", ("Una Roe", "OL55A")),
    ];
    for id in ["OL9W", "OL8W", "OL10W"] {
        ol.works.insert(
            id.into(),
            json!({"title": format!("Title {id}"), "year": 2999, "releaseDate": "2999-01-01",
                   "authors": [{"name": "Una Roe", "id": "OL7A"}]}),
        );
    }
    ol
}

async fn ctx(pool: PgPool) -> Ctx {
    crate::db::migrate(&pool).await.unwrap();
    let st = state(&pool, vec![provider()]);
    sqlx::raw_sql(
        r#"
        INSERT INTO roles (id, name, permissions, "isDefault") VALUES (1, 'R', '["media.read"]', false);
        INSERT INTO users (id, username, "isAdmin", "roleId") VALUES (1, 'admin', true, NULL), (2, 'reader', false, 1);
        INSERT INTO libraries (id, name, "mediaTypes") VALUES (1, 'Books', '["book"]'), (2, 'Films', '["movie"]');
        INSERT INTO library_folders ("libraryId", path) VALUES (1, '/b/one'), (2, '/b/two');
        INSERT INTO quality_profiles (id, name, family, cutoff, items)
          VALUES (1, 'Text', 'text', 1, '[]'), (2, 'Audio', 'audio', 1, '[]') ON CONFLICT (id) DO UPDATE SET name = EXCLUDED.name, family = EXCLUDED.family, cutoff = EXCLUDED.cutoff, items = EXCLUDED.items;
        INSERT INTO library_user_access ("libraryId", "userId") VALUES (1, 2), (2, 2);
        INSERT INTO persons (id, name) VALUES (1, 'Una Roe');
        INSERT INTO person_external_ids ("personId", provider, value) VALUES (1, 'openlibrary', 'OL7A');
        "#,
    )
    .execute(&pool)
    .await
    .unwrap();
    Ctx {
        admin: session::token(&st, 1, "admin").await,
        reader: session::token(&st, 2, "reader").await,
        app: media::router()
            .merge(super::router())
            .with_state(st.clone()),
        pool,
        st,
    }
}

impl Ctx {
    async fn call(
        &self,
        token: &str,
        method: &str,
        uri: &str,
        body: Option<Value>,
    ) -> (u16, Value) {
        let mut req = Request::builder()
            .method(method)
            .uri(uri)
            .header(
                "x-fliks-kinds",
                fliks_domain::media::kind::MediaKind::NAMES.join(","),
            )
            .header("authorization", format!("Bearer {token}"));
        let body = match body {
            Some(b) => {
                req = req.header("content-type", "application/json");
                Body::from(b.to_string())
            }
            None => Body::empty(),
        };
        let res = self
            .app
            .clone()
            .oneshot(req.body(body).unwrap())
            .await
            .unwrap();
        let status = res.status().as_u16();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn admin(&self, method: &str, uri: &str, body: Option<Value>) -> (u16, Value) {
        self.call(&self.admin, method, uri, body).await
    }

    /// A monitored book of library 1 with the shell's two wants.
    async fn book(&self) -> i32 {
        let mut tx = self.pool.begin().await.unwrap();
        let id: i32 = sqlx::query_scalar(
            r#"INSERT INTO media (title, type, "libraryId", monitored) VALUES ('Alpha', 'book', 1, true) RETURNING id"#,
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        media::items::create_shell(
            &mut tx,
            id,
            fliks_domain::media::kind::MediaKind::Book,
            Default::default(),
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    }

    async fn count(&self, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql).fetch_one(&self.pool).await.unwrap()
    }
}

fn wants_of(v: &Value) -> Vec<(String, Option<String>)> {
    v["wants"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| {
            (
                w["family"].as_str().unwrap().to_owned(),
                w["language"].as_str().map(str::to_owned),
            )
        })
        .collect()
}

#[sqlx::test(migrations = false)]
async fn wants_are_replaced_whole_and_validated(pool: PgPool) {
    let c = ctx(pool).await;
    let id = c.book().await;
    let uri = format!("/api/media/{id}/wants");
    let (s, v) = c.admin("GET", &uri, None).await;
    assert_eq!(
        (s, wants_of(&v)),
        (200, vec![("audio".into(), None), ("text".into(), None)])
    );

    let put = json!({"wants": [{"family": "text", "language": "fre"}, {"family": "audio", "language": "en"}]});
    let (s, v) = c.admin("PUT", &uri, Some(put)).await;
    assert_eq!(s, 200);
    assert_eq!(
        wants_of(&v),
        vec![
            ("audio".into(), Some("en".into())),
            ("text".into(), Some("fr".into()))
        ]
    );
    assert!(
        v["wants"]
            .as_array()
            .unwrap()
            .iter()
            .all(|w| w["folderId"].is_number())
    );

    let (s, v) = c
        .admin("PUT", &uri, Some(json!({"wants": [{"family": "text"}]})))
        .await;
    assert_eq!((s, wants_of(&v)), (200, vec![("text".into(), None)]));
    for bad in [
        json!({"wants": []}),
        json!({"wants": [{"family": "video"}]}),
        json!({"wants": [{"family": "text", "qualityProfileId": 99999}]}),
        json!({}),
    ] {
        assert_eq!(c.admin("PUT", &uri, Some(bad)).await.0, 400);
    }
    assert_eq!(
        c.call(
            &c.reader,
            "PUT",
            &uri,
            Some(json!({"wants": [{"family": "text"}]}))
        )
        .await
        .0,
        403
    );
    assert_eq!(c.admin("GET", "/api/media/9999/wants", None).await.0, 404);
}

#[sqlx::test(migrations = false)]
async fn concurrent_replacements_leave_one_whole_list(pool: PgPool) {
    let c = ctx(pool).await;
    let id = c.book().await;
    let uri = format!("/api/media/{id}/wants");
    let a = json!({"wants": [{"family": "text", "language": "fr"}]});
    let b = json!({"wants": [{"family": "audio", "language": "en"}, {"family": "text", "language": "de"}]});
    let (ra, rb) = tokio::join!(
        c.admin("PUT", &uri, Some(a.clone())),
        c.admin("PUT", &uri, Some(b.clone()))
    );
    assert_eq!((ra.0, rb.0), (200, 200));
    let (_, v) = c.admin("GET", &uri, None).await;
    let got = wants_of(&v);
    let a = vec![("text".to_owned(), Some("fr".to_owned()))];
    let b = vec![
        ("audio".to_owned(), Some("en".to_owned())),
        ("text".to_owned(), Some("de".to_owned())),
    ];
    assert!(got == a || got == b, "{got:?}");
}

#[sqlx::test(migrations = false)]
async fn the_wanted_list_holds_unsatisfied_wants_of_monitored_media(pool: PgPool) {
    let c = ctx(pool).await;
    let id = c.book().await;
    let (s, v) = c.admin("GET", "/api/wanted", None).await;
    assert_eq!((s, v["total"].clone()), (200, json!(2)));
    assert_eq!(v["data"][0]["type"], "book");
    assert_eq!(
        c.admin("GET", "/api/wanted?type=movie", None).await.1["total"],
        0
    );
    assert_eq!(
        c.admin("GET", "/api/wanted?released=false", None).await.1["total"],
        0
    );
    assert_eq!(
        c.admin("GET", "/api/wanted?released=true", None).await.1["total"],
        2
    );
    assert_eq!(c.admin("GET", "/api/wanted?bogus=1", None).await.0, 400);

    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        r#"INSERT INTO editions (id, "mediaId", family, language) VALUES (500, {id}, 'text', 'fr');
           INSERT INTO items (id, "mediaId", "editionId", monitored) VALUES (600, {id}, 500, true);
           INSERT INTO media_files (id, "mediaId", "relativePath", size, quality, "folderId")
             VALUES (700, {id}, 'a.epub', 1, 'epub', (SELECT id FROM library_folders WHERE "libraryId" = 1));
           INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", "version") VALUES (600, 700, {id}, 0);
           UPDATE media SET monitored = true WHERE id = {id};"#
    )))
    .execute(&c.pool)
    .await
    .unwrap();
    // a French ebook satisfies the any-language text want only; audio stays wanted
    let (_, v) = c.admin("GET", "/api/wanted", None).await;
    assert_eq!(v["total"], 1);
    assert_eq!(v["data"][0]["family"], "audio");
    sqlx::query("UPDATE media SET monitored = false")
        .execute(&c.pool)
        .await
        .unwrap();
    assert_eq!(c.admin("GET", "/api/wanted", None).await.1["total"], 0);
}

#[sqlx::test(migrations = false)]
async fn a_follow_names_its_role_or_takes_the_one_of_the_person(pool: PgPool) {
    let c = ctx(pool).await;
    let uri = "/api/persons/1/follow";
    let (s, v) = c.admin("GET", &format!("{uri}?role=artist"), None).await;
    assert_eq!(
        (s, v["canFollow"].clone()),
        (200, json!(false)),
        "an author is no artist"
    );
    let (_, v) = c.admin("GET", &format!("{uri}?role=author"), None).await;
    assert_eq!(
        (v["canFollow"].clone(), v["role"].clone()),
        (json!(true), json!("author"))
    );
    assert_eq!(
        c.admin("GET", &format!("{uri}?role=reader"), None).await.0,
        400
    );
    for body in [
        json!({"libraryId": 1, "role": "artist"}),
        json!({"libraryId": 1, "role": "reader"}),
        json!({"libraryId": 1, "role": 5}),
    ] {
        assert_eq!(c.admin("PUT", uri, Some(body)).await.0, 400);
    }
    let (s, v) = c
        .admin("PUT", uri, Some(json!({"libraryId": 1, "role": "author"})))
        .await;
    assert_eq!((s, v["follow"]["role"].clone()), (200, json!("author")));
    assert_eq!(
        c.admin("DELETE", &format!("{uri}?role=artist"), None)
            .await
            .0,
        204
    );
    assert_eq!(
        c.admin("GET", uri, None).await.1["follow"]["role"],
        "author",
        "another role is not deleted"
    );
    assert_eq!(
        c.admin("DELETE", &format!("{uri}?role=author"), None)
            .await
            .0,
        204
    );
    assert!(c.admin("GET", uri, None).await.1["follow"].is_null());
}

#[sqlx::test(migrations = false)]
async fn a_follow_is_saved_per_user_and_checked(pool: PgPool) {
    let c = ctx(pool).await;
    let uri = "/api/persons/1/follow";
    let (s, v) = c.admin("GET", uri, None).await;
    assert_eq!(
        (s, v["follow"].clone(), v["canFollow"].clone()),
        (200, Value::Null, json!(true))
    );
    let put = json!({"libraryId": 1, "wants": [{"family": "text", "language": "fr"}]});
    let (s, v) = c.admin("PUT", uri, Some(put)).await;
    assert_eq!(
        (
            s,
            v["follow"]["libraryId"].clone(),
            v["follow"]["newReleases"].clone()
        ),
        (200, json!(1), json!(true))
    );
    let (_, v) = c
        .admin(
            "PUT",
            uri,
            Some(json!({"libraryId": 1, "newReleases": false})),
        )
        .await;
    assert_eq!(v["follow"]["wants"][0]["language"], "fr");
    assert_eq!(v["follow"]["newReleases"], false);
    assert_eq!(
        c.admin("GET", "/api/follows", None).await.1["persons"][0]["name"],
        "Una Roe"
    );
    assert_eq!(
        c.call(&c.reader, "GET", "/api/follows", None).await.1["persons"],
        json!([])
    );
    assert_eq!(
        c.call(&c.reader, "PUT", uri, Some(json!({"libraryId": 1})))
            .await
            .0,
        403
    );
    assert_eq!(
        c.admin("PUT", uri, Some(json!({"libraryId": 2}))).await.0,
        400
    );
    assert_eq!(c.admin("PUT", uri, Some(json!({}))).await.0, 400);
    assert_eq!(
        c.admin(
            "PUT",
            "/api/persons/9/follow",
            Some(json!({"libraryId": 1}))
        )
        .await
        .0,
        404
    );
    assert_eq!(c.admin("DELETE", uri, None).await.0, 204);
    assert_eq!(c.admin("DELETE", uri, None).await.0, 204);
    assert_eq!(c.admin("GET", uri, None).await.1["follow"], Value::Null);
}

#[sqlx::test(migrations = false)]
async fn a_person_who_is_no_author_cannot_be_followed(pool: PgPool) {
    let c = ctx(pool).await;
    sqlx::query("INSERT INTO persons (id, name) VALUES (2, 'Actor')")
        .execute(&c.pool)
        .await
        .unwrap();
    let (s, v) = c.admin("GET", "/api/persons/2/follow", None).await;
    assert_eq!((s, v["canFollow"].clone()), (200, json!(false)));
    assert_eq!(
        c.admin(
            "PUT",
            "/api/persons/2/follow",
            Some(json!({"libraryId": 1}))
        )
        .await
        .0,
        400
    );
}

async fn follow(c: &Ctx) {
    sqlx::query(
        r#"INSERT INTO person_follows ("userId", "personId", role, "libraryId", wants, since)
           VALUES (1, 1, 'author', 1, '[{"family":"text","language":"fr"}]', '2020-01-01')"#,
    )
    .execute(&c.pool)
    .await
    .unwrap();
}

#[sqlx::test(migrations = false)]
async fn the_refresh_adds_each_new_title_once_with_the_follow_wants(pool: PgPool) {
    let c = ctx(pool).await;
    follow(&c).await;
    refresh_follows(&c.st).await.unwrap();
    let added =
        "SELECT count(*) FROM media_external_ids WHERE provider = 'openlibrary' AND value = 'OL9W'";
    assert_eq!(c.count(added).await, 1);
    assert_eq!(
        c.count(
            "SELECT count(*) FROM media_external_ids WHERE value IN ('OL8W', 'OL10W', 'OL11W')"
        )
        .await,
        0
    );
    let (id, user, monitored): (i32, Option<i32>, bool) =
        sqlx::query_as(r#"SELECT id, "addedById", monitored FROM media WHERE type = 'book'"#)
            .fetch_one(&c.pool)
            .await
            .unwrap();
    assert_eq!((user, monitored), (Some(1), true));
    let (_, v) = c
        .admin("GET", &format!("/api/media/{id}/wants"), None)
        .await;
    assert_eq!(wants_of(&v), vec![("text".into(), Some("fr".into()))]);
    assert!(
        c.count(r#"SELECT count(*) FROM person_follows WHERE "refreshedAt" IS NOT NULL AND "failedAdds" = 0"#)
            .await
            == 1
    );
    let ledger: Option<i32> = sqlx::query_scalar(r#"SELECT "mediaId" FROM discovered_works"#)
        .fetch_one(&c.pool)
        .await
        .unwrap();
    assert_eq!(ledger, Some(id));

    refresh_follows(&c.st).await.unwrap();
    assert_eq!(
        c.count("SELECT count(*) FROM media WHERE type = 'book'")
            .await,
        1
    );
    assert_eq!(c.count("SELECT count(*) FROM discovered_works").await, 1);

    let (_, cal) = c
        .admin(
            "GET",
            "/api/media/calendar?start=2999-01-01&end=2999-01-31&type=book",
            None,
        )
        .await;
    assert_eq!(cal[0]["type"], "book");
    assert_eq!(cal[0]["event"], "release");
}

#[sqlx::test(migrations = false)]
async fn overlapping_runs_add_a_title_once(pool: PgPool) {
    let c = ctx(pool).await;
    follow(&c).await;
    let (a, b) = tokio::join!(refresh_follows(&c.st), refresh_follows(&c.st));
    a.unwrap();
    b.unwrap();
    assert_eq!(
        c.count("SELECT count(*) FROM media WHERE type = 'book'")
            .await,
        1
    );
    assert_eq!(c.count("SELECT count(*) FROM discovered_works").await, 1);
}

#[sqlx::test(migrations = false)]
async fn a_deleted_title_is_not_added_again(pool: PgPool) {
    let c = ctx(pool).await;
    follow(&c).await;
    refresh_follows(&c.st).await.unwrap();
    sqlx::query("DELETE FROM media WHERE type = 'book'")
        .execute(&c.pool)
        .await
        .unwrap();
    refresh_follows(&c.st).await.unwrap();
    assert_eq!(
        c.count("SELECT count(*) FROM media WHERE type = 'book'")
            .await,
        0
    );
}

#[sqlx::test(migrations = false)]
async fn a_follow_removed_or_paused_adds_nothing(pool: PgPool) {
    let c = ctx(pool).await;
    follow(&c).await;
    let job = refresh::Job::author(1, 1, "Una Roe", "2020-01-01".parse().unwrap());
    sqlx::query(r#"DELETE FROM person_follows"#)
        .execute(&c.pool)
        .await
        .unwrap();
    assert!(
        !refresh::add(&c.st, &job, &refresh::Found::book("OL9W"))
            .await
            .unwrap()
    );
    follow(&c).await;
    sqlx::query(r#"UPDATE person_follows SET "newReleases" = false"#)
        .execute(&c.pool)
        .await
        .unwrap();
    refresh_follows(&c.st).await.unwrap();
    assert!(
        !refresh::add(&c.st, &job, &refresh::Found::book("OL9W"))
            .await
            .unwrap()
    );
    assert_eq!(
        c.count("SELECT count(*) FROM media WHERE type = 'book'")
            .await,
        0
    );
}

#[sqlx::test(migrations = false)]
async fn a_follower_who_may_no_longer_add_adds_nothing(pool: PgPool) {
    let c = ctx(pool).await;
    follow(&c).await;
    sqlx::query("UPDATE users SET enabled = false WHERE id = 1")
        .execute(&c.pool)
        .await
        .unwrap();
    refresh_follows(&c.st).await.unwrap();
    assert_eq!(
        c.count("SELECT count(*) FROM media WHERE type = 'book'")
            .await,
        0
    );
    sqlx::query("UPDATE users SET enabled = true WHERE id = 1")
        .execute(&c.pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM person_follows")
        .execute(&c.pool)
        .await
        .unwrap();
    // the reader has no media.create
    sqlx::query(
        r#"INSERT INTO person_follows ("userId", "personId", role, "libraryId", wants, since)
           VALUES (2, 1, 'author', 1, '[{"family":"text"}]', '2020-01-01')"#,
    )
    .execute(&c.pool)
    .await
    .unwrap();
    refresh_follows(&c.st).await.unwrap();
    assert_eq!(
        c.count("SELECT count(*) FROM media WHERE type = 'book'")
            .await,
        0
    );
    // and an admin who lost the library is skipped too
    sqlx::query("DELETE FROM person_follows")
        .execute(&c.pool)
        .await
        .unwrap();
    follow(&c).await;
    sqlx::query("DELETE FROM media_credits")
        .execute(&c.pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM person_external_ids")
        .execute(&c.pool)
        .await
        .unwrap();
    refresh_follows(&c.st).await.unwrap();
    assert_eq!(
        c.count("SELECT count(*) FROM media WHERE type = 'book'")
            .await,
        0
    );
}

#[sqlx::test(migrations = false)]
async fn a_follower_adds_only_to_a_library_they_can_read(pool: PgPool) {
    let c = ctx(pool).await;
    sqlx::raw_sql(
        r#"UPDATE roles SET permissions = '["media.read","media.create"]' WHERE id = 1;
           DELETE FROM library_user_access WHERE "libraryId" = 1 AND "userId" = 2;
           INSERT INTO person_follows ("userId", "personId", role, "libraryId", wants, since)
             VALUES (2, 1, 'author', 1, '[{"family":"text"}]', '2020-01-01')"#,
    )
    .execute(&c.pool)
    .await
    .unwrap();
    let books = "SELECT count(*) FROM media WHERE type = 'book'";
    refresh_follows(&c.st).await.unwrap();
    assert_eq!(c.count(books).await, 0);
    sqlx::query(r#"INSERT INTO library_user_access ("libraryId", "userId") VALUES (1, 2)"#)
        .execute(&c.pool)
        .await
        .unwrap();
    refresh_follows(&c.st).await.unwrap();
    assert_eq!(c.count(books).await, 1);
}

#[sqlx::test(migrations = false)]
async fn a_deleted_quality_profile_is_dropped_and_a_bad_one_is_refused(pool: PgPool) {
    let c = ctx(pool).await;
    let bad = json!({"libraryId": 1, "wants": [{"family": "text", "qualityProfileId": 99999}]});
    assert_eq!(
        c.admin("PUT", "/api/persons/1/follow", Some(bad)).await.0,
        400
    );
    sqlx::query(
        r#"INSERT INTO person_follows ("userId", "personId", role, "libraryId", wants, since)
           VALUES (1, 1, 'author', 1, '[{"family":"text","qualityProfileId":99999}]', '2020-01-01')"#,
    )
    .execute(&c.pool)
    .await
    .unwrap();
    refresh_follows(&c.st).await.unwrap();
    assert_eq!(
        c.count("SELECT count(*) FROM media WHERE type = 'book'")
            .await,
        1
    );
    assert_eq!(
        c.count("SELECT count(*) FROM wants WHERE \"qualityProfileId\" IS NOT NULL")
            .await,
        0
    );
    let body = json!({"type": "book", "provider": "openlibrary", "externalId": "OL8W",
                      "wants": [{"family": "text", "qualityProfileId": 99999}]});
    assert_eq!(
        c.admin("POST", "/api/media/import", Some(body)).await.0,
        400
    );
}

#[sqlx::test(migrations = false)]
async fn a_year_only_title_of_the_follow_year_is_new(pool: PgPool) {
    let c = ctx(pool).await;
    let mut fake = provider();
    fake.found = vec![json!({"externalId": "OL9W", "title": "Beta", "year": 2999,
                             "authors": [{"name": "Una Roe", "id": "OL7A"}]})];
    let st = state(&c.pool, vec![fake]);
    sqlx::query(
        r#"INSERT INTO person_follows ("userId", "personId", role, "libraryId", wants, since)
           VALUES (1, 1, 'author', 1, '[{"family":"text"}]', '2999-06-01')"#,
    )
    .execute(&c.pool)
    .await
    .unwrap();
    refresh_follows(&st).await.unwrap();
    assert_eq!(
        c.count("SELECT count(*) FROM media WHERE type = 'book'")
            .await,
        1
    );
}

#[sqlx::test(migrations = false)]
async fn a_file_goes_to_the_folder_of_a_language_specific_want(pool: PgPool) {
    let c = ctx(pool).await;
    let id = c.book().await;
    let extra: i32 = sqlx::query_scalar(
        r#"INSERT INTO library_folders ("libraryId", path) VALUES (1, '/b/extra') RETURNING id"#,
    )
    .fetch_one(&c.pool)
    .await
    .unwrap();
    c.admin(
        "PUT",
        &format!("/api/media/{id}/wants"),
        Some(json!({"wants": [{"family": "text", "language": "fr"}]})),
    )
    .await;
    sqlx::query(r#"UPDATE wants SET "folderId" = $1 WHERE "mediaId" = $2"#)
        .bind(extra)
        .bind(id)
        .execute(&c.pool)
        .await
        .unwrap();
    let f = crate::ingest::books::folder_for(
        &c.pool,
        id,
        fliks_domain::media::family::Family::Text,
        None,
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(f.id, extra);
}

/// A plugin listing the series `9`: volume 1 is held, 2 is dated in the future, 3 is an old dated one, 4 and 5
/// are undated (4 above the highest dated or held position, 5 below it).
fn listed_series() -> (Fake, Namespace) {
    let (mut f, work, _) = sample();
    f.listings.insert(
        "9".into(),
        json!([{"externalId": "1", "position": "1"}, {"externalId": "2", "position": "2"},
               {"externalId": "3", "position": "3"}, {"externalId": "4", "position": "4"},
               {"externalId": "5", "position": "2.5"}]),
    );
    for (id, title, date) in [
        ("2", "Beta", Some("2999-01-01")),
        ("3", "Gamma", Some("2001-05-01")),
        ("4", "Delta", None),
        ("5", "Epsilon", None),
    ] {
        let mut w = json!({"title": title, "authors": [{"name": "Una Roe"}]});
        if let Some(d) = date {
            w["releaseDate"] = json!(d);
        }
        f.works.insert(id.into(), w);
    }
    (f, work)
}

/// The series `9` as collection 1 with one book at position 1, holding the work `1` when `linked`.
async fn followed_series(c: &Ctx, linked: bool) -> i32 {
    let id = c.book().await;
    let link = if linked {
        format!(
            r#"INSERT INTO media_external_ids ("mediaId", kind, provider, value) VALUES ({id}, 'book', 'fliks.sample:work', '1');"#
        )
    } else {
        String::new()
    };
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        r#"INSERT INTO collections (id, name) VALUES (1, 'Cycle');
           INSERT INTO collection_external_ids ("collectionId", provider, value) VALUES (1, 'fliks.sample:series', '9');
           INSERT INTO collection_entries ("collectionId", "mediaId", position) VALUES (1, {id}, 1);
           {link}"#
    )))
    .execute(&c.pool)
    .await
    .unwrap();
    id
}

async fn plugin_works(c: &Ctx) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT value FROM media_external_ids WHERE provider = 'fliks.sample:work' ORDER BY value",
    )
    .fetch_all(&c.pool)
    .await
    .unwrap()
}

#[sqlx::test(migrations = false)]
async fn a_series_watch_adds_the_new_volumes_its_listing_names(pool: PgPool) {
    let c = ctx(pool).await;
    let st = state(&c.pool, vec![listed_series().0]);
    declare(&st).await;
    followed_series(&c, true).await;
    c.st.metadata
        .add_plugin(std::sync::Arc::new(listed_series().0));
    declare(&c.st).await;
    let uri = "/api/collections/1/watch";
    let (s, v) = c.admin("PUT", uri, Some(json!({"libraryId": 1}))).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(c.admin("GET", uri, None).await.1["watch"]["libraryId"], 1);
    refresh_follows(&st).await.unwrap();
    assert_eq!(
        plugin_works(&c).await,
        ["1", "2", "4"],
        "the dated new volume and the undated one above the highest are added, not the old or the lower one"
    );
    assert_eq!(
        c.count(
            "SELECT count(*) FROM editions e JOIN media_external_ids x ON x.\"mediaId\" = e.\"mediaId\" WHERE x.value IN ('2', '4')"
        )
        .await,
        2,
        "every plugin book has an edition"
    );
    assert_eq!(
        c.count("SELECT count(*) FROM collection_entries WHERE \"collectionId\" = 1")
            .await,
        3
    );
    sqlx::query(
        r#"DELETE FROM media WHERE id = (SELECT "mediaId" FROM media_external_ids WHERE value = '2')"#,
    )
    .execute(&c.pool)
    .await
    .unwrap();
    refresh_follows(&st).await.unwrap();
    assert_eq!(
        plugin_works(&c).await,
        ["1", "4"],
        "a deleted volume is not added again"
    );
    assert_eq!(c.admin("DELETE", uri, None).await.0, 204);
}

/// The reader's watch of series `9`, tied to a series request of theirs in `status`.
async fn member_watch(c: &Ctx, status: &str) {
    let request: i32 = sqlx::query_scalar(
        r#"INSERT INTO requests ("userId", "mediaType", kind, provider, "externalId", title, status, wants)
           VALUES (2, 'book', 'add', 'fliks.sample:series', '9', 'Cycle', $1::requests_status_enum,
                   '[{"family":"text","qualityProfileId":1}]') RETURNING id"#,
    )
    .bind(status)
    .fetch_one(&c.pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO series_watches ("userId", "collectionId", "libraryId", wants, "requestId")
           VALUES (2, 1, 1, '[{"family":"text"}]', $1)"#,
    )
    .bind(request)
    .execute(&c.pool)
    .await
    .unwrap();
}

#[sqlx::test(migrations = false)]
async fn a_member_watch_adds_volumes_while_its_request_is_live(pool: PgPool) {
    let c = ctx(pool).await;
    let st = state(&c.pool, vec![listed_series().0]);
    declare(&st).await;
    followed_series(&c, true).await;
    member_watch(&c, "approved").await;
    refresh_follows(&st).await.unwrap();
    assert_eq!(plugin_works(&c).await, ["1", "2", "4"]);

    let (mut grown, _) = listed_series();
    let mut listing = grown.listings["9"].as_array().unwrap().clone();
    listing.push(json!({"externalId": "6", "position": "6"}));
    grown.listings.insert("9".into(), json!(listing));
    grown.works.insert(
        "6".into(),
        json!({"title": "Zeta", "releaseDate": "2999-06-01", "authors": [{"name": "Una Roe"}]}),
    );
    let st = state(&c.pool, vec![grown]);
    declare(&st).await;
    refresh_follows(&st).await.unwrap();
    assert_eq!(
        plugin_works(&c).await,
        ["1", "2", "4", "6"],
        "a later volume is added for a member whose request is live"
    );
}

#[sqlx::test(migrations = false)]
async fn a_member_watch_adds_nothing_once_its_request_is_declined(pool: PgPool) {
    let c = ctx(pool).await;
    let st = state(&c.pool, vec![listed_series().0]);
    declare(&st).await;
    followed_series(&c, true).await;
    member_watch(&c, "declined").await;
    refresh_follows(&st).await.unwrap();
    assert_eq!(plugin_works(&c).await, ["1"]);
}

#[sqlx::test(migrations = false)]
async fn a_series_watch_skips_a_series_whose_plugin_is_down(pool: PgPool) {
    let c = ctx(pool).await;
    let st = state(&c.pool, vec![]);
    declare(&st).await;
    followed_series(&c, true).await;
    c.admin(
        "PUT",
        "/api/collections/1/watch",
        Some(json!({"libraryId": 1})),
    )
    .await;
    refresh_follows(&st).await.unwrap();
    assert_eq!(
        c.count("SELECT count(*) FROM media WHERE type = 'book'")
            .await,
        1
    );
}

#[sqlx::test(migrations = false)]
async fn a_listed_volume_makes_one_book_and_a_position_match_links_no_id(pool: PgPool) {
    let c = ctx(pool).await;
    let (f, work) = listed_series();
    let st = state(&c.pool, vec![f]);
    declare(&st).await;
    let held = followed_series(&c, false).await;
    let make = async |id: &str, at: &str| {
        let v = fliks_domain::books::provider::Volume {
            external_id: id.into(),
            position: at.into(),
        };
        crate::media::service::book_import::create_volume(
            &st,
            1,
            work,
            &v,
            1,
            &crate::libraries::Visibility::in_libs(vec![1]),
            None,
            Some(1),
            false,
            None,
        )
        .await
        .unwrap()
        .unwrap()
    };
    assert_eq!(make("1", "1").await, (held, false), "held by its position");
    assert!(
        plugin_works(&c).await.is_empty(),
        "a position match links no id"
    );
    let (two, created) = make("2", "2").await;
    assert!(created);
    assert_eq!(make("2", "2").await, (two, false), "one book per work");
    refresh_follows(&st).await.unwrap();
    assert_eq!(
        plugin_works(&c).await,
        ["2"],
        "a refresh of a held work adds nothing"
    );
}

#[sqlx::test(migrations = false)]
async fn a_watch_links_a_series_through_a_member_isbn_or_answers_not_listable(pool: PgPool) {
    let c = ctx(pool).await;
    let (f, _) = listed_series();
    let f = f.find(Namespace::ISBN, ISBN, "1");
    c.st.metadata.add_plugin(std::sync::Arc::new(f));
    declare(&c.st).await;
    let book = c.book().await;
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        r#"INSERT INTO collections (id, name) VALUES (3, 'Cycle'), (4, 'Nowhere'), (5, 'Listed only');
           INSERT INTO collection_entries ("collectionId", "mediaId", position) VALUES (3, {book}, 1), (4, {book}, 1);
           INSERT INTO editions (id, "mediaId", family) VALUES (700, {book}, 'text');
           INSERT INTO edition_external_ids ("editionId", "mediaId", provider, value) VALUES (700, {book}, 'isbn', '{ISBN}');
           INSERT INTO collection_external_ids ("collectionId", provider, value) VALUES (5, 'fliks.sample:series', '9')"#
    )))
    .execute(&c.pool)
    .await
    .unwrap();
    let put = |id: i32| format!("/api/collections/{id}/watch");
    let body = Some(json!({"libraryId": 1}));
    let (s, v) = c.admin("PUT", &put(4), body.clone()).await;
    assert_eq!(s, 400, "{v}");
    assert!(
        v["message"]
            .to_string()
            .contains("errors.series_not_listable")
    );
    let (s, _) = c.admin("PUT", &put(5), body.clone()).await;
    assert_eq!(
        s, 200,
        "a collection with a series id and no book can be watched"
    );
    sqlx::query(r#"DELETE FROM collection_external_ids WHERE "collectionId" = 5"#)
        .execute(&c.pool)
        .await
        .unwrap();
    let (s, _) = c.admin("PUT", &put(3), body).await;
    assert_eq!(s, 200);
    let linked: Vec<(String, String)> = sqlx::query_as(
        r#"SELECT provider, value FROM collection_external_ids WHERE "collectionId" = 3"#,
    )
    .fetch_all(&c.pool)
    .await
    .unwrap();
    assert_eq!(linked, [("fliks.sample:series".to_owned(), "9".to_owned())]);
}

#[sqlx::test(migrations = false)]
async fn an_import_of_a_plugin_work_gets_an_edition_and_a_series_id_is_refused(pool: PgPool) {
    let c = ctx(pool).await;
    c.st.metadata
        .add_plugin(std::sync::Arc::new(listed_series().0));
    declare(&c.st).await;
    let wants = json!([{"family": "text", "language": "fr", "qualityProfileId": 1}]);
    let import = |ns: &str, id: &str| json!({"type": "book", "provider": ns, "externalId": id, "libraryId": 1, "wants": wants});
    let (s, v) = c
        .admin(
            "POST",
            "/api/media/import",
            Some(import("fliks.sample:work", "1")),
        )
        .await;
    assert_eq!(s, 201, "{v}");
    let id = v["id"].as_i64().unwrap();
    let editions: i64 = sqlx::query_scalar(r#"SELECT count(*) FROM editions WHERE "mediaId" = $1"#)
        .bind(id)
        .fetch_one(&c.pool)
        .await
        .unwrap();
    assert_eq!(editions, 1);
    let (s, v) = c
        .admin(
            "POST",
            "/api/media/import",
            Some(import("fliks.sample:series", "9")),
        )
        .await;
    assert_eq!(s, 400, "{v}");
    assert!(
        v["message"]
            .to_string()
            .contains("errors.series_id_not_a_work")
    );
}

#[sqlx::test(migrations = false)]
async fn an_import_creates_the_book_with_the_chosen_wants(pool: PgPool) {
    let c = ctx(pool).await;
    let body = json!({"type": "book", "provider": "openlibrary", "externalId": "OL9W", "libraryId": 1,
                      "wants": [{"family": "text", "language": "fr", "qualityProfileId": 1},
                                {"family": "audio", "language": "en", "qualityProfileId": 2}]});
    let (s, v) = c.admin("POST", "/api/media/import", Some(body)).await;
    assert_eq!(s, 201, "{v}");
    let id = v["id"].as_i64().unwrap();
    let (_, w) = c
        .admin("GET", &format!("/api/media/{id}/wants"), None)
        .await;
    assert_eq!(
        wants_of(&w),
        vec![
            ("audio".into(), Some("en".into())),
            ("text".into(), Some("fr".into()))
        ]
    );
    let bad = json!({"type": "book", "provider": "openlibrary", "externalId": "OL8W", "wants": [{"family": "video"}]});
    assert_eq!(c.admin("POST", "/api/media/import", Some(bad)).await.0, 400);
    for (wants, message) in [
        (None, "wants must be an array"),
        (
            Some(json!([{"family": "text"}])),
            "A quality profile is required",
        ),
    ] {
        let mut body = json!({"type": "book", "provider": "openlibrary", "externalId": "OL8W", "libraryId": 1});
        if let Some(w) = wants {
            body["wants"] = w;
        }
        let (s, v) = c.admin("POST", "/api/media/import", Some(body)).await;
        assert_eq!(s, 400, "{v}");
        assert_eq!(v["message"], json!([message]));
    }
    let movie = |q: Value| json!({"type": "movie", "externalId": "1", "libraryId": 2, "qualityProfileId": q});
    for (q, message) in [
        (json!(null), json!(["A quality profile is required"])),
        (
            json!(0),
            json!(["qualityProfileId must not be less than 1"]),
        ),
        (json!(1), json!("Quality profile #1 not found")),
    ] {
        let (s, v) = c.admin("POST", "/api/media/import", Some(movie(q))).await;
        assert_eq!((s, &v["message"]), (400, &message));
    }
}
