//! `/api/metadata/*` and `/api/persons/*` (`docs/spec/metadata.md`, `persons.md`) through the real router, a loopback
//! stub for TMDB, TVDB and the image host, and a fresh database.
use crate::fakes::{Images, Scripted};
use crate::session;
use axum::{Router, body::Body, http::Request};
use fliks_domain::{
    external_id::{ExternalProvider, Namespace},
    media::kind::MediaKind,
};
use fliks_server::{app, config::Config, state::AppState};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{path::PathBuf, sync::Arc};
use tower::ServiceExt;

mod snapshots;

const SECRET: &str = "0123456789abcdef0123456789abcdef";

struct Ctx {
    app: Router,
    st: AppState,
    /// The TMDB provider.
    stub: Arc<Scripted>,
    tvdb: Arc<Scripted>,
    img: Arc<Images>,
    data: PathBuf,
    admin: String,
    reader: String,
}

async fn ctx_with(pool: PgPool, tvdb_on: bool) -> Ctx {
    fliks_server::db::migrate(&pool).await.unwrap();
    let st = AppState::new(pool.clone(), Config::from_lookup(|_| None), SECRET);
    let (stub, tvdb) = (
        Scripted::new(Namespace::TMDB),
        Scripted::new(Namespace::TVDB),
    );
    tvdb.on.store(tvdb_on, std::sync::atomic::Ordering::SeqCst);
    st.metadata.add_plugin(stub.clone());
    st.metadata.add_plugin(tvdb.clone());
    let img = Images::start(false).await;
    let mut st = st;
    let data = std::env::temp_dir().join(format!(
        "fliks-meta-{}",
        fliks_server::config::random_hex(6)
    ));
    st.images = Arc::new(img.store(data.clone()));
    fliks_server::tasks::spawn(&st);
    sqlx::query(r#"INSERT INTO roles (name, permissions) VALUES ('reader', '["media.read"]')"#)
        .execute(&pool)
        .await
        .unwrap();
    let mut tokens = vec![];
    for (name, admin) in [("admin", true), ("reader", false)] {
        let id: i32 = sqlx::query_scalar(
            r#"INSERT INTO users (username, "isAdmin", "roleId") VALUES ($1, $2, (SELECT id FROM roles WHERE NOT $2 LIMIT 1)) RETURNING id"#,
        )
        .bind(name)
        .bind(admin)
        .fetch_one(&pool)
        .await
        .unwrap();
        tokens.push((id, session::token(&st, id, name).await));
    }
    // library 1 is readable by `reader`, library 2 is not
    sqlx::raw_sql(
        r#"INSERT INTO libraries (id, name) VALUES (1, 'A'), (2, 'B');
INSERT INTO library_folders ("libraryId", path) VALUES (1, '/tmp/a'), (2, '/tmp/b')"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(r#"INSERT INTO library_user_access ("libraryId", "userId") VALUES (1, $1)"#)
        .bind(tokens[1].0)
        .execute(&pool)
        .await
        .unwrap();
    let app = app::router(st.clone(), None, "/nonexistent".into(), None);
    Ctx {
        app,
        st,
        stub,
        tvdb,
        img,
        data,
        reader: tokens.pop().unwrap().1,
        admin: tokens.pop().unwrap().1,
    }
}

async fn ctx(pool: PgPool) -> Ctx {
    ctx_with(pool, true).await
}

async fn call(c: &Ctx, uri: &str, tok: Option<&str>) -> (u16, Value) {
    let (s, _, v) = call_full(c, uri, tok).await;
    (s, v)
}

async fn call_full(c: &Ctx, uri: &str, tok: Option<&str>) -> (u16, axum::http::HeaderMap, Value) {
    let mut req = Request::builder().uri(uri);
    if let Some(t) = tok {
        req = req.header("authorization", format!("Bearer {t}"));
    }
    let res = c
        .app
        .clone()
        .oneshot(req.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let (status, headers) = (res.status().as_u16(), res.headers().clone());
    let b = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (
        status,
        headers,
        if b.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&b).expect("a JSON body")
        },
    )
}

fn movie(id: i64) -> Value {
    json!({"provider": "tmdb", "tmdbId": id, "title": format!("Movie {id}"), "year": 2020, "posterUrl": "https://image.tmdb.org/t/p/w500/p.jpg"})
}

async fn media(pool: &PgPool, id: i32, kind: &str, tmdb: Option<i32>, tvdb: Option<i32>, lib: i32) {
    sqlx::query(r#"WITH m AS (INSERT INTO media (id, title, type, "libraryId") VALUES ($1, $2, $3, $6) RETURNING id, type) INSERT INTO media_external_ids ("mediaId", kind, provider, value) SELECT m.id, m.type, p.provider, p.value FROM m, (VALUES ('tmdb', $4::int4::text), ('tvdb', $5::int4::text)) AS p(provider, value) WHERE p.value IS NOT NULL"#)
        .bind(id)
        .bind(format!("m{id}"))
        .bind(kind)
        .bind(tmdb)
        .bind(tvdb)
        .bind(lib)
        .execute(pool)
        .await
        .unwrap();
}

#[sqlx::test(migrations = false)]
async fn search_marks_media_the_caller_can_read(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    media(&pool, 1, "movie", Some(11), None, 1).await;
    media(&pool, 2, "movie", Some(22), None, 2).await;
    media(&pool, 3, "series", Some(33), None, 1).await;
    c.stub.ok(
        "search/movie",
        json!([movie(11), movie(22), movie(33), movie(44)]),
    );
    let ids = |v: &Value| -> Vec<Value> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|r| r["existingMediaId"].clone())
            .collect()
    };
    let (s, admin) = call(&c, "/api/metadata/search/movie?q=sample", Some(&c.admin)).await;
    assert_eq!(s, 200);
    assert_eq!(ids(&admin), [json!(1), json!(2), Value::Null, Value::Null]);
    assert_eq!(admin[0]["existingMediaType"], "movie");
    assert_eq!(admin[0]["year"], 2020);
    assert_eq!(admin[0]["externalId"], "11");
    assert!(admin[0].get("tvdbId").is_none() && admin[0]["provider"] == "tmdb");
    let (_, reader) = call(&c, "/api/metadata/search/movie?q=sample", Some(&c.reader)).await;
    assert_eq!(
        ids(&reader),
        [json!(1), Value::Null, Value::Null, Value::Null],
        "only the first hit is linked"
    );
    assert_eq!(reader[1]["existingMediaType"], Value::Null);
}

#[sqlx::test(migrations = false)]
async fn search_input_rules(pool: PgPool) {
    let c = ctx(pool).await;
    c.stub.ok("search/movie", json!([movie(11)]));
    for q in ["", "?q=", "?q=%20%20"] {
        assert_eq!(
            call(
                &c,
                &format!("/api/metadata/search/movie{q}"),
                Some(&c.reader)
            )
            .await,
            (200, json!([])),
            "{q:?}"
        );
    }
    assert!(c.stub.seen("search").is_empty());
    let (s, body) = call(&c, "/api/metadata/search/movie?q=a&q=b", Some(&c.reader)).await;
    assert_eq!(
        (s, body["error"].as_str()),
        (400, Some("Bad Request")),
        "a repeated q is a 400"
    );
    assert_eq!(
        call(&c, "/api/metadata/search/movie?q=a", None).await.0,
        401
    );
    call(
        &c,
        "/api/metadata/search/movie?q=x&year=1999",
        Some(&c.reader),
    )
    .await;
    call(
        &c,
        "/api/metadata/search/movie?q=x&year=abc",
        Some(&c.reader),
    )
    .await;
    call(&c, "/api/metadata/search/movie?q=x&year=0", Some(&c.reader)).await;
    let log = c.stub.seen("search/movie");
    assert!(
        log[0].contains("year=1999")
            && log[0].contains("query=x")
            && log[0].contains("language=en-US")
    );
    assert!(log[1..].iter().all(|l| !l.contains("year=")));
}

