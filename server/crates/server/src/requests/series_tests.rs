//! Series requests (`docs/spec/requests.md` rules 57-63) through the real routers over fake providers.
use super::services;
use crate::auth::testing as session;
use crate::sync::MutexExt;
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
use std::time::{Duration, Instant};
use tower::ServiceExt;

const SERIES: &str = "fliks.sample:series";
const WORK: &str = "fliks.sample:work";

struct Ctx {
    app: Router,
    st: AppState,
    pool: PgPool,
    admin: String,
    member: String,
    adder: String,
    other: String,
}

fn fakes() -> Vec<Fake> {
    fakes_with(|_| {})
}

fn fakes_with(tweak: impl FnOnce(&mut Fake)) -> Vec<Fake> {
    let (mut f, _, _) = sample();
    tweak(&mut f);
    let volumes = |n: usize| -> Value {
        (1..=n)
            .map(|i| json!({"externalId": i.to_string(), "position": i.to_string()}))
            .collect()
    };
    f.listings.insert("9".into(), volumes(4));
    f.listings.insert("8".into(), volumes(205));
    for n in 2..=4 {
        f.works.insert(
            n.to_string(),
            json!({"title": format!("Vol {n}"), "authors": [{"name": "Una Roe"}],
                   "series": [{"name": "Cycle", "position": n.to_string(), "id": "9", "namespace": SERIES}]}),
        );
    }
    let f = f.find(Namespace::ISBN, ISBN, "1");
    let mut ol = anchor().find(Namespace::ISBN, ISBN, "OL9W");
    ol.works
        .insert("OL9W".into(), json!({"title": "Iso", "isbn13": [ISBN]}));
    ol.works
        .insert("OL8W".into(), json!({"title": "Edition only"}));
    ol.children.insert(
        "OL8W".into(),
        vec![json!({"externalId": "OL8M", "title": "Edition only", "isbn13": [ISBN]})],
    );
    vec![ol, f]
}

async fn ctx(pool: PgPool) -> Ctx {
    ctx_with(pool, fakes()).await
}

async fn ctx_with(pool: PgPool, fakes: Vec<Fake>) -> Ctx {
    crate::db::migrate(&pool).await.unwrap();
    let st = state(&pool, fakes);
    crate::tasks::spawn(&st);
    declare(&st).await;
    sqlx::raw_sql(
        r#"
        INSERT INTO roles (id, name, permissions, "isDefault") VALUES
          (1, 'M', '["media.read","requests.create"]', false),
          (2, 'A', '["media.read","media.create","requests.create"]', false);
        INSERT INTO users (id, username, "isAdmin", "roleId") VALUES
          (1, 'admin', true, NULL), (2, 'member', false, 1), (3, 'adder', false, 2), (4, 'other', false, 2);
        INSERT INTO libraries (id, name, "mediaTypes") VALUES (1, 'Books', '["book"]'), (2, 'Hidden', '["book"]');
        INSERT INTO library_folders ("libraryId", path) VALUES (1, '/b/one'), (2, '/b/two');
        INSERT INTO quality_profiles (id, name, family, cutoff, items)
          VALUES (1, 'Text', 'text', 1, '[]'), (2, 'Audio', 'audio', 1, '[]')
          ON CONFLICT (id) DO UPDATE SET name = EXCLUDED.name, family = EXCLUDED.family, cutoff = EXCLUDED.cutoff, items = EXCLUDED.items;
        INSERT INTO library_user_access ("libraryId", "userId") VALUES (1, 2), (1, 3), (1, 4);
        "#,
    )
    .execute(&pool)
    .await
    .unwrap();
    Ctx {
        admin: session::token(&st, 1, "admin").await,
        member: session::token(&st, 2, "member").await,
        adder: session::token(&st, 3, "adder").await,
        other: session::token(&st, 4, "other").await,
        app: crate::metadata::router()
            .merge(media::router())
            .merge(super::router())
            .with_state(st.clone()),
        pool,
        st,
    }
}

impl Ctx {
    async fn call(&self, tok: &str, method: &str, uri: &str, body: Value) -> (u16, Value) {
        let rx = self.st.hub.subscribe_domain();
        let req = Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json")
            .header("x-fliks-kinds", "movie,series,book,comic,album")
            .header("authorization", format!("Bearer {tok}"))
            .body(Body::from(body.to_string()))
            .unwrap();
        let res = self.app.clone().oneshot(req).await.unwrap();
        let status = res.status().as_u16();
        let b = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        let body = serde_json::from_slice(&b).unwrap_or_default();
        if status == 201 && uri.ends_with("/approve") {
            return (status, super::tests::approved(&self.st, rx, &body).await);
        }
        (status, body)
    }

    async fn series(
        &self,
        tok: &str,
        series: &str,
        volumes: &[&str],
        follow: bool,
    ) -> (u16, Value) {
        self.series_titled(tok, "Cycle", series, volumes, follow)
            .await
    }

    /// `SENT` is shared by the parallel tests: a test that counts notifications uses a title of its own.
    async fn series_titled(
        &self,
        tok: &str,
        title: &str,
        series: &str,
        volumes: &[&str],
        follow: bool,
    ) -> (u16, Value) {
        let body = json!({"mediaType": "book", "provider": SERIES, "externalId": series, "title": title,
            "volumes": volumes, "wants": [{"family": "text", "qualityProfileId": 1}],
            "libraryId": 1, "monitorNewSeasons": follow});
        self.call(tok, "POST", "/api/requests", body).await
    }

    async fn single(&self, tok: &str, work: &str) -> (u16, Value) {
        let body = json!({"mediaType": "book", "provider": WORK, "externalId": work, "title": work,
            "wants": [{"family": "text", "qualityProfileId": 1}], "libraryId": 1});
        self.call(tok, "POST", "/api/requests", body).await
    }

