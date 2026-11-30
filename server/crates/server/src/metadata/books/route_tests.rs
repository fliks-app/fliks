//! The book metadata routes against fake providers (`docs/spec/book-metadata.md` rules 18-25).
use super::tests::{Fake, ISBN, anchor, state};
use crate::auth::testing as session;
use crate::sync::MutexExt;
use crate::{media, state::AppState};
use axum::{Router, body::Body, http::Request};
use fliks_domain::{external_id::Namespace, media::kind::MediaKind, metadata::limiter::Priority};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

struct Ctx {
    app: Router,
    admin: String,
    reader: String,
    pool: PgPool,
}

fn work_hit() -> Value {
    json!({"externalId": "OL1W", "title": "Alpha", "subtitle": "Sub", "authors": [{"name": "Una Roe", "id": "OL7A"}],
           "year": 1999, "posterUrl": "http://img/a.jpg", "series": [{"name": "Cycle", "position": 2}],
           "editionCount": 7, "publisher": "Pub", "pageCount": 320})
}

fn editions() -> Vec<Value> {
    vec![
        json!({"externalId": "OL5M", "title": "Alpha", "publisher": "Pub", "format": "EPUB", "language": "fre",
               "isbn13": [ISBN], "pageCount": 320, "releaseDate": "2001-05"}),
        json!({"externalId": "OL6M", "format": "m4b", "narrators": [{"name": "Vic Voice"}], "asin": "B000000001"}),
    ]
}

