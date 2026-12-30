//! `/api/requests/*` and the request lifecycle (`docs/spec/requests.md`) through the real router, with a fake
//! TMDB provider, a loopback image host and a local listener for the webhook notifications.
use crate::fakes::{Images, Scripted};
use crate::session;
use axum::{
    Json, Router,
    body::Body,
    extract::State,
    http::{Request, StatusCode},
    routing::post,
};
use fliks_domain::{external_id::Namespace, media::kind::MediaKind};
use fliks_server::sync::MutexExt;
use fliks_server::{
    app,
    config::Config,
    events::{Bus, DomainEvent, Identity, SseEvent},
    requests::{Lifecycle, MediaRef, TitleFacts},
    state::AppState,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::broadcast::Receiver;
use tower::ServiceExt;

const SECRET: &str = "0123456789abcdef0123456789abcdef";

/// TMDB for any id: the details follow `facts` (a plain title without), `down` ids answer 503.
#[derive(Default)]
struct Tmdb {
    facts: Mutex<Option<TitleFacts>>,
    down: Mutex<HashSet<i32>>,
}

impl Tmdb {
    fn seasons(&self) -> i32 {
        let f = self.facts.lock_clean();
        f.as_ref().and_then(|f| f.season_count).unwrap_or(3)
    }

    /// The mapped record or children of a `work/<kind>/<id>` or `children/<id>` key.
    fn answer(&self, key: &str) -> Option<Result<Value, u16>> {
        let parts: Vec<&str> = key.split('/').collect();
        let id: i32 = parts.last()?.parse().ok()?;
        if self.down.lock_clean().contains(&id) {
            return Some(Err(503));
        }
        if parts[0] == "children" {
            let seasons = (1..=self.seasons()).map(|n| {
                json!({"seasonNumber": n, "episodes": [{"episodeNumber": 1, "title": "E1", "airDate": "2020-01-01", "runtime": 40}]})
            });
            return Some(Ok(Value::Array(seasons.collect())));
        }
        let facts = self.facts.lock_clean().clone().unwrap_or_default();
        let series = parts[1] == "series";
        let mut body = json!({
            "tmdbId": id, "overview": "o", "genres": facts.genre_ids.iter().flatten().map(|g| format!("g{g}")).collect::<Vec<_>>(),
            "genreIds": facts.genre_ids.unwrap_or_default(), "posterUrl": "http://image.tmdb.org/t/p/w500/p.jpg",
            "status": "released", "runtime": 100, "year": facts.year.unwrap_or(2020),
            "title": format!("{} {id}", if series { "Series" } else { "Movie" }),
        });
        if series {
            body["seasonCount"] = json!(self.seasons());
        }
        Some(Ok(body))
    }
}

/// The webhook the notification connection posts to.
#[derive(Default)]
struct Hook(Mutex<Vec<Value>>);

async fn capture(State(h): State<Arc<Hook>>, Json(b): Json<Value>) -> StatusCode {
    h.0.lock_clean().push(b);
    StatusCode::OK
}

async fn serve(router: Router) -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async { axum::serve(l, router).await.unwrap() });
    base
}

struct Ctx {
    app: Router,
    st: AppState,
    tmdb: Arc<Tmdb>,
    hook: Arc<Hook>,
    rx: Receiver<Arc<Bus>>,
    admin: String,
    user: String,
    other: String,
    validator: String,
    /// `media.create` alone: every create of theirs is approved.
    adder: String,
}

type SeasonRow = (String, Option<String>, Option<Value>, Option<i32>);

const MOVIES: i32 = 1;
const SERIES: i32 = 2;

async fn ctx(pool: PgPool) -> Ctx {
    ctx_with_key(pool, true).await
}