    /// Waits for the background import of a parent to give every open child its media.
    async fn imported(&self, parent: i64) {
        for _ in 0..100 {
            let open: i64 = sqlx::query_scalar(
                r#"SELECT count(*) FROM requests WHERE "parentId" = $1 AND status = 'approved' AND "mediaId" IS NULL"#,
            )
            .bind(parent)
            .fetch_one(&self.pool)
            .await
            .unwrap();
            if open == 0 {
                return self.idle(parent).await;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("the volumes of #{parent} were not imported");
    }

    /// Waits for the parent's volume imports to leave the task queue.
    async fn idle(&self, parent: i64) {
        for _ in 0..500 {
            let active: bool = sqlx::query_scalar(
                r#"SELECT EXISTS (SELECT 1 FROM tasks WHERE kind = 'VolumeImport'
                   AND payload->>'parentId' = $1 AND state IN ('queued', 'running', 'paused'))"#,
            )
            .bind(parent.to_string())
            .fetch_one(&self.pool)
            .await
            .unwrap();
            if !active {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the volume imports of #{parent} never ended");
    }

    async fn children(
        &self,
        parent: i64,
    ) -> Vec<(i32, String, String, Option<i32>, Option<String>)> {
        sqlx::query_as(
            r#"SELECT id, "externalId", status::text, "mediaId", "declinedReason" FROM requests
               WHERE "parentId" = $1 ORDER BY id"#,
        )
        .bind(parent)
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    async fn status(&self, id: i64) -> String {
        sqlx::query_scalar("SELECT status::text FROM requests WHERE id = $1")
            .bind(id)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }
}

fn id(v: &Value) -> i64 {
    v["id"].as_i64().unwrap()
}

#[sqlx::test(migrations = false)]
async fn the_series_of_a_book_is_read_from_its_record_and_from_its_isbns(pool: PgPool) {
    let c = ctx(pool).await;
    let want = json!({"series": {"namespace": SERIES, "id": "9", "name": "Cycle"}});
    let (s, v) = c
        .call(
            &c.member,
            "GET",
            &format!("/api/metadata/{WORK}/book/1/series"),
            Value::Null,
        )
        .await;
    assert_eq!((s, &v), (200, &want), "{v}");
    let (s, v) = c
        .call(
            &c.member,
            "GET",
            "/api/metadata/openlibrary/book/OL9W/series",
            Value::Null,
        )
        .await;
    assert_eq!((s, &v), (200, &want), "{v}");
    let (s, v) = c
        .call(
            &c.member,
            "GET",
            "/api/metadata/openlibrary/book/OL8W/series",
            Value::Null,
        )
        .await;
    assert_eq!((s, &v), (200, &want), "an ISBN of an edition: {v}");
    let (s, v) = c
        .call(
            &c.member,
            "GET",
            "/api/metadata/openlibrary/book/OL1W/series",
            Value::Null,
        )
        .await;
    assert_eq!((s, &v["series"]), (200, &Value::Null), "{v}");
    let (s, _) = c
        .call(
            &c.member,
            "GET",
            &format!("/api/metadata/{SERIES}/book/9/series"),
            Value::Null,
        )
        .await;
    assert_eq!(s, 400);
}

#[sqlx::test(migrations = false)]
async fn a_plugin_work_is_requested_as_a_book_and_a_series_id_is_not_a_work(pool: PgPool) {
    let c = ctx(pool).await;
    let (s, r) = c.single(&c.admin, "2").await;
    assert_eq!((s, r["status"].as_str()), (201, Some("approved")), "{r}");
    let media: i32 = sqlx::query_scalar(
        "SELECT \"mediaId\" FROM media_external_ids WHERE provider = $1 AND value = '2'",
    )
    .bind(WORK)
    .fetch_one(&c.pool)
    .await
    .unwrap();
    let editions: i64 = sqlx::query_scalar("SELECT count(*) FROM editions WHERE \"mediaId\" = $1")
        .bind(media)
        .fetch_one(&c.pool)
        .await
        .unwrap();
    assert_eq!(editions, 1);
    let body = json!({"mediaType": "book", "provider": SERIES, "externalId": "9", "title": "t",
        "wants": [{"family": "text", "qualityProfileId": 1}]});
    let (s, r) = c.call(&c.admin, "POST", "/api/requests", body).await;
    assert_eq!(s, 400);
    assert!(r.to_string().contains("errors.series_id_not_a_work"), "{r}");
}

#[sqlx::test(migrations = false)]
async fn an_adder_adds_a_series_and_its_volumes_fill_in(pool: PgPool) {
    let c = ctx(pool).await;
    let (s, r) = c.series(&c.adder, "9", &["1", "2"], true).await;
    assert_eq!((s, r["status"].as_str()), (201, Some("approved")), "{r}");
    assert_eq!(r["volumes"].as_array().map(Vec::len), Some(2));
    assert_eq!(r["skipped"], json!([]));
    let collection = r["collectionId"].as_i64().expect("the page opens at once");
    c.imported(id(&r)).await;
    let kids = c.children(id(&r)).await;
    assert!(kids.iter().all(|k| k.3.is_some()), "{kids:?}");
    let entries: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM collection_entries WHERE "collectionId" = $1 AND "itemId" IS NULL"#,
    )
    .bind(collection)
    .fetch_one(&c.pool)
    .await
    .unwrap();
    assert_eq!(entries, 2);
    let watch: i64 =
        sqlx::query_scalar(r#"SELECT count(*) FROM series_watches WHERE "userId" = 3"#)
            .fetch_one(&c.pool)
            .await
            .unwrap();
    assert_eq!(watch, 1);
    let (_, list) = c.call(&c.adder, "GET", "/api/requests", Value::Null).await;
    assert_eq!(list["total"], 1, "children never show in the list: {list}");
    let (s, one) = c
        .call(
            &c.adder,
            "GET",
            &format!("/api/requests/{}", kids[0].0),
            Value::Null,
        )
        .await;
    assert_eq!((s, &one["parentId"]), (200, &json!(id(&r))), "{one}");
}

#[sqlx::test(migrations = false)]
async fn a_series_request_checks_its_volumes_and_its_caller(pool: PgPool) {
    let c = ctx(pool).await;
    assert_eq!(c.series(&c.adder, "9", &[], false).await.0, 400);
    assert_eq!(c.series(&c.adder, "9", &["77"], false).await.0, 400);
    let many: Vec<String> = (1..=201).map(|n| n.to_string()).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    assert_eq!(c.series(&c.adder, "8", &many, false).await.0, 400);
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM requests")
        .fetch_one(&c.pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
}

#[sqlx::test(migrations = false)]
async fn adding_a_series_again_grows_the_live_parent(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, first) = c.series(&c.adder, "9", &["1"], false).await;
    let parent = id(&first);
    c.imported(parent).await;
    for (status, volume) in [("approved", "2"), ("processing", "3"), ("available", "4")] {
        sqlx::query("UPDATE requests SET status = $2::requests_status_enum WHERE id = $1")
            .bind(parent as i32)
            .bind(status)
            .execute(&c.pool)
            .await
            .unwrap();
        let (s, r) = c.series(&c.adder, "9", &[volume], false).await;
        assert_eq!((s, id(&r)), (201, parent), "{status}: {r}");
        c.imported(parent).await;
    }
    assert_eq!(c.children(parent).await.len(), 4);
    let parents: i64 =
        sqlx::query_scalar(r#"SELECT count(*) FROM requests WHERE "parentId" IS NULL"#)
            .fetch_one(&c.pool)
            .await
            .unwrap();
    assert_eq!(parents, 1);
}

#[sqlx::test(migrations = false)]
async fn a_volume_already_requested_is_left_out_and_a_held_one_is_linked_or_declined(pool: PgPool) {
    let c = ctx(pool).await;
    assert_eq!(c.single(&c.admin, "1").await.0, 201);
    let (s, r) = c.series(&c.adder, "9", &["1", "2", "3"], false).await;
    assert_eq!(s, 201, "{r}");
    assert_eq!(
        r["skipped"],
        json!([{"externalId": "1", "reason": "requested"}])
    );
    let (s, _) = c.series(&c.other, "9", &["1"], false).await;
    assert_eq!(s, 409, "every volume left out");
    c.imported(id(&r)).await;

    // volume 4 is held in a library the caller cannot read, volume 3 gains the wants it lacks
    let hidden: i32 = sqlx::query_scalar(
        r#"INSERT INTO media (title, type, "libraryId", monitored) VALUES ('H', 'book', 2, true) RETURNING id"#,
    )
    .fetch_one(&c.pool)
    .await
    .unwrap();
    sqlx::query(r#"INSERT INTO media_external_ids ("mediaId", kind, provider, value) VALUES ($1, 'book', $2, '4')"#)
        .bind(hidden)
        .bind(WORK)
        .execute(&c.pool)
        .await
        .unwrap();
    let (_, more) = c.series(&c.adder, "9", &["4"], false).await;
    c.imported(id(&more)).await;
    let kids = c.children(id(&r)).await;
    let four = kids.iter().find(|k| k.1 == "4").unwrap();
    assert_eq!(
        (four.2.as_str(), four.4.as_deref()),
        ("declined", Some("errors.book_held_elsewhere")),
        "{kids:?}"
    );
}

#[sqlx::test(migrations = false)]
async fn a_held_volume_gets_the_wants_it_lacks(pool: PgPool) {
    let c = ctx(pool).await;
    let held: i32 = sqlx::query_scalar(
        r#"INSERT INTO media (title, type, "libraryId", monitored) VALUES ('Held', 'book', 1, true) RETURNING id"#,
    )
    .fetch_one(&c.pool)
    .await
    .unwrap();
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        r#"INSERT INTO media_external_ids ("mediaId", kind, provider, value) VALUES ({held}, 'book', '{WORK}', '2');
           INSERT INTO wants ("mediaId", family, language, "qualityProfileId") VALUES ({held}, 'audio', NULL, 2);"#
    )))
    .execute(&c.pool)
    .await
    .unwrap();
    let (s, r) = c.series(&c.adder, "9", &["2"], false).await;
    assert_eq!(s, 201, "{r}");
    c.imported(id(&r)).await;
    let kids = c.children(id(&r)).await;
    assert_eq!(kids[0].3, Some(held));
    let families: Vec<String> =
        sqlx::query_scalar(r#"SELECT family FROM wants WHERE "mediaId" = $1 ORDER BY family"#)
            .bind(held)
            .fetch_all(&c.pool)
            .await
            .unwrap();
    assert_eq!(families, ["audio", "text"]);
}

#[sqlx::test(migrations = false)]
async fn an_existing_watch_is_left_alone(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, r) = c.series(&c.adder, "9", &["1"], false).await;
    c.imported(id(&r)).await;
    let collection = r["collectionId"].as_i64().unwrap();
    sqlx::query(r#"INSERT INTO series_watches ("userId", "collectionId", "libraryId", wants) VALUES (3, $1, 1, '[{"family":"audio"}]')"#)
        .bind(collection as i32)
        .execute(&c.pool)
        .await
        .unwrap();
    let (_, r2) = c.series(&c.adder, "9", &["2"], true).await;
    c.imported(id(&r2)).await;
    let wants: Value = sqlx::query_scalar(r#"SELECT wants FROM series_watches WHERE "userId" = 3"#)
        .fetch_one(&c.pool)
        .await
        .unwrap();
    assert_eq!(wants, json!([{"family": "audio"}]));
}

#[sqlx::test(migrations = false)]
async fn the_parent_follows_its_children_and_they_refuse_every_action(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, r) = c.series(&c.adder, "9", &["1", "2"], false).await;
    let parent = id(&r);
    c.imported(parent).await;
    let kids = c.children(parent).await;
    let set = |status: &'static str, ids: Vec<i32>| {
        let pool = c.pool.clone();
        async move {
            sqlx::query("UPDATE requests SET status = $1::requests_status_enum WHERE id = ANY($2)")
                .bind(status)
                .bind(ids)
                .execute(&pool)
                .await
                .unwrap();
        }
    };
    set("processing", vec![kids[0].0]).await;
    services::announce(&c.st, &[kids[0].0]).await;
    assert_eq!(c.status(parent).await, "processing");
    set("available", vec![kids[0].0, kids[1].0]).await;
    services::announce(&c.st, &[kids[0].0]).await;
    assert_eq!(c.status(parent).await, "available");
    set("declined", vec![kids[1].0]).await;
    services::announce(&c.st, &[kids[1].0]).await;
    assert_eq!(
        c.status(parent).await,
        "available",
        "a declined child is left out"
    );
    set("declined", vec![kids[0].0]).await;
    services::announce(&c.st, &[kids[0].0]).await;
    assert_eq!(c.status(parent).await, "declined");

    for (method, suffix) in [
        ("POST", "/approve"),
        ("POST", "/decline"),
        ("POST", "/watch"),
        ("DELETE", ""),
        ("PATCH", ""),
    ] {
        let uri = format!("/api/requests/{}{suffix}", kids[0].0);
        let (s, r) = c.call(&c.admin, method, &uri, json!({})).await;
        assert_eq!(s, 409, "{method} {uri}: {r}");
        assert!(
            r.to_string().contains("errors.request_acts_on_series"),
            "{r}"
        );
    }
    let (s, _) = c
        .call(
            &c.admin,
            "POST",
            &format!("/api/requests/{}/comments", kids[0].0),
            json!({"message": "x"}),
        )
        .await;
    assert_eq!(s, 409);
}

#[sqlx::test(migrations = false)]
async fn reconcile_resumes_the_children_a_restart_left_open(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, r) = c.series(&c.adder, "9", &["1", "2"], false).await;
    let parent = id(&r);
    c.imported(parent).await;
    sqlx::query(r#"UPDATE requests SET "mediaId" = NULL WHERE "parentId" = $1"#)
        .bind(parent as i32)
        .execute(&c.pool)
        .await
        .unwrap();
    super::Lifecycle::of(&c.st).reconcile().await;
    c.imported(parent).await;
    assert!(c.children(parent).await.iter().all(|k| k.3.is_some()));
}

#[sqlx::test(migrations = false)]
async fn a_volume_that_keeps_failing_is_declined_after_three_attempts_and_never_retried(
    pool: PgPool,
) {
    let c = ctx(pool).await;
    sqlx::query(
        r#"INSERT INTO libraries (id, name, "mediaTypes") VALUES (3, 'Films', '["movie"]')"#,
    )
    .execute(&c.pool)
    .await
    .unwrap();
    let (_, r) = c.series(&c.member, "9", &["1", "2"], false).await;
    let parent = id(&r);
    sqlx::query(r#"UPDATE requests SET "libraryId" = 3 WHERE "parentId" = $1"#)
        .bind(parent as i32)
        .execute(&c.pool)
        .await
        .unwrap();
    approve(&c, parent).await;
    // The kind waits 60 s and 300 s between attempts: bring them forward.
    for _ in 0..200 {
        sqlx::query(
            r#"UPDATE tasks SET "notBefore" = now() WHERE kind = 'VolumeImport' AND state = 'queued'"#,
        )
        .execute(&c.pool)
        .await
        .unwrap();
        c.st.tasks.wake();
        tokio::time::sleep(Duration::from_millis(100)).await;
        if c.children(parent).await.iter().all(|k| k.2 == "declined") {
            break;
        }
    }
    c.idle(parent).await;
    let kids = c.children(parent).await;
    assert!(
        kids.iter().all(|k| k.3.is_none()
            && (k.2.as_str(), k.4.as_deref()) == ("declined", Some("errors.volume_import_failed"))),
        "{kids:?}"
    );
    super::series::resume_all(&c.st).await;
    c.idle(parent).await;
    assert!(
        c.children(parent).await.iter().all(|k| k.2 == "declined"),
        "a declined child is not retried"
    );
}

#[sqlx::test(migrations = false)]
async fn a_single_request_and_a_series_request_race_for_one_volume(pool: PgPool) {
    let c = ctx(pool).await;
    let (a, b) = tokio::join!(
        c.single(&c.admin, "1"),
        c.series(&c.adder, "9", &["1"], false)
    );
    let wins = [a.0, b.0].iter().filter(|s| **s == 201).count();
    assert_eq!(wins, 1, "{a:?} {b:?}");
    let live: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM requests WHERE "externalId" = '1' AND provider = $1"#,
    )
    .bind(WORK)
    .fetch_one(&c.pool)
    .await
    .unwrap();
    assert_eq!(live, 1);
}

#[sqlx::test(migrations = false)]
async fn two_hundred_volumes_are_answered_fast(pool: PgPool) {
    let c = ctx(pool).await;
    let all: Vec<String> = (1..=200).map(|n| n.to_string()).collect();
    let all: Vec<&str> = all.iter().map(String::as_str).collect();
    let started = Instant::now();
    let (s, r) = c.series(&c.adder, "8", &all, false).await;
    assert_eq!(s, 201, "{r}");
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(r["volumes"].as_array().map(Vec::len), Some(200));
}

/// Waits for the drainer to merge the books of one work into one.
async fn books_settle(c: &Ctx) -> i64 {
    let mut n = 0;
    for _ in 0..100 {
        n = sqlx::query_scalar("SELECT count(*) FROM media WHERE type = 'book'")
            .fetch_one(&c.pool)
            .await
            .unwrap();
        if n == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    n
}

async fn approve(c: &Ctx, parent: i64) -> (u16, Value) {
    c.call(
        &c.admin,
        "POST",
        &format!("/api/requests/{parent}/approve"),
        json!({}),
    )
    .await
}

#[sqlx::test(migrations = false)]
async fn a_member_series_request_waits_for_approval_and_counts_one_quota_unit(pool: PgPool) {
    let c = ctx(pool).await;
    sqlx::query(r#"INSERT INTO user_quotas ("userId", kind, "limit") VALUES (2, 'book', 1)"#)
        .execute(&c.pool)
        .await
        .unwrap();
    let (s, r) = c.series(&c.member, "9", &["1", "2", "3"], true).await;
    assert_eq!((s, r["status"].as_str()), (201, Some("pending")), "{r}");
    assert_eq!(r["collectionId"], Value::Null);
    let kids = c.children(id(&r)).await;
    assert!(
        kids.len() == 3 && kids.iter().all(|k| k.2 == "pending"),
        "{kids:?}"
    );
    // a pending parent absorbs new volumes and the quota is spent once
    let (s, more) = c.series(&c.member, "9", &["4"], true).await;
    assert_eq!((s, id(&more)), (201, id(&r)), "{more}");
    assert_eq!(c.children(id(&r)).await.len(), 4);
    let ol = json!({"mediaType": "book", "provider": "openlibrary", "externalId": "OL1W", "title": "Alpha",
        "wants": [{"family": "text", "qualityProfileId": 1}], "libraryId": 1});
    assert_eq!(
        c.call(&c.member, "POST", "/api/requests", ol).await.0,
        403,
        "quota is spent"
    );
    let watches: i64 = sqlx::query_scalar("SELECT count(*) FROM series_watches")
        .fetch_one(&c.pool)
        .await
        .unwrap();
    assert_eq!(watches, 0, "no follow before the approval");
}

#[sqlx::test(migrations = false)]
async fn the_guard_bridges_keys_through_the_holder(pool: PgPool) {
    let c = ctx(pool).await;
    let held: i32 = sqlx::query_scalar(
        r#"INSERT INTO media (title, type, "libraryId", monitored) VALUES ('Held', 'book', 1, true) RETURNING id"#,
    )
    .fetch_one(&c.pool)
    .await
    .unwrap();
    sqlx::query(r#"INSERT INTO media_external_ids ("mediaId", kind, provider, value) VALUES ($1, 'book', $2, '2')"#)
        .bind(held)
        .bind(WORK)
        .execute(&c.pool)
        .await
        .unwrap();
    sqlx::query(
        r#"INSERT INTO requests ("userId", "mediaType", kind, provider, "externalId", title, status, "mediaId", wants)
           VALUES (4, 'book', 'add', 'openlibrary', 'OL5W', 'Other key', 'approved', $1,
                   '[{"family":"text","qualityProfileId":1}]')"#,
    )
    .bind(held)
    .execute(&c.pool)
    .await
    .unwrap();
    let (s, r) = c.series(&c.member, "9", &["2", "3"], false).await;
    assert_eq!(s, 201, "{r}");
    assert_eq!(
        r["skipped"],
        json!([{"externalId": "2", "reason": "requested"}])
    );
    let (s, _) = c.series(&c.other, "9", &["3"], false).await;
    assert_eq!(s, 409, "a pending child of another user holds its key");
}

#[sqlx::test(migrations = false)]
async fn a_series_approval_that_fails_gives_the_parent_and_its_volumes_back(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, r) = c.series(&c.member, "9", &["1", "2"], true).await;
    let parent = id(&r);
    sqlx::query("ALTER TABLE collections ADD CONSTRAINT closed CHECK (false) NOT VALID")
        .execute(&c.pool)
        .await
        .unwrap();
    let (s, a) = approve(&c, parent).await;
    assert_eq!((s, a["status"].as_str()), (201, Some("pending")), "{a}");
    let kids = c.children(parent).await;
    assert!(kids.iter().all(|k| k.2 == "pending"), "{kids:?}");
    sqlx::query("ALTER TABLE collections DROP CONSTRAINT closed")
        .execute(&c.pool)
        .await
        .unwrap();
    let (s, a) = approve(&c, parent).await;
    assert_eq!((s, a["status"].as_str()), (201, Some("approved")), "{a}");
}

#[sqlx::test(migrations = false)]
async fn a_restart_before_a_series_import_starts_gives_the_parent_and_its_volumes_back(
    pool: PgPool,
) {
    let c = ctx(pool).await;
    let (_, r) = c.series(&c.member, "9", &["1", "2"], true).await;
    let parent = id(&r);
    // the approval waits for its turn, as behind another import, then the server goes
    let turn = c.st.ingest.imports.lock(plugin()).await;
    let manager = crate::http::auth::Authed::load(&c.pool, 1)
        .await
        .unwrap()
        .unwrap();
    super::flow::approve(&c.st, &manager, parent as i32, Default::default())
        .await
        .unwrap();
    assert!(
        c.children(parent).await.iter().all(|k| k.2 == "approved"),
        "the volumes are claimed with their parent"
    );
    super::series::resume_all(&c.st).await;
    super::Lifecycle::of(&c.st).give_back_orphans(0).await;
    assert_eq!(c.status(parent).await, "pending");
    let kids = c.children(parent).await;
    assert!(
        kids.iter().all(|k| k.2 == "pending" && k.3.is_none()),
        "{kids:?}"
    );
    drop(turn);
    drop(c.st.ingest.imports.lock(plugin()).await);
    assert_eq!(
        c.status(parent).await,
        "pending",
        "the late turn does nothing"
    );
    let (s, a) = approve(&c, parent).await;
    assert_eq!((s, a["status"].as_str()), (201, Some("approved")), "{a}");
    c.imported(parent).await;
    super::Lifecycle::of(&c.st).give_back_orphans(0).await;
    assert_ne!(
        c.status(parent).await,
        "pending",
        "a started import is resumed"
    );
    let follows: i64 = sqlx::query_scalar("SELECT count(*) FROM series_watches")
        .fetch_one(&c.pool)
        .await
        .unwrap();
    assert_eq!(follows, 1);
}

#[sqlx::test(migrations = false)]
async fn approving_a_member_series_creates_the_books_and_the_follow(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, r) = c.series(&c.member, "9", &["1", "2"], true).await;
    let parent = id(&r);
    let (s, a) = approve(&c, parent).await;
    assert_eq!((s, a["status"].as_str()), (201, Some("approved")), "{a}");
    assert!(a["collectionId"].is_i64(), "{a}");
    c.imported(parent).await;
    let kids = c.children(parent).await;
    assert!(
        kids.iter().all(|k| k.2 == "approved" && k.3.is_some()),
        "{kids:?}"
    );
    let tied: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM series_watches WHERE "userId" = 2 AND "requestId" = $1"#,
    )
    .bind(parent as i32)
    .fetch_one(&c.pool)
    .await
    .unwrap();
    assert_eq!(tied, 1);
    let (_, row) = c
        .call(
            &c.member,
            "GET",
            &format!("/api/requests/{parent}"),
            Value::Null,
        )
        .await;
    assert_eq!(row["follow"], json!({"inactive": false}), "{row}");

    // each volume page shows its request: title state and journal read the child
    let uri = format!("/api/requests/title-state?mediaType=book&provider={WORK}&externalId=1");
    let (s, ts) = c.call(&c.member, "GET", &uri, Value::Null).await;
    assert_eq!((s, &ts["requestId"]), (200, &json!(parent)), "{ts}");
    let media = kids[0].3.unwrap();
    let who = crate::acquisition::journal::Viewer {
        grabber: false,
        sees_names: true,
        user: 1,
    };
    let lines = super::timeline(&c.pool, media, &who).await.unwrap();
    assert!(
        lines.iter().any(|l| l.kind == "requested"),
        "{}",
        lines.len()
    );

    // available keeps the follow active; a declined parent leaves it inert and listed so
    for k in &kids {
        sqlx::query("UPDATE requests SET status = 'available' WHERE id = $1")
            .bind(k.0)
            .execute(&c.pool)
            .await
            .unwrap();
    }
    services::announce(&c.st, &[kids[0].0]).await;
    let (_, row) = c
        .call(
            &c.member,
            "GET",
            &format!("/api/requests/{parent}"),
            Value::Null,
        )
        .await;
    assert_eq!(
        (row["status"].as_str(), &row["follow"]),
        (Some("available"), &json!({"inactive": false}))
    );
    for k in &kids {
        sqlx::query("UPDATE requests SET status = 'declined' WHERE id = $1")
            .bind(k.0)
            .execute(&c.pool)
            .await
            .unwrap();
    }
    services::announce(&c.st, &[kids[0].0]).await;
    let (_, row) = c
        .call(
            &c.member,
            "GET",
            &format!("/api/requests/{parent}"),
            Value::Null,
        )
        .await;
    assert_eq!(
        (row["status"].as_str(), &row["follow"]),
        (Some("declined"), &json!({"inactive": true}))
    );

    // deleting the row removes the follow
    let (s, _) = c
        .call(
            &c.admin,
            "DELETE",
            &format!("/api/requests/{parent}"),
            Value::Null,
        )
        .await;
    assert_eq!(s, 200);
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM series_watches")
        .fetch_one(&c.pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
}

#[sqlx::test(migrations = false)]
async fn declining_a_member_series_declines_its_volumes(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, r) = c.series(&c.member, "9", &["1", "2"], true).await;
    let (s, _) = c
        .call(
            &c.admin,
            "POST",
            &format!("/api/requests/{}/decline", id(&r)),
            json!({"reason": "no"}),
        )
        .await;
    assert_eq!(s, 201);
    let kids = c.children(id(&r)).await;
    assert!(
        kids.iter()
            .all(|k| k.2 == "declined" && k.4.as_deref() == Some("no")),
        "{kids:?}"
    );
}

#[sqlx::test(migrations = false)]
async fn two_pending_keys_of_one_work_end_on_one_book(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, series) = c.series(&c.member, "9", &["1"], false).await;
    let body = json!({"mediaType": "book", "provider": "openlibrary", "externalId": "OL9W", "title": "Iso",
        "wants": [{"family": "text", "qualityProfileId": 1}], "libraryId": 1});
    let (s, single) = c.call(&c.member, "POST", "/api/requests", body).await;
    assert_eq!(
        (s, single["status"].as_str()),
        (201, Some("pending")),
        "{single}"
    );
    assert_eq!(approve(&c, id(&series)).await.0, 201);
    c.imported(id(&series)).await;
    assert_eq!(approve(&c, id(&single)).await.0, 201);
    let books = books_settle(&c).await;
    assert_eq!(books, 1);
}

#[sqlx::test(migrations = false)]
async fn a_book_rule_approves_a_series_only_up_to_its_volume_cap(pool: PgPool) {
    let c = ctx(pool).await;
    sqlx::query(r#"INSERT INTO auto_approval_rules (name, enabled, criteria) VALUES ('any', true, '{"mediaType":"book"}')"#)
        .execute(&c.pool)
        .await
        .unwrap();
    let (_, r) = c.series(&c.member, "9", &["1"], false).await;
    assert_eq!(
        r["status"], "pending",
        "a rule without maxSeasons never approves a series"
    );
    sqlx::query("DELETE FROM requests")
        .execute(&c.pool)
        .await
        .unwrap();
    sqlx::query(
        r#"UPDATE auto_approval_rules SET criteria = '{"mediaType":"book","maxSeasons":2}'"#,
    )
    .execute(&c.pool)
    .await
    .unwrap();
    let (_, r) = c.series(&c.member, "9", &["1", "2"], false).await;
    assert_eq!(r["status"], "approved", "{r}");
    c.imported(id(&r)).await;
    let (_, grow) = c.series(&c.member, "9", &["3"], false).await;
    assert_eq!(
        grow["status"], "pending",
        "the cap counts the earlier volumes: {grow}"
    );
    assert_ne!(id(&grow), id(&r));
}

#[sqlx::test(migrations = false)]
async fn the_listing_marks_requested_volumes(pool: PgPool) {
    let c = ctx(pool).await;
    c.series(&c.member, "9", &["2"], false).await;
    let (s, l) = c
        .call(
            &c.admin,
            "GET",
            &format!("/api/metadata/{SERIES}/series/9?libraryId=1"),
            Value::Null,
        )
        .await;
    assert_eq!(s, 200, "{l}");
    let flags: Vec<(String, bool)> = l["volumes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| {
            (
                v["externalId"].as_str().unwrap().to_owned(),
                v["requested"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        flags,
        [("1", false), ("2", true), ("3", false), ("4", false)].map(|(a, b)| (a.to_owned(), b))
    );
}

#[sqlx::test(migrations = false)]
async fn a_series_request_notifies_once_for_its_parent(pool: PgPool) {
    let c = ctx(pool).await;
    let body = json!({"mediaType": "book", "provider": SERIES, "externalId": "9", "title": "Notify Saga",
        "volumes": ["1", "2"], "wants": [{"family": "text", "qualityProfileId": 1}], "libraryId": 1});
    let (_, r) = c.call(&c.member, "POST", "/api/requests", body).await;
    approve(&c, id(&r)).await;
    c.imported(id(&r)).await;
    let kids = c.children(id(&r)).await;
    for k in &kids {
        sqlx::query("UPDATE requests SET status = 'available' WHERE id = $1")
            .bind(k.0)
            .execute(&c.pool)
            .await
            .unwrap();
    }
    services::announce(&c.st, &[kids[0].0]).await;
    let sent: Vec<_> = services::SENT
        .lock_clean()
        .iter()
        .filter(|s| s.1 == "Notify Saga")
        .cloned()
        .collect();
    let of = |e: &str| sent.iter().filter(|s| s.0 == e).count();
    assert_eq!(
        (
            of("request.created"),
            of("request.approved"),
            of("request.available")
        ),
        (1, 1, 1),
        "{sent:?}"
    );
    assert!(
        sent.iter().all(|s| s.2),
        "each one pushes to the requester or the approvers: {sent:?}"
    );
}

#[sqlx::test(migrations = false)]
async fn concurrent_announces_leave_the_parent_consistent(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, r) = c.series(&c.adder, "9", &["1", "2", "3", "4"], false).await;
    c.imported(id(&r)).await;
    let kids = c.children(id(&r)).await;
    sqlx::query(r#"UPDATE requests SET status = 'available' WHERE "parentId" = $1"#)
        .bind(id(&r) as i32)
        .execute(&c.pool)
        .await
        .unwrap();
    let ids: Vec<i32> = kids.iter().map(|k| k.0).collect();
    let runs = ids
        .iter()
        .map(|i| services::announce(&c.st, std::slice::from_ref(i)));
    futures_util::future::join_all(runs).await;
    assert_eq!(c.status(id(&r)).await, "available");
}

#[sqlx::test(migrations = false)]
async fn a_grow_follows_with_the_new_request_and_reopens_an_available_parent(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, first) = c.series(&c.adder, "9", &["1"], false).await;
    let parent = id(&first);
    c.imported(parent).await;
    sqlx::query("UPDATE requests SET status = 'available' WHERE id = ANY($1)")
        .bind(vec![parent as i32, c.children(parent).await[0].0])
        .execute(&c.pool)
        .await
        .unwrap();
    let (s, r) = c.series(&c.adder, "9", &["2"], true).await;
    assert_eq!((s, id(&r)), (201, parent), "{r}");
    assert_eq!(
        c.status(parent).await,
        "approved",
        "new volumes reopen the parent"
    );
    let follows: i64 =
        sqlx::query_scalar(r#"SELECT count(*) FROM series_watches WHERE "userId" = 3"#)
            .fetch_one(&c.pool)
            .await
            .unwrap();
    assert_eq!(follows, 1, "the watch comes from the growing request");
}

#[sqlx::test(migrations = false)]
async fn a_pending_grow_notifies_once_and_a_declined_parent_is_not_grown(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, first) = c
        .series_titled(&c.member, "Grow Saga", "9", &["1"], false)
        .await;
    let parent = id(&first);
    let (_, grown) = c
        .series_titled(&c.member, "Grow Saga", "9", &["2"], true)
        .await;
    assert_eq!(id(&grown), parent);
    let created = services::SENT
        .lock_clean()
        .iter()
        .filter(|s| s.0 == "request.created" && s.1 == "Grow Saga")
        .count();
    assert_eq!(created, 1, "one notification per parent, not per chunk");
    let (s, r) = c
        .call(
            &c.admin,
            "POST",
            &format!("/api/requests/{parent}/decline"),
            json!({}),
        )
        .await;
    assert_eq!(s, 201, "{r}");
    let (_, again) = c.series(&c.member, "9", &["3"], false).await;
    assert_ne!(
        id(&again),
        parent,
        "a declined parent is never absorbed into"
    );
    let pending: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM requests WHERE "parentId" = $1 AND status = 'pending'"#,
    )
    .bind(parent as i32)
    .fetch_one(&c.pool)
    .await
    .unwrap();
    assert_eq!(pending, 0);
}

fn spec(
    family: fliks_domain::media::family::Family,
    language: &str,
) -> fliks_domain::media::wants::WantSpec {
    fliks_domain::media::wants::WantSpec {
        family,
        language: Some(language.into()),
        quality_profile_id: None,
    }
}

fn plugin() -> Namespace {
    Namespace::parse(WORK).unwrap()
}

#[sqlx::test(migrations = false)]
async fn one_work_requested_under_two_keys_ends_on_one_book_after_the_drainer(pool: PgPool) {
    let c = ctx(pool).await;
    let body = json!({"mediaType": "book", "provider": "openlibrary", "externalId": "OL9W", "title": "Iso",
        "wants": [{"family": "text", "qualityProfileId": 1}], "libraryId": 1});
    let (s, single) = c.call(&c.admin, "POST", "/api/requests", body).await;
    assert_eq!(
        (s, single["status"].as_str()),
        (201, Some("approved")),
        "{single}"
    );
    let book = single["mediaId"].as_i64().expect("approved on the spot");
    for _ in 0..100 {
        let isbn: i64 = sqlx::query_scalar(
            r#"SELECT count(*) FROM edition_external_ids WHERE "mediaId" = $1 AND provider = 'isbn'"#,
        )
        .bind(book as i32)
        .fetch_one(&c.pool)
        .await
        .unwrap();
        if isbn > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let (s, r) = c.series(&c.adder, "9", &["1"], false).await;
    assert!(s == 201 || s == 409, "{s} {r}");
    if s == 201 {
        c.imported(id(&r)).await;
    }
    let books = books_settle(&c).await;
    assert_eq!(
        books, 1,
        "the plugin key and the Open Library key name one book"
    );
}

#[sqlx::test(migrations = false)]
async fn a_lost_creation_race_adds_the_wants_to_the_book_in_the_target_library(pool: PgPool) {
    use fliks_domain::media::family::Family;
    let c = ctx(pool).await;
    let import = |w| {
        let st = c.st.clone();
        tokio::spawn(async move {
            crate::media::service::import_book_for_request(
                &st,
                (plugin(), "2"),
                &[w],
                (Some(1), None),
                (Some(3), &crate::libraries::Visibility::in_libs(vec![1])),
                fliks_domain::metadata::limiter::Priority::Interactive,
            )
            .await
            .map_err(|e| e.status())
        })
    };
    let (a, b) = (
        import(spec(Family::Text, "fr")),
        import(spec(Family::Audio, "en")),
    );
    let (a, b) = (a.await.unwrap().unwrap(), b.await.unwrap().unwrap());
    assert_eq!(a, b);
    let wants: Vec<(String, Option<String>)> = sqlx::query_as(
        r#"SELECT family, language FROM wants WHERE "mediaId" = $1 ORDER BY family"#,
    )
    .bind(a)
    .fetch_all(&c.pool)
    .await
    .unwrap();
    assert_eq!(
        wants,
        [
            ("audio".into(), Some("en".into())),
            ("text".into(), Some("fr".into()))
        ]
    );
}

#[sqlx::test(migrations = false)]
async fn a_work_held_in_another_library_is_not_taken_for_the_target_one(pool: PgPool) {
    use crate::media::service::{Creation, book_import::create_book_from, resolve_target_in};
    use fliks_domain::{media::family::Family, media::kind::MediaKind};
    let c = ctx(pool).await;
    let held: i32 = sqlx::query_scalar(
        r#"INSERT INTO media (title, type, "libraryId", monitored) VALUES ('H', 'book', 2, true) RETURNING id"#,
    )
    .fetch_one(&c.pool)
    .await
    .unwrap();
    sqlx::query(r#"INSERT INTO media_external_ids ("mediaId", kind, provider, value) VALUES ($1, 'book', $2, '3')"#)
        .bind(held)
        .bind(WORK)
        .execute(&c.pool)
        .await
        .unwrap();
    let import = |readable: &'static [i32]| {
        let st = c.st.clone();
        async move {
            crate::media::service::import_book_for_request(
                &st,
                (plugin(), "3"),
                &[spec(Family::Text, "fr")],
                (Some(1), None),
                (
                    Some(3),
                    &crate::libraries::Visibility::in_libs(readable.to_vec()),
                ),
                fliks_domain::metadata::limiter::Priority::Interactive,
            )
            .await
            .map_err(|e| e.status().as_u16())
        }
    };
    assert_eq!(
        import(&[1]).await,
        Err(403),
        "held where the caller cannot read"
    );
    assert_eq!(
        import(&[1, 2]).await,
        Ok(held),
        "held elsewhere but readable"
    );

    // a creation into library 1 does not conflict with the copy in library 2
    let target = resolve_target_in(&c.st, &[1, 2], MediaKind::Book, Some(1), None)
        .await
        .unwrap();
    let made = create_book_from(
        &c.st,
        &Creation {
            monitored: true,
            kind: MediaKind::Book,
            id: (plugin(), "3"),
            target: &target,
            profiles: (None, None),
            user: Some(3),
            links: vec![],
            seasons: None,
            follow_new_seasons: None,
            wants: None,
            prio: fliks_domain::metadata::limiter::Priority::Interactive,
        },
    )
    .await
    .unwrap();
    assert_ne!(made, held);
    let again = create_book_from(
        &c.st,
        &Creation {
            monitored: true,
            kind: MediaKind::Book,
            id: (plugin(), "3"),
            target: &target,
            profiles: (None, None),
            user: Some(3),
            links: vec![],
            seasons: None,
            follow_new_seasons: None,
            wants: None,
            prio: fliks_domain::metadata::limiter::Priority::Interactive,
        },
    )
    .await
    .map_err(|e| e.status().as_u16());
    assert_eq!(again, Err(409), "the copy in the target library holds it");
}

#[sqlx::test(migrations = false)]
async fn album_and_tv_rows_keep_their_shape_next_to_series_requests(pool: PgPool) {
    let c = ctx(pool).await;
    sqlx::raw_sql(
        r#"INSERT INTO requests ("userId", "mediaType", kind, provider, "externalId", title, status, seasons, "monitorNewSeasons")
             VALUES (2, 'series', 'add', 'tmdb', '1399', 'Show', 'pending', '[1,2]', true);
           INSERT INTO requests ("userId", "mediaType", kind, provider, "externalId", title, status, recordings, "trackCount", wants)
             VALUES (2, 'album', 'add', 'musicbrainz', '11111111-1111-1111-1111-111111111111', 'Album', 'pending', ARRAY['r1'], 9, '[{"family":"audio","qualityProfileId":2}]');"#,
    )
    .execute(&c.pool)
    .await
    .unwrap();
    let (_, mine) = c.series(&c.member, "9", &["2"], true).await;
    let (s, list) = c.call(&c.admin, "GET", "/api/requests", json!({})).await;
    assert_eq!(s, 200, "{list}");
    let rows = list["data"].as_array().expect("a list");
    let by = |t: &str| {
        rows.iter()
            .find(|r| r["title"] == t)
            .unwrap_or_else(|| panic!("{t}: {list}"))
    };
    let (tv, album) = (by("Show"), by("Album"));
    assert_eq!(tv["seasons"], json!([1, 2]));
    assert_eq!(tv["monitorNewSeasons"], json!(true));
    assert_eq!(tv["followsNewSeasons"], json!(false), "not in the library");
    for k in ["parentId", "volumes", "progress", "follow", "wants"] {
        assert!(
            tv.get(k).is_none() && album.get(k).is_none(),
            "{k} leaked: {tv} {album}"
        );
    }
    assert_eq!(album["recordings"], json!(["r1"]));
    assert_eq!(album["trackCount"], json!(9));
    assert!(album.get("monitorNewSeasons").is_none() && album.get("followsNewSeasons").is_none());
    assert!(
        rows.iter()
            .any(|r| r["id"] == mine["id"] && r["volumes"].is_array())
    );
    sqlx::raw_sql(
        r#"WITH m AS (INSERT INTO media (title, type, "libraryId", "monitorNewSeasons") VALUES ('Show', 'series', 1, true) RETURNING id)
           INSERT INTO media_external_ids ("mediaId", kind, provider, value) SELECT id, 'series', 'tmdb', '1399' FROM m"#,
    )
    .execute(&c.pool)
    .await
    .unwrap();
    let uri = format!("/api/requests/{}", tv["id"]);
    let (_, held) = c.call(&c.admin, "GET", &uri, json!({})).await;
    assert_eq!(held["followsNewSeasons"], json!(true), "{held}");
}

#[sqlx::test(migrations = false)]
async fn a_held_volume_with_a_locked_series_field_is_not_entered(pool: PgPool) {
    let c = ctx(pool).await;
    for (work, locked) in [("2", true), ("3", false)] {
        let held: i32 = sqlx::query_scalar(
            r#"INSERT INTO media (title, type, "libraryId", monitored) VALUES ($1, 'book', 1, true) RETURNING id"#,
        )
        .bind(format!("Held {work}"))
        .fetch_one(&c.pool)
        .await
        .unwrap();
        sqlx::query(r#"INSERT INTO media_external_ids ("mediaId", kind, provider, value) VALUES ($1, 'book', $2, $3)"#)
            .bind(held)
            .bind(WORK)
            .bind(work)
            .execute(&c.pool)
            .await
            .unwrap();
        if locked {
            sqlx::query(r#"INSERT INTO media_field_sources ("mediaId", field, provider, locked) VALUES ($1, 'collection', 'user', true)"#)
                .bind(held)
                .execute(&c.pool)
                .await
                .unwrap();
        }
    }
    let (s, r) = c.series(&c.adder, "9", &["2", "3"], false).await;
    assert_eq!(s, 201, "{r}");
    c.imported(id(&r)).await;
    let entered: Vec<String> = sqlx::query_scalar(
        r#"SELECT m.title FROM collection_entries e JOIN media m ON m.id = e."mediaId"
           WHERE e."itemId" IS NULL ORDER BY m.title"#,
    )
    .fetch_all(&c.pool)
    .await
    .unwrap();
    assert_eq!(entered, ["Held 3"], "the locked one keeps its own series");
}

async fn child_rows(c: &Ctx, parent: i64) -> Vec<(i32, Option<i32>, Value)> {
    sqlx::query_as(
        r#"SELECT id, "libraryId", COALESCE(wants, 'null'::jsonb) FROM requests
           WHERE "parentId" = $1 ORDER BY id"#,
    )
    .bind(parent as i32)
    .fetch_all(&c.pool)
    .await
    .unwrap()
}

#[sqlx::test(migrations = false)]
async fn the_series_plugin_is_found_whatever_the_provider_order(pool: PgPool) {
    let c = ctx(pool).await;
    sqlx::query(
        r#"INSERT INTO app_settings ("key", "value") VALUES ('metadata.provider_order.book', '["openlibrary"]')"#,
    )
    .execute(&c.pool)
    .await
    .unwrap();
    c.st.metadata.load_orders(&c.st.namespaces()).await.unwrap();
    let (s, v) = c
        .call(
            &c.member,
            "GET",
            "/api/metadata/openlibrary/book/OL9W/series",
            Value::Null,
        )
        .await;
    assert_eq!(
        (s, &v["series"]["id"]),
        (200, &json!("9")),
        "a plugin outside the saved order still lists: {v}"
    );
}

#[sqlx::test(migrations = false)]
async fn series_of_answers_503_on_an_outage_never_null(pool: PgPool) {
    let c = ctx_with(pool, fakes_with(|f| f.find_fails = Some(429))).await;
    let (s, v) = c
        .call(
            &c.member,
            "GET",
            "/api/metadata/openlibrary/book/OL9W/series",
            Value::Null,
        )
        .await;
    assert_eq!(s, 503, "{v}");
}

#[sqlx::test(migrations = false)]
async fn a_work_the_plugin_cannot_read_does_not_block_the_next_volumes(pool: PgPool) {
    let c = ctx_with(pool, fakes_with(|f| drop(f.works.remove("3")))).await;
    let (s, r) = c.series(&c.adder, "9", &["1", "2", "3", "4"], false).await;
    assert_eq!(s, 201, "a 404 work does not fail the create: {r}");
    c.imported(id(&r)).await;
    let kids = c.children(id(&r)).await;
    assert!(
        kids.len() == 4 && kids.iter().all(|k| k.3.is_some()),
        "{kids:?}"
    );
}

#[sqlx::test(migrations = false)]
async fn a_pending_series_request_counts_once_in_the_pending_badge(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, r) = c.series(&c.member, "9", &["1", "2", "3"], false).await;
    assert_eq!(c.status(id(&r)).await, "pending");
    let (s, counts) = c.call(&c.admin, "GET", "/api/counts", Value::Null).await;
    assert_eq!(
        (s, &counts["pendingRequests"]),
        (200, &json!(1)),
        "{counts}"
    );
}

#[sqlx::test(migrations = false)]
async fn editing_a_pending_series_request_edits_its_volumes(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, r) = c.series(&c.member, "9", &["1", "2"], false).await;
    let (s, p) = c
        .call(
            &c.admin,
            "PATCH",
            &format!("/api/requests/{}", id(&r)),
            json!({"libraryId": 2, "wants": [{"family": "audio", "qualityProfileId": 2}]}),
        )
        .await;
    assert_eq!(s, 200, "{p}");
    for (_, library, wants) in child_rows(&c, id(&r)).await {
        assert_eq!(library, Some(2));
        assert_eq!(wants[0]["family"], "audio", "{wants}");
    }
}

#[sqlx::test(migrations = false)]
async fn a_single_book_add_leaves_a_volume_row_behind_its_parent(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, r) = c.series(&c.member, "9", &["2"], false).await;
    let body = json!({"mediaType": "book", "provider": WORK, "externalId": "2", "title": "Vol 2",
        "wants": [{"family": "text", "qualityProfileId": 1}], "libraryId": 1});
    let (s, v) = c.call(&c.adder, "POST", "/api/requests", body).await;
    assert_eq!(s, 409, "{v}");
    let kids = c.children(id(&r)).await;
    assert_eq!(kids[0].2, "pending", "{kids:?}");
    assert_eq!(c.status(id(&r)).await, "pending");
}

#[sqlx::test(migrations = false)]
async fn a_declined_parent_is_not_recomputed_from_its_children(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, r) = c.series(&c.member, "9", &["1", "2"], false).await;
    let (s, _) = c
        .call(
            &c.admin,
            "POST",
            &format!("/api/requests/{}/decline", id(&r)),
            json!({"reason": "no"}),
        )
        .await;
    assert_eq!(s, 201);
    let kid = c.children(id(&r)).await[0].0;
    sqlx::query("UPDATE requests SET status = 'approved' WHERE id = $1")
        .bind(kid)
        .execute(&c.pool)
        .await
        .unwrap();
    super::series::settle(&c.st, &[kid]).await;
    assert_eq!(c.status(id(&r)).await, "declined");
}

#[sqlx::test(migrations = false)]
async fn the_parent_of_a_plugin_series_has_the_art_of_its_first_volume(pool: PgPool) {
    use crate::images::paths::{Size, Target, Variant};
    let c = ctx(pool).await;
    let t = Target::request(
        fliks_domain::media::kind::MediaKind::Book,
        Namespace::parse(WORK).unwrap(),
        "2",
        Variant::Poster,
    )
    .expect("a plugin namespace names an art directory");
    let file = t.file(c.st.images.root(), Size::Full);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, b"jpeg").unwrap();
    let (s, r) = c.series(&c.adder, "9", &["2"], false).await;
    assert_eq!(s, 201, "{r}");
    assert_eq!(
        crate::images::guard::unkey(r["posterUrl"].as_str().unwrap()),
        t.api_path(),
        "{r}"
    );
}

#[sqlx::test(migrations = false)]
async fn a_new_parent_takes_over_the_watch_of_a_parent_no_longer_live(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, r) = c.series(&c.member, "9", &["1"], true).await;
    approve(&c, id(&r)).await;
    c.imported(id(&r)).await;
    sqlx::query("UPDATE requests SET status = 'declined' WHERE id = $1")
        .bind(id(&r) as i32)
        .execute(&c.pool)
        .await
        .unwrap();
    let (_, again) = c.series(&c.member, "9", &["2"], true).await;
    assert_ne!(id(&again), id(&r));
    approve(&c, id(&again)).await;
    let tied: Option<i32> =
        sqlx::query_scalar(r#"SELECT "requestId" FROM series_watches WHERE "userId" = 2"#)
            .fetch_one(&c.pool)
            .await
            .unwrap();
    assert_eq!(tied, Some(id(&again) as i32));
}

#[sqlx::test(migrations = false)]
async fn a_resumed_import_does_not_bring_back_a_deleted_watch(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, r) = c.series(&c.member, "9", &["1", "2"], true).await;
    approve(&c, id(&r)).await;
    c.imported(id(&r)).await;
    sqlx::query("DELETE FROM series_watches")
        .execute(&c.pool)
        .await
        .unwrap();
    sqlx::query(r#"UPDATE requests SET "mediaId" = NULL WHERE "parentId" = $1"#)
        .bind(id(&r) as i32)
        .execute(&c.pool)
        .await
        .unwrap();
    super::series::resume(&c.st, id(&r) as i32).await.unwrap();
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM series_watches")
        .fetch_one(&c.pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
}

#[sqlx::test(migrations = false)]
async fn an_outage_of_the_series_lookup_is_not_kept(pool: PgPool) {
    let mut fk = fakes_with(|f| f.ttl = Duration::from_secs(3600));
    fk[1].find_fails = Some(503);
    let calls = fk[1].calls.clone();
    let c = ctx_with(pool, fk).await;
    for _ in 0..2 {
        let uri = "/api/metadata/openlibrary/book/OL9W/series";
        let (s, v) = c.call(&c.member, "GET", uri, Value::Null).await;
        assert_eq!(s, 503, "{v}");
    }
    let asked = calls
        .lock_clean()
        .iter()
        .filter(|w| *w == "find_by")
        .count();
    assert_eq!(asked, 2, "an outage is asked again");
}

#[sqlx::test(migrations = false)]
async fn the_series_of_an_isbn_is_asked_once_hit_or_miss(pool: PgPool) {
    let mut fk = fakes_with(|f| f.ttl = Duration::from_secs(3600));
    fk[0].works.insert(
        "OL7W".into(),
        json!({"title": "Lone", "isbn13": ["9781234567897"]}),
    );
    let calls = fk[1].calls.clone();
    let c = ctx_with(pool, fk).await;
    let asked = || {
        calls
            .lock_clean()
            .iter()
            .filter(|w| *w == "find_by")
            .count()
    };
    for work in ["OL9W", "OL9W", "OL7W", "OL7W"] {
        let uri = format!("/api/metadata/openlibrary/book/{work}/series");
        let (s, v) = c.call(&c.member, "GET", &uri, Value::Null).await;
        assert_eq!(s, 200, "{v}");
    }
    assert_eq!(asked(), 2, "one call per ISBN, the miss kept as the hit");
}

#[sqlx::test(migrations = false)]
async fn a_work_record_without_a_title_still_becomes_the_volume(pool: PgPool) {
    let c = ctx_with(
        pool,
        fakes_with(|f| {
            drop(
                f.works
                    .insert("3".into(), json!({"authors": [{"name": "Una Roe"}]})),
            )
        }),
    )
    .await;
    let (s, r) = c.series(&c.adder, "9", &["1", "2", "3", "4"], false).await;
    assert_eq!(s, 201, "{r}");
    c.imported(id(&r)).await;
    let kids = c.children(id(&r)).await;
    assert!(
        kids.len() == 4 && kids.iter().all(|k| k.3.is_some() && k.2 != "declined"),
        "{kids:?}"
    );
    let title: String = sqlx::query_scalar("SELECT title FROM media WHERE id = $1")
        .bind(kids[2].3)
        .fetch_one(&c.pool)
        .await
        .unwrap();
    assert!(title.ends_with('3'), "{title}");
}

#[sqlx::test(migrations = false)]
async fn a_new_parent_resets_the_watch_it_takes_over(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, r) = c.series(&c.member, "9", &["1"], true).await;
    approve(&c, id(&r)).await;
    c.imported(id(&r)).await;
    sqlx::query("UPDATE requests SET status = 'declined' WHERE id = $1")
        .bind(id(&r) as i32)
        .execute(&c.pool)
        .await
        .unwrap();
    sqlx::query(
        r#"UPDATE series_watches SET "libraryId" = 2, wants = '[]', since = '2020-01-01', "failedAdds" = 2"#,
    )
    .execute(&c.pool)
    .await
    .unwrap();
    let (_, again) = c.series(&c.member, "9", &["2"], true).await;
    approve(&c, id(&again)).await;
    let (library, wants, fresh, failed): (i32, Value, bool, i32) = sqlx::query_as(
        r#"SELECT "libraryId", wants, since = CURRENT_DATE, "failedAdds" FROM series_watches"#,
    )
    .fetch_one(&c.pool)
    .await
    .unwrap();
    assert_eq!((library, fresh, failed), (1, true, 0));
    assert_eq!(wants[0]["family"], "text", "{wants}");
}

#[sqlx::test(migrations = false)]
async fn a_work_a_plugin_cannot_parse_is_no_outage_and_the_next_volumes_import(pool: PgPool) {
    let c = ctx_with(
        pool,
        fakes_with(|f| {
            f.works.remove("3");
            f.invalid = vec!["3".into()];
        }),
    )
    .await;
    let (s, r) = c.series(&c.adder, "9", &["1", "2", "3", "4"], false).await;
    assert_eq!(
        s, 201,
        "a statusless non-outage does not fail the create: {r}"
    );
    c.imported(id(&r)).await;
    let mut kids = c.children(id(&r)).await;
    for _ in 0..100 {
        if kids.iter().any(|k| k.1 == "3" && k.2 == "declined") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        kids = c.children(id(&r)).await;
    }
    let taken = |v: &str| kids.iter().any(|k| k.1 == v && k.3.is_some());
    assert!(
        kids.len() == 4 && taken("1") && taken("2") && taken("4"),
        "{kids:?}"
    );
    let three = kids.iter().find(|k| k.1 == "3").unwrap();
    assert_eq!(
        three.2, "declined",
        "the placeholder is unmonitored: {kids:?}"
    );
}

#[sqlx::test(migrations = false)]
async fn a_series_request_refuses_a_cleared_library(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, r) = c.series(&c.member, "9", &["1", "2"], false).await;
    let uri = format!("/api/requests/{}", id(&r));
    let (s, p) = c
        .call(&c.admin, "PATCH", &uri, json!({"libraryId": null}))
        .await;
    assert_eq!(s, 400, "{p}");
    assert!(
        p.to_string().contains("errors.series_library_required"),
        "{p}"
    );
    let (s, p) = c
        .call(&c.admin, "PATCH", &uri, json!({"libraryId": 2}))
        .await;
    assert_eq!(s, 200, "{p}");
    for (_, library, _) in child_rows(&c, id(&r)).await {
        assert_eq!(library, Some(2));
    }
}