#[sqlx::test(migrations = false)]
async fn provider_choice_and_fallback(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    sqlx::query(r#"UPDATE libraries SET "providerOrder" = '{"series":["tmdb"]}' WHERE id = 1"#)
        .execute(&pool)
        .await
        .unwrap();
    media(&pool, 5, "series", Some(500), Some(81189), 1).await;
    c.stub.ok(
        "search/series",
        json!([{"provider": "tmdb", "tmdbId": 500, "title": "T", "year": 2008}]),
    );
    c.tvdb.ok(
        "search/series",
        json!([{"provider": "tvdb", "tvdbId": 81189, "title": "V", "year": 2008}]),
    );
    let first = |v: &Value| (v[0]["provider"].clone(), v[0]["existingMediaId"].clone());
    let (_, v) = call(&c, "/api/metadata/search/tv?q=x&mediaId=5", Some(&c.admin)).await;
    assert_eq!(
        first(&v),
        (json!("tmdb"), json!(5)),
        "library preference, matched on tmdbId"
    );
    let (_, v) = call(
        &c,
        "/api/metadata/search/tv?q=x&mediaId=5&provider=tvdb",
        Some(&c.admin),
    )
    .await;
    assert_eq!(first(&v).0, "tvdb");
    for q in ["&mediaId=zz", "&mediaId=0", "&mediaId=99999999999"] {
        let (_, v) = call(
            &c,
            &format!("/api/metadata/search/tv?q=x{q}"),
            Some(&c.admin),
        )
        .await;
        assert_eq!(first(&v).0, "tvdb", "{q}");
    }
    let (_, v) = call(
        &c,
        "/api/metadata/search/tv?q=x&mediaId=5&provider=",
        Some(&c.admin),
    )
    .await;
    assert_eq!(first(&v).0, "tmdb", "an empty provider names none");
    let (s, _) = call(
        &c,
        "/api/metadata/search/tv?q=x&provider=foo",
        Some(&c.admin),
    )
    .await;
    assert_eq!(s, 400, "an unknown provider is refused");
    // an empty answer is final: the next provider is not asked
    c.tvdb.ok("search/series", json!([]));
    let (_, v) = call(
        &c,
        "/api/metadata/search/tv?q=x1&provider=tvdb",
        Some(&c.admin),
    )
    .await;
    assert_eq!(v, json!([]));
    c.stub.ok("search/series", json!([]));
    assert_eq!(
        call(&c, "/api/metadata/search/tv?q=x2", Some(&c.admin))
            .await
            .1,
        json!([])
    );
}

#[sqlx::test(migrations = false)]
async fn a_failing_provider_is_skipped_for_the_next_one(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    media(&pool, 7, "movie", Some(9), Some(90), 1).await;
    c.stub.fail("search/movie", 500);
    c.tvdb.ok(
        "search/movie",
        json!([{"provider": "tvdb", "tvdbId": 90, "title": "V", "year": 2001}]),
    );
    let (s, v) = call(&c, "/api/metadata/search/movie?q=x", Some(&c.admin)).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(
        (
            v[0]["provider"].clone(),
            v[0]["externalId"].clone(),
            v[0]["existingMediaId"].clone()
        ),
        (json!("tvdb"), json!("90"), json!(7))
    );
    assert_eq!(v[0]["mediaType"], "movie");
    c.tvdb.fail("search/movie", 500);
    let (s, b) = call(&c, "/api/metadata/search/movie?q=x2", Some(&c.admin)).await;
    assert_eq!(s, 503, "{b}");
    assert_eq!(
        call(&c, "/api/metadata/search/nope?q=x", Some(&c.admin))
            .await
            .0,
        400
    );
}

#[sqlx::test(migrations = false)]
async fn upstream_failures_are_503_without_the_url(pool: PgPool) {
    let c = ctx(pool).await;
    c.stub.fail("search/movie", 500);
    let (s, b) = call(&c, "/api/metadata/search/movie?q=x", Some(&c.reader)).await;
    assert_eq!((s, b["error"].as_str()), (503, Some("Service Unavailable")));
    let msg = b["message"].as_str().unwrap();
    assert_eq!(msg, "Metadata search failed on tmdb: HTTP 500");
    // the same failure on a list with no stale copy is a 503 too
    c.stub.fail("list/movie/genres", 500);
    let (s, b) = call(&c, "/api/metadata/genres/movie", Some(&c.reader)).await;
    assert_eq!(s, 503);
    assert!(
        b["message"]
            .as_str()
            .unwrap()
            .starts_with("Metadata request failed on tmdb: HTTP 500")
    );
}

#[sqlx::test(migrations = false)]
async fn lists_serve_the_last_good_copy(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    media(&pool, 1, "movie", Some(11), None, 1).await;
    c.stub.ok("list/movie/popular", json!([movie(11)]));
    let (_, live) = call(&c, "/api/metadata/popular/movie", Some(&c.admin)).await;
    c.stub.fail("list/movie/popular", 500);
    let (s, stale) = call(&c, "/api/metadata/popular/movie", Some(&c.admin)).await;
    assert_eq!((s, &stale), (200, &live));
    assert_eq!(stale[0]["existingMediaId"], 1);
    // the stale copy is before the existing-media lookup: it stays current
    sqlx::query("DELETE FROM media")
        .execute(&pool)
        .await
        .unwrap();
    let (_, again) = call(&c, "/api/metadata/popular/movie", Some(&c.admin)).await;
    assert_eq!(again[0]["existingMediaId"], Value::Null);
}

#[sqlx::test(migrations = false)]
async fn detail_routes_map_input_and_upstream_errors(pool: PgPool) {
    let c = ctx(pool).await;
    let get = |p: &'static str| call(&c, p, Some(&c.reader));
    assert_eq!(get("/api/metadata/foo/movie/1").await.0, 400);
    assert_eq!(get("/api/metadata/foo/tv/1/seasons").await.0, 400);
    assert_eq!(get("/api/metadata/tmdb/movie/abc").await.0, 400);
    assert_eq!(get("/api/metadata/tmdb/movie/007").await.0, 400);
    assert_eq!(get("/api/metadata/tv/tv/seasons").await.0, 400);
    assert_eq!(get("/api/metadata/tmdb/movie/9").await.0, 404);
    assert_eq!(get("/api/metadata/tmdb/tv/9/seasons").await.0, 404);
    c.stub.fail("work/movie/9", 500);
    assert_eq!(get("/api/metadata/tmdb/movie/9").await.0, 503);
    assert!(c.stub.seen("work/movie/abc").is_empty());
    assert_eq!(call(&c, "/api/metadata/tmdb/movie/9", None).await.0, 401);
}

#[sqlx::test(migrations = false)]
async fn details_seasons_and_stubs_pass_the_provider_records_through(pool: PgPool) {
    let c = ctx(pool).await;
    let film = json!({"tmdbId": 603, "title": "Sample Film", "year": 1999, "status": "released", "tmdbCollectionName": "C"});
    c.stub.ok("work/movie/603", film.clone());
    let (s, d) = call(&c, "/api/metadata/tmdb/movie/603", Some(&c.reader)).await;
    assert_eq!((s, d), (200, film));
    c.stub.ok(
        "stubs/7",
        json!([{"seasonNumber": 0, "episodeCount": 1}, {"seasonNumber": 1, "episodeCount": 2}]),
    );
    c.stub.ok(
        "children/7",
        json!([{"seasonNumber": 0, "episodes": [{"episodeNumber": 1}]}, {"seasonNumber": 1, "overview": "o", "episodes": []}]),
    );
    let (_, stubs) = call(&c, "/api/metadata/tmdb/tv/7/season-stubs", Some(&c.reader)).await;
    assert_eq!(
        stubs,
        json!([{"seasonNumber": 0, "episodeCount": 1}, {"seasonNumber": 1, "episodeCount": 2}])
    );
    let (_, seasons) = call(&c, "/api/metadata/tmdb/tv/7/seasons", Some(&c.reader)).await;
    assert_eq!(seasons[1]["overview"], "o");
    assert_eq!(seasons.as_array().unwrap().len(), 2);
}

#[sqlx::test(migrations = false)]
async fn a_season_override_asks_its_provider_for_that_season_only(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    media(&pool, 5, "series", Some(500), Some(81189), 1).await;
    sqlx::query(r#"INSERT INTO item_groups ("number", "mediaId", "preferredProvider") VALUES (2, 5, 'tvdb')"#)
        .execute(&pool)
        .await
        .unwrap();
    c.stub
        .ok("children/500", json!([{"seasonNumber": 1, "episodes": []}]));
    c.tvdb.ok(
        "children/81189",
        json!([{"seasonNumber": 1, "episodes": []}, {"seasonNumber": 2, "overview": "v", "episodes": []}]),
    );
    let seasons = fliks_server::metadata::service::seasons_for_media(
        &c.st,
        5,
        fliks_domain::metadata::limiter::Priority::Interactive,
    )
    .await
    .unwrap();
    assert_eq!(seasons.len(), 2);
    assert_eq!(c.stub.seen("children/"), ["children/500"]);
    assert_eq!(c.tvdb.seen("children/"), ["children/81189?season=2"]);
}

#[sqlx::test(migrations = false)]
async fn an_id_the_preferred_provider_dropped_falls_back(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    sqlx::query(r#"UPDATE libraries SET "providerOrder" = '{"series":["tvdb"]}' WHERE id = 1"#)
        .execute(&pool)
        .await
        .unwrap();
    media(&pool, 6, "series", Some(600), Some(99999), 1).await;
    c.tvdb.fail("work/series/99999", 404);
    c.stub.ok(
        "work/series/600",
        json!({"tmdbId": 600, "title": "Show", "year": 2020}),
    );
    c.stub.ok("children/600", json!([]));
    let prio = fliks_domain::metadata::limiter::Priority::Interactive;
    let found = fliks_server::metadata::service::for_media(&c.st, 6, prio)
        .await
        .unwrap();
    assert_eq!(found.provider, (Namespace::TMDB, "600".to_owned()));
    // a strict media override keeps the 404
    sqlx::query(r#"UPDATE media SET "preferredProvider" = 'tvdb' WHERE id = 6"#)
        .execute(&pool)
        .await
        .unwrap();
    let e = fliks_server::metadata::service::for_media(&c.st, 6, prio)
        .await
        .err()
        .unwrap();
    assert_eq!(e.status().as_u16(), 404);
}

#[sqlx::test(migrations = false)]
async fn the_library_order_tries_its_next_entry_when_the_first_cannot_resolve(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    sqlx::query(r#"UPDATE libraries SET "providerOrder" = '{"series":["openlibrary","tvdb"]}' WHERE id = 1"#)
        .execute(&pool)
        .await
        .unwrap();
    media(&pool, 7, "series", Some(700), Some(70000), 1).await;
    c.tvdb.ok(
        "work/series/70000",
        json!({"tvdbId": 70000, "title": "Show", "year": 2020}),
    );
    c.tvdb.ok("children/70000", json!([]));
    let prio = fliks_domain::metadata::limiter::Priority::Interactive;
    let found = fliks_server::metadata::service::for_media(&c.st, 7, prio)
        .await
        .unwrap();
    assert_eq!(found.provider, (Namespace::TVDB, "70000".to_owned()));
}

#[sqlx::test(migrations = false)]
async fn discover_params_and_language_reach_the_provider(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    c.stub.ok("list/movie/discover", json!([]));
    call(
        &c,
        "/api/metadata/discover/movie?genres=28,12&voteGte=7.5&yearGte=1999&yearLte=2003&sort=popularity.desc&x=1",
        Some(&c.reader),
    )
    .await;
    assert_eq!(
        c.stub.seen("list/movie/discover"),
        [
            "list/movie/discover?genres=28,12&sort=popularity.desc&voteGte=7.5&yearGte=1999&yearLte=2003"
        ]
    );
    c.stub.ok("list/movie/discover", json!([]));
    call(&c, "/api/metadata/discover/movie?page=3", Some(&c.reader)).await;
    call(&c, "/api/metadata/discover/movie?page=", Some(&c.reader)).await;
    assert_eq!(
        c.stub.seen("list/movie/discover")[1..],
        ["list/movie/discover?page=3", "list/movie/discover?"]
    );
    for bad in ["0", "501", "x"] {
        let uri = format!("/api/metadata/discover/tv?page={bad}");
        assert_eq!(call(&c, &uri, Some(&c.reader)).await.0, 400, "{bad}");
    }
    sqlx::query(r#"INSERT INTO app_settings ("key", "value") VALUES ('metadata_language', 'fr')"#)
        .execute(&pool)
        .await
        .unwrap();
    c.st.metadata
        .lang
        .settings_changed(&["metadata_language".into()]);
    c.stub.ok("search/movie", json!([]));
    call(&c, "/api/metadata/search/movie?q=x", Some(&c.reader)).await;
    assert!(c.stub.seen("search/movie")[0].contains("language=fr-FR"));
}

// ---- persons

async fn person(pool: &PgPool, id: i32, provider: &str, tmdb: i32, name: &str, refreshed: &str) {
    sqlx::query(
        r#"WITH p AS (
             INSERT INTO persons (id, name, biography, birthday, "metadataRefreshedAt")
             VALUES ($1, $4, 'stored', '1970-01-01', CASE WHEN $5 = 'never' THEN NULL ELSE now() - ($5)::interval END)
             RETURNING id)
           INSERT INTO person_external_ids ("personId", provider, value) SELECT id, $2, ($3)::text FROM p"#,
    )
    .bind(id)
    .bind(provider)
    .bind(tmdb)
    .bind(name)
    .bind(refreshed)
    .execute(pool)
    .await
    .unwrap();
}

/// The `RefreshPerson` body: the only place a provider is asked about a person.
async fn refresh(c: &Ctx, id: i32) -> Result<(), String> {
    fliks_server::persons::service::refresh(&c.st, id).await
}

fn names(v: &Value) -> Vec<&str> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect()
}

#[sqlx::test(migrations = false)]
async fn person_search(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    for (i, n) in [
        "Claire Danes",
        "Claude Rains",
        "Conan O'Brien",
        "Jean-Luc Godard",
        "Amélie Poulain",
    ]
    .iter()
    .enumerate()
    {
        person(&pool, i as i32 + 1, "tmdb", 100 + i as i32, n, "1 day").await;
    }
    person(&pool, 6, "tmdb", 106, "Hidden Claude", "1 day").await;
    media(&pool, 1, "movie", Some(11), None, 1).await;
    media(&pool, 2, "movie", Some(22), None, 2).await;
    sqlx::raw_sql(
        r#"INSERT INTO media_credits (role, character, position, "mediaId", "personId")
             SELECT 'cast', 'x', id, 1, id FROM persons WHERE id <= 5;
           INSERT INTO media_credits (role, character, position, "mediaId", "personId") VALUES ('cast', 'x', 1, 2, 6)"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let cr = &c;
    let search = |q: &'static str| async move {
        call(cr, &format!("/api/persons/search{q}"), Some(&cr.reader)).await
    };
    assert_eq!(
        names(&search("?q=cla").await.1),
        ["Claire Danes", "Claude Rains"]
    );
    assert_eq!(
        names(&search("?q=claude%20rains").await.1),
        ["Claude Rains"]
    );
    assert_eq!(names(&search("?q=o%27brien").await.1), ["Conan O'Brien"]);
    assert_eq!(names(&search("?q=Jean-Luc").await.1), ["Jean-Luc Godard"]);
    assert_eq!(names(&search("?q=jean%20luc").await.1), ["Jean-Luc Godard"]);
    assert_eq!(names(&search("?q=am%C3%A9lie").await.1), ["Amélie Poulain"]);
    assert_eq!(names(&search("?q=amelie").await.1), ["Amélie Poulain"]);
    assert_eq!(
        names(&search("?q=claude").await.1),
        ["Claude Rains"],
        "a person credited only in an unreadable library is not listed"
    );
    assert_eq!(names(&search("").await.1).len(), 5);
    sqlx::raw_sql(
        r#"INSERT INTO persons (id, name) SELECT 10000 + g, 'Zz ' || g FROM generate_series(1, 100) g;
           INSERT INTO person_external_ids SELECT 10000 + g, 'tmdb', (10000 + g)::text FROM generate_series(1, 100) g;
           INSERT INTO media_credits (role, character, position, "mediaId", "personId")
             SELECT 'cast', 'x', g, 1, 10000 + g FROM generate_series(1, 100) g"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        names(&search("").await.1).len(),
        50,
        "a blank query lists one page"
    );
    let page3_body = search("?page=3").await.1;
    let (page2, page3) = (names(&search("?page=2").await.1).len(), names(&page3_body));
    assert_eq!(
        (page2, page3.len(), page3.last().copied()),
        (50, 5, Some("Zz 99")),
        "the next pages carry on past the first 50"
    );
    assert_eq!(names(&search("?page=1&limit=2").await.1).len(), 2);
    assert_eq!(search("?page=0").await.0, 400);
    assert_eq!(
        names(&search("?letter=z&limit=200").await.1).len(),
        100,
        "the letter is applied before the page"
    );
    assert_eq!(names(&search("?letter=A").await.1), ["Amélie Poulain"]);
    assert_eq!(names(&search("?letter=%23").await.1).len(), 0);
    sqlx::query(
        r#"UPDATE persons SET departments = '["Acting"]' WHERE name IN ('Zz 7', 'Claude Rains')"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        names(&search("?department=Acting&limit=200").await.1),
        ["Claude Rains", "Zz 7"],
        "the department is applied before the page"
    );
    for q in ["8%C2%BD", "%E2%91%B4"] {
        let (s, _) = search(Box::leak(format!("?q={q}").into_boxed_str())).await;
        assert_eq!(s, 200, "search {q}");
    }
    sqlx::query("DELETE FROM persons WHERE name LIKE 'Zz %'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(names(&search("?q=%20%20").await.1)[0], "Amélie Poulain");
    for q in [
        "%28", "a%26", "x%21", "a%3Ab", "%27", "a%7Cb", "-", "a%5Cb", "%3A",
    ] {
        let (s, _) = search(Box::leak(format!("?q={q}").into_boxed_str())).await;
        assert_eq!(s, 200, "search {q}");
    }
    assert!(!search("?q=a%26").await.1.as_array().unwrap().is_empty());
    assert_eq!(search("?q=%28").await.1, json!([]));
    assert_eq!(search("?q=a&q=b").await.0, 400);
    assert_eq!(
        call(&c, "/api/persons/search", None).await.0,
        401,
        "auth required"
    );
    // the trigger keeps the index in step with the name
    sqlx::query("UPDATE persons SET name = 'Zed Renamed' WHERE id = 1")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(names(&search("?q=zed").await.1), ["Zed Renamed"]);
    assert_eq!(names(&search("?q=claire").await.1), Vec::<&str>::new());
}

fn tmdb_person(name: &str, avatar: Option<&str>) -> Value {
    json!({"name": name, "biography": "fresh bio", "birthday": null, "deathday": null, "placeOfBirth": "Paris",
           "avatarUrl": avatar.map(|a| format!("http://image.tmdb.org/t/p/w500{a}")), "knownForDepartment": "Acting"})
}

async fn seed_credits(pool: &PgPool) {
    media(pool, 1, "movie", Some(11), None, 1).await;
    media(pool, 2, "movie", Some(22), None, 2).await;
    sqlx::raw_sql(
        r#"INSERT INTO media_credits (role, character, position, "mediaId", "personId")
             VALUES ('cast', 'A', 1, 1, 1), ('cast', 'B', 0, 2, 1);
           INSERT INTO media_credits (role, job, department, "mediaId", "personId")
             VALUES ('crew', 'Director', 'Directing', 2, 1)"#,
    )
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrations = false)]
async fn person_detail_applies_the_library_acl(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    person(&pool, 1, "tmdb", 5, "Fresh", "1 day").await;
    seed_credits(&pool).await;
    let (s, d) = call(&c, "/api/persons/1", Some(&c.admin)).await;
    assert_eq!(s, 200);
    assert_eq!(d["person"]["name"], "Fresh");
    let cast: Vec<_> = d["cast"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["character"].clone())
        .collect();
    assert_eq!(cast, [json!("B"), json!("A")], "cast by order");
    assert_eq!(d["cast"][0]["media"]["library"]["path"], "/tmp/b");
    assert_eq!(d["cast"][0]["person"]["id"], 1);
    assert_eq!(d["cast"][0]["media"]["metadata"], Value::Null);
    assert!(d["cast"][0]["media"].get("files").is_none());
    assert_eq!(d["crew"].as_array().unwrap().len(), 1);
    assert!(
        c.stub.seen("person").is_empty(),
        "a fresh person is not refreshed"
    );
    let (_, r) = call(&c, "/api/persons/1", Some(&c.reader)).await;
    assert_eq!(r["cast"].as_array().unwrap().len(), 1, "one cast entry");
    assert_eq!(r["cast"][0]["character"], "A");
    assert!(
        r["cast"][0]["media"].get("path").is_none()
            && r["cast"][0]["media"]["library"].get("path").is_none(),
        "no path leaks"
    );
    assert_eq!(r["crew"], json!([]));
}

#[sqlx::test(migrations = false)]
async fn person_detail_input_errors(pool: PgPool) {
    let c = ctx(pool).await;
    let (s, b) = call(&c, "/api/persons/999", Some(&c.reader)).await;
    assert_eq!(
        (s, b["message"].as_str()),
        (404, Some("Person #999 not found"))
    );
    for p in ["abc", "007", "1e1"] {
        assert_eq!(
            call(&c, &format!("/api/persons/{p}"), Some(&c.reader))
                .await
                .0,
            400,
            "{p}"
        );
        assert_eq!(
            call(
                &c,
                &format!("/api/persons/{p}/provider-credits"),
                Some(&c.reader)
            )
            .await
            .0,
            400,
            "{p}"
        );
    }
    assert_eq!(call(&c, "/api/persons/1", None).await.0, 401);
    assert_eq!(
        call(&c, "/api/persons/1/provider-credits", None).await.0,
        401
    );
    assert_eq!(
        call(&c, "/api/persons/999/provider-credits", Some(&c.reader))
            .await
            .0,
        404
    );
}

#[sqlx::test(migrations = false)]
async fn a_stale_person_is_refreshed_with_its_avatar(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    person(&pool, 1, "tmdb", 5, "Old Name", "8 days").await;
    c.stub
        .ok("person/5", tmdb_person("New Name", Some("/face.jpg")));
    let src = crate::fakes::jpeg();
    c.img.put("/t/p/h632/face.jpg", src.clone());
    let (_, d) = call(&c, "/api/persons/1", Some(&c.reader)).await;
    assert_eq!(
        d["person"]["name"], "Old Name",
        "viewing a person asks no provider"
    );
    assert!(c.stub.seen("person/5").is_empty());
    refresh(&c, 1).await.unwrap();
    let (s, d) = call(&c, "/api/persons/1", Some(&c.reader)).await;
    assert_eq!(s, 200);
    let p = &d["person"];
    assert_eq!(
        (
            p["name"].as_str(),
            p["biography"].as_str(),
            p["placeOfBirth"].as_str()
        ),
        (Some("New Name"), Some("fresh bio"), Some("Paris"))
    );
    assert!(
        p["avatarUrl"]
            .as_str()
            .unwrap()
            .starts_with("/api/images/person/1/")
    );
    assert_eq!(
        p["birthday"], "1970-01-01",
        "a provider null never clears a stored value"
    );
    assert_eq!(p["deathday"], Value::Null);
    assert!(p["metadataRefreshedAt"].is_string() && p["knownForDepartment"] == "Acting");
    assert_eq!(std::fs::read(c.data.join("persons/1.jpg")).unwrap(), src);
    assert!(
        c.data.join("persons/1-thumb.jpg").exists() && c.data.join("persons/1-medium.jpg").exists()
    );
    // a second task is inside the 7 days
    refresh(&c, 1).await.unwrap();
    assert_eq!(c.stub.seen("person/5").len(), 1);
    // the original avatar was asked at `original`
    assert_eq!(c.img.seen("/t/p/").len(), 1);
}

#[sqlx::test(migrations = false)]
async fn refreshing_a_deleted_person_is_not_a_failure(pool: PgPool) {
    let c = ctx(pool).await;
    refresh(&c, 99).await.unwrap();
}

#[sqlx::test(migrations = false)]
async fn a_lock_made_during_the_refresh_is_honoured(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    person(&pool, 1, "tmdb", 5, "Stored", "never").await;
    sqlx::query(r#"UPDATE persons SET "lockedFields" = ARRAY['name']"#)
        .execute(&pool)
        .await
        .unwrap();
    c.stub.ok("person/5", tmdb_person("Remote", None));
    refresh(&c, 1).await.unwrap();
    let n: String = sqlx::query_scalar("SELECT name FROM persons WHERE id = 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, "Stored");
}

#[sqlx::test(migrations = false)]
async fn a_failing_refresh_serves_the_stored_row_and_counts_as_an_attempt(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    person(&pool, 1, "tmdb", 5, "Stored", "never").await;
    c.stub.fail("person/5", 500);
    let e = refresh(&c, 1).await.unwrap_err();
    assert!(e.starts_with("tmdb: "), "{e}");
    let (s, d) = call(&c, "/api/persons/1", Some(&c.reader)).await;
    assert_eq!((s, d["person"]["name"].as_str()), (200, Some("Stored")));
    assert!(d["person"]["metadataRefreshedAt"].is_string());
    sqlx::query(r#"UPDATE persons SET "metadataRefreshedAt" = NULL"#)
        .execute(&pool)
        .await
        .unwrap();
    // an unreachable avatar leaves the stored avatar alone but still refreshes the rest
    c.stub
        .ok("person/5", tmdb_person("Stored", Some("/missing.jpg")));
    refresh(&c, 1).await.unwrap();
    let (_, d) = call(&c, "/api/persons/1", Some(&c.reader)).await;
    assert_eq!(d["person"]["avatarUrl"], Value::Null);
    assert_eq!(d["person"]["biography"], "fresh bio");
}

const MBID: &str = "5b11f4ce-a62d-471e-81fc-a69a8278c7da";

async fn artist(pool: &PgPool, id: i32) {
    artist_with_id(pool, id, MBID).await;
}

async fn artist_with_id(pool: &PgPool, id: i32, mbid: &str) {
    sqlx::query(
        r#"WITH p AS (INSERT INTO persons (id, name) VALUES ($1, 'Stored') RETURNING id)
           INSERT INTO person_external_ids ("personId", provider, value) SELECT id, 'musicbrainz', $2 FROM p"#,
    )
    .bind(id)
    .bind(mbid)
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrations = false)]
async fn a_musicbrainz_artist_is_read_from_its_provider_and_filled_from_the_next(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    let mb = Scripted::new(Namespace::MUSICBRAINZ);
    let fanart = Scripted::new(Namespace::Core(ExternalProvider::FanartTv));
    fanart.serve_persons_of(Namespace::MUSICBRAINZ);
    c.st.metadata.add_plugin(fanart.clone());
    c.st.metadata.add_plugin(mb.clone());
    artist(&pool, 1).await;
    mb.ok(
        &format!("person/{MBID}"),
        json!({"name": "Ana", "birthday": "1943-02-01", "placeOfBirth": "Lyon"}),
    );
    fanart.ok(
        &format!("person/{MBID}"),
        json!({"biography": "from fanart", "avatarUrl": "http://image.tmdb.org/t/p/w500/f.jpg"}),
    );
    c.img.put("/t/p/h632/f.jpg", crate::fakes::jpeg());
    refresh(&c, 1).await.unwrap();
    let (s, d) = call(&c, "/api/persons/1", Some(&c.reader)).await;
    let p = &d["person"];
    assert_eq!(
        (
            s,
            p["name"].as_str(),
            p["biography"].as_str(),
            p["placeOfBirth"].as_str()
        ),
        (200, Some("Ana"), Some("from fanart"), Some("Lyon"))
    );
    assert!(
        p["avatarUrl"]
            .as_str()
            .unwrap()
            .starts_with("/api/images/person/1/")
    );
    assert_eq!(
        (mb.seen("person").len(), fanart.seen("person").len()),
        (1, 1)
    );
    // a record that holds an image and a biography asks nobody else
    mb.ok(
        &format!("person/{MBID}"),
        json!({"name": "Ana", "biography": "own", "avatarUrl": "http://image.tmdb.org/t/p/w500/f.jpg"}),
    );
    sqlx::query(r#"UPDATE persons SET "metadataRefreshedAt" = NULL WHERE id = 1"#)
        .execute(&pool)
        .await
        .unwrap();
    refresh(&c, 1).await.unwrap();
    assert_eq!(
        (mb.seen("person").len(), fanart.seen("person").len()),
        (2, 1)
    );
    // a failing filler never fails the artist
    fanart.fail(&format!("person/{MBID}"), 500);
    mb.ok(&format!("person/{MBID}"), json!({"name": "Ana"}));
    sqlx::query(
        r#"UPDATE persons SET "metadataRefreshedAt" = NULL, biography = NULL WHERE id = 1"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    refresh(&c, 1).await.unwrap();
    let (_, d) = call(&c, "/api/persons/1", Some(&c.reader)).await;
    assert!(d["person"]["metadataRefreshedAt"].is_string());
    assert_eq!(fanart.seen("person").len(), 2);
}

#[sqlx::test(migrations = false)]
async fn the_discography_reads_the_database_and_asks_no_provider(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    let mb = Scripted::new(Namespace::MUSICBRAINZ);
    c.st.metadata.add_plugin(mb.clone());
    artist(&pool, 1).await;
    mb.ok(
        &format!("credits/{MBID}"),
        json!({"albums": [{"externalId": "rg-1", "title": "One"}]}),
    );
    let (s, d) = call(&c, "/api/persons/1/discography", Some(&c.reader)).await;
    assert_eq!(
        (s, &d["albums"], &d["partial"], &d["popular"]),
        (200, &json!([]), &json!(false), &json!([]))
    );
    assert_eq!(
        d["artist"]["externalIds"],
        json!([{"provider": "musicbrainz", "value": MBID}])
    );
    assert!(mb.seen("credits").is_empty() && mb.seen("person").is_empty());
}

#[sqlx::test(migrations = false)]
async fn a_404_asks_the_other_provider_and_pins_the_row(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    person(&pool, 1, "tmdb", 5, "Stored", "8 days").await;
    c.tvdb.ok(
        "person/5",
        json!({"name": "From Tvdb", "biography": "english", "knownForDepartment": "Directing"}),
    );
    refresh(&c, 1).await.unwrap();
    let (_, d) = call(&c, "/api/persons/1", Some(&c.reader)).await;
    assert_eq!(
        (
            d["person"]["name"].as_str(),
            d["person"]["provider"].as_str()
        ),
        (Some("From Tvdb"), Some("tvdb"))
    );
    assert_eq!(d["person"]["knownForDepartment"], "Directing");
    let stored: String =
        sqlx::query_scalar(r#"SELECT provider FROM person_external_ids WHERE "personId" = 1"#)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(stored, "tvdb");
}

#[sqlx::test(migrations = false)]
async fn a_pin_that_breaks_the_unique_pair_keeps_the_provider(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    person(&pool, 1, "tmdb", 5, "Stored", "8 days").await;
    person(&pool, 2, "tvdb", 5, "Holder", "1 day").await;
    c.tvdb.ok("person/5", json!({"name": "From Tvdb"}));
    c.tvdb.ok("credits/5", json!({"cast": [], "crew": []}));
    let (s, d) = call(&c, "/api/persons/1/provider-credits", Some(&c.reader)).await;
    assert_eq!(
        (s, d["provider"].as_str()),
        (200, Some("tmdb")),
        "provider credits"
    );
    refresh(&c, 1).await.unwrap();
    let (_, d) = call(&c, "/api/persons/1", Some(&c.reader)).await;
    assert_eq!(d["person"]["provider"], "tmdb");
    assert_eq!(d["person"]["name"], "From Tvdb");
}

#[sqlx::test(migrations = false)]
async fn with_tvdb_unavailable_a_tvdb_person_is_asked_of_tmdb(pool: PgPool) {
    let c = ctx_with(pool.clone(), false).await;
    person(&pool, 1, "tvdb", 5, "Stored", "8 days").await;
    c.stub.ok("person/5", tmdb_person("Via Tmdb", None));
    refresh(&c, 1).await.unwrap();
    let (_, d) = call(&c, "/api/persons/1", Some(&c.reader)).await;
    assert_eq!(d["person"]["name"], "Via Tmdb");
    assert!(c.tvdb.seen("person").is_empty());
}

#[sqlx::test(migrations = false)]
async fn provider_credits_link_on_type_and_id_for_readable_media(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    person(&pool, 1, "tmdb", 5, "P", "1 day").await;
    media(&pool, 1, "movie", Some(11), None, 1).await;
    media(&pool, 2, "series", Some(11), None, 1).await;
    media(&pool, 3, "movie", Some(33), None, 2).await;
    c.stub.ok(
        "credits/5",
        json!({"cast": [
            {"externalId": 11, "mediaType": "movie", "title": "M", "character": "X", "posterUrl": "https://image.tmdb.org/t/p/w500/a.jpg"},
            {"externalId": 11, "mediaType": "series", "title": "S", "character": "Y"},
            {"externalId": 33, "mediaType": "movie", "title": "Hidden", "character": "Z"},
            {"externalId": 99, "mediaType": "movie", "title": "Unowned", "character": "W"}],
        "crew": [{"externalId": 11, "mediaType": "movie", "title": "M", "job": "Director", "department": "Directing"}]}),
    );
    let (s, d) = call(&c, "/api/persons/1/provider-credits", Some(&c.reader)).await;
    assert_eq!((s, d["provider"].as_str()), (200, Some("tmdb")));
    let link = |list: &str| -> Vec<Value> {
        d[list]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["mediaId"].clone())
            .collect()
    };
    assert_eq!(
        link("cast"),
        [json!(1), json!(2), Value::Null, Value::Null],
        "linked by (type, id)"
    );
    assert_eq!(link("crew"), [json!(1)]);
    assert_eq!(d["cast"][0]["title"], "M");
    assert_eq!(d["cast"][1]["mediaType"], "series");
    assert_eq!(d["cast"][1]["title"], "S");
    assert!(d["cast"][0].get("job").is_none() && d["crew"][0].get("character").is_none());
    let (_, a) = call(&c, "/api/persons/1/provider-credits", Some(&c.admin)).await;
    assert_eq!(a["cast"][2]["mediaId"], 3);
    // the credits route does not refresh the row
    let refreshed: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar(r#"SELECT "metadataRefreshedAt" FROM persons WHERE id = 1"#)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(refreshed.is_some());
    c.stub.fail("credits/5", 500);
    let (s, b) = call(&c, "/api/persons/1/provider-credits", Some(&c.reader)).await;
    assert_eq!(s, 503);
    assert!(
        b["message"]
            .as_str()
            .unwrap()
            .starts_with("Metadata request failed on tmdb")
    );
}

#[sqlx::test(migrations = false)]
async fn persisting_credits_does_not_fetch_person_details(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    media(&pool, 1, "movie", Some(603), None, 1).await;
    let d = fliks_server::metadata::service::Details::from_value(&json!({
        "provider": "tmdb", "title": "T",
        "cast": [{"externalId": 5, "name": "A", "character": "X", "order": 0}],
        "crew": [{"externalId": 6, "name": "B", "job": "Director", "department": "Directing"}],
    }));
    fliks_server::metadata::service::persist_credits(
        &c.st,
        1,
        MediaKind::Movie,
        Namespace::TMDB,
        &d,
        &[],
    )
    .await
    .unwrap();
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM persons")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 2);
    assert!(c.stub.seen("person").is_empty());
}

#[sqlx::test(migrations = false)]
async fn persisting_details_writes_the_table_of_the_kind(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    media(&pool, 1, "movie", Some(603), None, 1).await;
    media(&pool, 2, "series", Some(604), None, 2).await;
    let d = |v: Value| fliks_server::metadata::service::Details::from_value(&v);
    let first = d(
        json!({"provider": "tmdb", "title": "T", "budget": 7, "tagline": "x",
        "voteCount": 3, "keywords": ["a"]}),
    );
    for (id, kind) in [(1, MediaKind::Movie), (2, MediaKind::Series)] {
        fliks_server::metadata::service::persist_credits(
            &c.st,
            id,
            kind,
            Namespace::TMDB,
            &first,
            &[],
        )
        .await
        .unwrap();
    }
    let again = d(json!({"provider": "tmdb", "title": "T", "voteCount": 4}));
    fliks_server::metadata::service::persist_credits(
        &c.st,
        2,
        MediaKind::Series,
        Namespace::TMDB,
        &again,
        &[],
    )
    .await
    .unwrap();
    let movie: (Option<i64>, Option<String>) =
        sqlx::query_as(r#"SELECT budget, tagline FROM movie_details WHERE "mediaId" = 1"#)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(movie, (Some(7), Some("x".into())));
    let series: (Option<i32>, Option<String>, Value) = sqlx::query_as(
        r#"SELECT "voteCount", tagline, keywords FROM series_details WHERE "mediaId" = 2"#,
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        series,
        (Some(4), Some("x".into()), json!(["a"])),
        "an absent field keeps the stored value"
    );
    let n: i64 = sqlx::query_scalar(
        r#"SELECT (SELECT COUNT(*) FROM movie_details WHERE "mediaId" = 2)
                + (SELECT COUNT(*) FROM series_details WHERE "mediaId" = 1)"#,
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(n, 0);
}

#[sqlx::test(migrations = false)]
async fn concurrent_credit_persists_make_one_person_per_id(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    for id in 1..=2 {
        media(&pool, id, "movie", Some(600 + id), None, id).await;
    }
    let cast = |extra: i64| {
        let mut rows: Vec<Value> = (1..=40)
            .map(
                |i| json!({"externalId": i, "name": format!("P{i}"), "character": "X", "order": i}),
            )
            .collect();
        rows.push(json!({"externalId": 100 + extra, "name": "Own", "character": "Y", "order": 41}));
        fliks_server::metadata::service::Details::from_value(
            &json!({"provider": "tmdb", "title": "T", "cast": rows}),
        )
    };
    let (a, b) = (cast(1), cast(2));
    let (ra, rb) = tokio::join!(
        fliks_server::metadata::service::persist_credits(
            &c.st,
            1,
            MediaKind::Movie,
            Namespace::TMDB,
            &a,
            &[]
        ),
        fliks_server::metadata::service::persist_credits(
            &c.st,
            2,
            MediaKind::Movie,
            Namespace::TMDB,
            &b,
            &[]
        )
    );
    ra.unwrap();
    rb.unwrap();
    let (persons, ids): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM persons), (SELECT COUNT(DISTINCT value) FROM person_external_ids)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((persons, ids), (42, 42));
}

#[sqlx::test(migrations = false)]
async fn a_person_without_an_id_is_served_and_never_refreshed(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    sqlx::query("INSERT INTO persons (id, name, \"metadataRefreshedAt\") VALUES (1, 'Solo', NULL)")
        .execute(&pool)
        .await
        .unwrap();
    let (s, d) = call(&c, "/api/persons/1", Some(&c.reader)).await;
    assert_eq!(s, 200);
    assert_eq!(
        (
            &d["person"]["provider"],
            &d["person"]["tmdbId"],
            &d["person"]["metadataRefreshedAt"]
        ),
        (&Value::Null, &Value::Null, &Value::Null)
    );
    let (s, d) = call(&c, "/api/persons/1/provider-credits", Some(&c.reader)).await;
    assert_eq!(s, 200);
    assert_eq!(d, json!({"provider": null, "cast": [], "crew": []}));
}

#[sqlx::test(migrations = false)]
async fn persisting_credits_skips_person_ids_the_table_refuses(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    media(&pool, 1, "movie", Some(603), None, 1).await;
    let d = fliks_server::metadata::service::Details::from_value(&json!({
        "provider": "tmdb", "title": "T",
        "cast": [
            {"externalId": 5, "name": "A", "character": "X", "order": 0},
            {"externalId": 0, "name": "Z", "character": "X", "order": 1},
            {"externalId": 1_000_000_000, "name": "Big", "character": "X", "order": 2},
            {"externalId": -3, "name": "Neg", "character": "X", "order": 3}
        ],
    }));
    fliks_server::metadata::service::persist_credits(
        &c.st,
        1,
        MediaKind::Movie,
        Namespace::TMDB,
        &d,
        &[],
    )
    .await
    .unwrap();
    let (persons, credits): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM persons), (SELECT COUNT(*) FROM media_credits)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((persons, credits), (1, 1));
}

const REC: &str = "6b5fb1a0-12a3-4f0c-9a4d-0c9f6c8d2e11";
const GROUP: &str = "7c6ac2b1-23b4-4a1d-8b5e-1d0a7d9e3f22";

fn recording(id: &str, group: &str) -> Value {
    json!({"externalId": id, "title": "Song", "durationMs": 180000,
           "artists": [{"name": "Ana", "id": MBID}],
           "album": {"externalId": group, "title": "Alpha", "year": 1999, "mediaType": "album"}})
}

async fn music_ctx(pool: PgPool) -> (Ctx, Arc<Scripted>) {
    let c = ctx(pool).await;
    let mb = Scripted::new(Namespace::MUSICBRAINZ);
    c.st.metadata.add_plugin(mb.clone());
    (c, mb)
}

#[sqlx::test(migrations = false)]
async fn an_answer_a_later_provider_gave_after_an_earlier_one_failed_is_not_cached(pool: PgPool) {
    let c = ctx(pool).await;
    let uri = "/api/metadata/search/movie?q=degraded";
    c.stub.fail("search/movie", 500);
    c.tvdb.ok("search/movie", json!([movie(12)]));
    let (s, first) = call(&c, uri, Some(&c.admin)).await;
    assert_eq!(s, 200, "{first}");
    c.stub.ok("search/movie", json!([movie(11)]));
    let (_, again) = call(&c, uri, Some(&c.admin)).await;
    assert_ne!(again, first, "the healthy provider is asked again");
    assert_eq!(c.stub.seen("search/movie").len(), 2);
    call(&c, uri, Some(&c.admin)).await;
    assert_eq!(
        c.stub.seen("search/movie").len(),
        2,
        "a healthy answer is kept"
    );
}

#[sqlx::test(migrations = false)]
async fn a_repeated_search_is_served_from_the_cache_and_still_marked_live(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    c.stub.ok("search/movie", json!([movie(11)]));
    let uri = |q: &str| format!("/api/metadata/search/movie?q={q}");
    let (_, first) = call(&c, &uri("Sample%20%20Query"), Some(&c.admin)).await;
    assert_eq!(first[0]["existingMediaId"], Value::Null);
    media(&pool, 1, "movie", Some(11), None, 1).await;
    let (_, again) = call(&c, &uri("sample%20query"), Some(&c.admin)).await;
    assert_eq!(
        again[0]["existingMediaId"], 1,
        "marks are read after the cache"
    );
    assert_eq!(c.stub.seen("search/movie").len(), 1);
    call(
        &c,
        "/api/metadata/search/movie?q=sample%20query&page=2",
        Some(&c.admin),
    )
    .await;
    assert_eq!(
        c.stub.seen("search/movie").len(),
        2,
        "the page is part of the key"
    );
    // a failed walk is not kept
    c.stub.fail("search/movie", 500);
    c.tvdb.fail("search/movie", 500);
    assert_eq!(call(&c, &uri("other"), Some(&c.admin)).await.0, 503);
    c.stub.ok("search/movie", json!([movie(12)]));
    assert_eq!(call(&c, &uri("other"), Some(&c.admin)).await.0, 200);
}

#[sqlx::test(migrations = false)]
async fn a_search_names_its_provider_and_a_pinned_page_asks_that_provider_alone(pool: PgPool) {
    let c = ctx(pool).await;
    let name = |h: &axum::http::HeaderMap| {
        h.get("x-fliks-provider")
            .map(|v| v.to_str().unwrap().to_owned())
    };
    c.stub.ok("search/movie", json!([movie(11)]));
    let uri = "/api/metadata/search/movie?q=named";
    let (_, h, _) = call_full(&c, uri, Some(&c.admin)).await;
    assert_eq!(name(&h).as_deref(), Some("tmdb"));
    assert!(h.get("x-fliks-degraded").is_none(), "healthy: not degraded");
    let (_, h, _) = call_full(&c, uri, Some(&c.admin)).await;
    assert_eq!(name(&h).as_deref(), Some("tmdb"), "a cache hit too");
    assert_eq!(c.stub.seen("search/movie").len(), 1);
    c.stub.fail("search/movie", 500);
    c.tvdb.ok(
        "search/movie",
        json!([{"provider": "tvdb", "tvdbId": 90, "title": "V", "year": 2001}]),
    );
    let (_, h, v) = call_full(&c, "/api/metadata/search/movie?q=empty", Some(&c.admin)).await;
    assert_eq!(
        name(&h).as_deref(),
        Some("tvdb"),
        "the next one answers when the first fails"
    );
    assert_eq!(
        h.get("x-fliks-degraded").map(|v| v.to_str().unwrap()),
        Some("1")
    );
    assert_eq!(v.as_array().unwrap().len(), 1);
    c.stub.ok("search/movie", json!([]));
    c.tvdb.ok("search/movie", json!([]));
    let (_, h, v) = call_full(&c, "/api/metadata/search/movie?q=none", Some(&c.admin)).await;
    assert_eq!(
        (name(&h), v),
        (None, json!([])),
        "no header on an empty answer"
    );
    // a pinned page ends with its provider; an unpinned one is final on empty too
    c.tvdb.ok(
        "search/movie",
        json!([{"provider": "tvdb", "tvdbId": 91, "title": "W", "year": 2002}]),
    );
    let seen = c.tvdb.seen("search/movie").len();
    let (_, h, v) = call_full(
        &c,
        "/api/metadata/search/movie?q=paged&page=2&provider=tmdb",
        Some(&c.admin),
    )
    .await;
    assert_eq!((name(&h), v), (None, json!([])));
    assert_eq!(
        c.tvdb.seen("search/movie").len(),
        seen,
        "the other provider is not asked"
    );
    let (_, h, v) = call_full(
        &c,
        "/api/metadata/search/movie?q=paged&page=2",
        Some(&c.admin),
    )
    .await;
    assert_eq!((name(&h), v), (None, json!([])), "an empty answer is final");
    c.stub.fail("search/movie", 500);
    let uri = "/api/metadata/search/movie?q=down&page=2&provider=tmdb";
    assert_eq!(call(&c, uri, Some(&c.admin)).await.0, 503);
}

#[sqlx::test(migrations = false)]
async fn a_hit_carries_the_state_of_its_media_and_the_request_of_the_caller(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    media(&pool, 1, "movie", Some(11), None, 1).await;
    media(&pool, 2, "movie", Some(22), None, 1).await;
    media(&pool, 3, "movie", Some(33), None, 1).await;
    sqlx::raw_sql(
        r#"UPDATE media SET monitored = true WHERE id IN (1, 2);
           UPDATE media SET monitored = false WHERE id = 3;
           INSERT INTO media_files (id, "mediaId", "folderId", "relativePath", size, quality)
             SELECT 1, 1, id, '1.mkv', 1, 'x' FROM library_folders WHERE "libraryId" = 1 LIMIT 1"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let reader: i32 = sqlx::query_scalar("SELECT id FROM users WHERE username = 'reader'")
        .fetch_one(&pool)
        .await
        .unwrap();
    for (ext, status, user) in [
        ("44", "approved", reader),
        ("55", "removed", reader),
        ("66", "pending", 1),
    ] {
        sqlx::query(
            r#"INSERT INTO requests ("userId", "mediaType", title, status, provider, "externalId")
               VALUES ($1, 'movie', 't', $2::requests_status_enum, 'tmdb', $3)"#,
        )
        .bind(user)
        .bind(status)
        .bind(ext)
        .execute(&pool)
        .await
        .unwrap();
    }
    c.stub.ok(
        "search/movie",
        json!([
            movie(11),
            movie(22),
            movie(33),
            movie(44),
            movie(55),
            movie(66)
        ]),
    );
    let (_, v) = call(&c, "/api/metadata/search/movie?q=s", Some(&c.reader)).await;
    let pick = |k: &str| {
        v.as_array()
            .unwrap()
            .iter()
            .map(|h| h[k].clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        pick("state"),
        [
            json!("owned"),
            json!("wanted"),
            json!("missing"),
            Value::Null,
            Value::Null,
            Value::Null
        ]
    );
    assert_eq!(
        pick("requestStatus"),
        [
            Value::Null,
            Value::Null,
            Value::Null,
            json!("approved"),
            Value::Null,
            Value::Null
        ],
        "a removed request and another user's request are not the caller's"
    );
    assert_eq!(
        pick("othersRequestStatus")[5],
        json!("pending"),
        "another user's in-flight request"
    );
}

#[sqlx::test(migrations = false)]
async fn a_slow_provider_is_cut_after_three_seconds_and_the_next_one_answers(pool: PgPool) {
    let c = ctx(pool).await;
    c.stub.slow(std::time::Duration::from_millis(3300));
    c.stub.ok("search/movie", json!([movie(11)]));
    c.tvdb.ok(
        "search/movie",
        json!([{"provider": "tvdb", "tvdbId": 90, "title": "V", "year": 2001}]),
    );
    let t = std::time::Instant::now();
    let (s, v) = call(&c, "/api/metadata/search/movie?q=slow", Some(&c.admin)).await;
    assert_eq!((s, v[0]["provider"].as_str()), (200, Some("tvdb")), "{v}");
    assert!(t.elapsed() < std::time::Duration::from_millis(3300));
    c.tvdb.fail("search/movie", 500);
    let (s, b) = call(&c, "/api/metadata/search/movie?q=slow2", Some(&c.admin)).await;
    assert_eq!(s, 503);
    assert!(
        b["message"]
            .as_str()
            .unwrap()
            .ends_with("failed on tmdb: timed out"),
        "{b}"
    );
}

#[sqlx::test(migrations = false)]
async fn an_album_search_targets_artists_and_recordings(pool: PgPool) {
    let (c, mb) = music_ctx(pool.clone()).await;
    artist(&pool, 7).await;
    mb.ok(
        "search/album/artist",
        json!([{"externalId": MBID, "name": "Ana", "artistType": "Person", "country": "FR"},
               {"externalId": "8d7bd3c2-34c5-4b2e-9c6f-2e1b8eaf4a33", "name": "Bo"},
               {"externalId": "bad", "name": "Dropped"}]),
    );
    let (s, v) = call(
        &c,
        "/api/metadata/search/album?q=a&target=artist",
        Some(&c.reader),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v.as_array().unwrap().len(), 2);
    assert_eq!(
        (v[0]["personId"].clone(), v[1]["personId"].clone()),
        (json!(7), Value::Null)
    );
    assert_eq!(
        (v[0]["artistType"].as_str(), v[0]["country"].as_str()),
        (Some("Person"), Some("FR"))
    );

    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        r#"INSERT INTO libraries (id, name, "mediaTypes") VALUES (3, 'M', '["album"]');
           INSERT INTO library_folders ("libraryId", path) VALUES (3, '/tmp/m');
           INSERT INTO media (id, title, type, "libraryId", "folderName") VALUES (50, 'Alpha', 'album', 3, 'a');
           INSERT INTO media_external_ids ("mediaId", kind, provider, value) VALUES (50, 'album', 'musicbrainz', '{GROUP}');
           INSERT INTO editions (id, "mediaId", family) VALUES (50, 50, 'audio');
           INSERT INTO items (id, "mediaId", "editionId", title) VALUES (50, 50, 50, 'Song');
           INSERT INTO track_details ("itemId", "mediaId", position, "recordingMbid") VALUES (50, 50, 1, '{REC}');
           INSERT INTO media_files (id, "mediaId", "folderId", "relativePath", size, quality)
             SELECT 50, 50, id, 's.flac', 1, 'FLAC' FROM library_folders WHERE "libraryId" = 3;
           INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", version, position) VALUES (50, 50, 50, 0, 0);
           INSERT INTO media (id, title, type, "libraryId", "folderName", monitored) VALUES (51, 'Beta', 'album', 3, 'b', true);
           INSERT INTO editions (id, "mediaId", family) VALUES (51, 51, 'audio');
           INSERT INTO items (id, "mediaId", "editionId", title, monitored) VALUES (51, 51, 51, 'Other', true);
           INSERT INTO track_details ("itemId", "mediaId", position, "recordingMbid")
             VALUES (51, 51, 1, '9e8ce4d3-45d6-4c3f-8d70-3f2c9fb05b44')"#
    )))
    .execute(&pool)
    .await
    .unwrap();
    mb.ok(
        "search/album/recording",
        json!([
            recording(REC, GROUP),
            recording(
                "9e8ce4d3-45d6-4c3f-8d70-3f2c9fb05b44",
                "0f9df5e4-56e7-4d40-9e81-4a3dafc16c55"
            )
        ]),
    );
    let uri = "/api/metadata/search/album?q=song&target=recording";
    let (s, v) = call(&c, uri, Some(&c.admin)).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(
        (v[0]["trackId"].clone(), v[1]["trackId"].clone()),
        (json!(50), Value::Null)
    );
    assert_eq!(
        (v[0]["existingMediaId"].clone(), v[0]["state"].clone()),
        (json!(50), json!("owned"))
    );
    assert_eq!(
        (v[1]["existingMediaId"].clone(), v[1]["state"].clone()),
        (json!(51), json!("wanted")),
        "a fileless monitored track is held"
    );
    assert_eq!(v[0]["album"]["existingMediaId"], 50);
    assert_eq!(v[0]["album"]["state"], "owned");
    assert_eq!(v[1]["album"]["existingMediaId"], Value::Null);
    assert_eq!(
        (v[0]["artists"][0].as_str(), v[0]["durationMs"].as_u64()),
        (Some("Ana"), Some(180000))
    );
    let (_, reader) = call(&c, uri, Some(&c.reader)).await;
    assert_eq!(
        reader[0]["trackId"],
        Value::Null,
        "a library the caller cannot read holds nothing"
    );
    assert_eq!(mb.seen("search/album/recording").len(), 1, "cached");

    for bad in ["target=nope", "target=artist"] {
        let kind = if bad == "target=artist" {
            "movie"
        } else {
            "album"
        };
        let (s, _) = call(
            &c,
            &format!("/api/metadata/search/{kind}?q=x&{bad}"),
            Some(&c.admin),
        )
        .await;
        assert_eq!(s, 400, "{bad} on {kind}");
    }
    mb.ok("search/album", json!([]));
    assert_eq!(
        call(
            &c,
            "/api/metadata/search/album?q=x&target=album",
            Some(&c.admin)
        )
        .await
        .0,
        200
    );
}

#[sqlx::test(migrations = false)]
async fn music_hits_carry_the_downloading_state_and_the_request_status_of_the_caller(pool: PgPool) {
    const REC2: &str = "9e8ce4d3-45d6-4c3f-8d70-3f2c9fb05b44";
    let (c, mb) = music_ctx(pool.clone()).await;
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        r#"INSERT INTO libraries (id, name, "mediaTypes") VALUES (3, 'M', '["album"]');
           INSERT INTO library_folders ("libraryId", path) VALUES (3, '/tmp/m');
           INSERT INTO media (id, title, type, "libraryId", "folderName", monitored) VALUES (60, 'Beta', 'album', 3, 'b', true);
           INSERT INTO media_external_ids ("mediaId", kind, provider, value) VALUES (60, 'album', 'musicbrainz', '{GROUP}');
           INSERT INTO editions (id, "mediaId", family) VALUES (60, 60, 'audio');
           INSERT INTO items (id, "mediaId", "editionId", title, monitored) VALUES (60, 60, 60, 'A', true), (61, 60, 60, 'B', true);
           INSERT INTO track_details ("itemId", "mediaId", position, "recordingMbid") VALUES (60, 60, 1, '{REC}'), (61, 60, 2, '{REC2}');
           INSERT INTO acquisition_queue ("pluginId", ref, "mediaId", "itemIds", "sourceId", "sourceName", title,
             quality, method, state) VALUES ('p', 'x', 60, '{{60}}', 's', 'S', 't', 'q', 'auto', 'active')"#
    )))
    .execute(&pool)
    .await
    .unwrap();
    mb.ok(
        "search/album/recording",
        json!([recording(REC, GROUP), recording(REC2, GROUP)]),
    );
    mb.ok(
        "search/album",
        json!([{"externalId": GROUP, "title": "Beta", "year": 1999, "mediaType": "album"}]),
    );
    let ask = |recordings: Option<&'static str>, status: &'static str, ago: i32| {
        let pool = pool.clone();
        async move {
            sqlx::query(
                r#"INSERT INTO requests ("userId", "mediaType", title, status, provider, "externalId", wants, recordings,
                     "createdAt") VALUES ((SELECT id FROM users WHERE username = 'admin'), 'album', 'Beta',
                     $1::requests_status_enum, 'musicbrainz', $2, '[{"family":"audio"}]', $4,
                     now() - make_interval(mins => $3))"#,
            )
            .bind(status)
            .bind(GROUP)
            .bind(ago)
            .bind(recordings.map(|r| vec![r.to_owned()]))
            .execute(&pool)
            .await
            .unwrap();
        }
    };
    let hits = |target: &'static str| {
        let c = &c;
        let uri = format!("/api/metadata/search/album?q=beta&target={target}");
        async move {
            let (s, v) = call(c, &uri, Some(&c.admin)).await;
            assert_eq!(s, 200, "{v}");
            v
        }
    };
    let pick = |v: &Value, k: &str| {
        v.as_array()
            .unwrap()
            .iter()
            .map(|h| h[k].clone())
            .collect::<Vec<_>>()
    };
    ask(Some(REC2), "pending", 3).await;
    let rec = hits("recording").await;
    assert_eq!(pick(&rec, "state"), [json!("downloading"), json!("wanted")]);
    assert_eq!(
        pick(&rec, "requestStatus"),
        [Value::Null, json!("pending")],
        "a request naming a recording covers only it"
    );
    let album = hits("album").await;
    assert_eq!(
        (album[0]["state"].clone(), album[0]["requestStatus"].clone()),
        (json!("downloading"), Value::Null),
        "a track request is not a whole-album one"
    );

    ask(None, "approved", 2).await;
    let rec = hits("recording").await;
    assert_eq!(
        pick(&rec, "requestStatus"),
        [json!("approved"), json!("approved")]
    );
    assert_eq!(hits("album").await[0]["requestStatus"], "approved");

    ask(None, "removed", 1).await;
    let rec = hits("recording").await;
    assert_eq!(
        pick(&rec, "requestStatus"),
        [Value::Null, Value::Null],
        "the newest is removed"
    );
    assert_eq!(hits("album").await[0]["requestStatus"], Value::Null);
}

#[sqlx::test(migrations = false)]
async fn resolving_an_artist_is_idempotent_names_it_from_the_provider_and_never_matches_by_name(
    pool: PgPool,
) {
    let (c, mb) = music_ctx(pool.clone()).await;
    mb.serve_persons_of(Namespace::MUSICBRAINZ);
    mb.ok(
        &format!("person/{MBID}"),
        json!({"name": "Ana", "sortName": "Ana"}),
    );
    let post = |body: Value, tok: String| {
        let app = c.app.clone();
        async move {
            let res = app
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/api/persons/resolve")
                        .header("authorization", format!("Bearer {tok}"))
                        .header("content-type", "application/json")
                        .body(Body::from(body.to_string()))
                        .unwrap(),
                )
                .await
                .unwrap();
            let s = res.status().as_u16();
            let b = axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap();
            (
                s,
                serde_json::from_slice::<Value>(&b).unwrap_or(Value::Null),
            )
        }
    };
    let body = json!({"provider": "musicbrainz", "externalId": MBID.to_uppercase()});
    assert_eq!(
        post(body.clone(), c.reader.clone()).await.0,
        403,
        "media.create"
    );
    let ((s1, a), (s2, b)) = (
        post(body.clone(), c.admin.clone()).await,
        post(body, c.admin.clone()).await,
    );
    assert_eq!((s1, s2, &a["id"]), (200, 200, &b["id"]));
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM persons WHERE name = 'Ana'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 1, "the name comes from the provider");
    let other = "8d7bd3c2-34c5-4b2e-9c6f-2e1b8eaf4a33";
    artist_with_id(&pool, 71, other).await;
    mb.ok(&format!("person/{other}"), json!({"name": "Whoever"}));
    let (_, held) = post(
        json!({"provider": "musicbrainz", "externalId": other}),
        c.admin.clone(),
    )
    .await;
    assert_eq!(held["id"], 71, "the person holding the id wins");
    // A person of the same name that holds no MusicBrainz id never takes the id.
    sqlx::query("INSERT INTO persons (id, name) VALUES (72, 'Namesake')")
        .execute(&pool)
        .await
        .unwrap();
    let third = "0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d";
    mb.ok(&format!("person/{third}"), json!({"name": "Namesake"}));
    let (s, fresh) = post(
        json!({"provider": "musicbrainz", "externalId": third}),
        c.admin.clone(),
    )
    .await;
    assert_eq!(s, 200, "{fresh}");
    assert_ne!(fresh["id"], 72, "the same name is another person");
    for bad in [
        json!({"provider": "tmdb", "externalId": "1"}),
        json!({"provider": "musicbrainz", "externalId": "x"}),
        json!({"provider": "musicbrainz", "externalId": MBID, "name": "client name"}),
    ] {
        assert_eq!(post(bad, c.admin.clone()).await.0, 400);
    }
}

async fn identify_series(c: &Ctx, listed: &[i32]) {
    let eps: Vec<Value> = listed
        .iter()
        .map(|n| json!({"episodeNumber": n, "title": format!("E{n}")}))
        .collect();
    c.stub.ok(
        "children/500",
        json!([{"seasonNumber": 1, "episodes": eps}]),
    );
    let req = Request::builder()
        .method("POST")
        .uri("/api/media/5/identify")
        .header("authorization", format!("Bearer {}", c.admin))
        .header("content-type", "application/json")
        .body(Body::from(json!({"tmdbId": 500}).to_string()))
        .unwrap();
    let res = c.app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status().as_u16(), 201);
    for _ in 0..200 {
        if crate::fakes::active_tasks(&c.st.db).await == 0 {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("the identify task did not settle");
}

/// A provider that stops listing an episode takes it out of the library unless a file or a user's
/// row holds it (`media-write.md` rules 50-51).
#[sqlx::test(migrations = false)]
async fn identify_keeps_the_unlisted_episodes_a_file_or_a_user_holds(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    media(&pool, 5, "series", Some(500), None, 1).await;
    sqlx::query(r#"INSERT INTO editions ("mediaId", family) VALUES (5, 'video')"#)
        .execute(&pool)
        .await
        .unwrap();
    c.stub.ok(
        "work/series/500",
        json!({"tmdbId": 500, "title": "Show", "year": 2020}),
    );
    identify_series(&c, &[1, 2, 3, 4, 5]).await;
    let ids: Vec<(i32, i32)> = sqlx::query_as(
        r#"SELECT i."number", i.id FROM items i JOIN item_groups g ON g.id = i."groupId"
           WHERE g."mediaId" = 5 ORDER BY 1"#,
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(ids.len(), 5);
    let id = |n: i32| ids.iter().find(|(m, _)| *m == n).unwrap().1;
    sqlx::query(r#"INSERT INTO users (id, username) VALUES (50, 'watcher')"#)
        .execute(&pool)
        .await
        .unwrap();
    for n in [3, 4] {
        sqlx::query(r#"INSERT INTO playback_history ("userId", "itemId") VALUES (50, $1)"#)
            .bind(id(n))
            .execute(&pool)
            .await
            .unwrap();
    }
    sqlx::query(
        r#"WITH f AS (INSERT INTO media_files ("mediaId", "folderId", "relativePath", size, quality)
                      VALUES (5, 1, 'Show - S01E03.mkv', 1, 'WEBDL-1080p') RETURNING id)
           INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", version) SELECT $1, f.id, 5, 0 FROM f"#,
    )
    .bind(id(3))
    .execute(&pool)
    .await
    .unwrap();

    identify_series(&c, &[1, 2]).await;

    let left: Vec<i32> = sqlx::query_scalar(
        r#"SELECT i."number" FROM items i JOIN item_groups g ON g.id = i."groupId"
           WHERE g."mediaId" = 5 ORDER BY 1"#,
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        left,
        [1, 2, 3, 4],
        "episode 5 had nothing, episodes 3 and 4 stay"
    );
    let wanted: Vec<(i32, bool)> =
        sqlx::query_as(r#"SELECT "number", monitored FROM items WHERE id = ANY($1) ORDER BY 1"#)
            .bind([id(3), id(4)])
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        wanted,
        [(3, true), (4, false)],
        "only the one with no file is unmonitored"
    );
    let history: i64 = sqlx::query_scalar(r#"SELECT count(*) FROM playback_history"#)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(history, 2);
}

#[sqlx::test(migrations = false)]
async fn metadata_routes_need_media_read_and_a_bounded_page(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    sqlx::raw_sql(
        r#"INSERT INTO roles (name, permissions) VALUES ('none', '[]');
INSERT INTO users (username, "isAdmin", "roleId") VALUES ('none', false, (SELECT id FROM roles WHERE name = 'none'))"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let id: i32 = sqlx::query_scalar("SELECT id FROM users WHERE username = 'none'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let tok = session::token(&c.st, id, "none").await;
    for uri in [
        "/api/metadata/providers",
        "/api/metadata/search/movie?q=x",
        "/api/metadata/trending/movie",
        "/api/metadata/trending/album",
        "/api/metadata/genres/tv",
        "/api/persons/1/provider-credits",
        "/api/metadata/tmdb/movie/1",
        "/api/metadata/metron/comic/1",
        "/api/metadata/openlibrary/book/OL1W",
        "/api/metadata/musicbrainz/album/1",
    ] {
        assert_eq!(call(&c, uri, Some(&tok)).await.0, 403, "{uri}");
    }
    let (s, _) = call(
        &c,
        "/api/metadata/search/movie?q=x&page=501",
        Some(&c.reader),
    )
    .await;
    assert_eq!(s, 400);
    let (s, _) = call(
        &c,
        "/api/metadata/search/movie?q=x&page=500",
        Some(&c.reader),
    )
    .await;
    assert_ne!(s, 400);
}

/// Identification asks the next provider when the first answers empty (`metadata.md` rule 8).
#[sqlx::test(migrations = false)]
async fn an_identification_walk_falls_through_an_empty_first_provider(pool: PgPool) {
    let c = ctx(pool).await;
    c.stub.ok("search/movie", json!([]));
    c.tvdb.ok(
        "search/movie",
        json!([{"provider": "tvdb", "tvdbId": 92, "title": "X", "year": 2003}]),
    );
    let search = fliks_server::metadata::Search::text(MediaKind::Movie, "ident", None);
    let hits = fliks_server::metadata::walk(
        &c.st,
        std::iter::empty(),
        &search,
        fliks_domain::metadata::limiter::Priority::Background,
    )
    .await
    .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(c.stub.seen("search/movie").len(), 1, "the first was asked");
}