async fn ctx_with_key(pool: PgPool, tmdb_key: bool) -> Ctx {
    fliks_server::db::migrate(&pool).await.unwrap();
    let tmdb = Arc::new(Tmdb::default());
    let hook = Arc::new(Hook::default());
    let hook_base = serve(
        Router::new()
            .route("/hook", post(capture))
            .with_state(hook.clone()),
    )
    .await;
    let mut st = AppState::new(pool.clone(), Config::from_lookup(|_| None), SECRET);
    if tmdb_key {
        let fake = Scripted::new(Namespace::TMDB);
        let t = tmdb.clone();
        fake.otherwise(move |k| t.answer(k));
        st.metadata.add_plugin(fake);
    }
    let data = std::env::temp_dir().join(format!(
        "fliks-requests-{}",
        fliks_server::config::random_hex(6)
    ));
    st.images = Arc::new(Images::start(true).await.store(data));
    sqlx::query(
        r#"INSERT INTO notification_connections (name, type, settings, events, enabled)
           VALUES ('hook', 'webhook', $1, $2, true)"#,
    )
    .bind(json!({"url": format!("{hook_base}/hook")}))
    .bind(json!([
        "request.created",
        "request.approved",
        "request.declined",
        "request.processing",
        "request.available",
        "request.delete.created",
        "request.delete.approved",
        "request.delete.declined"
    ]))
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO quality_profiles (id, name, cutoff, items) VALUES (1, 'HD', 1, '[]') ON CONFLICT (id) DO UPDATE SET name = EXCLUDED.name, family = EXCLUDED.family, cutoff = EXCLUDED.cutoff, items = EXCLUDED.items")
        .execute(&pool)
        .await
        .unwrap();
    for (id, name, types) in [
        (MOVIES, "Movies", r#"["movie"]"#),
        (SERIES, "Series", r#"["series"]"#),
    ] {
        sqlx::query(r#"WITH l AS (INSERT INTO libraries (id, name, "mediaTypes") VALUES ($1, $2, $3::jsonb) RETURNING id) INSERT INTO library_folders ("libraryId", path) SELECT id, $4 FROM l"#)
            .bind(id)
            .bind(name)
            .bind(types)
            .bind(format!("/tmp/fliks-requests-test/{name}"))
            .execute(&pool)
            .await
            .unwrap();
    }
    let mut toks = vec![];
    for (name, admin, perms, libs) in [
        ("admin", true, "[]", vec![]),
        (
            "user",
            false,
            r#"["media.read","requests.create"]"#,
            vec![MOVIES, SERIES],
        ),
        (
            "other",
            false,
            r#"["media.read","requests.create"]"#,
            vec![MOVIES, SERIES],
        ),
        (
            "validator",
            false,
            r#"["requests.create","requests.manage"]"#,
            vec![MOVIES],
        ),
        (
            "adder",
            false,
            r#"["media.read","media.create"]"#,
            vec![MOVIES, SERIES],
        ),
    ] {
        let role: i32 = sqlx::query_scalar(
            "INSERT INTO roles (name, permissions) VALUES ($1, $2::jsonb) RETURNING id",
        )
        .bind(name)
        .bind(perms)
        .fetch_one(&pool)
        .await
        .unwrap();
        let id: i32 = sqlx::query_scalar(
            r#"INSERT INTO users (username, "isAdmin", "roleId") VALUES ($1, $2, $3) RETURNING id"#,
        )
        .bind(name)
        .bind(admin)
        .bind(role)
        .fetch_one(&pool)
        .await
        .unwrap();
        for l in libs {
            sqlx::query(
                r#"INSERT INTO library_user_access ("libraryId", "userId") VALUES ($1, $2)"#,
            )
            .bind(l)
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
        }
        toks.push(session::token(&st, id, name).await);
    }
    let app = app::router(st.clone(), None, "/nonexistent".into(), None);
    Ctx {
        app,
        rx: st.hub.subscribe(),
        st,
        tmdb,
        hook,
        adder: toks.pop().unwrap(),
        validator: toks.pop().unwrap(),
        other: toks.pop().unwrap(),
        user: toks.pop().unwrap(),
        admin: toks.pop().unwrap(),
    }
}

/// `send`, then for an approval the row once the import that follows its answer has ended.
async fn call(c: &Ctx, method: &str, uri: &str, tok: &str, body: Value) -> (u16, Value) {
    let mut rx = c.st.hub.subscribe_domain();
    let (status, answer) = send(c, method, uri, tok, body).await;
    if status != 201 || !uri.ends_with("/approve") || answer["kind"] == "delete" {
        return (status, answer);
    }
    let id = rid(&answer);
    for _ in 0..2000 {
        let mut done = false;
        while let Ok(e) = rx.try_recv() {
            done |=
                matches!(&*e, DomainEvent::RequestApproved { request_id, .. } if *request_id == id);
        }
        let (_, row) = send(
            c,
            "GET",
            &format!("/api/requests/{id}"),
            &c.admin,
            json!(null),
        )
        .await;
        if done || row["status"] == "pending" {
            return (status, row);
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the approval of request {id} never ended");
}

async fn send(c: &Ctx, method: &str, uri: &str, tok: &str, body: Value) -> (u16, Value) {
    let mut req = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .header("authorization", format!("Bearer {tok}"));
    if method == "GET" || method == "DELETE" {
        req = req.header("accept", "application/json");
    }
    let res = c
        .app
        .clone()
        .oneshot(req.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = res.status().as_u16();
    let b = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, serde_json::from_slice(&b).unwrap_or(Value::Null))
}

fn domain(c: &mut Ctx) -> Vec<DomainEvent> {
    let mut out = vec![];
    while let Ok(b) = c.rx.try_recv() {
        if let Bus::Domain(d) = &*b {
            out.push(d.clone());
        }
    }
    out
}

async fn q(pool: &PgPool, sql: &str) {
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .execute(pool)
        .await
        .unwrap();
}

async fn rule(c: &Ctx, criteria: Value) {
    let (s, _) = call(
        c,
        "POST",
        "/api/auto-approval-rules",
        &c.admin,
        json!({"name": "r", "criteria": criteria}),
    )
    .await;
    assert_eq!(s, 201);
}

fn rid(v: &Value) -> i64 {
    v["id"].as_i64().unwrap_or_else(|| panic!("{v}"))
}

fn movie(tmdb: i32) -> Value {
    json!({"mediaType": "movie", "tmdbId": tmdb, "title": format!("Movie {tmdb}"), "qualityProfileId": 1})
}

fn series(tmdb: i32, seasons: Value) -> Value {
    json!({"mediaType": "series", "tmdbId": tmdb, "title": format!("Series {tmdb}"), "seasons": seasons, "qualityProfileId": 1})
}

async fn status_of(c: &Ctx, id: i64) -> (String, Option<i64>) {
    let (s, r) = call(
        c,
        "GET",
        &format!("/api/requests/{id}"),
        &c.admin,
        json!(null),
    )
    .await;
    assert_eq!(s, 200, "{r}");
    (r["status"].as_str().unwrap().into(), r["mediaId"].as_i64())
}

#[sqlx::test(migrations = false)]
async fn a_direct_import_searches_once_with_the_media_added_reason(pool: PgPool) {
    let mut c = ctx(pool).await;
    for (uri, body, library) in [
        (
            "/api/media/import/tmdb",
            json!({"type": "movie", "tmdbId": 41, "libraryId": MOVIES, "qualityProfileId": 1}),
            MOVIES,
        ),
        (
            "/api/media/import",
            json!({"type": "series", "externalId": "42", "provider": "tmdb", "libraryId": SERIES, "qualityProfileId": 1}),
            SERIES,
        ),
    ] {
        let _ = domain(&mut c);
        let (s, r) = call(&c, "POST", uri, &c.admin, body).await;
        assert_eq!(s, 201, "{uri}: {r}");
        let id = r["id"].as_i64().unwrap();
        let asked: Vec<(Vec<i64>, String)> = domain(&mut c)
            .into_iter()
            .filter_map(|e| match e {
                DomainEvent::MediaAcquisitionRequested { media_ids, reason } => {
                    Some((media_ids, reason))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            asked,
            [(vec![id], "media-added".to_owned())],
            "library {library}"
        );
    }
}

#[sqlx::test(migrations = false)]
async fn an_add_with_nothing_wanted_asks_no_search(pool: PgPool) {
    let mut c = ctx(pool.clone()).await;
    let (s, r) = call(
        &c,
        "POST",
        "/api/media/import/tmdb",
        &c.admin,
        json!({"type": "movie", "tmdbId": 43, "libraryId": MOVIES, "qualityProfileId": 1}),
    )
    .await;
    assert_eq!(s, 201, "{r}");
    let id = r["id"].as_i64().unwrap() as i32;
    sqlx::query("DELETE FROM wants WHERE \"mediaId\" = $1")
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    let _ = domain(&mut c);
    fliks_server::media::service::search_added(&c.st, id).await;
    assert!(domain(&mut c).is_empty());
}

#[sqlx::test(migrations = false)]
async fn a_book_is_not_a_tmdb_title(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    let book = json!({"mediaType": "book", "tmdbId": 10, "title": "b"});
    let (s, r) = call(&c, "POST", "/api/requests", &c.user, book).await;
    assert_eq!(s, 400, "{r}");
    let (s, r) = call(
        &c,
        "GET",
        "/api/requests/title-state?tmdbId=10&mediaType=book",
        &c.user,
        json!(null),
    )
    .await;
    assert_eq!(s, 400, "{r}");
    for (uri, body) in [
        (
            "/api/media/import/tmdb",
            json!({"type": "book", "tmdbId": 10}),
        ),
        (
            "/api/media/import",
            json!({"type": "book", "externalId": "10", "provider": "tmdb"}),
        ),
    ] {
        let (s, r) = call(&c, "POST", uri, &c.admin, body).await;
        assert_eq!(s, 400, "{uri}: {r}");
    }
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM requests")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
}

#[sqlx::test(migrations = false)]
async fn a_member_cannot_choose_profiles_and_gets_the_default(pool: PgPool) {
    let c = ctx(pool).await;
    let default: i32 = sqlx::query_scalar(
        "SELECT id FROM quality_profiles WHERE family = 'video' ORDER BY id LIMIT 1",
    )
    .fetch_one(&c.pool())
    .await
    .unwrap();
    let mut body = movie(11);
    body.as_object_mut().unwrap().remove("qualityProfileId");
    let (s, r) = call(&c, "POST", "/api/requests", &c.user, body).await;
    assert_eq!(s, 201, "{r}");
    assert_eq!(r["qualityProfileId"], json!(default));
    let mut chosen = movie(12);
    chosen["qualityProfileId"] = json!(999);
    let (s, r) = call(&c, "POST", "/api/requests", &c.user, chosen).await;
    assert_eq!(s, 201, "{r}");
    assert_eq!(r["qualityProfileId"], json!(default));
}

#[sqlx::test(migrations = false)]
async fn a_video_request_needs_a_quality_profile(pool: PgPool) {
    let c = ctx(pool).await;
    for profile in [None, Some(json!(null))] {
        let mut body = movie(10);
        body.as_object_mut().unwrap().remove("qualityProfileId");
        if let Some(p) = profile {
            body["qualityProfileId"] = p;
        }
        let (s, r) = call(&c, "POST", "/api/requests", &c.admin, body).await;
        assert_eq!(s, 400, "{r}");
        assert_eq!(r["message"], json!(["A quality profile is required"]));
    }
    q(&c.pool(), "INSERT INTO quality_profiles (id, name, family, cutoff, items) VALUES (3, 'T', 'text', 1, '[]') ON CONFLICT (id) DO UPDATE SET name = EXCLUDED.name, family = EXCLUDED.family, cutoff = EXCLUDED.cutoff, items = EXCLUDED.items").await;
    let mut body = movie(10);
    body["qualityProfileId"] = json!(3);
    let (s, r) = call(&c, "POST", "/api/requests", &c.admin, body).await;
    assert_eq!(
        (s, &r["message"]),
        (400, &json!("Quality profile #3 not found"))
    );
}

#[sqlx::test(migrations = false)]
async fn an_explicit_library_must_accept_the_requested_kind(pool: PgPool) {
    let c = ctx(pool).await;
    let body = json!({"mediaType": "movie", "tmdbId": 10, "title": "m", "libraryId": SERIES, "qualityProfileId": 1});
    let (s, r) = call(&c, "POST", "/api/requests", &c.user, body).await;
    assert_eq!(s, 400, "{r}");
}

#[sqlx::test(migrations = false)]
async fn a_media_link_skips_an_openlibrary_edition_or_author_id(pool: PgPool) {
    fliks_server::db::migrate(&pool).await.unwrap();
    q(
        &pool,
        "INSERT INTO media (id, title, type) VALUES (1, 'b', 'book')",
    )
    .await;
    let mut conn = pool.acquire().await.unwrap();
    for (id, stored) in [("OL12M", 0), ("OL12A", 0), ("OL12W", 1)] {
        let l = fliks_server::media::external_ids::link(
            &mut conn,
            &Default::default(),
            1,
            MediaKind::Book,
            fliks_domain::external_id::Namespace::OPENLIBRARY,
            id,
        )
        .await
        .unwrap();
        assert!(
            matches!(l, fliks_server::media::external_ids::Link::Linked),
            "{id}"
        );
        let n: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM media_external_ids WHERE provider = 'openlibrary'",
        )
        .fetch_one(&mut *conn)
        .await
        .unwrap();
        assert_eq!(n, stored, "{id}");
    }
}

#[sqlx::test(migrations = false)]
async fn a_tmdb_id_taken_by_a_concurrent_commit_leaves_the_transaction_usable(pool: PgPool) {
    use fliks_server::media::external_ids::Ids;
    fliks_server::db::migrate(&pool).await.unwrap();
    q(
        &pool,
        "INSERT INTO media (id, title, type) VALUES (1, 'a', 'movie'), (2, 'b', 'movie')",
    )
    .await;
    let ids = Ids {
        tmdb: Some(603),
        imdb: Some("tt0133093".into()),
        ..Default::default()
    };
    let mut first = pool.begin().await.unwrap();
    assert!(
        ids.fill(&mut first, 1, MediaKind::Movie)
            .await
            .unwrap()
            .taken
            .is_empty()
    );
    let blocker: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *first)
        .await
        .unwrap();
    let p2 = pool.clone();
    let second = tokio::spawn(async move {
        let mut tx = p2.begin().await.unwrap();
        let w = Ids {
            tmdb: Some(603),
            imdb: Some("tt0000002".into()),
            ..Default::default()
        }
        .fill(&mut tx, 2, MediaKind::Movie)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        w
    });
    tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            assert!(!second.is_finished(), "the second link never waited on the first");
            let blocked: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM pg_stat_activity WHERE $1 = ANY(pg_blocking_pids(pid)))",
            )
            .bind(blocker)
            .fetch_one(&pool)
            .await
            .unwrap();
            if blocked {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the second link never blocked on the first");
    first.commit().await.unwrap();
    let w = second.await.unwrap();
    assert_eq!(w.taken, vec![Namespace::TMDB]);
    let imdb: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM media_external_ids WHERE \"mediaId\" = 2 AND provider = 'imdb'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(imdb, 1);
}

#[sqlx::test(migrations = false)]
async fn create_with_sole_library_and_no_rule_stays_pending(pool: PgPool) {
    let mut c = ctx(pool).await;
    let (s, r) = call(&c, "POST", "/api/requests", &c.user, movie(10)).await;
    assert_eq!(s, 201, "{r}");
    assert_eq!(
        (r["status"].clone(), r["library"].clone()),
        (json!("pending"), json!({"id": MOVIES}))
    );
    assert_eq!(r["libraryId"], MOVIES);
    assert!(r["approvedBy"].is_null() && r["media"].is_null());
    assert!(
        c.imports().await.is_empty(),
        "pending requests import nothing"
    );
    assert!(
        matches!(&domain(&mut c)[..], [DomainEvent::RequestCreated { kind, .. }] if kind == "add")
    );
    assert_eq!(
        c.notified("request.created").await[0],
        json!({"title": "Movie 10", "mediaType": "movie"})
    );
}

#[sqlx::test(migrations = false)]
async fn auto_approval_by_user_role_and_library_imports_before_inserting(pool: PgPool) {
    let mut c = ctx(pool).await;
    rule(&c, json!({"userIds": [999]})).await;
    let (s, _) = call(&c, "POST", "/api/requests", &c.user, movie(11)).await;
    assert_eq!(s, 201);
    assert!(c.imports().await.is_empty(), "no rule matches");
    rule(&c, json!({"mediaType": "movie", "libraryIds": [MOVIES]})).await;
    let _ = domain(&mut c);
    let (s, r) = call(&c, "POST", "/api/requests", &c.user, movie(12)).await;
    assert_eq!(s, 201, "{r}");
    assert_eq!(r["status"], "approved");
    assert_eq!(r["approvedBy"]["username"], "user");
    assert_eq!(r["media"]["tmdbId"], 12);
    let imports = c.imports().await;
    assert_eq!(imports.len(), 1);
    assert_eq!(
        imports[0],
        (Some(MOVIES), r["userId"].as_i64().map(|u| u as i32)),
        "the persisted destination and the requester as importer"
    );
    // the import adopts the committed row and asks the acquisition before the request's own events
    let ev: Vec<DomainEvent> = domain(&mut c)
        .into_iter()
        .filter(|e| {
            matches!(
                e,
                DomainEvent::RequestCreated { .. }
                    | DomainEvent::RequestApproved { .. }
                    | DomainEvent::MediaAcquisitionRequested { .. }
            )
        })
        .collect();
    assert!(
        matches!(
            &ev[..],
            [
                DomainEvent::MediaAcquisitionRequested { reason, .. },
                DomainEvent::RequestCreated { .. },
                DomainEvent::RequestApproved {
                    media_id: Some(_),
                    ..
                }
            ] if reason == "media-imported"
        ),
        "{ev:?}"
    );
    assert_eq!(c.notified("request.approved").await.len(), 1);
}

#[sqlx::test(migrations = false)]
async fn a_metadata_rule_fails_closed_when_tmdb_is_unavailable(pool: PgPool) {
    let c = ctx(pool).await;
    rule(&c, json!({"genreIds": [16]})).await;
    c.tmdb.down.lock_clean().insert(21);
    let (s, r) = call(&c, "POST", "/api/requests", &c.user, movie(21)).await;
    assert_eq!(s, 201, "{r}");
    assert_eq!(
        r["status"], "pending",
        "a failed lookup cannot match a genre criterion"
    );
    *c.tmdb.facts.lock_clean() = Some(TitleFacts {
        genre_ids: Some(vec![16, 18]),
        year: Some(2010),
        season_count: Some(2),
        rating: None,
    });
    let (_, r) = call(&c, "POST", "/api/requests", &c.user, movie(22)).await;
    assert_eq!(r["status"], "approved");
}

#[sqlx::test(migrations = false)]
async fn without_a_tmdb_key_an_approval_is_refused_and_a_metadata_rule_fails_closed(pool: PgPool) {
    let c = ctx_with_key(pool, false).await;
    rule(&c, json!({"genreIds": [16]})).await;
    let (s, r) = call(&c, "POST", "/api/requests", &c.user, movie(23)).await;
    assert_eq!((s, r["status"].clone()), (201, json!("pending")));
    rule(&c, json!({})).await;
    let (s, r) = call(&c, "POST", "/api/requests", &c.user, movie(24)).await;
    assert_eq!(
        (s, r["message"].clone()),
        (503, json!("The tmdb provider is not available"))
    );
    let (_, list) = call(&c, "GET", "/api/requests?tmdbId=24", &c.admin, json!(null)).await;
    assert_eq!(list["total"], 0, "the failed import aborted the create");
}

#[sqlx::test(migrations = false)]
async fn max_seasons_counts_the_requested_scope_else_the_show(pool: PgPool) {
    let c = ctx(pool).await;
    rule(&c, json!({"mediaType": "series", "maxSeasons": 2})).await;
    *c.tmdb.facts.lock_clean() = Some(TitleFacts {
        genre_ids: Some(vec![]),
        year: None,
        season_count: Some(5),
        rating: None,
    });
    let (_, r) = call(
        &c,
        "POST",
        "/api/requests",
        &c.user,
        series(30, json!([1, 2])),
    )
    .await;
    assert_eq!(
        r["status"], "approved",
        "two requested seasons fit the cap, whatever the show has"
    );
    let (_, r) = call(
        &c,
        "POST",
        "/api/requests",
        &c.user,
        series(31, json!([1, 2, 3])),
    )
    .await;
    assert_eq!(r["status"], "pending");
    let (_, r) = call(&c, "POST", "/api/requests", &c.user, series(32, json!([]))).await;
    assert_eq!(
        r["status"], "pending",
        "an empty scope is the whole show of 5 seasons"
    );
    let (_, r) = call(&c, "POST", "/api/requests", &c.user, movie(33)).await;
    assert_eq!(r["status"], "pending", "the rule is for series");
}

#[sqlx::test(migrations = false)]
async fn a_failed_import_aborts_the_create(pool: PgPool) {
    let c = ctx(pool).await;
    rule(&c, json!({})).await;
    c.tmdb.down.lock_clean().insert(40);
    let (s, _) = call(&c, "POST", "/api/requests", &c.user, movie(40)).await;
    assert_eq!(s, 503, "TMDB answering 503 is a 503");
    let (_, list) = call(&c, "GET", "/api/requests", &c.admin, json!(null)).await;
    assert_eq!(list["total"], 0, "nothing inserted");
}

#[sqlx::test(migrations = false)]
async fn quota_counts_only_pending_and_approved_adds_and_blocks_at_the_limit(pool: PgPool) {
    let c = ctx(pool).await;
    q(
        &c.pool(),
        r#"INSERT INTO user_quotas ("userId", kind, "limit")
        SELECT id, 'movie', 2 FROM users WHERE username = 'user'"#,
    )
    .await;
    for t in [50, 51] {
        let (s, _) = call(&c, "POST", "/api/requests", &c.user, movie(t)).await;
        assert_eq!(s, 201);
    }
    let (s, r) = call(&c, "POST", "/api/requests", &c.user, movie(52)).await;
    assert_eq!(
        (s, r["message"].clone()),
        (
            403,
            json!("Quota exceeded: 2/2 movie requests in last 7 days")
        )
    );
    assert_eq!(r["key"], "requests.quotaExceeded");
    assert_eq!(r["params"]["limit"], 2);
    let (s, al) = call(&c, "GET", "/api/requests/allowance", &c.user, json!(null)).await;
    assert_eq!(s, 200);
    assert_eq!(
        (al["movie"]["limit"].clone(), al["movie"]["used"].clone()),
        (json!(2), json!(2))
    );
    assert!(al["movie"]["nextFreeAt"].is_string());
    assert!(al.get("series").is_none(), "an unlimited kind is omitted");
    // a request that moved on or was declined stops counting; a series is another quota
    q(
        &c.pool(),
        r#"UPDATE requests SET status = 'processing' WHERE "externalId" = '50'"#,
    )
    .await;
    let (s, _) = call(&c, "POST", "/api/requests", &c.user, movie(52)).await;
    assert_eq!(s, 201);
    let (s, _) = call(&c, "POST", "/api/requests", &c.user, series(53, json!([1]))).await;
    assert_eq!(s, 201);
}

#[sqlx::test(migrations = false)]
async fn the_quota_window_is_the_period_in_24_hour_days(pool: PgPool) {
    let c = ctx(pool).await;
    q(
        &c.pool(),
        r#"WITH u AS (UPDATE users SET "quotaPeriodDays" = 3 WHERE username = 'user' RETURNING id)
        INSERT INTO user_quotas ("userId", kind, "limit") SELECT id, 'movie', 1 FROM u"#,
    )
    .await;
    let (s, _) = call(&c, "POST", "/api/requests", &c.user, movie(55)).await;
    assert_eq!(s, 201);
    for (age, want) in [("71 hours", 403), ("73 hours", 201)] {
        q(
            &c.pool(),
            &format!(
                r#"UPDATE requests SET "createdAt" = now() - interval '{age}' WHERE "externalId" = '55'"#
            ),
        )
        .await;
        let (s, _) = call(&c, "POST", "/api/requests", &c.user, movie(56)).await;
        assert_eq!(s, want, "{age}");
        q(
            &c.pool(),
            r#"DELETE FROM requests WHERE "externalId" = '56'"#,
        )
        .await;
    }
}

#[sqlx::test(migrations = false)]
async fn duplicates_series_seasons_and_profile_lock(pool: PgPool) {
    let c = ctx(pool).await;
    q(
        &c.pool(),
        "INSERT INTO quality_profiles (id, name, cutoff, items) VALUES (2, 'SD', 1, '[]') ON CONFLICT (id) DO UPDATE SET name = EXCLUDED.name, family = EXCLUDED.family, cutoff = EXCLUDED.cutoff, items = EXCLUDED.items",
    )
    .await;
    let mut first = series(60, json!([1, 2]));
    first["qualityProfileId"] = json!(1);
    let (s, _) = call(&c, "POST", "/api/requests", &c.user, first).await;
    assert_eq!(s, 201);
    let (s, r) = call(
        &c,
        "POST",
        "/api/requests",
        &c.other,
        series(60, json!([2, 3, 1, 2])),
    )
    .await;
    assert_eq!(
        (s, r["message"].clone()),
        (409, json!("Season(s) 2, 1, 2 have already been requested"))
    );
    let mut third = series(60, json!([3]));
    third["qualityProfileId"] = json!(2);
    let (s, r) = call(&c, "POST", "/api/requests", &c.other, third).await;
    assert_eq!(s, 201, "{r}");
    assert_eq!(
        r["qualityProfileId"], 1,
        "the series keeps the profile of its first request"
    );
    let (s, r) = call(
        &c,
        "POST",
        "/api/requests",
        &c.other,
        json!({"mediaType": "series", "tmdbId": 60, "title": "t", "qualityProfileId": 1}),
    )
    .await;
    assert_eq!(
        (s, r["message"].clone()),
        (409, json!("This title has already been requested"))
    );
    q(
        &c.pool(),
        "UPDATE requests SET seasons = NULL WHERE seasons = '[1,2]'",
    )
    .await;
    let (s, r) = call(
        &c,
        "POST",
        "/api/requests",
        &c.other,
        series(60, json!([4])),
    )
    .await;
    assert_eq!(
        (s, r["message"].clone()),
        (409, json!("The whole series has already been requested"))
    );
}

#[sqlx::test(migrations = false)]
async fn concurrent_creates_of_one_title_leave_a_single_active_request(pool: PgPool) {
    let c = ctx(pool).await;
    let (a, b, d, e) = tokio::join!(
        call(&c, "POST", "/api/requests", &c.user, movie(90)),
        call(&c, "POST", "/api/requests", &c.other, movie(90)),
        call(&c, "POST", "/api/requests", &c.validator, movie(90)),
        call(&c, "POST", "/api/requests", &c.user, movie(90)),
    );
    let codes = [a.0, b.0, d.0, e.0];
    assert_eq!(codes.iter().filter(|s| **s == 201).count(), 1, "{codes:?}");
    assert!(codes.iter().all(|s| matches!(s, 201 | 409)), "{codes:?}");
    let rows: i64 =
        sqlx::query_scalar(r#"SELECT count(*) FROM requests WHERE "externalId" = '90'"#)
            .fetch_one(&c.pool())
            .await
            .unwrap();
    assert_eq!(rows, 1);
}

#[sqlx::test(migrations = false)]
async fn title_state_and_the_add_path_ignore_delete_rows(pool: PgPool) {
    let c = ctx(pool).await;
    q(
        &c.pool(),
        r#"WITH m AS (INSERT INTO media (title, type, "libraryId") VALUES ('M', 'movie', 1) RETURNING id, type) INSERT INTO media_external_ids ("mediaId", kind, provider, value) SELECT m.id, m.type, p.provider, p.value FROM m, (VALUES ('tmdb', (70)::text)) AS p(provider, value) WHERE p.value IS NOT NULL"#,
    )
    .await;
    let (s, r) = call(
        &c,
        "POST",
        "/api/requests",
        &c.user,
        json!({"mediaType": "movie", "kind": "delete", "tmdbId": 70, "title": "M"}),
    )
    .await;
    assert_eq!(s, 201, "{r}");
    assert_eq!(
        (
            r["kind"].clone(),
            r["library"].clone(),
            r["media"]["path"].clone()
        ),
        (json!("delete"), json!({"id": 1}), Value::Null)
    );
    let (_, st) = call(
        &c,
        "GET",
        "/api/requests/title-state?tmdbId=70&mediaType=movie",
        &c.user,
        json!(null),
    )
    .await;
    assert_eq!(st["requested"], false);
    let (s, _) = call(&c, "POST", "/api/requests", &c.other, movie(70)).await;
    assert_eq!(s, 201, "an add request is not blocked by a delete row");
    let (s, r) = call(
        &c,
        "POST",
        "/api/requests",
        &c.other,
        json!({"mediaType": "movie", "kind": "delete", "tmdbId": 70, "title": "M"}),
    )
    .await;
    assert_eq!(
        (s, r["message"].clone()),
        (
            409,
            json!("A deletion request for this title is already pending")
        )
    );
}

#[sqlx::test(migrations = false)]
async fn delete_request_approve_removes_the_media_and_resolves_every_duplicate(pool: PgPool) {
    let mut c = ctx(pool).await;
    q(&c.pool(), r#"WITH m AS (INSERT INTO media (id, title, type, "libraryId") VALUES (7, 'M', 'movie', 1) RETURNING id, type) INSERT INTO media_external_ids ("mediaId", kind, provider, value) SELECT m.id, m.type, p.provider, p.value FROM m, (VALUES ('tmdb', (71)::text)) AS p(provider, value) WHERE p.value IS NOT NULL"#).await;
    let del = json!({"mediaType": "movie", "kind": "delete", "tmdbId": 71, "title": "M"});
    let (_, a) = call(&c, "POST", "/api/requests", &c.user, del.clone()).await;
    // a concurrent duplicate the dedup could not prevent
    q(
        &c.pool(),
        r#"INSERT INTO requests ("userId", kind, "mediaType", provider, "externalId", title, status, "mediaId")
        SELECT "userId", 'delete', 'movie', 'tmdb', '71', 'M', 'pending', 7 FROM requests LIMIT 1"#,
    )
    .await;
    let id = rid(&a);
    let (s, r) = call(
        &c,
        "POST",
        &format!("/api/requests/{id}/approve"),
        &c.admin,
        json!(null),
    )
    .await;
    assert_eq!(
        (s, r["status"].clone(), r["mediaId"].clone()),
        (201, json!("approved"), Value::Null),
        "{r}"
    );
    let gone: i64 = sqlx::query_scalar("SELECT count(*) FROM media WHERE id = 7")
        .fetch_one(&c.pool())
        .await
        .unwrap();
    assert_eq!(gone, 0);
    let open: i64 = sqlx::query_scalar("SELECT count(*) FROM requests WHERE status = 'pending'")
        .fetch_one(&c.pool())
        .await
        .unwrap();
    assert_eq!(open, 0, "the duplicate is done with it");
    assert_eq!(c.notified("request.delete.approved").await.len(), 1);
    assert!(
        domain(&mut c)
            .iter()
            .all(|e| !matches!(e, DomainEvent::RequestApproved { .. })),
        "no request.approved for a delete"
    );
}

#[sqlx::test(migrations = false)]
async fn approving_a_delete_never_removes_a_media_that_changed_identity(pool: PgPool) {
    let c = ctx(pool).await;
    q(&c.pool(), r#"WITH m AS (INSERT INTO media (id, title, type, "libraryId") VALUES (7, 'M', 'movie', 1) RETURNING id, type) INSERT INTO media_external_ids ("mediaId", kind, provider, value) SELECT m.id, m.type, 'tmdb', '73' FROM m"#).await;
    let del = json!({"mediaType": "movie", "kind": "delete", "tmdbId": 73, "title": "M"});
    let (s, a) = call(&c, "POST", "/api/requests", &c.user, del).await;
    assert_eq!(s, 201, "{a}");
    q(
        &c.pool(),
        "UPDATE media_external_ids SET value = '99' WHERE \"mediaId\" = 7",
    )
    .await;
    let (s, r) = call(
        &c,
        "POST",
        &format!("/api/requests/{}/approve", rid(&a)),
        &c.admin,
        json!(null),
    )
    .await;
    assert_eq!(s, 409, "{r}");
    let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM media WHERE id = 7")
        .fetch_one(&c.pool())
        .await
        .unwrap();
    assert_eq!(kept, 1, "the media is not deleted");
    let pending: i64 = sqlx::query_scalar("SELECT count(*) FROM requests WHERE status = 'pending'")
        .fetch_one(&c.pool())
        .await
        .unwrap();
    assert_eq!(pending, 1, "the request is not claimed");
}

#[sqlx::test(migrations = false)]
async fn a_delete_request_needs_a_readable_library_and_a_detail_hides_the_media(pool: PgPool) {
    let c = ctx(pool).await;
    q(&c.pool(), r#"INSERT INTO libraries (id, name, "mediaTypes") VALUES (9, 'Hidden', '["movie"]'::jsonb)"#).await;
    q(&c.pool(), r#"WITH m AS (INSERT INTO media (id, title, type, "libraryId") VALUES (8, 'H', 'movie', 9) RETURNING id, type) INSERT INTO media_external_ids ("mediaId", kind, provider, value) SELECT m.id, m.type, 'tmdb', '74' FROM m"#).await;
    let del = json!({"mediaType": "movie", "kind": "delete", "tmdbId": 74, "title": "H"});
    let (s, r) = call(&c, "POST", "/api/requests", &c.user, del).await;
    assert_eq!(
        (s, r["message"].clone()),
        (
            400,
            json!("This title is not in the library and cannot be deleted")
        ),
        "{r}"
    );
    let add = json!({"mediaType": "movie", "tmdbId": 75, "title": "A", "qualityProfileId": 1});
    let (s, a) = call(&c, "POST", "/api/requests", &c.user, add).await;
    assert_eq!(s, 201, "{a}");
    q(&c.pool(), "UPDATE requests SET \"mediaId\" = 8").await;
    let (s, r) = call(
        &c,
        "GET",
        &format!("/api/requests/{}", rid(&a)),
        &c.user,
        json!(null),
    )
    .await;
    assert_eq!((s, &r["media"]), (200, &Value::Null), "{r}");
}

#[sqlx::test(migrations = false)]
async fn delete_request_rolls_back_when_the_removal_fails(pool: PgPool) {
    let c = ctx(pool).await;
    q(&c.pool(), r#"WITH m AS (INSERT INTO media (id, title, type, "libraryId") VALUES (8, 'M', 'movie', 1) RETURNING id, type) INSERT INTO media_external_ids ("mediaId", kind, provider, value) SELECT m.id, m.type, p.provider, p.value FROM m, (VALUES ('tmdb', (72)::text)) AS p(provider, value) WHERE p.value IS NOT NULL"#).await;
    let del = json!({"mediaType": "movie", "kind": "delete", "tmdbId": 72, "title": "M"});
    let (_, a) = call(&c, "POST", "/api/requests", &c.user, del).await;
    let id = rid(&a);
    q(
        &c.pool(),
        "CREATE FUNCTION refuse_delete() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'boom'; END $$",
    )
    .await;
    q(
        &c.pool(),
        "CREATE TRIGGER refuse BEFORE DELETE ON media FOR EACH ROW EXECUTE FUNCTION refuse_delete()",
    )
    .await;
    let (s, _) = call(
        &c,
        "POST",
        &format!("/api/requests/{id}/approve"),
        &c.admin,
        json!(null),
    )
    .await;
    assert_eq!(s, 500);
    assert_eq!(status_of(&c, id).await.0, "pending");
    let (_, d) = call(
        &c,
        "POST",
        &format!("/api/requests/{id}/decline"),
        &c.admin,
        json!({"reason": "keep"}),
    )
    .await;
    assert_eq!(d["status"], "declined");
    assert_eq!(
        c.notified("request.delete.declined").await[0],
        json!({"title": "M", "reason": "keep"})
    );
}

#[sqlx::test(migrations = false)]
async fn approve_imports_for_the_requester_links_and_announces_once(pool: PgPool) {
    let mut c = ctx(pool).await;
    let (_, a) = call(&c, "POST", "/api/requests", &c.user, movie(80)).await;
    let id = rid(&a);
    let _ = domain(&mut c);
    let (s, r) = call(
        &c,
        "POST",
        &format!("/api/requests/{id}/approve"),
        &c.admin,
        json!(null),
    )
    .await;
    assert_eq!(s, 201, "{r}");
    assert_eq!(
        (r["status"].clone(), r["approvedBy"]["username"].clone()),
        (json!("approved"), json!("admin"))
    );
    assert_eq!(r["media"]["tmdbId"], 80);
    let media = r["media"]["id"].as_i64().unwrap() as i32;
    crate::items::assert_media_have_shells(&c.pool(), &[media]).await;
    let imports = c.imports().await;
    assert_eq!(
        imports[0].1,
        a["userId"].as_i64().map(|u| u as i32),
        "the requester is the importer"
    );
    let reasons: Vec<String> = domain(&mut c)
        .into_iter()
        .filter_map(|e| match e {
            DomainEvent::MediaAcquisitionRequested { reason, .. } => Some(reason),
            _ => None,
        })
        .collect();
    assert_eq!(reasons, ["media-imported", "request-approved"]);
    assert_eq!(
        c.notified("request.approved").await.last().unwrap(),
        &json!({"title": "Movie 80"})
    );
    let (s, _) = call(
        &c,
        "POST",
        &format!("/api/requests/{id}/approve"),
        &c.admin,
        json!(null),
    )
    .await;
    assert_eq!(s, 409);
}

/// `request.changed` frames as (request, status, sorted audience).
type Seen = Mutex<Vec<(SseEvent, Vec<i32>)>>;

fn frames(seen: &Seen) -> Vec<(i64, String, Vec<i32>)> {
    // The claim and the adoption of an import both announce `approved`.
    let mut out: Vec<_> = seen
        .lock_clean()
        .drain(..)
        .filter_map(|(ev, mut users)| match ev {
            SseEvent::RequestChanged {
                request_id, status, ..
            } => {
                users.sort_unstable();
                Some((request_id, status, users))
            }
            _ => None,
        })
        .collect();
    out.dedup();
    out
}

#[sqlx::test(migrations = false)]
async fn a_request_status_change_reaches_the_requester_and_the_managers_only(pool: PgPool) {
    let c = ctx(pool).await;
    let seen: Arc<Seen> = Arc::default();
    let sink = seen.clone();
    c.st.hub
        .register_users_hook(move |ev, users| sink.lock_clean().push((ev.clone(), users.to_vec())));
    let id_of = async |name: &str| -> i32 {
        sqlx::query_scalar("SELECT id FROM users WHERE username = $1")
            .bind(name)
            .fetch_one(&c.st.db)
            .await
            .unwrap()
    };
    let mut audience = vec![
        id_of("admin").await,
        id_of("user").await,
        id_of("validator").await,
    ];
    audience.sort_unstable();
    assert!(!audience.contains(&id_of("other").await));

    let (_, a) = call(&c, "POST", "/api/requests", &c.user, movie(90)).await;
    let a = rid(&a);
    assert_eq!(
        frames(&seen),
        [(a, "pending".to_owned(), audience.clone())],
        "the create announces itself"
    );
    let (s, _) = call(
        &c,
        "POST",
        &format!("/api/requests/{a}/approve"),
        &c.admin,
        json!(null),
    )
    .await;
    assert_eq!(s, 201);
    assert_eq!(
        frames(&seen),
        [(a, "approved".to_owned(), audience.clone())]
    );

    let (_, b) = call(&c, "POST", "/api/requests", &c.user, movie(91)).await;
    let b = rid(&b);
    let _ = frames(&seen);
    let (_, d) = call(
        &c,
        "POST",
        &format!("/api/requests/{b}/decline"),
        &c.admin,
        json!({"reason": "no"}),
    )
    .await;
    assert_eq!(d["status"], "declined");
    assert_eq!(frames(&seen), [(b, "declined".to_owned(), audience)]);
}

#[sqlx::test(migrations = false)]
async fn a_request_change_skips_managers_who_cannot_read_its_library(pool: PgPool) {
    let c = ctx(pool).await;
    let seen: Arc<Seen> = Arc::default();
    let sink = seen.clone();
    c.st.hub
        .register_users_hook(move |ev, users| sink.lock_clean().push((ev.clone(), users.to_vec())));
    let validator: i32 = sqlx::query_scalar("SELECT id FROM users WHERE username = 'validator'")
        .fetch_one(&c.st.db)
        .await
        .unwrap();
    let (_, a) = call(&c, "POST", "/api/requests", &c.user, series(92, json!([1]))).await;
    let f = frames(&seen);
    assert_eq!(f.len(), 1, "{a}");
    assert!(!f[0].2.contains(&validator), "{:?}", f[0].2);
}

#[sqlx::test(migrations = false)]
async fn a_failed_import_gives_the_request_back_and_tells_the_approver_alone(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, a) = call(&c, "POST", "/api/requests", &c.user, movie(81)).await;
    let id = rid(&a);
    c.tmdb.down.lock_clean().insert(81);
    let mut conns = vec![];
    for name in ["admin", "validator", "user"] {
        let user = i32::try_from(uid(&c, name).await).unwrap();
        conns.push(c.st.hub.connect(user, Identity::default()));
    }
    q(
        &c.pool(),
        r#"UPDATE users SET "pushMuted" = '{requests}' WHERE username = 'admin'"#,
    )
    .await;
    let mut bus = c.st.hub.subscribe();
    let uri = format!("/api/requests/{id}/approve");
    let (s, r) = call(&c, "POST", &uri, &c.admin, json!(null)).await;
    assert_eq!(
        (s, r["status"].clone(), r["approvedById"].clone()),
        (201, json!("pending"), Value::Null)
    );
    let mut told = vec![];
    while let Ok(ev) = tokio::time::timeout(Duration::from_secs(2), bus.recv()).await {
        // the create notifies from its own task, possibly after the subscription
        if let Bus::Sse(SseEvent::Notification { title, actions, .. }) = &*ev.unwrap()
            && title != "New request"
        {
            told.push((title.clone(), json!(actions).as_array().map_or(0, Vec::len)));
        }
    }
    assert_eq!(told, [("Movie 81".to_owned(), 2)]);
}

#[sqlx::test(migrations = false)]
async fn existing_media_is_reused_only_when_its_profiles_cover_the_request(pool: PgPool) {
    let c = ctx(pool).await;
    q(&c.pool(), "INSERT INTO language_profiles (id, name, \"audioLanguages\") VALUES (101, 'EN', '[{\"isoCode\":\"en\",\"name\":\"English\"}]'), (102, 'FR', '[{\"isoCode\":\"fr\",\"name\":\"French\"}]')").await;
    q(&c.pool(), r#"WITH m AS (INSERT INTO media (id, title, type, "libraryId", "languageProfileId", monitored) VALUES (9, 'M', 'movie', 1, 101, false) RETURNING id, type) INSERT INTO media_external_ids ("mediaId", kind, provider, value) SELECT m.id, m.type, p.provider, p.value FROM m, (VALUES ('tmdb', (82)::text)) AS p(provider, value) WHERE p.value IS NOT NULL"#).await;
    q(
        &c.pool(),
        r#"INSERT INTO wants ("mediaId", family, "qualityProfileId") VALUES (9, 'video', 1)"#,
    )
    .await;
    let (_, a) = call(&c, "POST", "/api/requests", &c.user, movie(82)).await;
    let id = rid(&a);
    q(&c.pool(), "UPDATE requests SET \"languageProfileId\" = 102").await;
    let (s, r) = call(
        &c,
        "POST",
        &format!("/api/requests/{id}/approve"),
        &c.admin,
        json!(null),
    )
    .await;
    assert_eq!(s, 409, "{r}");
    assert!(
        r["message"]
            .as_str()
            .unwrap()
            .starts_with("This title is already in the library with a different profile")
    );
    assert_eq!(status_of(&c, id).await.0, "pending");
    q(&c.pool(), "UPDATE requests SET \"languageProfileId\" = 101").await;
    let (s, r) = call(
        &c,
        "POST",
        &format!("/api/requests/{id}/approve"),
        &c.admin,
        json!(null),
    )
    .await;
    assert_eq!((s, r["mediaId"].clone()), (201, json!(9)), "{r}");
    let monitored: bool = sqlx::query_scalar("SELECT monitored FROM media WHERE id = 9")
        .fetch_one(&c.pool())
        .await
        .unwrap();
    assert!(monitored, "the request scope is monitored");
}

#[sqlx::test(migrations = false)]
async fn series_import_monitors_the_requested_seasons_only(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, a) = call(&c, "POST", "/api/requests", &c.user, series(83, json!([2]))).await;
    let id = rid(&a);
    let (s, _) = call(
        &c,
        "POST",
        &format!("/api/requests/{id}/approve"),
        &c.admin,
        json!(null),
    )
    .await;
    assert_eq!(s, 201);
    let m: Vec<(i32, bool)> =
        sqlx::query_as(r#"SELECT "number", monitored FROM item_groups ORDER BY 1"#)
            .fetch_all(&c.pool())
            .await
            .unwrap();
    assert_eq!(m, [(1, false), (2, true), (3, false)]);
}

#[sqlx::test(migrations = false)]
async fn on_media_imported_adopts_only_covered_requests(pool: PgPool) {
    let mut c = ctx(pool).await;
    q(&c.pool(), "INSERT INTO language_profiles (id, name, \"audioLanguages\") VALUES (101, 'EN', '[{\"isoCode\":\"en\",\"name\":\"English\"}]'), (102, 'FR', '[{\"isoCode\":\"fr\",\"name\":\"French\"}]')").await;
    let mut fr = movie(90);
    fr["languageProfileId"] = json!(102);
    let (_, fr) = call(&c, "POST", "/api/requests", &c.user, fr).await;
    // a second row for the title: the duplicate guard stops it through the API
    q(
        &c.pool(),
        r#"INSERT INTO requests ("userId", kind, "mediaType", provider, "externalId", title, status, "libraryId")
        VALUES (1, 'add', 'movie', 'tmdb', '90', 'M', 'pending', 1)"#,
    )
    .await;
    let any = json!({"id": 2});
    let _ = domain(&mut c);
    q(&c.pool(), r#"WITH m AS (INSERT INTO media (id, title, type, "libraryId", "languageProfileId", monitored) VALUES (11, 'M', 'movie', 1, 101, false) RETURNING id, type) INSERT INTO media_external_ids ("mediaId", kind, provider, value) SELECT m.id, m.type, p.provider, p.value FROM m, (VALUES ('tmdb', (90)::text)) AS p(provider, value) WHERE p.value IS NOT NULL"#).await;
    let lc = Lifecycle::of(&c.st);
    lc.on_media_imported(
        MediaRef {
            id: 11,
            media_type: MediaKind::Movie,
            monitored: false,
        },
        Some(1),
    )
    .await;
    let (st, linked) = status_of(&c, rid(&any)).await;
    assert_eq!((st.as_str(), linked), ("approved", Some(11)));
    let (st, linked) = status_of(&c, rid(&fr)).await;
    assert_eq!(
        (st.as_str(), linked),
        ("pending", None),
        "an EN library row never satisfies a FR request"
    );
    let ev = domain(&mut c);
    assert!(
        matches!(&ev[..], [DomainEvent::MediaAcquisitionRequested { reason, .. }] if reason == "media-imported")
    );
    // a media holding another title adopts nothing and announces nothing
    q(&c.pool(), r#"WITH m AS (INSERT INTO media (id, title, type, monitored) VALUES (99, 'Other', 'movie', false) RETURNING id, type) INSERT INTO media_external_ids ("mediaId", kind, provider, value) SELECT id, type, 'tmdb', '1234' FROM m"#).await;
    lc.on_media_imported(
        MediaRef {
            id: 99,
            media_type: MediaKind::Movie,
            monitored: false,
        },
        None,
    )
    .await;
    assert!(domain(&mut c).is_empty());
}

#[sqlx::test(migrations = false)]
async fn a_media_without_external_ids_adopts_no_request(pool: PgPool) {
    let mut c = ctx(pool).await;
    let (s, _) = call(&c, "POST", "/api/requests", &c.user, movie(120)).await;
    assert_eq!(s, 201);
    q(&c.pool(), r#"INSERT INTO media (id, title, type, "libraryId", monitored) VALUES (98, 'Unidentified', 'movie', 1, false)"#).await;
    let _ = domain(&mut c);
    Lifecycle::of(&c.st)
        .on_media_imported(
            MediaRef {
                id: 98,
                media_type: MediaKind::Movie,
                monitored: false,
            },
            Some(1),
        )
        .await;
    assert_eq!(status_of(&c, 1).await, ("pending".to_owned(), None));
    assert!(domain(&mut c).is_empty());
}

#[sqlx::test(migrations = false)]
async fn removal_declines_add_rows_resolves_delete_rows_and_retires_available(pool: PgPool) {
    let c = ctx(pool).await;
    q(&c.pool(), r#"WITH m AS (INSERT INTO media (id, title, type, "libraryId") VALUES (12, 'M', 'movie', 1) RETURNING id, type) INSERT INTO media_external_ids ("mediaId", kind, provider, value) SELECT m.id, m.type, p.provider, p.value FROM m, (VALUES ('tmdb', (91)::text)) AS p(provider, value) WHERE p.value IS NOT NULL"#).await;
    for (kind, status) in [
        ("add", "pending"),
        ("add", "processing"),
        ("add", "available"),
        ("delete", "pending"),
    ] {
        q(&c.pool(), &format!(r#"INSERT INTO requests ("userId", kind, "mediaType", provider, "externalId", title, status, "mediaId")
            VALUES (1, '{kind}', 'movie', 'tmdb', '91', 'M', '{status}', 12)"#)).await;
    }
    let mut conn = c.pool().acquire().await.unwrap();
    Lifecycle::of(&c.st)
        .on_media_removed(
            &mut conn,
            &MediaRef {
                id: 12,
                media_type: MediaKind::Movie,
                monitored: true,
            },
        )
        .await
        .unwrap();
    let rows: Vec<(String, String, Option<String>, Option<i32>)> = sqlx::query_as(
        r#"SELECT kind::text, status::text, "declinedReason", "mediaId" FROM requests ORDER BY id"#,
    )
    .fetch_all(&c.pool())
    .await
    .unwrap();
    let declined = Some("Media removed from library".to_owned());
    assert_eq!(
        rows,
        [
            ("add".into(), "declined".into(), declined.clone(), None),
            ("add".into(), "declined".into(), declined, None),
            ("add".into(), "removed".into(), None, None),
            ("delete".into(), "approved".into(), None, None),
        ]
    );
}

#[sqlx::test(migrations = false)]
async fn unmonitoring_declines_linked_adds_and_trims_season_scopes(pool: PgPool) {
    let c = ctx(pool).await;
    q(&c.pool(), r#"WITH m AS (INSERT INTO media (id, title, type, "libraryId") VALUES (13, 'S', 'series', 2) RETURNING id, type) INSERT INTO media_external_ids ("mediaId", kind, provider, value) SELECT m.id, m.type, p.provider, p.value FROM m, (VALUES ('tmdb', (92)::text)) AS p(provider, value) WHERE p.value IS NOT NULL"#).await;
    for seasons in ["NULL", "'[1]'", "'[1,2]'"] {
        q(&c.pool(), &format!(r#"INSERT INTO requests ("userId", kind, "mediaType", provider, "externalId", title, status, "mediaId", seasons)
            VALUES (1, 'add', 'series', 'tmdb', '92', 'S', 'approved', 13, {seasons})"#)).await;
    }
    let lc = Lifecycle::of(&c.st);
    let media = MediaRef {
        id: 13,
        media_type: MediaKind::Series,
        monitored: true,
    };
    lc.on_season_monitor_change(media.clone(), 1, true, false)
        .await;
    lc.on_season_monitor_change(media.clone(), 2, false, false)
        .await;
    let rows: Vec<SeasonRow> = sqlx::query_as(
        r#"SELECT status::text, "declinedReason", seasons, "mediaId" FROM requests ORDER BY id"#,
    )
    .fetch_all(&c.pool())
    .await
    .unwrap();
    assert_eq!(
        rows,
        [
            ("approved".into(), None, None, Some(13)),
            (
                "declined".into(),
                Some("Season 1 was unmonitored".into()),
                Some(json!([1])),
                None
            ),
            ("approved".into(), None, Some(json!([2])), Some(13)),
        ]
    );
    lc.on_media_monitor_change(
        MediaRef {
            monitored: true,
            ..media.clone()
        },
        true,
    )
    .await;
    let open: i64 = sqlx::query_scalar("SELECT count(*) FROM requests WHERE status = 'approved'")
        .fetch_one(&c.pool())
        .await
        .unwrap();
    assert_eq!(open, 2, "still monitored");
    lc.on_media_monitor_change(
        MediaRef {
            monitored: false,
            ..media
        },
        true,
    )
    .await;
    let reason: Option<String> =
        sqlx::query_scalar(r#"SELECT "declinedReason" FROM requests WHERE id = 1"#)
            .fetch_one(&c.pool())
            .await
            .unwrap();
    assert_eq!(reason.as_deref(), Some("Media was unmonitored"));
}

#[sqlx::test(migrations = false)]
async fn grabs_move_approved_requests_to_processing_by_season(pool: PgPool) {
    let c = ctx(pool).await;
    q(&c.pool(), r#"WITH m AS (INSERT INTO media (id, title, type, "libraryId") VALUES (14, 'S', 'series', 2) RETURNING id, type) INSERT INTO media_external_ids ("mediaId", kind, provider, value) SELECT m.id, m.type, p.provider, p.value FROM m, (VALUES ('tmdb', (93)::text)) AS p(provider, value) WHERE p.value IS NOT NULL"#).await;
    for seasons in ["NULL", "'[1]'", "'[2]'"] {
        q(&c.pool(), &format!(r#"INSERT INTO requests ("userId", kind, "mediaType", provider, "externalId", title, status, "mediaId", seasons)
            VALUES (1, 'add', 'series', 'tmdb', '93', 'S', 'approved', 14, {seasons})"#)).await;
    }
    Lifecycle::of(&c.st)
        .mark_in_progress(14, Some(2), fliks_domain::media::family::Family::Video)
        .await
        .unwrap();
    let st: Vec<String> = sqlx::query_scalar("SELECT status::text FROM requests ORDER BY id")
        .fetch_all(&c.pool())
        .await
        .unwrap();
    assert_eq!(st, ["processing", "approved", "processing"]);
    assert_eq!(c.notified("request.processing").await.len(), 2);
}

async fn episode(
    pool: &PgPool,
    season: i32,
    number: i32,
    end: Option<i32>,
    has_file: bool,
    monitored: bool,
) {
    sqlx::query(
        r#"WITH i AS (
             INSERT INTO items ("number", "endNumber", title, monitored, "groupId", "mediaId", "editionId")
             VALUES ($1, $2, 'e', $4, (SELECT id FROM item_groups WHERE "mediaId" = 15 AND "number" = $5), 15,
                     (SELECT id FROM editions WHERE "mediaId" = 15))
             RETURNING id),
           f AS (
             INSERT INTO media_files ("mediaId", "relativePath", size, quality, "folderId")
             SELECT 15, 's' || $5 || 'e' || $1, 1, 'q', (SELECT min(id) FROM library_folders) FROM i WHERE $3 RETURNING id)
           INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", "version") SELECT i.id, f.id, 15, 0 FROM i, f"#,
    ).bind(number).bind(end).bind(has_file).bind(monitored).bind(season).execute(pool).await.unwrap();
}

#[sqlx::test(migrations = false)]
async fn import_complete_makes_requests_available_when_the_scope_is_on_disk(pool: PgPool) {
    let c = ctx(pool).await;
    let p = c.pool();
    q(&p, r#"WITH m AS (INSERT INTO media (id, title, type, "libraryId") VALUES (15, 'S', 'series', 2) RETURNING id, type) INSERT INTO media_external_ids ("mediaId", kind, provider, value) SELECT m.id, m.type, p.provider, p.value FROM m, (VALUES ('tmdb', (94)::text)) AS p(provider, value) WHERE p.value IS NOT NULL"#).await;
    q(
        &p,
        r#"INSERT INTO editions ("mediaId", family) VALUES (15, 'video')"#,
    )
    .await;
    q(&p, r#"INSERT INTO item_groups ("number", "mediaId", monitored) VALUES (1, 15, true), (2, 15, true), (3, 15, false)"#).await;
    // season 1: a two-episode file covers E2; season 2: E2 is missing
    episode(&p, 1, 1, None, true, true).await;
    episode(&p, 1, 2, None, false, true).await;
    episode(&p, 2, 1, None, true, true).await;
    episode(&p, 2, 2, None, false, true).await;
    q(&p, r#"UPDATE items SET "endNumber" = 2 WHERE "number" = 1 AND "groupId" = (SELECT id FROM item_groups WHERE "number" = 1)"#).await;
    fliks_server::media::items::cover_ranges(&mut p.acquire().await.unwrap(), 15)
        .await
        .unwrap();
    for seasons in ["'[1]'", "'[2]'", "'[3]'", "NULL"] {
        q(&p, &format!(r#"INSERT INTO requests ("userId", kind, "mediaType", provider, "externalId", title, status, "mediaId", seasons)
            VALUES (1, 'add', 'series', 'tmdb', '94', 'S', 'processing', 15, {seasons})"#)).await;
    }
    Lifecycle::of(&c.st).on_import_complete(15).await.unwrap();
    let st: Vec<String> = sqlx::query_scalar("SELECT status::text FROM requests ORDER BY id")
        .fetch_all(&p)
        .await
        .unwrap();
    assert_eq!(
        st,
        ["available", "processing", "processing", "processing"],
        "season 2 lacks E2, season 3 is unmonitored (nothing to check is not delivered), the whole show lacks season 2"
    );
    assert_eq!(c.notified("request.available").await.len(), 1);
}

#[sqlx::test(migrations = false)]
async fn import_complete_needs_a_file_for_a_movie(pool: PgPool) {
    let c = ctx(pool).await;
    let p = c.pool();
    q(&p, r#"WITH m AS (INSERT INTO media (id, title, type, "libraryId") VALUES (16, 'M', 'movie', 1) RETURNING id, type) INSERT INTO media_external_ids ("mediaId", kind, provider, value) SELECT m.id, m.type, p.provider, p.value FROM m, (VALUES ('tmdb', (95)::text)) AS p(provider, value) WHERE p.value IS NOT NULL"#).await;
    q(&p, r#"INSERT INTO requests ("userId", kind, "mediaType", provider, "externalId", title, status, "mediaId") VALUES (1, 'add', 'movie', 'tmdb', '95', 'M', 'approved', 16)"#).await;
    let lc = Lifecycle::of(&c.st);
    lc.on_import_complete(16).await.unwrap();
    assert_eq!(status_of(&c, 1).await.0, "approved");
    q(&p, r#"INSERT INTO media_files ("relativePath", size, quality, language, "streamInfo", "mediaId", "folderId") VALUES ('m.mkv', 1, 'WEBDL-1080p', 'en', '{}', 16, (SELECT min(id) FROM library_folders))"#).await;
    lc.on_import_complete(16).await.unwrap();
    assert_eq!(status_of(&c, 1).await.0, "available");
}

#[sqlx::test(migrations = false)]
async fn reconcile_makes_open_requests_available_when_their_scope_is_on_disk(pool: PgPool) {
    let c = ctx(pool).await;
    let p = c.pool();
    for (id, tmdb, file) in [(18, 97, true), (19, 98, false)] {
        q(&p, &format!(r#"WITH m AS (INSERT INTO media (id, title, type, "libraryId") VALUES ({id}, 'M', 'movie', 1) RETURNING id, type) INSERT INTO media_external_ids ("mediaId", kind, provider, value) SELECT m.id, m.type, p.provider, p.value FROM m, (VALUES ('tmdb', ({tmdb})::text)) AS p(provider, value) WHERE p.value IS NOT NULL"#)).await;
        if file {
            q(&p, &format!(r#"INSERT INTO media_files ("relativePath", size, quality, language, "streamInfo", "mediaId", "folderId") VALUES ('m.mkv', 1, 'WEBDL-1080p', 'en', '{{}}', {id}, (SELECT min(id) FROM library_folders))"#)).await;
        }
    }
    // approved and processing with a file, approved without, pending with a file (never touched)
    for (tmdb, media, status) in [
        (97, 18, "approved"),
        (97, 18, "processing"),
        (98, 19, "approved"),
        (97, 18, "pending"),
    ] {
        q(&p, &format!(r#"INSERT INTO requests ("userId", kind, "mediaType", provider, "externalId", title, status, "mediaId") VALUES (1, 'add', 'movie', 'tmdb', '{tmdb}', 'M', '{status}', {media})"#)).await;
    }
    let lc = Lifecycle::of(&c.st);
    lc.reconcile().await;
    lc.reconcile().await;
    let st: Vec<String> = sqlx::query_scalar("SELECT status::text FROM requests ORDER BY id")
        .fetch_all(&p)
        .await
        .unwrap();
    assert_eq!(st, ["available", "available", "approved", "pending"]);
    assert_eq!(c.notified("request.available").await.len(), 2);
}

#[sqlx::test(migrations = false)]
async fn the_event_subscriptions_drive_the_lifecycle(pool: PgPool) {
    let c = ctx(pool).await;
    let p = c.pool();
    fliks_server::requests::spawn(&c.st);
    q(&p, r#"WITH m AS (INSERT INTO media (id, title, type, "libraryId") VALUES (17, 'M', 'movie', 1) RETURNING id, type) INSERT INTO media_external_ids ("mediaId", kind, provider, value) SELECT m.id, m.type, p.provider, p.value FROM m, (VALUES ('tmdb', (96)::text)) AS p(provider, value) WHERE p.value IS NOT NULL"#).await;
    q(&p, r#"INSERT INTO media_files ("relativePath", size, quality, language, "streamInfo", "mediaId", "folderId") VALUES ('m.mkv', 1, 'WEBDL-1080p', 'en', '{}', 17, (SELECT min(id) FROM library_folders))"#).await;
    q(&p, r#"INSERT INTO requests ("userId", kind, "mediaType", provider, "externalId", title, status, "mediaId") VALUES (1, 'add', 'movie', 'tmdb', '96', 'M', 'approved', 17)"#).await;
    c.st.hub.emit_domain(DomainEvent::AcquisitionGrabbed {
        media_id: 17,
        family: fliks_domain::media::family::Family::Video,
        season_number: None,
        episode_number: None,
    });
    wait_status(&c, 1, "processing").await;
    c.st.hub.emit_domain(DomainEvent::AcquisitionImported {
        media_id: 17,
        family: fliks_domain::media::family::Family::Video,
        season_number: None,
        episode_number: None,
    });
    wait_status(&c, 1, "available").await;
}

async fn wait_status(c: &Ctx, id: i64, want: &str) {
    for _ in 0..100 {
        if status_of(c, id).await.0 == want {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("request {id} never became {want}");
}

#[sqlx::test(migrations = false)]
async fn art_lands_in_the_response_and_a_failure_is_swallowed(pool: PgPool) {
    let c = ctx(pool).await;
    c.tmdb.down.lock_clean().insert(100);
    let (s, r) = call(&c, "POST", "/api/requests", &c.user, movie(100)).await;
    assert_eq!(
        (s, r["posterUrl"].clone()),
        (201, Value::Null),
        "a failed prefetch leaves the art empty"
    );
    c.tmdb.down.lock_clean().remove(&100);
    let (_, r) = call(&c, "POST", "/api/requests", &c.user, movie(101)).await;
    let poster = r["posterUrl"].as_str().unwrap().to_owned();
    assert!(
        poster.starts_with("/api/images/request/movie-tmdb-101/poster/") && poster.contains("?v="),
        "{poster}"
    );
    assert_eq!(r["fanartUrl"], Value::Null, "the stub has no backdrop");
    let (_, l) = call(&c, "GET", "/api/requests?tmdbId=101", &c.admin, json!(null)).await;
    assert_eq!(l["data"][0]["posterUrl"], poster.as_str(), "stored too");
}

#[sqlx::test(migrations = false)]
async fn visibility_follows_ownership_manager_and_library_access(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, mine) = call(&c, "POST", "/api/requests", &c.user, movie(110)).await;
    let (_, tv) = call(
        &c,
        "POST",
        "/api/requests",
        &c.user,
        series(111, json!([1])),
    )
    .await;
    let (id, tv_id) = (rid(&mine), rid(&tv));
    let get = |tok: &str, id: i64| {
        let uri = format!("/api/requests/{id}");
        let tok = tok.to_owned();
        let c = &c;
        async move { call(c, "GET", &uri, &tok, json!(null)).await }
    };
    assert_eq!(get(&c.other, id).await.0, 403);
    assert_eq!(
        get(&c.validator, id).await.0,
        200,
        "managers read any request of a library they reach"
    );
    let (s, r) = get(&c.validator, tv_id).await;
    assert_eq!(
        (s, r["message"].clone()),
        (
            403,
            json!("You do not have access to this request's target library")
        )
    );
    assert_eq!(get(&c.user, tv_id).await.0, 200, "the owner keeps access");
    let (_, l) = call(&c, "GET", "/api/requests", &c.validator, json!(null)).await;
    assert_eq!(l["total"], 1);
    let (_, l) = call(&c, "GET", "/api/requests?userId=1", &c.user, json!(null)).await;
    assert_eq!(l["total"], 2, "a non-manager's userId filter is ignored");
    let (s, _) = call(
        &c,
        "POST",
        &format!("/api/requests/{tv_id}/approve"),
        &c.validator,
        json!(null),
    )
    .await;
    assert_eq!(s, 403);
}

#[sqlx::test(migrations = false)]
async fn two_approvals_cannot_both_import(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, a) = call(&c, "POST", "/api/requests", &c.user, movie(120)).await;
    let id = rid(&a);
    let uri = format!("/api/requests/{id}/approve");
    let (x, y) = tokio::join!(
        call(&c, "POST", &uri, &c.admin, json!(null)),
        call(&c, "POST", &uri, &c.admin, json!(null)),
    );
    let mut codes = [x.0, y.0];
    codes.sort_unstable();
    assert_eq!(codes, [201, 409]);
    assert_eq!(c.imports().await.len(), 1);
}

impl Ctx {
    fn pool(&self) -> PgPool {
        self.st.db.clone()
    }

    /// The payloads the webhook received for `event`, once the first one arrived.
    async fn notified(&self, event: &str) -> Vec<Value> {
        let mine = || -> Vec<Value> {
            self.hook
                .0
                .lock_clean()
                .iter()
                .filter(|b| b["event"] == event)
                .map(|b| {
                    let mut p = b.clone();
                    p.as_object_mut().unwrap().remove("event");
                    p
                })
                .collect()
        };
        for _ in 0..40 {
            if !mine().is_empty() {
                tokio::time::sleep(Duration::from_millis(150)).await;
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        mine()
    }

    /// `(libraryId, addedById)` of every media a request imported.
    async fn imports(&self) -> Vec<(Option<i32>, Option<i32>)> {
        sqlx::query_as(r#"SELECT "libraryId", "addedById" FROM media ORDER BY id"#)
            .fetch_all(&self.st.db)
            .await
            .unwrap()
    }
}

/// An `available` movie request on media 14 (tmdb 93), then the same title requested again by `c.user`.
async fn available_then(c: &Ctx, media_call: (&str, &str, Value)) {
    q(&c.pool(), r#"WITH m AS (INSERT INTO media (id, title, type, "libraryId") VALUES (14, 'M', 'movie', 1) RETURNING id, type) INSERT INTO media_external_ids ("mediaId", kind, provider, value) SELECT m.id, m.type, p.provider, p.value FROM m, (VALUES ('tmdb', (93)::text)) AS p(provider, value) WHERE p.value IS NOT NULL"#).await;
    q(
        &c.pool(),
        r#"INSERT INTO requests ("userId", kind, "mediaType", provider, "externalId", title, status, "mediaId")
        VALUES (1, 'add', 'movie', 'tmdb', '93', 'Movie 93', 'available', 14)"#,
    )
    .await;
    let (s, _) = call(c, "POST", "/api/requests", &c.user, movie(93)).await;
    assert_eq!(s, 409, "an available request blocks a re-request");
    let (m, uri, body) = media_call;
    let (s, r) = call(c, m, uri, &c.admin, body).await;
    assert_eq!(s, 200, "{r}");
    assert_eq!(status_of(c, 1).await, ("removed".into(), None));
    let (_, st) = call(
        c,
        "GET",
        "/api/requests/title-state?tmdbId=93&mediaType=movie",
        &c.user,
        json!(null),
    )
    .await;
    assert_eq!(st["requested"], false);
    let (s, r) = call(c, "POST", "/api/requests", &c.user, movie(93)).await;
    assert_eq!(s, 201, "{r}");
}

#[sqlx::test(migrations = false)]
async fn a_deleted_media_retires_its_available_request_and_the_title_can_be_requested_again(
    pool: PgPool,
) {
    let c = ctx(pool).await;
    available_then(&c, ("DELETE", "/api/media/14", json!(null))).await;
}

#[sqlx::test(migrations = false)]
async fn an_unmonitored_media_retires_its_available_request_and_the_title_can_be_requested_again(
    pool: PgPool,
) {
    let c = ctx(pool).await;
    available_then(&c, ("PUT", "/api/media/14", json!({"monitored": false}))).await;
}

#[sqlx::test(migrations = false)]
async fn a_bulk_unmonitor_retires_available_requests_and_the_title_can_be_requested_again(
    pool: PgPool,
) {
    let c = ctx(pool).await;
    let body = json!({"ids": [14], "monitored": false});
    available_then(&c, ("PATCH", "/api/media/bulk", body)).await;
}

#[sqlx::test(migrations = false)]
async fn unmonitoring_a_season_trims_or_retires_available_scopes(pool: PgPool) {
    let c = ctx(pool).await;
    q(&c.pool(), r#"WITH m AS (INSERT INTO media (id, title, type, "libraryId") VALUES (15, 'S', 'series', 2) RETURNING id, type) INSERT INTO media_external_ids ("mediaId", kind, provider, value) SELECT m.id, m.type, p.provider, p.value FROM m, (VALUES ('tmdb', (94)::text)) AS p(provider, value) WHERE p.value IS NOT NULL"#).await;
    for seasons in ["'[1]'", "'[1,2]'"] {
        q(&c.pool(), &format!(r#"INSERT INTO requests ("userId", kind, "mediaType", provider, "externalId", title, status, "mediaId", seasons)
            VALUES (1, 'add', 'series', 'tmdb', '94', 'S', 'available', 15, {seasons})"#)).await;
    }
    let media = MediaRef {
        id: 15,
        media_type: MediaKind::Series,
        monitored: true,
    };
    Lifecycle::of(&c.st)
        .on_season_monitor_change(media, 1, true, false)
        .await;
    let rows: Vec<SeasonRow> = sqlx::query_as(
        r#"SELECT status::text, "declinedReason", seasons, "mediaId" FROM requests ORDER BY id"#,
    )
    .fetch_all(&c.pool())
    .await
    .unwrap();
    assert_eq!(
        rows,
        [
            ("removed".into(), None, Some(json!([1])), None),
            ("available".into(), None, Some(json!([2])), Some(15)),
        ]
    );
}

#[sqlx::test(migrations = false)]
async fn unmonitoring_a_season_keeps_a_whole_series_request_on_the_other_seasons(pool: PgPool) {
    let c = ctx(pool).await;
    q(&c.pool(), r#"WITH m AS (INSERT INTO media (id, title, type, "libraryId") VALUES (15, 'S', 'series', 2) RETURNING id, type) INSERT INTO media_external_ids ("mediaId", kind, provider, value) SELECT m.id, m.type, p.provider, p.value FROM m, (VALUES ('tmdb', (94)::text)) AS p(provider, value) WHERE p.value IS NOT NULL"#).await;
    q(&c.pool(), r#"INSERT INTO item_groups ("number", "mediaId", monitored) VALUES (1, 15, true), (2, 15, true), (3, 15, true)"#).await;
    q(
        &c.pool(),
        r#"INSERT INTO requests ("userId", kind, "mediaType", provider, "externalId", title, status, "mediaId")
        VALUES (1, 'add', 'series', 'tmdb', '94', 'S', 'available', 15)"#,
    )
    .await;
    let (s, _) = call(&c, "POST", "/api/requests", &c.user, series(94, json!([2]))).await;
    assert_eq!(s, 409, "the whole series is available");
    let season: i32 = sqlx::query_scalar(r#"SELECT id FROM item_groups WHERE "number" = 2"#)
        .fetch_one(&c.pool())
        .await
        .unwrap();
    let uri = format!("/api/media/seasons/{season}");
    let (s, r) = call(&c, "PATCH", &uri, &c.admin, json!({"monitored": false})).await;
    assert_eq!(s, 200, "{r}");
    let row: (String, Option<Value>) =
        sqlx::query_as("SELECT status::text, seasons FROM requests WHERE id = 1")
            .fetch_one(&c.pool())
            .await
            .unwrap();
    assert_eq!(row, ("available".into(), Some(json!([1, 3]))));
    let (s, r) = call(&c, "POST", "/api/requests", &c.user, series(94, json!([2]))).await;
    assert_eq!(s, 201, "{r}");
}

async fn uid(c: &Ctx, name: &str) -> i64 {
    sqlx::query_scalar::<_, i32>("SELECT id FROM users WHERE username = $1")
        .bind(name)
        .fetch_one(&c.pool())
        .await
        .unwrap()
        .into()
}

/// `(status, approvedById, qualityProfileId, seasons)` of a request row.
async fn row(c: &Ctx, id: i64) -> (String, Option<i32>, Option<i32>, Option<Value>) {
    sqlx::query_as(
        r#"SELECT status::text, "approvedById", "qualityProfileId", seasons FROM requests WHERE id = $1"#,
    )
    .bind(id as i32)
    .fetch_one(&c.pool())
    .await
    .unwrap()
}

async fn second_profile(c: &Ctx) {
    q(&c.pool(), "INSERT INTO quality_profiles (id, name, family, cutoff, items) VALUES (2, 'UHD', 'video', 1, '[]') ON CONFLICT (id) DO UPDATE SET name = EXCLUDED.name, family = EXCLUDED.family, cutoff = EXCLUDED.cutoff, items = EXCLUDED.items").await;
}

#[sqlx::test(migrations = false)]
async fn an_adder_is_approved_without_a_rule_picks_profiles_and_has_no_quota(pool: PgPool) {
    let c = ctx(pool).await;
    second_profile(&c).await;
    q(
        &c.pool(),
        r#"INSERT INTO user_quotas ("userId", kind, "limit") SELECT id, 'movie', 1 FROM users WHERE username = 'adder'"#,
    )
    .await;
    for t in [60, 61] {
        let mut body = movie(t);
        body["qualityProfileId"] = json!(2);
        let (s, r) = call(&c, "POST", "/api/requests", &c.adder, body).await;
        assert_eq!(s, 201, "{r}");
        assert_eq!(
            (&r["absorbed"], &r["qualityProfileId"]),
            (&json!([]), &json!(2))
        );
        assert_eq!(status_of(&c, rid(&r)).await.0, "approved");
    }
    let (s, al) = call(&c, "GET", "/api/requests/allowance", &c.adder, json!(null)).await;
    assert_eq!((s, al), (200, json!({})));
    let mut bare = movie(62);
    bare.as_object_mut().unwrap().remove("qualityProfileId");
    let (s, r) = call(&c, "POST", "/api/requests", &c.adder, bare).await;
    assert_eq!(s, 400, "an adder chooses, so a profile is required: {r}");
}

#[sqlx::test(migrations = false)]
async fn the_auto_approval_hint_follows_the_permission_and_the_rule_shape(pool: PgPool) {
    let c = ctx(pool).await;
    let kinds = |tok: &str| {
        let tok = tok.to_owned();
        let c = &c;
        async move {
            let (s, r) = call(c, "GET", "/api/requests/auto-approval", &tok, json!(null)).await;
            assert_eq!(s, 200, "{r}");
            r["kinds"].clone()
        }
    };
    assert!(
        kinds(&c.adder)
            .await
            .as_array()
            .unwrap()
            .contains(&json!("movie"))
    );
    assert_eq!(kinds(&c.user).await, json!([]));
    rule(&c, json!({"libraryIds": [MOVIES], "mediaType": "movie"})).await;
    assert_eq!(
        kinds(&c.user).await,
        json!([]),
        "a library criterion is no certainty"
    );
    let role: i32 = sqlx::query_scalar(r#"SELECT "roleId" FROM users WHERE username = 'user'"#)
        .fetch_one(&c.pool())
        .await
        .unwrap();
    rule(
        &c,
        json!({"roleIds": [role], "mediaType": "series", "libraryIds": []}),
    )
    .await;
    assert_eq!(kinds(&c.user).await, json!(["series"]));
    assert_eq!(kinds(&c.other).await, json!([]), "another role");
}

#[sqlx::test(migrations = false)]
async fn an_adder_absorbs_another_users_pending_movie_request(pool: PgPool) {
    let mut c = ctx(pool).await;
    second_profile(&c).await;
    let (s, asked) = call(&c, "POST", "/api/requests", &c.user, movie(70)).await;
    assert_eq!(s, 201, "{asked}");
    let uri = "/api/requests/title-state?tmdbId=70&mediaType=movie";
    let (_, state) = call(&c, "GET", uri, &c.adder, json!(null)).await;
    assert_eq!(state["pendingRequestIds"], json!([rid(&asked)]), "{state}");
    let _ = domain(&mut c);
    let mut body = movie(70);
    body["qualityProfileId"] = json!(2);
    let (s, r) = call(&c, "POST", "/api/requests", &c.adder, body.clone()).await;
    assert_eq!(s, 201, "{r}");
    assert_eq!(
        (rid(&r), &r["absorbed"]),
        (rid(&asked), &json!([rid(&asked)]))
    );
    let adder = uid(&c, "adder").await as i32;
    let (status, by, quality, _) = row(&c, rid(&asked)).await;
    assert_eq!(
        (status.as_str(), by, quality),
        ("approved", Some(adder), Some(2))
    );
    assert_eq!(
        r["userId"],
        json!(uid(&c, "user").await),
        "the requester stays"
    );
    let approved = domain(&mut c)
        .into_iter()
        .filter(|e| matches!(e, DomainEvent::RequestApproved { .. }))
        .count();
    assert_eq!(approved, 1);
    let (s, r) = call(&c, "POST", "/api/requests", &c.adder, body).await;
    assert_eq!(
        (s, &r["message"]),
        (409, &json!("This title has already been requested"))
    );
    let rows: i64 =
        sqlx::query_scalar(r#"SELECT count(*) FROM requests WHERE "externalId" = '70'"#)
            .fetch_one(&c.pool())
            .await
            .unwrap();
    assert_eq!(rows, 1);
}

#[sqlx::test(migrations = false)]
async fn a_whole_series_add_absorbs_season_requests_and_adds_the_other_seasons(pool: PgPool) {
    let c = ctx(pool).await;
    *c.tmdb.facts.lock_clean() = Some(TitleFacts {
        season_count: Some(4),
        ..TitleFacts::default()
    });
    let (_, a) = call(&c, "POST", "/api/requests", &c.user, series(80, json!([1]))).await;
    let (_, b) = call(
        &c,
        "POST",
        "/api/requests",
        &c.other,
        series(80, json!([3])),
    )
    .await;
    let (s, r) = call(&c, "POST", "/api/requests", &c.adder, series(80, json!([]))).await;
    assert_eq!(s, 201, "{r}");
    assert_eq!(r["absorbed"], json!([rid(&a), rid(&b)]));
    assert_eq!(
        (&r["seasons"], &r["status"]),
        (&json!([2, 4]), &json!("approved"))
    );
    for id in [rid(&a), rid(&b)] {
        assert_eq!(row(&c, id).await.0, "approved");
    }
}

#[sqlx::test(migrations = false)]
async fn an_add_leaves_out_approved_seasons_and_keeps_their_profiles(pool: PgPool) {
    let c = ctx(pool).await;
    second_profile(&c).await;
    let (_, a) = call(&c, "POST", "/api/requests", &c.user, series(81, json!([1]))).await;
    let (s, _) = call(
        &c,
        "POST",
        &format!("/api/requests/{}/approve", rid(&a)),
        &c.admin,
        json!({}),
    )
    .await;
    assert_eq!(s, 201);
    let (_, b) = call(
        &c,
        "POST",
        "/api/requests",
        &c.other,
        series(81, json!([2])),
    )
    .await;
    let mut body = series(81, json!([1, 2, 3]));
    body["qualityProfileId"] = json!(2);
    let (s, r) = call(&c, "POST", "/api/requests", &c.adder, body).await;
    assert_eq!(s, 201, "{r}");
    assert_eq!(
        (&r["absorbed"], &r["seasons"]),
        (&json!([rid(&b)]), &json!([3]))
    );
    let (status, _, quality, _) = row(&c, rid(&b)).await;
    assert_eq!(
        (status.as_str(), quality),
        ("approved", Some(1)),
        "the approved row locks the profiles"
    );
    assert_eq!(r["qualityProfileId"], json!(1));
    let (s, r) = call(
        &c,
        "POST",
        "/api/requests",
        &c.adder,
        series(81, json!([2, 3])),
    )
    .await;
    assert_eq!(
        (s, &r["message"]),
        (409, &json!("Season(s) 2, 3 have already been requested")),
        "nothing pending, nothing left"
    );
}

#[sqlx::test(migrations = false)]
async fn concurrent_absorbing_creates_approve_a_pending_request_once(pool: PgPool) {
    let mut c = ctx(pool).await;
    let (_, asked) = call(&c, "POST", "/api/requests", &c.user, movie(75)).await;
    let _ = domain(&mut c);
    let (a, b) = tokio::join!(
        call(&c, "POST", "/api/requests", &c.adder, movie(75)),
        call(&c, "POST", "/api/requests", &c.admin, movie(75)),
    );
    let mut codes = [a.0, b.0];
    codes.sort_unstable();
    assert_eq!(codes, [201, 409], "{a:?} {b:?}");
    assert_eq!(row(&c, rid(&asked)).await.0, "approved");
    let approved = domain(&mut c)
        .into_iter()
        .filter(|e| matches!(e, DomainEvent::RequestApproved { .. }))
        .count();
    assert_eq!(approved, 1);
}

async fn follows_new(c: &Ctx, tmdb: i32) -> bool {
    sqlx::query_scalar(
        r#"SELECT m."monitorNewSeasons" FROM media m JOIN media_external_ids e ON e."mediaId" = m.id
           WHERE e.provider = 'tmdb' AND e.value = $1"#,
    )
    .bind(tmdb.to_string())
    .fetch_one(&c.pool())
    .await
    .unwrap()
}

#[sqlx::test(migrations = false)]
async fn monitor_new_seasons_is_stored_patched_and_honoured_at_approval(pool: PgPool) {
    let c = ctx(pool).await;
    let mut body = series(85, json!([]));
    body["monitorNewSeasons"] = json!(true);
    let (s, r) = call(&c, "POST", "/api/requests", &c.user, body).await;
    assert_eq!((s, &r["monitorNewSeasons"]), (201, &json!(true)), "{r}");
    let id = rid(&r);
    for (v, want) in [(json!(false), json!(false)), (json!(null), json!(null))] {
        let (s, r) = call(
            &c,
            "PATCH",
            &format!("/api/requests/{id}"),
            &c.user,
            json!({"monitorNewSeasons": v}),
        )
        .await;
        assert_eq!((s, &r["monitorNewSeasons"]), (200, &want), "{r}");
    }
    let mut m = movie(86);
    m["monitorNewSeasons"] = json!(true);
    let (s, r) = call(&c, "POST", "/api/requests", &c.user, m).await;
    assert_eq!(s, 400, "{r}");
    let (s, r) = call(
        &c,
        "POST",
        &format!("/api/requests/{id}/approve"),
        &c.admin,
        json!({"monitorNewSeasons": false}),
    )
    .await;
    assert_eq!(s, 201, "{r}");
    assert!(
        !follows_new(&c, 85).await,
        "false leaves a whole series unfollowed"
    );

    let mut scoped = series(87, json!([1]));
    scoped["monitorNewSeasons"] = json!(true);
    let (s, r) = call(&c, "POST", "/api/requests", &c.adder, scoped).await;
    assert_eq!(s, 201, "{r}");
    assert!(
        follows_new(&c, 87).await,
        "true follows though the scope misses the latest season"
    );
    let (s, _) = call(&c, "POST", "/api/requests", &c.adder, series(88, json!([]))).await;
    assert_eq!(s, 201);
    assert!(follows_new(&c, 88).await, "null derives it");
}

#[sqlx::test(migrations = false)]
async fn approve_with_edits_sets_series_profiles_on_every_pending_row(pool: PgPool) {
    let c = ctx(pool).await;
    second_profile(&c).await;
    let (_, a) = call(&c, "POST", "/api/requests", &c.user, series(90, json!([1]))).await;
    let (_, b) = call(
        &c,
        "POST",
        "/api/requests",
        &c.other,
        series(90, json!([2])),
    )
    .await;
    let uri = format!("/api/requests/{}/approve", rid(&a));
    let (s, _) = call(&c, "POST", &uri, &c.user, json!({"qualityProfileId": 2})).await;
    assert_eq!(s, 403, "a requester does not approve");
    let (s, r) = call(
        &c,
        "POST",
        &uri,
        &c.admin,
        json!({"qualityProfileId": 2, "extra": 1}),
    )
    .await;
    assert_eq!(s, 400, "{r}");
    let (s, r) = call(&c, "POST", &uri, &c.admin, json!({"qualityProfileId": 2})).await;
    assert_eq!(s, 201, "{r}");
    assert_eq!(row(&c, rid(&a)).await.2, Some(2));
    let (status, _, quality, _) = row(&c, rid(&b)).await;
    assert_eq!(
        (status.as_str(), quality),
        ("approved", Some(2)),
        "the other row took the profile, so the import adopted it"
    );
    let (_, d) = call(&c, "POST", "/api/requests", &c.user, series(90, json!([3]))).await;
    let uri = format!("/api/requests/{}/approve", rid(&d));
    let (s, r) = call(&c, "POST", &uri, &c.admin, json!({"qualityProfileId": 1})).await;
    assert_eq!(s, 201, "{r}");
    assert_eq!(
        row(&c, rid(&d)).await.2,
        Some(2),
        "an approved row locks the series' profiles"
    );
    let (_, m) = call(&c, "POST", "/api/requests", &c.user, movie(91)).await;
    let uri = format!("/api/requests/{}/approve", rid(&m));
    let (s, r) = call(
        &c,
        "POST",
        &uri,
        &c.admin,
        json!({"monitorNewSeasons": true}),
    )
    .await;
    assert_eq!(s, 400, "{r}");
}

#[sqlx::test(migrations = false)]
async fn an_absorbed_row_whose_import_fails_goes_back_to_pending(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, asked) = call(&c, "POST", "/api/requests", &c.user, movie(77)).await;
    c.tmdb.down.lock_clean().insert(77);
    let (s, r) = call(&c, "POST", "/api/requests", &c.adder, movie(77)).await;
    assert_eq!(s, 503, "the import's error is answered: {r}");
    let (status, by, _, _) = row(&c, rid(&asked)).await;
    assert_eq!((status.as_str(), by), ("pending", None));
}

#[sqlx::test(migrations = false)]
async fn a_whole_series_add_over_season_requests_needs_the_season_list(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, asked) = call(&c, "POST", "/api/requests", &c.user, series(78, json!([1]))).await;
    c.tmdb.down.lock_clean().insert(78);
    let (s, r) = call(&c, "POST", "/api/requests", &c.adder, series(78, json!([]))).await;
    assert_eq!(
        (s, &r["message"]),
        (
            503,
            &json!("The seasons of this series cannot be read, try again shortly")
        )
    );
    assert_eq!(row(&c, rid(&asked)).await.0, "pending", "nothing changed");
    let rows: i64 =
        sqlx::query_scalar(r#"SELECT count(*) FROM requests WHERE "externalId" = '78'"#)
            .fetch_one(&c.pool())
            .await
            .unwrap();
    assert_eq!(rows, 1);
}

#[sqlx::test(migrations = false)]
async fn absorbing_charges_no_quota_to_a_rule_approved_caller(pool: PgPool) {
    let c = ctx(pool).await;
    let user = uid(&c, "user").await;
    rule(&c, json!({"userIds": [user]})).await;
    q(
        &c.pool(),
        r#"INSERT INTO user_quotas ("userId", kind, "limit") SELECT id, 'movie', 1 FROM users WHERE username = 'user'"#,
    )
    .await;
    let (s, _) = call(&c, "POST", "/api/requests", &c.user, movie(96)).await;
    assert_eq!(s, 201);
    let (_, asked) = call(&c, "POST", "/api/requests", &c.other, movie(97)).await;
    let (s, r) = call(&c, "POST", "/api/requests", &c.user, movie(97)).await;
    assert_eq!((s, &r["absorbed"]), (201, &json!([rid(&asked)])), "{r}");
    let (s, _) = call(&c, "POST", "/api/requests", &c.user, movie(98)).await;
    assert_eq!(s, 403, "a row of theirs still counts");
}

#[sqlx::test(migrations = false)]
async fn approve_with_edits_rolls_back_to_pending_when_the_import_fails(pool: PgPool) {
    let c = ctx(pool).await;
    second_profile(&c).await;
    let (_, asked) = call(&c, "POST", "/api/requests", &c.user, movie(93)).await;
    c.tmdb.down.lock_clean().insert(93);
    let uri = format!("/api/requests/{}/approve", rid(&asked));
    let (s, r) = call(&c, "POST", &uri, &c.admin, json!({"qualityProfileId": 2})).await;
    assert_eq!(s, 201, "{r}");
    let (status, by, quality, _) = row(&c, rid(&asked)).await;
    assert_eq!((status.as_str(), by, quality), ("pending", None, Some(2)));
}

#[sqlx::test(migrations = false)]
async fn two_approvals_with_edits_apply_one(pool: PgPool) {
    let c = ctx(pool).await;
    second_profile(&c).await;
    let (_, asked) = call(&c, "POST", "/api/requests", &c.user, movie(94)).await;
    let uri = format!("/api/requests/{}/approve", rid(&asked));
    let (a, b) = tokio::join!(
        call(&c, "POST", &uri, &c.admin, json!({"qualityProfileId": 1})),
        call(
            &c,
            "POST",
            &uri,
            &c.validator,
            json!({"qualityProfileId": 2})
        ),
    );
    let mut codes = [a.0, b.0];
    codes.sort_unstable();
    assert_eq!(codes, [201, 409], "{a:?} {b:?}");
    let won = if a.0 == 201 { 1 } else { 2 };
    assert_eq!(
        row(&c, rid(&asked)).await.2,
        Some(won),
        "the winner's edits only"
    );
}

#[sqlx::test(migrations = false)]
async fn title_state_tells_pending_rows_only_and_names_the_requester_to_a_manager(pool: PgPool) {
    let c = ctx(pool).await;
    let (s, asked) = call(&c, "POST", "/api/requests", &c.user, movie(71)).await;
    assert_eq!(s, 201, "{asked}");
    let uri = "/api/requests/title-state?tmdbId=71&mediaType=movie";
    let (_, own) = call(&c, "GET", uri, &c.user, json!(null)).await;
    assert!(
        own["requestedAt"].is_string() && own.get("pendingBy").is_none(),
        "{own}"
    );
    let (_, other) = call(&c, "GET", uri, &c.other, json!(null)).await;
    assert!(
        other["requestedAt"].is_null() && other["pendingRequestIds"] == json!([]),
        "{other}"
    );
    let (_, admin) = call(&c, "GET", uri, &c.admin, json!(null)).await;
    assert_eq!(admin["pendingBy"], "user", "{admin}");
    let approve = format!("/api/requests/{}/approve", rid(&asked));
    let (s, r) = call(&c, "POST", &approve, &c.admin, json!({})).await;
    assert_eq!(s, 201, "{r}");
    let (_, after) = call(&c, "GET", uri, &c.user, json!(null)).await;
    assert!(
        after["requestedAt"].is_null() && after["pendingRequestIds"] == json!([]),
        "{after}"
    );
}

#[sqlx::test(migrations = false)]
async fn an_album_request_shows_its_media_by_the_link_with_its_monitoring(pool: PgPool) {
    let c = ctx(pool).await;
    q(&c.pool(), r#"INSERT INTO media (id, title, type, "libraryId", monitored) VALUES (60, 'Alpha', 'album', 1, true)"#).await;
    q(
        &c.pool(),
        r#"INSERT INTO editions (id, "mediaId", family) VALUES (60, 60, 'audio')"#,
    )
    .await;
    q(&c.pool(), r#"INSERT INTO items (id, "mediaId", "editionId", title, monitored) VALUES (601, 60, 60, 'a', true), (602, 60, 60, 'b', false)"#).await;
    q(&c.pool(), r#"INSERT INTO track_details ("itemId", "mediaId", position) VALUES (601, 60, 1), (602, 60, 2)"#).await;
    q(
        &c.pool(),
        r#"INSERT INTO media_external_ids ("mediaId", kind, provider, value)
             VALUES (60, 'album', 'musicbrainz', 'a0000000-0000-4000-8000-0000000000aa')"#,
    )
    .await;
    q(&c.pool(), r#"INSERT INTO requests ("userId", kind, "mediaType", provider, "externalId", title, status, "mediaId", wants)
             SELECT id, 'add', 'album', 'musicbrainz', 'a0000000-0000-4000-8000-0000000000bb', 'Alpha', 'approved', 60,
                    '[{"family": "audio"}]'::jsonb
               FROM users LIMIT 1"#).await;
    let res = c
        .app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/requests")
                .header("x-fliks-kinds", "album")
                .header("authorization", format!("Bearer {}", c.admin))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let s = res.status().as_u16();
    let list: Value = serde_json::from_slice(
        &axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(s, 200, "{list}");
    let m = &list["data"][0]["media"];
    assert_eq!(
        (&m["id"], &m["monitoring"]),
        (&json!(60), &json!("partial")),
        "{list}"
    );
}