/// Library 1 takes books and is readable by `reader` (media.read only); library 2 is not.
async fn ctx(pool: PgPool, fakes: Vec<Fake>) -> (Ctx, AppState) {
    crate::db::migrate(&pool).await.unwrap();
    let st = state(&pool, fakes);
    sqlx::raw_sql(
        r#"
        INSERT INTO roles (id, name, permissions, "isDefault") VALUES (1, 'R', '["media.read"]', false);
        INSERT INTO users (id, username, "isAdmin", "roleId") VALUES (1, 'admin', true, NULL), (2, 'reader', false, 1);
        INSERT INTO libraries (id, name, "mediaTypes") VALUES (1, 'Books', '["book"]'), (2, 'Other', '["book"]');
        INSERT INTO library_folders ("libraryId", path) VALUES (1, '/b/one'), (2, '/b/two');
        INSERT INTO quality_profiles (id, name, family, cutoff, items)
          VALUES (1, 'Text', 'text', 1, '[]'), (2, 'Audio', 'audio', 1, '[]') ON CONFLICT (id) DO UPDATE SET name = EXCLUDED.name, family = EXCLUDED.family, cutoff = EXCLUDED.cutoff, items = EXCLUDED.items;
        INSERT INTO library_user_access ("libraryId", "userId") VALUES (1, 2);
        "#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let c = Ctx {
        admin: session::token(&st, 1, "admin").await,
        reader: session::token(&st, 2, "reader").await,
        app: crate::metadata::router()
            .merge(media::router())
            .merge(crate::collections::router())
            .merge(crate::persons::router())
            .with_state(st.clone()),
        pool,
    };
    (c, st)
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
            .header("x-fliks-kinds", "movie,series,book,comic,album")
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

    async fn get(&self, uri: &str) -> (u16, Value) {
        self.call(&self.admin, "GET", uri, None).await
    }

    async fn book(&self, library: i32) -> i32 {
        sqlx::query_scalar(r#"INSERT INTO media (title, type, "libraryId") VALUES ('Untitled', 'book', $1) RETURNING id"#)
            .bind(library)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    /// A new person credited as author of each media given.
    async fn author(&self, name: &str, media: &[i32]) -> i32 {
        let p: i32 = sqlx::query_scalar("INSERT INTO persons (name) VALUES ($1) RETURNING id")
            .bind(name)
            .fetch_one(&self.pool)
            .await
            .unwrap();
        for m in media {
            sqlx::query(r#"INSERT INTO media_credits ("mediaId", "personId", role, position) VALUES ($1, $2, 'author', 0)"#)
                .bind(m)
                .bind(p)
                .execute(&self.pool)
                .await
                .unwrap();
        }
        p
    }

    async fn edition(&self, media: i32, family: &str) -> i32 {
        sqlx::query_scalar(
            r#"INSERT INTO editions ("mediaId", family) VALUES ($1, $2) RETURNING id"#,
        )
        .bind(media)
        .bind(family)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }
}

fn full_anchor() -> Fake {
    let mut ol = anchor();
    ol.found = vec![work_hit(), json!({"title": "no id"})];
    ol.children.insert("OL1W".into(), editions());
    ol.works.insert("OL2W".into(), json!({"title": "Beta"}));
    ol
}

#[sqlx::test(migrations = false)]
async fn the_providers_route_lists_the_book_providers(pool: PgPool) {
    let (c, _) = ctx(pool, vec![anchor()]).await;
    let (_, v) = c.get("/api/metadata/providers").await;
    assert_eq!(
        v["serving"]["book"],
        json!([{"provider": "openlibrary", "label": "Open Library"}])
    );
}

#[sqlx::test(migrations = false)]
async fn search_maps_hits_and_marks_owned_works(pool: PgPool) {
    let (c, _) = ctx(pool, vec![full_anchor()]).await;
    let owned = c.book(1).await;
    sqlx::query(r#"INSERT INTO media_external_ids ("mediaId", kind, provider, value) VALUES ($1, 'book', 'openlibrary', 'OL1W')"#)
        .bind(owned)
        .execute(&c.pool)
        .await
        .unwrap();
    let (s, v) = c.get("/api/metadata/search/book?q=alpha").await;
    let mut v = v;
    crate::images::guard::unkey_json(&mut v);
    assert_eq!(s, 200, "{v}");
    assert_eq!(
        v,
        json!([{"provider": "openlibrary", "externalId": "OL1W", "mediaType": "book", "title": "Alpha",
                "subtitle": "Sub", "authors": ["Una Roe"], "year": 1999, "posterUrl": "http://img/a.jpg",
                "series": {"name": "Cycle", "position": "2"}, "editionCount": 7, "publisher": "Pub", "pageCount": 320, "existingMediaId": owned, "state": "wanted", "requestStatus": null, "othersRequestStatus": null}])
    );
    let (_, v) = c
        .get("/api/metadata/search/book?title=alpha&author=roe")
        .await;
    assert_eq!(v[0]["existingMediaId"], owned);
}

#[sqlx::test(migrations = false)]
async fn search_hides_a_work_held_in_an_unreadable_library(pool: PgPool) {
    let (c, _) = ctx(pool, vec![full_anchor()]).await;
    let hidden = c.book(2).await;
    sqlx::query(r#"INSERT INTO media_external_ids ("mediaId", kind, provider, value) VALUES ($1, 'book', 'openlibrary', 'OL1W')"#)
        .bind(hidden)
        .execute(&c.pool)
        .await
        .unwrap();
    let (_, v) = c
        .call(&c.reader, "GET", "/api/metadata/search/book?q=a", None)
        .await;
    assert_eq!(
        v[0]["existingMediaId"],
        Value::Null,
        "library 2 is hidden from the reader"
    );
    let (_, v) = c.get("/api/metadata/search/book?q=a").await;
    assert_eq!(v[0]["existingMediaId"], hidden);
}

#[sqlx::test(migrations = false)]
async fn search_validates_and_falls_back(pool: PgPool) {
    let mut gb = Fake::new(Namespace::GOOGLEBOOKS);
    gb.found = vec![json!({"externalId": "gb1", "title": "Gamma", "authors": ["Sol"]})];
    let mut ol = full_anchor();
    ol.found = vec![];
    let (c, _) = ctx(pool, vec![ol, gb]).await;
    assert_eq!(c.get("/api/metadata/search/book").await, (200, json!([])));
    assert_eq!(c.get("/api/metadata/search/book?page=0&q=a").await.0, 400);
    assert_eq!(c.get("/api/metadata/search/book?page=x&q=a").await.0, 400);
    assert_eq!(
        c.get("/api/metadata/search/book?provider=tmdb&q=a").await.0,
        400
    );
    assert_eq!(
        c.call("bad", "GET", "/api/metadata/search/book?q=a", None)
            .await
            .0,
        401
    );
    let (_, v) = c.get("/api/metadata/search/book?q=a").await;
    assert_eq!(
        (v[0]["provider"].as_str(), v[0]["externalId"].as_str()),
        (Some("googlebooks"), Some("gb1"))
    );
    assert_eq!(v[0]["authors"], json!(["Sol"]));
    let (_, v) = c
        .get("/api/metadata/search/book?q=a&provider=openlibrary")
        .await;
    assert_eq!(v[0]["provider"], "googlebooks");
}

#[sqlx::test(migrations = false)]
async fn search_names_an_audible_hit_by_its_asin_and_finds_the_held_edition(pool: PgPool) {
    let mut audible = Fake::new(Namespace::AUDIBLE);
    audible.found =
        vec![json!({"externalId": "B000000001", "title": "Alpha", "authors": ["Una Roe"]})];
    let mut ol = full_anchor();
    ol.found = vec![];
    let (c, _) = ctx(pool, vec![ol, audible]).await;
    let (_, v) = c.get("/api/metadata/search/book?q=a").await;
    assert_eq!(
        (v[0]["provider"].as_str(), v[0]["externalId"].as_str()),
        (Some("asin"), Some("B000000001"))
    );
    assert_eq!(
        v[0]["existingMediaId"],
        Value::Null,
        "library 2 is hidden from the reader"
    );
    let owned = c.book(1).await;
    let e = c.edition(owned, "audio").await;
    sqlx::query(r#"INSERT INTO edition_external_ids ("editionId", "mediaId", provider, value) VALUES ($1, $2, 'asin', 'B000000001')"#)
        .bind(e)
        .bind(owned)
        .execute(&c.pool)
        .await
        .unwrap();
    let (_, v) = c.get("/api/metadata/search/book?q=a").await;
    assert_eq!(v[0]["existingMediaId"], owned);
}

#[sqlx::test(migrations = false)]
async fn search_asks_the_preferred_provider_of_the_media_first(pool: PgPool) {
    let mut gb = Fake::new(Namespace::GOOGLEBOOKS);
    gb.found = vec![json!({"externalId": "gb1", "title": "Gamma", "authors": ["Sol"]})];
    let (c, _) = ctx(pool, vec![full_anchor(), gb]).await;
    let m = c.book(1).await;
    sqlx::query(r#"UPDATE libraries SET "preferredProvider" = 'googlebooks' WHERE id = 1"#)
        .execute(&c.pool)
        .await
        .unwrap();
    let (_, v) = c.get("/api/metadata/search/book?q=a").await;
    assert_eq!(v[0]["provider"], "openlibrary");
    let (_, v) = c
        .get(&format!("/api/metadata/search/book?q=a&mediaId={m}"))
        .await;
    assert_eq!(v[0]["provider"], "googlebooks");
}

#[sqlx::test(migrations = false)]
async fn search_answers_503_when_every_provider_fails(pool: PgPool) {
    let mut ol = full_anchor();
    ol.broken = true;
    let (c, _) = ctx(pool, vec![ol]).await;
    assert_eq!(c.get("/api/metadata/search/book?q=a").await.0, 503);
}

#[sqlx::test(migrations = false)]
async fn preview_describes_the_work_and_its_editions(pool: PgPool) {
    let (c, _) = ctx(pool, vec![full_anchor()]).await;
    let (s, v) = c.get("/api/metadata/openlibrary/book/OL1W").await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(
        (
            v["title"].as_str(),
            v["description"].as_str(),
            v["editionCount"].as_i64()
        ),
        (Some("Alpha"), Some("OL text"), Some(2))
    );
    assert_eq!(v["subjects"], json!(["Novel"]));
    assert_eq!(v["unofficial"], false);
    assert_eq!(
        v["editions"][0],
        json!({"provider": "openlibrary", "externalId": "OL5M", "family": "text", "format": "epub", "language": "fre",
               "title": "Alpha", "publisher": "Pub", "published": "2001-05", "isbn13": [ISBN], "asin": null,
               "coverUrl": null, "narrators": [], "durationSeconds": null, "pageCount": 320})
    );
    assert_eq!(
        (
            v["editions"][1]["family"].as_str(),
            v["editions"][1]["narrators"].clone()
        ),
        (Some("audio"), json!(["Vic Voice"]))
    );
    assert_eq!(c.get("/api/metadata/openlibrary/book/OL9W").await.0, 404);
    assert_eq!(c.get("/api/metadata/openlibrary/book/OL1M").await.0, 400);
    assert_eq!(c.get("/api/metadata/googlebooks/book/OL1W").await.0, 400);
    assert_eq!(c.get("/api/metadata/tmdb/book/OL1W").await.0, 400);
}

#[sqlx::test(migrations = false)]
async fn preview_takes_an_edition_cover_when_the_work_has_none(pool: PgPool) {
    let mut ol = full_anchor();
    ol.works.insert("OL3W".into(), json!({"title": "Gamma"}));
    ol.children.insert(
        "OL3W".into(),
        vec![
            json!({"externalId": "OL7M", "title": "Gamma"}),
            json!({"externalId": "OL8M", "title": "Gamma", "posterUrl": "http://img/e.jpg"}),
        ],
    );
    let (c, _) = ctx(pool, vec![ol]).await;
    let (s, v) = c.get("/api/metadata/openlibrary/book/OL3W").await;
    let mut v = v;
    crate::images::guard::unkey_json(&mut v);
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["posterUrl"], "http://img/e.jpg");
}

fn import(extra: Value) -> Value {
    let mut b = json!({"type": "book", "provider": "openlibrary", "externalId": "OL1W",
        "wants": [{"family": "text", "qualityProfileId": 1}, {"family": "audio", "qualityProfileId": 2}]});
    b.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    b
}

#[sqlx::test(migrations = false)]
async fn import_creates_the_book_and_links_the_work(pool: PgPool) {
    let (c, _) = ctx(pool, vec![full_anchor()]).await;
    let (s, v) = c.get("/api/media").await;
    assert_eq!((s, v["total"].as_i64()), (200, Some(0)));
    let (s, v) = c
        .call(
            &c.admin,
            "POST",
            "/api/media/import",
            Some(import(json!({"libraryId": 1}))),
        )
        .await;
    assert_eq!(s, 201, "{v}");
    assert_eq!(
        (
            v["type"].as_str(),
            v["title"].as_str(),
            v["libraryId"].as_i64()
        ),
        (Some("book"), Some("Alpha"), Some(1))
    );
    assert_eq!(v["folderName"], "Alpha");
    assert_eq!(v["book"]["authors"][0]["name"], "Una Roe");
    assert_eq!(v["book"]["series"][0]["name"], "Cycle");
    let id = v["id"].as_i64().unwrap();
    let (_, src) = c.get(&format!("/api/media/{id}/sources")).await;
    assert_eq!(
        src["work"],
        json!({"provider": "openlibrary", "value": "OL1W"})
    );
    let wants: i64 = sqlx::query_scalar("SELECT count(*) FROM wants WHERE \"mediaId\" = $1")
        .bind(id as i32)
        .fetch_one(&c.pool)
        .await
        .unwrap();
    assert_eq!(wants, 2);
    let (s, v) = c
        .call(
            &c.admin,
            "POST",
            "/api/media/import",
            Some(import(json!({}))),
        )
        .await;
    assert_eq!(
        (s, v["message"].as_str()),
        (409, Some("This title is already in the library"))
    );
}

#[sqlx::test(migrations = false)]
async fn import_records_the_chosen_folder_on_both_wants(pool: PgPool) {
    let (c, _) = ctx(pool, vec![full_anchor()]).await;
    let second: i32 = sqlx::query_scalar(
        r#"INSERT INTO library_folders ("libraryId", path) VALUES (1, '/b/extra') RETURNING id"#,
    )
    .fetch_one(&c.pool)
    .await
    .unwrap();
    let (s, v) = c
        .call(
            &c.admin,
            "POST",
            "/api/media/import",
            Some(import(json!({"libraryId": 1, "folderId": second}))),
        )
        .await;
    assert_eq!(s, 201, "{v}");
    let rows: Vec<(String, Option<i32>)> = sqlx::query_as(
        r#"SELECT family, "folderId" FROM wants WHERE "mediaId" = $1 ORDER BY family"#,
    )
    .bind(v["id"].as_i64().unwrap() as i32)
    .fetch_all(&c.pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|(_, f)| *f == Some(second)), "{rows:?}");
}

#[sqlx::test(migrations = false)]
async fn import_validates_before_it_writes(pool: PgPool) {
    let (c, _) = ctx(pool, vec![full_anchor()]).await;
    let post = |b: Value| c.call(&c.admin, "POST", "/api/media/import", Some(b));
    let (s, v) = post(import(json!({"libraryId": 1, "folderId": 2}))).await;
    assert_eq!(
        (s, v["message"].as_str()),
        (400, Some("errors.folder_not_in_library"))
    );
    assert_eq!(
        post(import(json!({"libraryId": 1, "folderId": 1}))).await.0,
        201
    );
    assert_eq!(
        post(import(
            json!({"externalId": "OL2W", "libraryId": 1, "qualityProfileId": 1})
        ))
        .await
        .0,
        400
    );
    assert_eq!(post(import(json!({"externalId": "OL1M"}))).await.0, 400);
    let partial = json!([{"family": "text", "qualityProfileId": 1}, {"family": "audio"}]);
    let (s, v) = post(import(
        json!({"libraryId": 1, "externalId": "OL2W", "wants": partial}),
    ))
    .await;
    assert_eq!(
        (s, &v["message"]),
        (400, &json!(["A quality profile is required"]))
    );
    let no_wants =
        json!({"type": "book", "provider": "openlibrary", "externalId": "OL2W", "libraryId": 1});
    let (s, v) = post(no_wants).await;
    assert_eq!(
        (s, &v["message"]),
        (400, &json!(["wants must be an array"]))
    );
    assert_eq!(
        post(import(
            json!({"provider": "googlebooks", "externalId": "x"})
        ))
        .await
        .0,
        400
    );
    assert_eq!(
        post(import(json!({"libraryId": 99, "externalId": "OL2W"})))
            .await
            .0,
        404
    );
    assert_eq!(
        c.call(
            &c.reader,
            "POST",
            "/api/media/import",
            Some(import(json!({"libraryId": 1})))
        )
        .await
        .0,
        403
    );
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM media")
        .fetch_one(&c.pool)
        .await
        .unwrap();
    assert_eq!(n, 1);
}

#[sqlx::test(migrations = false)]
async fn a_failed_import_leaves_no_book(pool: PgPool) {
    let (c, _) = ctx(pool, vec![full_anchor()]).await;
    let (s, _) = c
        .call(
            &c.admin,
            "POST",
            "/api/media/import",
            Some(import(json!({"externalId": "OL9W", "libraryId": 1}))),
        )
        .await;
    assert_eq!(s, 404);
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM media")
        .fetch_one(&c.pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
}

fn sources_uri(id: i32) -> String {
    format!("/api/media/{id}/sources")
}

#[sqlx::test(migrations = false)]
async fn the_work_is_identified_and_never_put(pool: PgPool) {
    let (c, _) = ctx(pool, vec![full_anchor()]).await;
    let a = c.book(1).await;
    let (s, v) = c
        .call(
            &c.admin,
            "POST",
            &format!("/api/media/{a}/identify"),
            Some(json!({"provider": "openlibrary", "externalId": "OL1W"})),
        )
        .await;
    assert_eq!(s, 201, "{v}");
    let put = json!({"level": "work", "provider": "openlibrary", "value": "OL2W"});
    let (s, _) = c.call(&c.admin, "PUT", &sources_uri(a), Some(put)).await;
    assert_eq!(s, 400);
    let (_, v) = c.get(&sources_uri(a)).await;
    assert_eq!(v["work"]["value"], "OL1W");
    let (s, v) = c
        .call(
            &c.admin,
            "DELETE",
            &format!(
                "{}?level=work&provider=openlibrary&value=OL1W",
                sources_uri(a)
            ),
            None,
        )
        .await;
    assert_eq!((s, v["work"].clone()), (200, Value::Null));
}

#[sqlx::test(migrations = false)]
async fn edition_ids_are_added_replaced_and_removed(pool: PgPool) {
    let (c, _) = ctx(pool, vec![full_anchor()]).await;
    let media = c.book(1).await;
    let ed = c.edition(media, "audio").await;
    let uri = sources_uri(media);
    let put = |p: &str, v: &str| {
        c.call(
            &c.admin,
            "PUT",
            &uri,
            Some(json!({"level": "edition", "editionId": ed, "provider": p, "value": v})),
        )
    };
    // no work yet: the id is stored, nothing is read
    let (s, v) = put("asin", "B000000001").await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(
        v["editions"],
        json!([{"editionId": ed, "ids": [{"provider": "asin", "value": "B000000001"}]}])
    );
    c.call(
        &c.admin,
        "POST",
        &format!("/api/media/{media}/identify"),
        Some(json!({"provider": "openlibrary", "externalId": "OL1W"})),
    )
    .await;
    let (_, v) = put("asin", "B000000002").await;
    assert_eq!(
        v["editions"][0]["ids"],
        json!([{"provider": "asin", "value": "B000000002"}])
    );
    let (_, v) = put("isbn", ISBN).await;
    let ids = &v["editions"][0]["ids"];
    assert!(
        ids.as_array()
            .unwrap()
            .contains(&json!({"provider": "isbn", "value": ISBN})),
        "{ids}"
    );
    let (_, v) = c
        .call(
            &c.admin,
            "DELETE",
            &format!("{uri}?level=edition&editionId={ed}&provider=isbn&value={ISBN}"),
            None,
        )
        .await;
    assert!(!v["editions"][0]["ids"].to_string().contains(ISBN), "{v}");
}

#[sqlx::test(migrations = false)]
async fn sources_check_access_kind_and_input(pool: PgPool) {
    let (c, _) = ctx(pool, vec![full_anchor()]).await;
    let (mine, hidden) = (c.book(1).await, c.book(2).await);
    let movie: i32 = sqlx::query_scalar(
        r#"INSERT INTO media (title, type, "libraryId") VALUES ('M', 'movie', 1) RETURNING id"#,
    )
    .fetch_one(&c.pool)
    .await
    .unwrap();
    let ed = c.edition(hidden, "text").await;
    let work = json!({"level": "work", "provider": "openlibrary", "value": "OL1W"});
    assert_eq!(
        c.call(&c.reader, "GET", &sources_uri(mine), None).await.0,
        200
    );
    assert_eq!(
        c.call(&c.reader, "PUT", &sources_uri(mine), Some(work.clone()))
            .await
            .0,
        403
    );
    assert_eq!(
        c.call(&c.reader, "GET", &sources_uri(hidden), None).await.0,
        404
    );
    assert_eq!(
        c.call(&c.admin, "GET", &sources_uri(movie), None).await.0,
        400
    );
    let bad = [
        json!({"level": "work", "provider": "asin", "value": "B000000001"}),
        json!({"level": "work", "provider": "openlibrary", "value": "OL1M"}),
        json!({"level": "work", "editionId": 1, "provider": "openlibrary", "value": "OL1W"}),
        json!({"level": "edition", "provider": "isbn", "value": ISBN}),
        json!({"level": "edition", "editionId": ed, "provider": "isbn", "value": "123"}),
        json!({"level": "edition", "editionId": ed, "provider": "audible", "value": "B000000001"}),
        json!({"level": "volume", "provider": "isbn", "value": ISBN}),
        json!({"level": "work", "provider": "openlibrary", "value": "OL1W", "extra": 1}),
    ];
    for b in bad {
        assert_eq!(
            c.call(&c.admin, "PUT", &sources_uri(mine), Some(b.clone()))
                .await
                .0,
            400,
            "{b}"
        );
    }
    let (s, v) = c
        .call(
            &c.admin,
            "PUT",
            &sources_uri(mine),
            Some(json!({"level": "edition", "editionId": ed, "provider": "isbn", "value": ISBN})),
        )
        .await;
    assert_eq!(
        (s, v["message"].as_str()),
        (404, Some(&*format!("Edition #{ed} not found")))
    );
}

#[sqlx::test(migrations = false)]
async fn identify_links_the_work_of_a_book_and_refuses_one_another_book_holds(pool: PgPool) {
    let (c, _) = ctx(pool, vec![full_anchor()]).await;
    let (a, b) = (c.book(1).await, c.book(1).await);
    let identify = async |id: i32, body: Value| {
        c.call(
            &c.admin,
            "POST",
            &format!("/api/media/{id}/identify"),
            Some(body),
        )
        .await
    };
    let (s, v) = identify(a, json!({"provider": "openlibrary", "externalId": "OL1W"})).await;
    assert_eq!(s, 201, "{v}");
    let (_, v) = c.get(&sources_uri(a)).await;
    assert_eq!(v["work"]["value"], "OL1W");
    let (s, _) = identify(b, json!({"provider": "openlibrary", "externalId": "OL1W"})).await;
    assert_eq!(s, 409);
    let (s, _) = identify(b, json!({"tmdbId": 5})).await;
    assert_eq!(s, 400);
}

#[sqlx::test(migrations = false)]
async fn identify_takes_an_asin_from_an_audible_hit(pool: PgPool) {
    let mut ol = full_anchor();
    ol = ol.find(Namespace::ASIN, "B000000001", "OL1W");
    let (c, _) = ctx(pool, vec![ol, Fake::new(Namespace::AUDIBLE)]).await;
    let a = c.book(1).await;
    let (s, v) = c
        .call(
            &c.admin,
            "POST",
            &format!("/api/media/{a}/identify"),
            Some(json!({"provider": "asin", "externalId": "B000000001"})),
        )
        .await;
    assert_eq!(s, 201, "{v}");
    let (_, v) = c.get(&sources_uri(a)).await;
    assert_eq!(v["work"]["value"], "OL1W");
}

#[sqlx::test(migrations = false)]
async fn attaching_a_work_another_book_holds_writes_nothing(pool: PgPool) {
    let (c, st) = ctx(pool, vec![full_anchor()]).await;
    let (a, b) = (c.book(1).await, c.book(1).await);
    let m = super::identify::BookMatch {
        work: "OL1W".into(),
        edition: vec![],
        confidence: 100,
    };
    let go = fliks_domain::metadata::limiter::Priority::Interactive;
    super::link::attach(&st, a, None, &m, go).await.unwrap();
    super::link::attach(&st, b, None, &m, go).await.unwrap();
    let title: String = sqlx::query_scalar("SELECT title FROM media WHERE id = $1")
        .bind(b)
        .fetch_one(&c.pool)
        .await
        .unwrap();
    assert_eq!(title, "Untitled");
    assert!(
        super::link::stored(&c.pool, b, None)
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrations = false)]
async fn a_held_book_is_named_only_to_a_reader_of_its_library(pool: PgPool) {
    let (c, _) = ctx(pool, vec![full_anchor()]).await;
    let hidden = c.book(2).await;
    sqlx::query(r#"INSERT INTO media_external_ids ("mediaId", kind, provider, value) VALUES ($1, 'book', 'openlibrary', 'OL1W')"#)
        .bind(hidden)
        .execute(&c.pool)
        .await
        .unwrap();
    async fn held(pool: &PgPool, readable: &[i32]) -> sqlx::Result<Option<i32>> {
        match super::held(pool, Namespace::OPENLIBRARY, "OL1W", &[], None).await? {
            Some(h) => Ok(h
                .readable_in(
                    pool,
                    &crate::libraries::Visibility::in_libs(readable.to_vec()),
                )
                .await?
                .map(|h| h.media)),
            None => Ok(None),
        }
    }
    assert_eq!(held(&c.pool, &[1]).await.unwrap(), None);
    assert_eq!(held(&c.pool, &[1, 2]).await.unwrap(), Some(hidden));
}

#[sqlx::test(migrations = false)]
async fn search_goes_on_to_the_next_provider_when_every_hit_is_dropped(pool: PgPool) {
    let mut ol = anchor();
    ol.found = vec![json!({"title": "no id"})];
    let mut gb = Fake::new(Namespace::GOOGLEBOOKS);
    gb.found = vec![json!({"externalId": "gb1", "title": "Gamma", "authors": ["Sol"]})];
    let (c, _) = ctx(pool, vec![ol, gb]).await;
    let (_, v) = c.get("/api/metadata/search/book?q=a").await;
    assert_eq!(v[0]["provider"], "googlebooks");
}

#[sqlx::test(migrations = false)]
async fn the_bibliography_lists_the_anchor_works_of_an_author(pool: PgPool) {
    let mut ol = full_anchor();
    ol.found
        .push(json!({"externalId": "OL3W", "title": "Homonym",
        "authors": [{"name": "Una Roe", "id": "OL9A"}]}));
    let calls = ol.calls.clone();
    let (c, _) = ctx(pool, vec![ol]).await;
    let owned = c.book(2).await;
    sqlx::raw_sql(
        r#"
        INSERT INTO persons (id, name) VALUES (1, 'Una Roe'), (2, 'Asin Only'), (3, 'No Id');
        INSERT INTO person_external_ids ("personId", provider, value) VALUES
          (1, 'openlibrary', 'OL7A'), (2, 'asin', 'B000000001');
        "#,
    )
    .execute(&c.pool)
    .await
    .unwrap();
    sqlx::query(r#"INSERT INTO media_external_ids ("mediaId", kind, provider, value) VALUES ($1, 'book', 'openlibrary', 'OL1W')"#)
        .bind(owned)
        .execute(&c.pool)
        .await
        .unwrap();
    let (s, v) = c.get("/api/persons/1/bibliography").await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v.as_array().unwrap().len(), 1, "the homonym is dropped");
    assert_eq!(v[0]["externalId"], "OL1W");
    assert_eq!(v[0]["existingMediaId"], owned);
    let (_, v) = c
        .call(&c.reader, "GET", "/api/persons/1/bibliography", None)
        .await;
    assert_eq!(
        v[0]["existingMediaId"],
        Value::Null,
        "library 2 is hidden from the reader"
    );
    let searches = calls.lock_clean().len();
    assert_eq!(c.get("/api/persons/2/bibliography").await, (200, json!([])));
    assert_eq!(c.get("/api/persons/3/bibliography").await, (200, json!([])));
    assert_eq!(c.get("/api/persons/9/bibliography").await.0, 404);
    assert_eq!(calls.lock_clean().len(), searches, "no provider call");
}

#[sqlx::test(migrations = false)]
async fn the_bibliography_fails_with_the_anchor(pool: PgPool) {
    let mut ol = full_anchor();
    ol.broken = true;
    let (c, _) = ctx(pool, vec![ol]).await;
    sqlx::raw_sql(
        r#"INSERT INTO persons (id, name) VALUES (1, 'Una Roe');
        INSERT INTO person_external_ids ("personId", provider, value) VALUES (1, 'openlibrary', 'OL7A');"#,
    )
    .execute(&c.pool)
    .await
    .unwrap();
    assert_eq!(c.get("/api/persons/1/bibliography").await.0, 503);
}

async fn series_rows(c: &Ctx, media: i32) -> Vec<String> {
    sqlx::query_scalar(
        r#"SELECT c.name || '|' || COALESCE(e.position::text, '') || '|' || COALESCE(e."positionLabel", '')
           FROM collection_entries e JOIN collections c ON c.id = e."collectionId"
           WHERE e."mediaId" = $1 ORDER BY 1"#,
    )
    .bind(media)
    .fetch_all(&c.pool)
    .await
    .unwrap()
}

#[sqlx::test(migrations = false)]
async fn a_series_is_set_changed_and_removed_by_hand(pool: PgPool) {
    let (c, _) = ctx(pool, vec![]).await;
    let (a, b) = (c.book(1).await, c.book(1).await);
    c.author("Una Roe", &[a, b]).await;
    let uri = format!("/api/media/{a}/series");
    let put = |name: &str, position: Value| json!({"name": name, "position": position});

    let (s, v) = c
        .call(&c.admin, "PUT", &uri, Some(put(" Saga ", json!("2"))))
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["series"]["name"], "Saga");
    assert_eq!(v["series"]["position"], 2.0);
    c.call(
        &c.admin,
        "PUT",
        &format!("/api/media/{b}/series"),
        Some(put("Saga", json!(null))),
    )
    .await;
    assert_eq!(series_rows(&c, a).await, ["Saga|2|"]);
    assert_eq!(series_rows(&c, b).await, ["Saga||"]);

    let (_, v) = c
        .call(
            &c.admin,
            "PUT",
            &uri,
            Some(put("Other", json!("Hors-série"))),
        )
        .await;
    assert_eq!(v["series"]["positionLabel"], "Hors-série");
    assert_eq!(series_rows(&c, a).await, ["Other||Hors-série"]);
    let saga: i64 = sqlx::query_scalar("SELECT count(*) FROM collections WHERE name = 'Saga'")
        .fetch_one(&c.pool)
        .await
        .unwrap();
    assert_eq!(saga, 1, "Saga keeps the other book");

    let (s, v) = c.call(&c.admin, "DELETE", &uri, None).await;
    assert_eq!((s, &v["series"]), (200, &Value::Null));
    assert!(series_rows(&c, a).await.is_empty());
    let other: i64 = sqlx::query_scalar("SELECT count(*) FROM collections WHERE name = 'Other'")
        .fetch_one(&c.pool)
        .await
        .unwrap();
    assert_eq!(other, 0, "an emptied series is deleted");
    let locked: bool = sqlx::query_scalar(
        r#"SELECT locked FROM media_field_sources WHERE "mediaId" = $1 AND field = 'collection'"#,
    )
    .bind(a)
    .fetch_one(&c.pool)
    .await
    .unwrap();
    assert!(locked);
}

async fn media_of(c: &Ctx, kind: &str) -> i32 {
    sqlx::query_scalar(
        r#"INSERT INTO media (title, type, "libraryId") VALUES ('T', $1, 1) RETURNING id"#,
    )
    .bind(kind)
    .fetch_one(&c.pool)
    .await
    .unwrap()
}

#[sqlx::test(migrations = false)]
async fn a_collection_is_edited_by_hand_for_a_movie_a_series_and_a_book(pool: PgPool) {
    let (c, _) = ctx(pool, vec![]).await;
    let (m1, m2) = (media_of(&c, "movie").await, media_of(&c, "movie").await);
    let (show, book, comic) = (
        media_of(&c, "series").await,
        media_of(&c, "book").await,
        media_of(&c, "comic").await,
    );
    let uri = |m: i32, tail: &str| format!("/api/media/{m}/{tail}");
    let put = |m: i32, body: Value| {
        let (c, uri) = (&c, uri(m, "collection"));
        async move { c.call(&c.admin, "PUT", &uri, Some(body)).await }
    };

    let (s, v) = put(m1, json!({"name": "Saga", "position": "1"})).await;
    assert_eq!((s, &v["collection"]["name"]), (200, &json!("Saga")), "{v}");
    let id = v["collection"]["id"].clone();
    let (s, v) = put(m2, json!({"id": id, "position": "2"})).await;
    assert_eq!(
        (s, v["collection"]["position"].as_f64()),
        (200, Some(2.0)),
        "{v}"
    );
    let (s, v) = c.get(&uri(m1, "collection")).await;
    assert_eq!(s, 200);
    assert_eq!(
        (
            &v["name"],
            &v["collectionId"],
            &v["id"],
            v["items"].as_array().map(Vec::len)
        ),
        (&json!("Saga"), &id, &Value::Null, Some(2)),
        "a collection with no tmdb id reads id null and its own collectionId"
    );
    let (_, detail) = c.get(&format!("/api/media/{m1}")).await;
    assert_eq!(detail["fieldSources"]["collection"]["locked"], true);
    assert!(detail["fieldSources"].get("series").is_none());

    let (s, v) = put(show, json!({"name": "Show Saga"})).await;
    assert_eq!(
        (s, &v["collection"]["name"]),
        (200, &json!("Show Saga")),
        "{v}"
    );
    let (s, v) = put(book, json!({"name": "Cycle"})).await;
    assert_eq!((s, &v["collection"]["name"]), (200, &json!("Cycle")), "{v}");
    let (_, detail) = c.get(&format!("/api/media/{book}")).await;
    assert_eq!(
        detail["fieldSources"]["series"], detail["fieldSources"]["collection"],
        "a book keeps emitting fieldSources.series"
    );
    let (s, v) = c
        .call(
            &c.admin,
            "PUT",
            &uri(book, "series"),
            Some(json!({"name": "Cycle"})),
        )
        .await;
    assert_eq!((s, &v["series"]["name"]), (200, &json!("Cycle")), "{v}");

    assert_eq!(
        c.call(
            &c.admin,
            "PUT",
            &uri(m1, "series"),
            Some(json!({"name": "A"}))
        )
        .await
        .0,
        400,
        "the alias stays book-only"
    );
    assert_eq!(put(comic, json!({"name": "A"})).await.0, 400);
    let (s, v) = c
        .call(&c.admin, "DELETE", &uri(m1, "collection"), None)
        .await;
    assert_eq!((s, &v["collection"]), (200, &Value::Null));
    let left: Vec<i32> =
        sqlx::query_scalar(r#"SELECT "mediaId" FROM collection_entries WHERE "collectionId" = $1"#)
            .bind(id.as_i64().unwrap() as i32)
            .fetch_all(&c.pool)
            .await
            .unwrap();
    assert_eq!(left, [m2], "the collection keeps its other member");
    assert_eq!(
        c.call(
            &c.reader,
            "PUT",
            &uri(m1, "collection"),
            Some(json!({"name": "A"}))
        )
        .await
        .0,
        403
    );
    assert_eq!(
        c.call(
            &c.admin,
            "PUT",
            &uri(m1, "collection"),
            Some(json!({"id": 9999}))
        )
        .await
        .0,
        404
    );
}

#[sqlx::test(migrations = false)]
async fn the_series_route_checks_input_access_and_kind(pool: PgPool) {
    let (c, _) = ctx(pool, vec![]).await;
    let book = c.book(1).await;
    let film: i32 = sqlx::query_scalar(
        r#"INSERT INTO media (title, type, "libraryId") VALUES ('F', 'movie', 1) RETURNING id"#,
    )
    .fetch_one(&c.pool)
    .await
    .unwrap();
    let uri = format!("/api/media/{book}/series");
    for body in [
        json!({}),
        json!({"name": "  "}),
        json!({"name": "x".repeat(256)}),
        json!({"name": "A", "position": 3}),
        json!({"name": "A", "extra": 1}),
    ] {
        assert_eq!(c.call(&c.admin, "PUT", &uri, Some(body)).await.0, 400);
    }
    assert_eq!(
        c.call(
            &c.admin,
            "PUT",
            &format!("/api/media/{film}/series"),
            Some(json!({"name": "A"}))
        )
        .await
        .0,
        400
    );
    assert_eq!(
        c.call(&c.reader, "PUT", &uri, Some(json!({"name": "A"})))
            .await
            .0,
        403
    );
    assert_eq!(c.call(&c.reader, "DELETE", &uri, None).await.0, 403);
    assert_eq!(
        c.call(
            &c.admin,
            "PUT",
            "/api/media/9999/series",
            Some(json!({"name": "A"}))
        )
        .await
        .0,
        404
    );
}

#[sqlx::test(migrations = false)]
async fn a_hand_set_series_survives_an_attach(pool: PgPool) {
    use crate::metadata::books::{identify::BookMatch, link::attach};
    use fliks_domain::metadata::limiter::Priority;
    let (c, st) = ctx(pool, vec![anchor()]).await;
    let book = c.book(1).await;
    let m = BookMatch {
        work: "OL1W".into(),
        edition: vec![],
        confidence: 100,
    };
    let uri = format!("/api/media/{book}/series");
    c.call(
        &c.admin,
        "PUT",
        &uri,
        Some(json!({"name": "Mine", "position": "1"})),
    )
    .await;
    attach(&st, book, None, &m, Priority::Interactive)
        .await
        .unwrap();
    assert_eq!(series_rows(&c, book).await, ["Mine|1|"]);

    c.call(&c.admin, "DELETE", &uri, None).await;
    attach(&st, book, None, &m, Priority::Interactive)
        .await
        .unwrap();
    assert!(
        series_rows(&c, book).await.is_empty(),
        "an explicit no series stays"
    );
}

#[sqlx::test(migrations = false)]
async fn a_resave_keeps_the_collection_of_a_book_with_no_author(pool: PgPool) {
    let (c, _) = ctx(pool, vec![]).await;
    let book = c.book(1).await;
    let uri = format!("/api/media/{book}/series");
    let (_, first) = c
        .call(
            &c.admin,
            "PUT",
            &uri,
            Some(json!({"name": "Saga", "position": "1"})),
        )
        .await;
    let (_, again) = c
        .call(
            &c.admin,
            "PUT",
            &uri,
            Some(json!({"name": "saga", "position": "2"})),
        )
        .await;
    assert_eq!(first["series"]["id"], again["series"]["id"]);
    assert_eq!(series_rows(&c, book).await, ["Saga|2|"]);
}

#[sqlx::test(migrations = false)]
async fn a_series_is_joined_by_id_without_a_shared_author(pool: PgPool) {
    let (c, _) = ctx(pool, vec![]).await;
    let (a, b) = (c.book(1).await, c.book(1).await);
    c.author("Una Roe", &[a]).await;
    c.author("Vic Doe", &[b]).await;
    let (_, v) = c
        .call(
            &c.admin,
            "PUT",
            &format!("/api/media/{a}/series"),
            Some(json!({"name": "Saga"})),
        )
        .await;
    let saga = v["series"]["id"].as_i64().unwrap();
    let uri = format!("/api/media/{b}/series");
    let (s, v) = c
        .call(
            &c.admin,
            "PUT",
            &uri,
            Some(json!({"id": saga, "position": "3"})),
        )
        .await;
    assert_eq!((s, &v["series"]["id"]), (200, &json!(saga)), "{v}");
    assert_eq!(series_rows(&c, b).await, ["Saga|3|"]);
    let (s, _) = c
        .call(&c.admin, "PUT", &uri, Some(json!({"id": 9999})))
        .await;
    assert_eq!(s, 404);
    let film: i32 = sqlx::query_scalar(
        r#"INSERT INTO media (title, type, "libraryId") VALUES ('F', 'movie', 1) RETURNING id"#,
    )
    .fetch_one(&c.pool)
    .await
    .unwrap();
    let other: i32 =
        sqlx::query_scalar("INSERT INTO collections (name) VALUES ('Films') RETURNING id")
            .fetch_one(&c.pool)
            .await
            .unwrap();
    sqlx::query(r#"INSERT INTO collection_entries ("collectionId", "mediaId") VALUES ($1, $2)"#)
        .bind(other)
        .bind(film)
        .execute(&c.pool)
        .await
        .unwrap();
    assert_eq!(
        c.call(&c.admin, "PUT", &uri, Some(json!({"id": other})))
            .await
            .0,
        404
    );
}

#[sqlx::test(migrations = false)]
async fn a_watched_series_is_not_deleted_when_its_last_book_leaves(pool: PgPool) {
    let (c, _) = ctx(pool, vec![]).await;
    let book = c.book(1).await;
    let uri = format!("/api/media/{book}/series");
    let (_, v) = c
        .call(&c.admin, "PUT", &uri, Some(json!({"name": "Saga"})))
        .await;
    sqlx::query(r#"INSERT INTO series_watches ("userId", "collectionId", "libraryId", wants) VALUES (1, $1, 1, '{}')"#)
        .bind(v["series"]["id"].as_i64().unwrap() as i32)
        .execute(&c.pool)
        .await
        .unwrap();
    c.call(&c.admin, "DELETE", &uri, None).await;
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM series_watches")
        .fetch_one(&c.pool)
        .await
        .unwrap();
    assert_eq!(left, 1);
}

#[sqlx::test(migrations = false)]
async fn a_hand_edit_committed_before_the_attach_transaction_wins(pool: PgPool) {
    use crate::metadata::books::{
        identify::BookMatch,
        link::{BEFORE_TX, attach},
    };
    use fliks_domain::metadata::limiter::Priority;
    let (c, st) = ctx(pool, vec![anchor()]).await;
    let book = c.book(1).await;
    let m = BookMatch {
        work: "OL1W".into(),
        edition: vec![],
        confidence: 100,
    };
    let db = c.pool.clone();
    let hook: std::sync::Arc<
        dyn Fn() -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> + Send + Sync,
    > = std::sync::Arc::new(move || {
        let db = db.clone();
        Box::pin(async move {
            sqlx::query(
                r#"WITH c AS (INSERT INTO collections (name) VALUES ('Mine') RETURNING id),
                        e AS (INSERT INTO collection_entries ("collectionId", "mediaId") SELECT id, $1 FROM c)
                   INSERT INTO media_field_sources ("mediaId", field, provider, locked) VALUES ($1, 'collection', NULL, true)"#,
            )
            .bind(book)
                .execute(&db)
                .await
                .unwrap();
        })
    });
    BEFORE_TX
        .scope(hook, async {
            attach(&st, book, None, &m, Priority::Interactive)
                .await
                .unwrap()
        })
        .await;
    assert_eq!(series_rows(&c, book).await, ["Mine||"]);
}

#[sqlx::test(migrations = false)]
async fn a_hand_set_series_survives_a_file_only_rescan(pool: PgPool) {
    use crate::metadata::books::link::attach_with;
    use fliks_domain::metadata::limiter::Priority;
    let (c, st) = ctx(pool, vec![]).await;
    let book = c.book(1).await;
    c.call(
        &c.admin,
        "PUT",
        &format!("/api/media/{book}/series"),
        Some(json!({"name": "Mine"})),
    )
    .await;
    let file = json!({"title": "Untitled", "series": [{"name": "File Saga", "position": "1"}]});
    attach_with(
        &st,
        book,
        None,
        None,
        file.as_object(),
        Priority::Interactive,
    )
    .await
    .unwrap();
    assert_eq!(series_rows(&c, book).await, ["Mine||"]);
}

#[sqlx::test(migrations = false)]
async fn resetting_the_series_unlocks_it_for_the_providers(pool: PgPool) {
    use crate::metadata::books::{identify::BookMatch, link::attach};
    use fliks_domain::metadata::limiter::Priority;
    let (c, st) = ctx(pool, vec![anchor()]).await;
    let book = c.book(1).await;
    let m = BookMatch {
        work: "OL1W".into(),
        edition: vec![],
        confidence: 100,
    };
    c.call(
        &c.admin,
        "PUT",
        &format!("/api/media/{book}/series"),
        Some(json!({"name": "Mine"})),
    )
    .await;
    let (s, _) = c
        .call(
            &c.admin,
            "POST",
            &format!("/api/media/{book}/series/reset"),
            None,
        )
        .await;
    assert_eq!(s, 200);
    attach(&st, book, None, &m, Priority::Interactive)
        .await
        .unwrap();
    assert_eq!(series_rows(&c, book).await, ["Cycle|2|"]);
    assert_eq!(
        c.call(
            &c.reader,
            "POST",
            &format!("/api/media/{book}/series/reset"),
            None
        )
        .await
        .0,
        403
    );
}

/// A plugin that lists the series `9` (volumes `1` and `2`) and serves the work `1`, snapshots kept for an hour.
pub(crate) fn sample() -> (Fake, Namespace, Namespace) {
    let mut k = fliks_domain::external_id::Namespaces::default();
    let work = k
        .declare("fliks.sample:work", "Work", "^[0-9]+$", "preserve")
        .unwrap();
    let series = k
        .declare("fliks.sample:series", "Series", "^[0-9]+$", "preserve")
        .unwrap();
    let mut f = Fake::new(work);
    f.series_ns = vec![series.as_str().to_owned()];
    f.ttl = std::time::Duration::from_secs(3600);
    f.listings.insert(
        "9".into(),
        json!([{"externalId": "1", "position": "1"}, {"externalId": "2", "position": "2"}, {"externalId": "3", "position": "1-2"}]),
    );
    f.works.insert(
        "1".into(),
        json!({"title": "Alpha", "releaseDate": "2020-01-01", "posterUrl": "http://img/a.jpg",
               "authors": [{"name": "Una Roe"}], "isbn13": [ISBN],
               "series": [{"name": "Cycle", "position": "1", "id": "9", "namespace": series.as_str()}]}),
    );
    (f, work, series)
}

/// The plugin's two namespaces, in the registry and in the table that makes an id link live.
pub(crate) async fn declare(st: &AppState) {
    st.plugins.namespaces.edit(|k| {
        k.declare("fliks.sample:work", "Work", "^[0-9]+$", "preserve");
        k.declare("fliks.sample:series", "Series", "^[0-9]+$", "preserve");
    });
    sqlx::raw_sql(
        r#"INSERT INTO plugin_packages ("pluginId", version, archive, origin, signature, manifest)
             VALUES ('fliks.sample', '1.0.0', '\x00', 'manual', 'sig',
                     '{"id": "fliks.sample", "homepage": "https://sample.test"}') ON CONFLICT DO NOTHING;
           INSERT INTO provider_namespaces (name, "pluginId", "idPattern", "case", label) VALUES
             ('fliks.sample:work', 'fliks.sample', '^[0-9]+$', 'preserve', 'Work'),
             ('fliks.sample:series', 'fliks.sample', '^[0-9]+$', 'preserve', 'Series')
           ON CONFLICT DO NOTHING"#,
    )
    .execute(&st.db)
    .await
    .unwrap();
}

#[sqlx::test(migrations = false)]
async fn the_series_route_reads_snapshots_and_holders_and_checks_the_library(pool: PgPool) {
    let (f, work, _) = sample();
    let (c, st) = ctx(pool, vec![f]).await;
    declare(&st).await;
    let lang = fliks_domain::metadata::language::resolve(None, None);
    st.metadata
        .work(work, MediaKind::Book, "1", &lang, Priority::Interactive)
        .await
        .unwrap();
    let held = c.book(1).await;
    sqlx::query(r#"INSERT INTO media_external_ids ("mediaId", kind, provider, value) VALUES ($1, 'book', $2, '2')"#)
        .bind(held)
        .bind(work.as_str())
        .execute(&c.pool)
        .await
        .unwrap();
    let uri = "/api/metadata/fliks.sample:series/series/9";
    let (s, v) = c.get(&format!("{uri}?libraryId=1")).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(
        (v["name"].as_str(), &v["authors"]),
        (Some("Cycle"), &json!(["Una Roe"]))
    );
    let vols = v["volumes"].as_array().unwrap();
    assert_eq!(vols.len(), 2, "the omnibus range is not a volume");
    assert_eq!(
        (
            vols[0]["title"].as_str(),
            vols[0]["existingMediaId"].as_i64()
        ),
        (Some("Alpha"), None)
    );
    assert_eq!(
        (
            vols[1]["title"].is_null(),
            vols[1]["existingMediaId"].as_i64()
        ),
        (true, Some(i64::from(held)))
    );
    assert_eq!(c.get(uri).await.0, 400);
    let (s, _) = c
        .call(&c.reader, "GET", &format!("{uri}?libraryId=2"), None)
        .await;
    assert_eq!(s, 404);
    assert_eq!(
        c.get("/api/metadata/tmdb/series/9?libraryId=1").await.0,
        400
    );
}

#[sqlx::test(migrations = false)]
async fn held_matches_by_id_then_isbn_then_position_and_a_position_match_is_marked(pool: PgPool) {
    let (c, _) = ctx(pool, vec![]).await;
    let ns = Namespace::OPENLIBRARY;
    let by_isbn = c.book(1).await;
    let by_position = c.book(1).await;
    let with_id = c.book(1).await;
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        r#"INSERT INTO editions (id, "mediaId", family) VALUES (700, {by_isbn}, 'text');
           INSERT INTO edition_external_ids ("editionId", "mediaId", provider, value) VALUES (700, {by_isbn}, 'isbn', '{ISBN}');
           INSERT INTO collections (id, name) VALUES (1, 'Cycle');
           INSERT INTO collection_entries ("collectionId", "mediaId", position) VALUES (1, {by_position}, 2), (1, {with_id}, 3);
           INSERT INTO media_external_ids ("mediaId", kind, provider, value) VALUES ({with_id}, 'book', 'openlibrary', 'OL3W');"#
    )))
    .execute(&c.pool)
    .await
    .unwrap();
    let get = |id: &str, isbns: &[String], at| {
        let (pool, id, isbns) = (c.pool.clone(), id.to_owned(), isbns.to_vec());
        async move { super::held(&pool, ns, &id, &isbns, at).await.unwrap() }
    };
    let h = get("OL3W", &[], None).await.unwrap();
    assert_eq!((h.media, h.by), (with_id, super::By::Id));
    let h = get("OL9W", &[ISBN.to_owned()], None).await.unwrap();
    assert_eq!((h.media, h.by), (by_isbn, super::By::Isbn));
    let h = get("OL9W", &[], Some((1, "2"))).await.unwrap();
    assert_eq!((h.media, h.by), (by_position, super::By::Position));
    assert!(
        get("OL9W", &[], Some((1, "3"))).await.is_none(),
        "an id of the namespace excludes it"
    );
    assert!(get("OL9W", &[], Some((1, "4"))).await.is_none());
}

#[sqlx::test(migrations = false)]
async fn importing_a_plugin_work_makes_an_edition_that_is_stamped_then_searched(pool: PgPool) {
    let (f, _, _) = sample();
    let (c, st) = ctx(pool, vec![anchor(), f]).await;
    declare(&st).await;
    let mut rx = st.hub.subscribe_domain();
    let body = import(json!({"libraryId": 1, "provider": "fliks.sample:work", "externalId": "1"}));
    let (s, v) = c
        .call(&c.admin, "POST", "/api/media/import", Some(body))
        .await;
    assert_eq!(s, 201, "{v}");
    let id = v["id"].as_i64().unwrap();
    let editions: i64 = sqlx::query_scalar(r#"SELECT count(*) FROM editions WHERE "mediaId" = $1"#)
        .bind(id)
        .fetch_one(&c.pool)
        .await
        .unwrap();
    assert_eq!(editions, 1);
    for _ in 0..100 {
        let stamped: bool = sqlx::query_scalar(
            r#"SELECT "metadataRefreshedAt" IS NOT NULL FROM media WHERE id = $1"#,
        )
        .bind(id as i32)
        .fetch_one(&c.pool)
        .await
        .unwrap();
        if stamped {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let mut searched = false;
    while let Ok(e) = rx.try_recv() {
        searched |= matches!(&*e, crate::events::DomainEvent::MediaAcquisitionRequested { media_ids, .. } if media_ids.contains(&id));
    }
    assert!(searched, "the first stamp fires the search");
}

fn gb_edition() -> Fake {
    Fake::new(Namespace::GOOGLEBOOKS).edition(
        Namespace::GOOGLEBOOKS,
        "gb1",
        json!({"externalId": "gb1", "title": "Alpha GB", "overview": "GB text", "posterUrl": "http://img/gb.jpg",
               "isbn13": [ISBN], "format": "EPUB"}),
    )
}

#[sqlx::test(migrations = false)]
async fn preview_of_an_edition_hit_is_its_work_led_by_the_edition(pool: PgPool) {
    let ol = full_anchor().find(Namespace::ISBN, ISBN, "OL1W");
    let (c, _) = ctx(pool, vec![ol, gb_edition()]).await;
    let (s, v) = c.get("/api/metadata/googlebooks/book/gb1").await;
    let mut v = v;
    crate::images::guard::unkey_json(&mut v);
    assert_eq!(s, 200, "{v}");
    assert_eq!(
        (v["provider"].as_str(), v["externalId"].as_str()),
        (Some("openlibrary"), Some("OL1W"))
    );
    assert_eq!(
        (v["description"].as_str(), v["editionCount"].as_i64()),
        (Some("OL text"), Some(3))
    );
    assert_eq!(
        (
            v["editions"][0]["provider"].as_str(),
            v["editions"][0]["externalId"].as_str()
        ),
        (Some("googlebooks"), Some("gb1"))
    );
    assert_eq!(v["editions"][1]["externalId"], "OL5M");
    assert_eq!(v["unofficial"], false);
    assert_eq!(c.get("/api/metadata/googlebooks/book/gb9").await.0, 404);
    assert_eq!(c.get("/api/metadata/isbn/book/9780000000002").await.0, 400);
}

#[sqlx::test(migrations = false)]
async fn preview_of_an_edition_without_work_is_the_edition_itself(pool: PgPool) {
    let (c, _) = ctx(pool, vec![anchor(), gb_edition()]).await;
    let (s, v) = c.get("/api/metadata/googlebooks/book/gb1").await;
    let mut v = v;
    crate::images::guard::unkey_json(&mut v);
    assert_eq!(s, 200, "{v}");
    assert_eq!(
        (
            v["provider"].as_str(),
            v["externalId"].as_str(),
            v["title"].as_str()
        ),
        (Some("googlebooks"), Some("gb1"), Some("Alpha GB"))
    );
    assert_eq!(
        (
            v["description"].as_str(),
            v["posterUrl"].as_str(),
            v["editionCount"].as_i64()
        ),
        (Some("GB text"), Some("http://img/gb.jpg"), Some(1))
    );
    assert_eq!(v["subjects"], json!([]));
    assert_eq!(v["editions"][0]["isbn13"], json!([ISBN]));
}

#[sqlx::test(migrations = false)]
async fn preview_of_an_edition_is_a_503_when_its_provider_is_down(pool: PgPool) {
    let mut gb = gb_edition();
    gb.broken = true;
    let (c, _) = ctx(pool, vec![anchor(), gb]).await;
    assert_eq!(c.get("/api/metadata/googlebooks/book/gb1").await.0, 503);
}

#[sqlx::test(migrations = false)]
async fn preview_of_an_edition_is_a_503_when_the_work_lookup_is_down(pool: PgPool) {
    let mut ol = anchor();
    ol.find_fails = Some(503);
    let (c, _) = ctx(pool, vec![ol, gb_edition()]).await;
    assert_eq!(c.get("/api/metadata/googlebooks/book/gb1").await.0, 503);
}

#[sqlx::test(migrations = false)]
async fn preview_of_an_asin_hit_is_unofficial(pool: PgPool) {
    let audible = Fake::new(Namespace::AUDIBLE).edition(
        Namespace::ASIN,
        "B000000001",
        json!({"externalId": "B000000001", "title": "Alpha", "durationSeconds": 3600}),
    );
    let (c, _) = ctx(pool, vec![anchor(), audible]).await;
    let (s, v) = c.get("/api/metadata/asin/book/B000000001").await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(
        (v["provider"].as_str(), v["unofficial"].as_bool()),
        (Some("asin"), Some(true))
    );
    assert_eq!(v["editions"][0]["family"], "audio");
}

#[sqlx::test(migrations = false)]
async fn preview_of_a_plugin_work_has_no_editions_when_the_plugin_lists_none(pool: PgPool) {
    let (f, work, _) = sample();
    let (c, st) = ctx(pool, vec![anchor(), f]).await;
    declare(&st).await;
    let (s, v) = c
        .get(&format!("/api/metadata/{}/book/1", work.as_str()))
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(
        (
            v["provider"].as_str(),
            v["externalId"].as_str(),
            v["title"].as_str()
        ),
        (Some(work.as_str()), Some("1"), Some("Alpha"))
    );
    assert_eq!(v["editions"], json!([]));
}

#[sqlx::test(migrations = false)]
async fn preview_of_an_edition_names_the_book_holding_the_edition(pool: PgPool) {
    let ol = full_anchor().find(Namespace::ISBN, ISBN, "OL1W");
    let (c, _) = ctx(pool, vec![ol, gb_edition()]).await;
    let media = c.book(1).await;
    sqlx::query(
        r#"WITH e AS (INSERT INTO editions ("mediaId", family) VALUES ($1, 'text') RETURNING id)
           INSERT INTO edition_external_ids ("editionId", "mediaId", provider, value)
           SELECT id, $1, 'googlebooks', 'gb1' FROM e"#,
    )
    .bind(media)
    .execute(&c.pool)
    .await
    .unwrap();
    let (_, v) = c.get("/api/metadata/googlebooks/book/gb1").await;
    assert_eq!(v["existingMediaId"], media);
}

#[sqlx::test(migrations = false)]
async fn the_series_of_an_edition_hit_is_read_from_its_work(pool: PgPool) {
    let mut ol = anchor().find(Namespace::ISBN, ISBN, "OL1W");
    ol.works.insert(
        "OL1W".into(),
        json!({"title": "Alpha", "series": [{"name": "Cycle", "position": "1", "id": "9",
               "namespace": "fliks.sample:series"}]}),
    );
    let (f, _, _) = sample();
    let (c, st) = ctx(pool, vec![ol, gb_edition(), f]).await;
    declare(&st).await;
    let (s, v) = c.get("/api/metadata/googlebooks/book/gb1/series").await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(
        v["series"],
        json!({"namespace": "fliks.sample:series", "id": "9", "name": "Cycle"})
    );
}

#[sqlx::test(migrations = false)]
async fn two_id_less_entries_of_one_name_make_one_collection(pool: PgPool) {
    let (c, st) = ctx(pool, vec![]).await;
    let a = c.book(1).await;
    let merged = json!({"collection": [
        {"name": "Cycle", "position": 1},
        {"name": "cycle", "position": 2}
    ]});
    let mut conn = c.pool.acquire().await.unwrap();
    crate::collections::write::provider_book(
        &st,
        &mut conn,
        a,
        merged.as_object().unwrap(),
        None,
        &[],
    )
    .await
    .unwrap();
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM collections")
        .fetch_one(&c.pool)
        .await
        .unwrap();
    assert_eq!(n, 1);
}

#[sqlx::test(migrations = false)]
async fn resetting_the_collection_of_an_unidentified_movie_answers_200(pool: PgPool) {
    let (c, _st) = ctx(pool, vec![]).await;
    sqlx::query(
        r#"INSERT INTO libraries (id, name, "mediaTypes") VALUES (3, 'Films', '["movie"]')"#,
    )
    .execute(&c.pool)
    .await
    .unwrap();
    let m: i32 = sqlx::query_scalar(
        r#"INSERT INTO media (title, type, "libraryId") VALUES ('Solo', 'movie', 3) RETURNING id"#,
    )
    .fetch_one(&c.pool)
    .await
    .unwrap();
    let uri = format!("/api/media/{m}/collection");
    let (s, v) = c
        .call(&c.admin, "PUT", &uri, Some(json!({"name": "Saga"})))
        .await;
    assert_eq!(s, 200, "{v}");
    let (s, v) = c
        .call(&c.admin, "POST", &format!("{uri}/reset"), None)
        .await;
    assert_eq!(s, 200, "{v}");
}

#[sqlx::test(migrations = false)]
async fn a_movie_detail_carries_its_own_collection_even_alone_in_it(pool: PgPool) {
    let (c, _st) = ctx(pool, vec![]).await;
    sqlx::query(
        r#"INSERT INTO libraries (id, name, "mediaTypes") VALUES (3, 'Films', '["movie"]')"#,
    )
    .execute(&c.pool)
    .await
    .unwrap();
    let m: i32 = sqlx::query_scalar(
        r#"INSERT INTO media (title, type, "libraryId") VALUES ('Solo', 'movie', 3) RETURNING id"#,
    )
    .fetch_one(&c.pool)
    .await
    .unwrap();
    let (_, v) = c.get(&format!("/api/media/{m}")).await;
    assert!(
        v["collection"].is_null() && v.get("collection").is_some(),
        "{v}"
    );
    let uri = format!("/api/media/{m}/collection");
    let (s, _) = c
        .call(
            &c.admin,
            "PUT",
            &uri,
            Some(json!({"name": "Saga", "position": "2"})),
        )
        .await;
    assert_eq!(s, 200);
    let (_, v) = c.get(&format!("/api/media/{m}")).await;
    assert_eq!(v["collection"]["name"], "Saga", "{v}");
    assert_eq!(v["collection"]["position"], 2);
    let (_, v) = c.get(&uri).await;
    assert!(v.is_null(), "the released empty answer stays: {v}");
}
