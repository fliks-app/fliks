//! A Fliks without TMDB (`provider-plugins.md` section 5.3): lists, search and requests with no TMDB provider,
//! then with a third-party provider. The third-party cases need the fixture wasm, skipped without it.
use super::harness::*;
use crate::session;
use serde_json::{Value, json};

const NS: &str = "org.example.anime:aid";

async fn series_library(h: &H) {
    sqlx::query("INSERT INTO quality_profiles (id, name, cutoff, items) VALUES (1, 'P', 18, '[]') ON CONFLICT (id) DO UPDATE SET name = EXCLUDED.name, family = EXCLUDED.family, cutoff = EXCLUDED.cutoff, items = EXCLUDED.items")
        .execute(&h.st.db)
        .await
        .unwrap();
    sqlx::query(r#"INSERT INTO libraries (id, name, "mediaTypes") VALUES (1, 'Series', '["series"]'::jsonb)"#)
        .execute(&h.st.db)
        .await
        .unwrap();
    sqlx::query(r#"INSERT INTO library_folders ("libraryId", path) VALUES (1, '/tmp/fliks-no-tmdb/Series')"#)
        .execute(&h.st.db)
        .await
        .unwrap();
}

async fn get(h: &H, uri: &str) -> (u16, Value) {
    h.call("GET", uri, Some(&h.admin), None).await
}

/// A request manager without `media.create`, whose requests wait for an approval.
async fn manager(h: &H) -> String {
    let role: i32 = sqlx::query_scalar(
        r#"INSERT INTO roles (name, permissions) VALUES ('manager', '["media.read","requests.create","requests.manage"]') RETURNING id"#,
    )
    .fetch_one(&h.st.db)
    .await
    .unwrap();
    let uid: i32 = sqlx::query_scalar(
        r#"INSERT INTO users (username, "isAdmin", "roleId") VALUES ('manager', false, $1) RETURNING id"#,
    )
    .bind(role)
    .fetch_one(&h.st.db)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO library_user_access ("libraryId", "userId") SELECT id, $1 FROM libraries"#,
    )
    .bind(uid)
    .execute(&h.st.db)
    .await
    .unwrap();
    session::token(&h.st, uid, "manager").await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn with_no_provider_lists_and_search_answer_empty_and_a_request_waits() {
    let Some(s) = Scratch::create("notmdb").await else {
        return;
    };
    let h = harness(&s, "notmdb", |_| {}).await;
    series_library(&h).await;
    for uri in [
        "search/movie?q=x",
        "search/tv?q=x",
        "trending/movie",
        "popular/tv",
        "upcoming/movie",
        "discover/tv",
        "genres/movie",
        "genres/tv",
    ] {
        let (st, body) = get(&h, &format!("/api/metadata/{uri}")).await;
        assert_eq!((st, &body), (200, &json!([])), "{uri}");
    }
    let (st, body) = get(&h, "/api/metadata/tmdb/movie/603").await;
    assert_eq!(st, 400, "{body}");
    assert_eq!(body["message"], "Unknown provider: tmdb");

    let ask = json!({"mediaType": "series", "tmdbId": 1396, "title": "T", "qualityProfileId": 1});
    let asker = manager(&h).await;
    let (st, r) = h
        .call("POST", "/api/requests", Some(&asker), Some(ask))
        .await;
    assert_eq!((st, &r["status"]), (201, &json!("pending")), "{r}");
    let id = r["id"].as_i64().unwrap();
    let (st, r) = h
        .call(
            "POST",
            &format!("/api/requests/{id}/approve"),
            Some(&h.admin),
            None,
        )
        .await;
    assert_eq!(st, 201, "{r}");
    let mut row = json!(null);
    for _ in 0..200 {
        (_, row) = get(&h, &format!("/api/requests/{id}")).await;
        if row["status"] == "pending" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!(
        row["status"], "pending",
        "no provider to import from: {row}"
    );
    h.finish().await;
    s.finish().await;
}

async fn held(h: &H, id: i32, ids: &[(&str, &str)]) {
    sqlx::query(
        r#"INSERT INTO media (id, title, type, "libraryId") VALUES ($1, 'm', 'series', 1)"#,
    )
    .bind(id)
    .execute(&h.st.db)
    .await
    .unwrap();
    for (p, v) in ids {
        sqlx::query(r#"INSERT INTO media_external_ids ("mediaId", kind, provider, value) VALUES ($1, 'series', $2, $3)"#)
            .bind(id)
            .bind(p)
            .bind(v)
            .execute(&h.st.db)
            .await
            .unwrap();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_library_title_is_one_request_whichever_key_asks_and_a_double_hold_is_no_error() {
    let Some(s) = Scratch::create("notmdbkeys").await else {
        return;
    };
    let h = harness(&s, "notmdbkeys", |_| {}).await;
    series_library(&h).await;
    held(&h, 100, &[("tmdb", "1396"), ("tvdb", "81189")]).await;
    held(&h, 101, &[("tmdb", "2"), ("tvdb", "20")]).await;
    held(&h, 102, &[("tmdb", "3"), ("tvdb", "555")]).await;
    held(&h, 103, &[("tmdb", "4"), ("tvdb", "555")]).await;
    let asker = manager(&h).await;
    let ask = |body: Value| h.call("POST", "/api/requests", Some(&asker), Some(body));
    let tmdb =
        |id: i64| json!({"mediaType": "series", "tmdbId": id, "title": "T", "qualityProfileId": 1});
    let tvdb = |id: &str| json!({"mediaType": "series", "provider": "tvdb", "externalId": id, "title": "T", "qualityProfileId": 1});
    assert_eq!(ask(tmdb(1396)).await.0, 201);
    assert_eq!(ask(tvdb("81189")).await.0, 409, "tmdb first, then tvdb");
    assert_eq!(ask(tvdb("20")).await.0, 201);
    assert_eq!(ask(tmdb(2)).await.0, 409, "tvdb first, then tmdb");
    let (st, state) = get(
        &h,
        "/api/requests/title-state?mediaType=series&provider=tvdb&externalId=555",
    )
    .await;
    assert_eq!(
        st, 200,
        "a tvdb id held twice names no library row: {state}"
    );
    h.finish().await;
    s.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_third_party_provider_serves_search_and_requests_without_tmdb() {
    let Some(w) = wasm("fixture_provider") else {
        return;
    };
    let Some(s) = Scratch::create("notmdb3p").await else {
        return;
    };
    let h = harness(&s, "notmdb3p", |_| {}).await;
    allow_unsigned(&h).await;
    series_library(&h).await;
    let m = template("fixture-provider");
    let r = h.install(&pack(&m, "0.1.0", &w, None)).await;
    assert_eq!(r["status"], "active", "{r}");

    let (st, found) = get(&h, "/api/metadata/search/tv?q=x").await;
    assert_eq!(st, 200, "{found}");
    assert_eq!(found[0]["provider"], NS);
    assert_eq!(found[0]["externalId"], "1");
    assert_eq!(found[0]["mediaType"], "series");
    assert_eq!(found[0]["existingMediaId"], Value::Null);
    let (_, found) = get(&h, "/api/metadata/search/movie?q=x").await;
    assert_eq!(found, json!([]), "the fixture serves no movie");
    let (st, d) = get(&h, &format!("/api/metadata/{NS}/tv/1")).await;
    assert_eq!((st, &d["title"]), (200, &json!("Sample")), "{d}");

    let ask = json!({"mediaType": "series", "provider": NS, "externalId": "1", "title": "Sample", "qualityProfileId": 1});
    let asker = manager(&h).await;
    let (st, r) = h
        .call("POST", "/api/requests", Some(&asker), Some(ask.clone()))
        .await;
    assert_eq!(st, 201, "{r}");
    assert_eq!(
        (&r["provider"], &r["externalId"], &r["tmdbId"]),
        (&json!(NS), &json!("1"), &Value::Null)
    );
    let id = r["id"].as_i64().unwrap();
    let (_, dup) = h
        .call("POST", "/api/requests", Some(&asker), Some(ask))
        .await;
    assert_eq!(
        dup["statusCode"], 409,
        "the same title is one request: {dup}"
    );

    let q = format!("provider={NS}&externalId=1&mediaType=series");
    let (st, state) = get(&h, &format!("/api/requests/title-state?{q}")).await;
    assert_eq!((st, &state["requested"]), (200, &json!(true)), "{state}");
    let (_, list) = get(&h, &format!("/api/requests?{q}")).await;
    assert_eq!(list["total"], 1, "{list}");
    let (_, none) = get(&h, &format!("/api/requests?provider={NS}&externalId=2")).await;
    assert_eq!(none["total"], 0);

    let (st, r) = h
        .call(
            "POST",
            &format!("/api/requests/{id}/approve"),
            Some(&h.admin),
            None,
        )
        .await;
    assert_eq!(st, 201, "{r}");
    let mut held: i64 = 0;
    for _ in 0..500 {
        held = sqlx::query_scalar(
            "SELECT count(*) FROM media_external_ids WHERE provider = $1 AND value = '1'",
        )
        .bind(NS)
        .fetch_one(&h.st.db)
        .await
        .unwrap();
        if held > 0 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!(
        held, 1,
        "the approval imported the title under its own namespace"
    );
    let (_, found) = get(&h, "/api/metadata/search/tv?q=x").await;
    assert!(found[0]["existingMediaId"].is_i64(), "{found}");

    let (st, r) = h
        .call(
            "POST",
            "/api/media/import",
            Some(&h.admin),
            Some(
                json!({"type": "series", "provider": NS, "externalId": "1", "qualityProfileId": 1}),
            ),
        )
        .await;
    assert_eq!(st, 409, "the plugin title is already held: {r}");
    let media: i64 = sqlx::query_scalar("SELECT count(*) FROM media")
        .fetch_one(&h.st.db)
        .await
        .unwrap();
    assert_eq!(media, 1, "one media row for the title");

    sqlx::query(r#"INSERT INTO libraries (id, name, "mediaTypes") VALUES (2, 'Other', '["series"]'::jsonb)"#)
        .execute(&h.st.db)
        .await
        .unwrap();
    sqlx::query(r#"UPDATE media SET "libraryId" = 2"#)
        .execute(&h.st.db)
        .await
        .unwrap();
    sqlx::query("UPDATE requests SET status = 'declined'")
        .execute(&h.st.db)
        .await
        .unwrap();
    let role: i32 = sqlx::query_scalar(
        r#"INSERT INTO roles (name, permissions) VALUES ('limited', '["media.read","requests.create"]') RETURNING id"#,
    )
    .fetch_one(&h.st.db)
    .await
    .unwrap();
    let uid: i32 = sqlx::query_scalar(
        r#"INSERT INTO users (username, "isAdmin", "roleId") VALUES ('limited', false, $1) RETURNING id"#,
    )
    .bind(role)
    .fetch_one(&h.st.db)
    .await
    .unwrap();
    sqlx::query(r#"INSERT INTO library_user_access ("libraryId", "userId") VALUES (1, $1)"#)
        .bind(uid)
        .execute(&h.st.db)
        .await
        .unwrap();
    let limited = session::token(&h.st, uid, "limited").await;
    let (st, _) = h
        .call(
            "POST",
            "/api/auto-approval-rules",
            Some(&h.admin),
            Some(json!({"name": "r", "criteria": {}})),
        )
        .await;
    assert_eq!(st, 201);
    let (st, r) = h
        .call(
            "POST",
            "/api/requests",
            Some(&limited),
            Some(json!({"mediaType": "series", "provider": NS, "externalId": "1", "title": "T", "libraryId": 1, "qualityProfileId": 1})),
        )
        .await;
    assert_eq!(
        st, 403,
        "a library the user cannot reach is not adopted: {r}"
    );
    let (st, r) = h
        .call(
            "POST",
            "/api/requests",
            Some(&h.admin),
            Some(json!({"mediaType": "series", "provider": "org.example.gone:aid", "externalId": "1", "title": "T", "qualityProfileId": 1})),
        )
        .await;
    assert_eq!(st, 400, "an unknown provider is refused: {r}");
    h.finish().await;
    s.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_plugin_title_is_identified_by_its_namespace_and_deleted_through_a_request() {
    let Some(w) = wasm("fixture_provider") else {
        return;
    };
    let Some(s) = Scratch::create("notmdbid").await else {
        return;
    };
    let h = harness(&s, "notmdbid", |_| {}).await;
    allow_unsigned(&h).await;
    series_library(&h).await;
    let r = h
        .install(&pack(&template("fixture-provider"), "0.1.0", &w, None))
        .await;
    assert_eq!(r["status"], "active", "{r}");
    held(&h, 200, &[]).await;

    let (st, r) = h
        .call(
            "POST",
            "/api/media/200/identify",
            Some(&h.admin),
            Some(json!({"provider": NS, "externalId": "1"})),
        )
        .await;
    assert_eq!(st, 201, "{r}");
    assert_eq!(r["preferredProvider"], NS, "{r}");
    assert_eq!(
        r["externalIds"],
        json!([{"provider": NS, "value": "1"}]),
        "{r}"
    );
    let (st, r) = h
        .call(
            "POST",
            "/api/media/200/identify",
            Some(&h.admin),
            Some(json!({"provider": NS})),
        )
        .await;
    assert_eq!(st, 400, "a provider without its id: {r}");
    let (st, r) = h
        .call(
            "POST",
            "/api/media/200/identify",
            Some(&h.admin),
            Some(json!({"provider": NS, "externalId": "1", "preferredProvider": "tvdb"})),
        )
        .await;
    assert_eq!(st, 400, "a pair and a pin contradict: {r}");

    let del = json!({"kind": "delete", "mediaType": "series", "provider": NS, "externalId": "1", "title": "T"});
    let (st, r) = h
        .call("POST", "/api/requests", Some(&h.admin), Some(del))
        .await;
    assert_eq!((st, &r["kind"]), (201, &json!("delete")), "{r}");
    h.finish().await;
    s.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_media_holding_only_a_plugin_id_refreshes_from_that_provider() {
    let Some(w) = wasm("fixture_provider") else {
        return;
    };
    let Some(s) = Scratch::create("notmdbrefresh").await else {
        return;
    };
    let h = harness(&s, "notmdbrefresh", |_| {}).await;
    allow_unsigned(&h).await;
    series_library(&h).await;
    let r = h
        .install(&pack(&template("fixture-provider"), "0.1.0", &w, None))
        .await;
    assert_eq!(r["status"], "active", "{r}");
    held(&h, 201, &[(NS, "1")]).await;
    let (st, r) = h
        .call("POST", "/api/media/201/refresh", Some(&h.admin), None)
        .await;
    assert_eq!(st, 201, "{r}");
    let mut title = String::new();
    for _ in 0..50 {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        title = sqlx::query_scalar("SELECT title FROM media WHERE id = 201")
            .fetch_one(&h.st.db)
            .await
            .unwrap();
        if title == "Sample" {
            break;
        }
    }
    assert_eq!(title, "Sample");
    h.finish().await;
    s.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_plugin_brings_its_own_collection_for_a_series_and_never_a_tmdb_one() {
    let Some(w) = wasm("fixture_provider") else {
        return;
    };
    let Some(s) = Scratch::create("notmdbcoll").await else {
        return;
    };
    let h = harness(&s, "notmdbcoll", |_| {}).await;
    allow_unsigned(&h).await;
    series_library(&h).await;
    let r = h
        .install(&pack(&template("fixture-provider"), "0.1.0", &w, None))
        .await;
    assert_eq!(r["status"], "active", "{r}");
    held(&h, 202, &[(NS, "coll")]).await;
    let (st, r) = h
        .call("POST", "/api/media/202/refresh", Some(&h.admin), None)
        .await;
    assert_eq!(st, 201, "{r}");
    let mut got: Vec<(String, String, String, Option<String>)> = vec![];
    for _ in 0..50 {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        got = sqlx::query_as(
            r#"SELECT c.name, x.provider, x.value, e.position::text FROM collection_entries e
               JOIN collections c ON c.id = e."collectionId"
               JOIN collection_external_ids x ON x."collectionId" = c.id
               WHERE e."mediaId" = 202"#,
        )
        .fetch_all(&h.st.db)
        .await
        .unwrap();
        if !got.is_empty() {
            break;
        }
    }
    assert_eq!(
        got,
        [(
            "Sample Saga".to_owned(),
            NS.to_owned(),
            "7".to_owned(),
            Some("2".to_owned())
        )],
        "the plugin's own collection joined, its tmdb keys dropped"
    );
    h.finish().await;
    s.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_collection_lock_taken_when_the_refresh_read_it_holds_after_a_release() {
    let Some(w) = wasm("fixture_provider") else {
        return;
    };
    let Some(s) = Scratch::create("notmdblocked").await else {
        return;
    };
    let h = harness(&s, "notmdblocked", |_| {}).await;
    allow_unsigned(&h).await;
    series_library(&h).await;
    let r = h
        .install(&pack(&template("fixture-provider"), "0.1.0", &w, None))
        .await;
    assert_eq!(r["status"], "active", "{r}");
    held(&h, 203, &[(NS, "slow-coll")]).await;
    let (st, r) = h
        .call(
            "PUT",
            "/api/media/203/collection",
            Some(&h.admin),
            Some(json!({"name": "Mine"})),
        )
        .await;
    assert_eq!(st, 200, "{r}");
    let (st, r) = h
        .call("POST", "/api/media/203/refresh", Some(&h.admin), None)
        .await;
    assert_eq!(st, 201, "{r}");
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    sqlx::query(
        r#"DELETE FROM media_field_sources WHERE "mediaId" = 203 AND field = 'collection'"#,
    )
    .execute(&h.st.db)
    .await
    .unwrap();
    let mut title = String::new();
    for _ in 0..100 {
        title = sqlx::query_scalar("SELECT title FROM media WHERE id = 203")
            .fetch_one(&h.st.db)
            .await
            .unwrap();
        if title == "Sample" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert_eq!(title, "Sample", "the refresh finished");
    let names: Vec<String> = sqlx::query_scalar(
        r#"SELECT c.name FROM collection_entries e JOIN collections c ON c.id = e."collectionId"
           WHERE e."mediaId" = 203"#,
    )
    .fetch_all(&h.st.db)
    .await
    .unwrap();
    assert_eq!(
        names,
        ["Mine"],
        "the lock the refresh read still guards the write"
    );
    h.finish().await;
    s.finish().await;
}
