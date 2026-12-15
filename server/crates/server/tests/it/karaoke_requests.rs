//! Sing requests (`karaoke.md` rules 44-48): the routes, the limits and the task body, over the real routers.
use crate::session;
use axum::{Router, body::Body, http::Request};
use fliks_server::{
    config::Config,
    karaoke::store::{self, New},
    party,
    state::AppState,
    tasks,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::time::Duration;
use tower::ServiceExt;

const SECRET: &str = "0123456789abcdef0123456789abcdef";

struct Ctx {
    app: Router,
    st: AppState,
    admin: String,
    bob: String,
}

/// An album with a prepared track (item 1) and a bare one (item 2), a film for a party, and two users: an admin
/// and a guest who follows nobody. The dispatcher runs only when `run` is set: otherwise requests stay queued.
async fn ctx(pool: &PgPool, run: bool) -> Ctx {
    fliks_server::db::migrate(pool).await.unwrap();
    let st = AppState::new(pool.clone(), Config::from_lookup(|_| None), SECRET);
    sqlx::raw_sql(
        r#"
        INSERT INTO app_settings (key, value) VALUES ('karaoke.enabled', 'true');
        INSERT INTO roles (id, name, permissions, "isDefault") VALUES (1, 'G', '["media.read","parties.create"]', false);
        INSERT INTO users (id, username, "isAdmin", "roleId") VALUES (1, 'admin', true, NULL), (2, 'bob', false, 1);
        INSERT INTO libraries (id, name, "mediaTypes") VALUES (1, 'L1', '["album","movie"]');
        INSERT INTO library_folders ("libraryId", path) VALUES (1, '/m');
        INSERT INTO library_user_access ("libraryId", "userId") VALUES (1, 2);
        INSERT INTO user_follows ("followerId", "followingId") VALUES (1, 2);
        INSERT INTO media (id, title, year, type, "libraryId", "folderName") VALUES (10, 'Sample Album', 1973, 'album', 1, 'a');
        INSERT INTO album_details ("mediaId", "primaryType") VALUES (10, 'album');
        INSERT INTO editions (id, "mediaId", family, "trackCount", "discCount") VALUES (1, 10, 'audio', 2, 1);
        INSERT INTO items (id, "mediaId", "editionId", title) VALUES (1, 10, 1, 'Sample Song'), (2, 10, 1, 'Other Song');
        INSERT INTO track_details ("itemId", "mediaId", "discNumber", position, "durationMs") VALUES (1, 10, 1, 1, 200000), (2, 10, 1, 2, 200000);
        INSERT INTO media_files (id, "mediaId", "folderId", "relativePath", size, quality, "streamInfo") VALUES
          (1, 10, 1, '1.flac', 1, 'FLAC', '{}'), (2, 10, 1, '2.flac', 1, 'FLAC', '{}');
        INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", version, position) VALUES (1, 1, 10, 0, 0), (2, 2, 10, 0, 0);
        INSERT INTO media (id, title, type, "libraryId") VALUES (20, 'Sample Film', 'movie', 1);
        INSERT INTO editions (id, "mediaId", family) VALUES (20, 20, 'video');
        INSERT INTO items (id, "mediaId", "editionId") VALUES (20, 20, 20);
        INSERT INTO media_files (id, "mediaId", "folderId", "relativePath", size, quality) VALUES (3, 20, 1, 'film', 1, 'q');
        INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", version, position) VALUES (20, 3, 20, 0, 0);
        "#,
    )
    .execute(pool)
    .await
    .unwrap();
    let dir = std::env::temp_dir().join(format!(
        "fliks-sing-{}",
        fliks_server::config::random_hex(4)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    for kind in ["vocals", "instrumental"] {
        let path = dir.join(format!("1-{kind}.opus"));
        std::fs::write(&path, b"0123456789").unwrap();
        store::put(
            &st.db,
            &New {
                file: 1,
                kind,
                model: "m",
                model_version: "1",
                provider: "cpu",
                path: path.to_str().unwrap(),
                size: 10,
                duration_ms: 200_000,
                revision: 1,
                audio: Some("a"),
            },
        )
        .await
        .unwrap();
    }
    if run {
        tasks::spawn(&st);
    }
    let app = fliks_server::karaoke::router()
        .merge(party::router())
        .with_state(st.clone());
    Ctx {
        app,
        admin: session::token(&st, 1, "admin").await,
        bob: session::token(&st, 2, "bob").await,
        st,
    }
}

impl Ctx {
    async fn call(
        &self,
        method: &str,
        uri: &str,
        token: &str,
        body: Option<Value>,
    ) -> (u16, Value) {
        let mut req = Request::builder()
            .method(method)
            .uri(uri)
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
        (status, serde_json::from_slice(&bytes).unwrap_or_default())
    }

    async fn party(&self, rotation: bool) -> i64 {
        let (s, p) = self
            .call(
                "POST",
                "/api/parties",
                &self.admin,
                Some(json!({"name": "n", "mediaId": 20, "inviteeIds": [2]})),
            )
            .await;
        assert_eq!(s, 201);
        let id = p["id"].as_i64().unwrap();
        let (s, _) = self
            .call(
                "POST",
                &format!("/api/parties/{id}/start"),
                &self.admin,
                None,
            )
            .await;
        assert_eq!(s, 200);
        let (s, _) = self
            .call(
                "PATCH",
                &format!("/api/parties/{id}"),
                &self.admin,
                Some(json!({"rotation": rotation})),
            )
            .await;
        assert_eq!(s, 200);
        id
    }

    /// The request `id` as `GET` lists it, once `done` says it is over.
    async fn settled(&self, id: i64, token: &str, party: Option<i64>) -> Value {
        let uri = match party {
            Some(p) => format!("/api/karaoke/requests?partyId={p}"),
            None => "/api/karaoke/requests".to_owned(),
        };
        for _ in 0..100 {
            let (s, list) = self.call("GET", &uri, token, None).await;
            assert_eq!(s, 200);
            let row = list["data"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["id"] == id)
                .cloned()
                .unwrap();
            if ["ready", "failed", "cancelled"].contains(&row["state"].as_str().unwrap()) {
                return row;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("request {id} did not end");
    }
}

fn hit(n: usize) -> Value {
    json!({"provider": "p", "externalId": format!("r{n}"), "albumExternalId": "g", "title": format!("Song {n}")})
}

#[sqlx::test(migrations = false)]
async fn a_prepared_track_reaches_the_party_programme_and_the_request_is_done(pool: PgPool) {
    let c = ctx(&pool, true).await;
    let party = c.party(false).await;
    let (s, row) = c
        .call(
            "POST",
            "/api/karaoke/requests",
            &c.bob,
            Some(json!({"itemId": 1, "partyId": party})),
        )
        .await;
    assert_eq!((s, row["state"].clone()), (202, json!("searching")));
    assert_eq!(row["by"], json!({"userId": 2, "username": "bob"}));
    let done = c
        .settled(row["id"].as_i64().unwrap(), &c.bob, Some(party))
        .await;
    assert_eq!(done["state"], "ready");
    assert_eq!(done["itemId"], 1);
    assert_eq!(done["mediaId"], 10);
    let rows: Vec<(i32, Option<i32>)> = sqlx::query_as(
        r#"SELECT "itemId", "addedBy" FROM watch_party_items WHERE "partyId" = $1 ORDER BY position"#,
    )
    .bind(party as i32)
    .fetch_all(&c.st.db)
    .await
    .unwrap();
    assert!(rows.contains(&(1, Some(2))), "{rows:?}");
}

#[sqlx::test(migrations = false)]
async fn a_second_request_for_the_same_song_joins_the_first(pool: PgPool) {
    let c = ctx(&pool, false).await;
    let body = json!({"itemId": 2});
    let (s1, a) = c
        .call("POST", "/api/karaoke/requests", &c.bob, Some(body.clone()))
        .await;
    let (s2, b) = c
        .call("POST", "/api/karaoke/requests", &c.bob, Some(body))
        .await;
    assert_eq!((s1, s2, a["id"].clone()), (202, 200, b["id"].clone()));
}

#[sqlx::test(migrations = false)]
async fn concurrent_requests_stop_at_five_active_per_user(pool: PgPool) {
    let c = ctx(&pool, false).await;
    let calls = (0..9).map(|n| {
        let c = &c;
        async move {
            c.call("POST", "/api/karaoke/requests", &c.admin, Some(hit(n)))
                .await
        }
    });
    let out = futures_util::future::join_all(calls).await;
    let ok = out.iter().filter(|(s, _)| *s == 202).count();
    let busy: Vec<_> = out.iter().filter(|(s, _)| *s == 429).collect();
    assert_eq!((ok, busy.len()), (5, 4));
    assert_eq!(busy[0].1["message"], "karaoke_request_busy");
    assert_eq!(busy[0].1["key"], "karaoke.error.request_busy");
}

#[sqlx::test(migrations = false)]
async fn a_member_under_rotation_holds_the_cap_pending_requests_included(pool: PgPool) {
    let c = ctx(&pool, false).await;
    sqlx::query(
        "UPDATE roles SET permissions = '[\"media.read\",\"parties.create\",\"requests.create\"]'",
    )
    .execute(&c.st.db)
    .await
    .unwrap();
    let party = c.party(true).await;
    let mut codes = vec![];
    for n in 0..3 {
        let mut b = hit(n);
        b["partyId"] = json!(party);
        let (s, v) = c
            .call("POST", "/api/karaoke/requests", &c.bob, Some(b))
            .await;
        codes.push((s, v["message"].as_str().unwrap_or_default().to_owned()));
    }
    assert_eq!(
        codes,
        vec![
            (202, String::new()),
            (202, String::new()),
            (409, "party.error_queue_full".to_owned())
        ]
    );
}

#[sqlx::test(migrations = false)]
async fn only_a_member_lists_a_party_and_only_the_requester_or_host_stops_a_request(pool: PgPool) {
    let c = ctx(&pool, false).await;
    let party = c.party(false).await;
    let (s, row) = c
        .call(
            "POST",
            "/api/karaoke/requests",
            &c.bob,
            Some(json!({"itemId": 2, "partyId": party})),
        )
        .await;
    assert_eq!(s, 202);
    let id = row["id"].as_i64().unwrap();
    sqlx::query("INSERT INTO users (id, username, \"roleId\") VALUES (3, 'eve', 1)")
        .execute(&c.st.db)
        .await
        .unwrap();
    let eve = session::token(&c.st, 3, "eve").await;
    let uri = format!("/api/karaoke/requests?partyId={party}");
    let (s, e) = c.call("GET", &uri, &eve, None).await;
    assert_eq!(
        (s, e["message"].clone()),
        (404, json!("party.error_not_found"))
    );
    let (s, _) = c
        .call("DELETE", &format!("/api/karaoke/requests/{id}"), &eve, None)
        .await;
    assert_eq!(s, 404);
    let (s, _) = c
        .call(
            "DELETE",
            &format!("/api/karaoke/requests/{id}"),
            &c.admin,
            None,
        )
        .await;
    assert_eq!(s, 204);
    let (s, _) = c
        .call(
            "DELETE",
            &format!("/api/karaoke/requests/{id}"),
            &c.bob,
            None,
        )
        .await;
    assert_eq!(s, 409);
    let (_, list) = c.call("GET", &uri, &c.admin, None).await;
    assert_eq!(list["data"][0]["state"], "cancelled");
}

#[sqlx::test(migrations = false)]
async fn a_resumed_body_with_its_item_wants_nothing_twice(pool: PgPool) {
    let c = ctx(&pool, false).await;
    let (s, row) = c
        .call("POST", "/api/karaoke/requests", &c.admin, Some(hit(1)))
        .await;
    assert_eq!(s, 202);
    let id = row["id"].as_i64().unwrap();
    tasks::store::patch_payload(
        &c.st.db,
        id,
        &json!({"itemId": 1, "recording": "r1"}),
        Some(10),
    )
    .await
    .unwrap();
    let before: i64 = sqlx::query_scalar("SELECT count(*) FROM media")
        .fetch_one(&c.st.db)
        .await
        .unwrap();
    tasks::spawn(&c.st);
    let done = c.settled(id, &c.admin, None).await;
    let after: i64 = sqlx::query_scalar("SELECT count(*) FROM media")
        .fetch_one(&c.st.db)
        .await
        .unwrap();
    assert_eq!((done["state"].clone(), before), (json!("ready"), after));
}

#[sqlx::test(migrations = false)]
async fn the_routes_refuse_what_the_caller_may_not_ask(pool: PgPool) {
    let c = ctx(&pool, false).await;
    let post = |b: Value, t: String| {
        let c = &c;
        async move { c.call("POST", "/api/karaoke/requests", &t, Some(b)).await }
    };
    assert_eq!(post(json!({"itemId": 99}), c.admin.clone()).await.0, 404);
    assert_eq!(post(json!({}), c.admin.clone()).await.0, 400);
    assert_eq!(
        post(json!({"itemId": 1, "title": "t"}), c.admin.clone())
            .await
            .0,
        400
    );
    assert_eq!(post(hit(1), c.bob.clone()).await.0, 403);
    let mut ended = hit(2);
    ended["partyId"] = json!(99);
    assert_eq!(post(ended, c.admin.clone()).await.0, 404);
    sqlx::query("DELETE FROM app_settings WHERE key = 'karaoke.enabled'")
        .execute(&c.st.db)
        .await
        .unwrap();
    assert_eq!(post(json!({"itemId": 1}), c.admin.clone()).await.0, 409);
}

#[sqlx::test(migrations = false)]
async fn a_track_without_a_file_takes_what_a_catalog_hit_takes(pool: PgPool) {
    let c = ctx(&pool, false).await;
    sqlx::raw_sql(
        r#"INSERT INTO items (id, "mediaId", "editionId", title) VALUES (3, 10, 1, 'Bare Song');
           INSERT INTO track_details ("itemId", "mediaId", "discNumber", position, "durationMs") VALUES (3, 10, 1, 3, 200000);"#,
    )
    .execute(&c.st.db)
    .await
    .unwrap();
    let post = |t: String, item: i64| {
        let c = &c;
        async move {
            c.call(
                "POST",
                "/api/karaoke/requests",
                &t,
                Some(json!({"itemId": item})),
            )
            .await
            .0
        }
    };
    assert_eq!(post(c.bob.clone(), 3).await, 403);
    assert_eq!(post(c.bob.clone(), 2).await, 202);
    assert_eq!(post(c.admin.clone(), 3).await, 202);
}

#[sqlx::test(migrations = false)]
async fn a_stopped_request_never_enters_the_programme(pool: PgPool) {
    let c = ctx(&pool, true).await;
    let party = c.party(false).await;
    let (_, row) = c
        .call(
            "POST",
            "/api/karaoke/requests",
            &c.bob,
            Some(json!({"itemId": 1, "partyId": party})),
        )
        .await;
    let id = row["id"].as_i64().unwrap();
    let (stopped, _) = c
        .call(
            "DELETE",
            &format!("/api/karaoke/requests/{id}"),
            &c.bob,
            None,
        )
        .await;
    let end = c.settled(id, &c.bob, Some(party)).await;
    let added: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM watch_party_items WHERE "partyId" = $1 AND "itemId" = 1"#,
    )
    .bind(party as i32)
    .fetch_one(&c.st.db)
    .await
    .unwrap();
    // A stop that lands after the song went in answers 409 and the request stays ready.
    match stopped {
        204 => assert_eq!((end["state"].clone(), added), (json!("cancelled"), 0)),
        _ => assert_eq!((end["state"].clone(), added), (json!("ready"), 1)),
    }
}

#[sqlx::test(migrations = false)]
async fn a_stop_that_lands_while_the_song_goes_in_removes_it_again(pool: PgPool) {
    let c = ctx(&pool, true).await;
    let party = c.party(false).await;
    let gate = fliks_server::party::hold(&c.st, party as i32).await;
    let (_, row) = c
        .call(
            "POST",
            "/api/karaoke/requests",
            &c.bob,
            Some(json!({"itemId": 1, "partyId": party})),
        )
        .await;
    let id = row["id"].as_i64().unwrap();
    // The lyrics step ends with this warning, right before the insertion that waits on the gate.
    for _ in 0..100 {
        let (_, list) = c.call("GET", "/api/karaoke/requests", &c.bob, None).await;
        if list["data"][0]["warning"] == "no_lyrics" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let uri = format!("/api/karaoke/requests/{id}");
    assert_eq!(c.call("DELETE", &uri, &c.bob, None).await.0, 204);
    drop(gate);
    let end = c.settled(id, &c.bob, Some(party)).await;
    let added: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM watch_party_items WHERE "partyId" = $1 AND "itemId" = 1"#,
    )
    .bind(party as i32)
    .fetch_one(&c.st.db)
    .await
    .unwrap();
    assert_eq!((end["state"].clone(), added), (json!("cancelled"), 0));
}

#[sqlx::test(migrations = false)]
async fn a_request_that_grabbed_its_track_too_often_ends_download_failed(pool: PgPool) {
    let c = ctx(&pool, false).await;
    sqlx::raw_sql(
        r#"INSERT INTO items (id, "mediaId", "editionId", title) VALUES (3, 10, 1, 'Bare Song');
           INSERT INTO track_details ("itemId", "mediaId", "discNumber", position, "durationMs") VALUES (3, 10, 1, 3, 200000);"#,
    )
    .execute(&c.st.db)
    .await
    .unwrap();
    let (s, row) = c
        .call(
            "POST",
            "/api/karaoke/requests",
            &c.admin,
            Some(json!({"itemId": 3})),
        )
        .await;
    assert_eq!(s, 202);
    let id = row["id"].as_i64().unwrap();
    tasks::store::patch_payload(&c.st.db, id, &json!({"itemId": 3, "grabs": 4}), Some(10))
        .await
        .unwrap();
    tasks::spawn(&c.st);
    let end = c.settled(id, &c.admin, None).await;
    assert_eq!(
        (end["state"].clone(), end["error"].clone()),
        (json!("failed"), json!("download_failed"))
    );
}

#[sqlx::test(migrations = false)]
async fn a_track_without_stems_ends_ready_with_the_original_and_a_warning(pool: PgPool) {
    let c = ctx(&pool, true).await;
    let (s, row) = c
        .call(
            "POST",
            "/api/karaoke/requests",
            &c.bob,
            Some(json!({"itemId": 2})),
        )
        .await;
    assert_eq!(s, 202);
    let done = c.settled(row["id"].as_i64().unwrap(), &c.bob, None).await;
    assert_eq!(done["state"], "ready");
    assert_eq!(done["warning"], "no_stems");
}

#[sqlx::test(migrations = false)]
async fn a_party_request_for_a_track_a_member_cannot_open_is_refused(pool: PgPool) {
    let c = ctx(&pool, false).await;
    sqlx::raw_sql(
        r#"INSERT INTO libraries (id, name, "mediaTypes") VALUES (2, 'L2', '["album"]');
           INSERT INTO media (id, title, year, type, "libraryId", "folderName") VALUES (30, 'Hidden', 1980, 'album', 2, 'h');
           INSERT INTO editions (id, "mediaId", family, "trackCount", "discCount") VALUES (30, 30, 'audio', 1, 1);
           INSERT INTO items (id, "mediaId", "editionId", title) VALUES (30, 30, 30, 'Secret');
           INSERT INTO track_details ("itemId", "mediaId", "discNumber", position, "durationMs") VALUES (30, 30, 1, 1, 100000);"#,
    )
    .execute(&c.st.db)
    .await
    .unwrap();
    let party = c.party(false).await;
    let (s, body) = c
        .call(
            "POST",
            "/api/karaoke/requests",
            &c.admin,
            Some(json!({"itemId": 30, "partyId": party})),
        )
        .await;
    assert_eq!(s, 409, "{body}");
}

#[sqlx::test(migrations = false)]
async fn a_song_already_in_the_programme_ends_ready_with_a_warning(pool: PgPool) {
    let c = ctx(&pool, true).await;
    let party = c.party(false).await;
    let body = Some(json!({"itemId": 1, "partyId": party}));
    let (_, first) = c
        .call("POST", "/api/karaoke/requests", &c.bob, body.clone())
        .await;
    c.settled(first["id"].as_i64().unwrap(), &c.bob, Some(party))
        .await;
    let (_, second) = c
        .call("POST", "/api/karaoke/requests", &c.admin, body)
        .await;
    let end = c
        .settled(second["id"].as_i64().unwrap(), &c.admin, Some(party))
        .await;
    assert_eq!(end["state"], "ready");
    assert_eq!(end["warning"], "already_queued");
}