#[sqlx::test(migrations = false)]
async fn a_holder_matched_by_isbn_in_an_unreadable_library_is_left_untouched(pool: PgPool) {
    let mut fk = fakes();
    fk[1].works.insert(
        "3".into(),
        json!({"title": "Vol 3", "isbn13": ["9781234567897"],
               "series": [{"name": "Cycle", "position": "3", "id": "9", "namespace": SERIES}]}),
    );
    let c = ctx_with(pool, fk).await;
    let held: i32 = sqlx::query_scalar(
        r#"INSERT INTO media (title, type, "libraryId", monitored) VALUES ('H', 'book', 2, true) RETURNING id"#,
    )
    .fetch_one(&c.pool)
    .await
    .unwrap();
    sqlx::query(
        r#"WITH e AS (INSERT INTO editions ("mediaId", family) VALUES ($1, 'text') RETURNING id)
           INSERT INTO edition_external_ids ("editionId", "mediaId", provider, value)
           SELECT id, $1, 'isbn', '9781234567897' FROM e"#,
    )
    .bind(held)
    .execute(&c.pool)
    .await
    .unwrap();
    let (_, r) = c.series(&c.adder, "9", &["3"], false).await;
    for _ in 0..100 {
        if c.children(id(&r)).await[0].2 == "declined" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let kids = c.children(id(&r)).await;
    assert_eq!(kids[0].4.as_deref(), Some("errors.book_held_elsewhere"));
    let (ids, entries): (i64, i64) = sqlx::query_as(
        r#"SELECT (SELECT count(*) FROM media_external_ids WHERE "mediaId" = $1),
                  (SELECT count(*) FROM collection_entries WHERE "mediaId" = $1)"#,
    )
    .bind(held)
    .fetch_one(&c.pool)
    .await
    .unwrap();
    assert_eq!((ids, entries), (0, 0), "no plugin id, no series entry");
}

#[sqlx::test(migrations = false)]
async fn a_holder_the_requester_cannot_read_is_declined_before_the_volume_is_made(pool: PgPool) {
    let c = ctx(pool).await;
    let held: i32 = sqlx::query_scalar(
        r#"INSERT INTO media (title, type, "libraryId", monitored) VALUES ('H', 'book', 2, true) RETURNING id"#,
    )
    .fetch_one(&c.pool)
    .await
    .unwrap();
    sqlx::query(r#"INSERT INTO media_external_ids ("mediaId", kind, provider, value) VALUES ($1, 'book', $2, '2')"#)
        .bind(held)
        .bind(WORK)
        .execute(&c.pool)
        .await
        .unwrap();
    let (_, r) = c.series(&c.adder, "9", &["2"], false).await;
    for _ in 0..100 {
        if c.children(id(&r)).await[0].2 == "declined" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let kids = c.children(id(&r)).await;
    assert_eq!(kids[0].4.as_deref(), Some("errors.book_held_elsewhere"));
    let entries: i64 =
        sqlx::query_scalar(r#"SELECT count(*) FROM collection_entries WHERE "mediaId" = $1"#)
            .bind(held)
            .fetch_one(&c.pool)
            .await
            .unwrap();
    assert_eq!(entries, 0, "the holder was not entered in the series");
}
