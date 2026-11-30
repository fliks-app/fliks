//! `/abs/*` (`docs/spec/abs.md`): login, items, the play session, the track redirect and progress.
use crate::fakes::jpeg;
use axum::{
    Router,
    body::Body,
    http::{Request, header::LOCATION},
};
use fliks_server::{
    abs,
    config::Config,
    device_tokens::{self, Kind},
    images::paths::{Size, Target, Variant},
    paths::data_dir,
    state::AppState,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

const SECRET: &str = "0123456789abcdef0123456789abcdef";

struct Ctx {
    app: Router,
    pool: PgPool,
    /// App password of alice (reads library 1) and bob (reads none).
    alice: String,
    bob: String,
    /// Keyed ids of the audio editions 1 (alice's) and 2 (hidden).
    i1: String,
    i2: String,
}

async fn password(pool: &PgPool, user: i32) -> String {
    let (token, hash) = device_tokens::issue(Kind::Abs);
    sqlx::query(
        r#"INSERT INTO device_tokens ("userId", name, kind, hash) VALUES ($1, 'app', 'abs', $2)"#,
    )
    .bind(user)
    .bind(hash)
    .execute(pool)
    .await
    .unwrap();
    token
}

async fn ctx(pool: PgPool) -> Ctx {
    fliks_server::db::migrate(&pool).await.unwrap();
    let st = AppState::new(pool.clone(), Config::from_lookup(|_| None), SECRET);
    let hash = fliks_server::auth::hash_password("pw-alice".into())
        .await
        .unwrap();
    sqlx::raw_sql(
        r#"
        INSERT INTO roles (id, name, permissions, "isDefault") VALUES (1, 'R', '["media.read"]', false);
        INSERT INTO users (id, username, "isAdmin", "roleId", enabled) VALUES (1, 'alice', false, 1, true), (2, 'bob', false, 1, true);
        INSERT INTO libraries (id, name, "mediaTypes") VALUES (1, 'Books', '["book"]'), (2, 'Hidden', '["book"]');
        INSERT INTO library_folders ("libraryId", path) VALUES (1, '/b/one'), (2, '/b/two');
        INSERT INTO library_user_access ("libraryId", "userId") VALUES (1, 1);
        INSERT INTO persons (id, name, "sortName") VALUES (1, 'Ann Author', NULL), (2, 'Nat Narrator', NULL);
        INSERT INTO media (id, title, type, year, "libraryId", "folderName") VALUES
          (10, 'Placeholder Book', 'book', 2020, 1, 'a'), (11, 'Secret Book', 'book', 2021, 2, 'b');
        INSERT INTO media_credits ("mediaId", "personId", role, position) VALUES (10, 1, 'author', 0), (11, 1, 'author', 0);
        INSERT INTO editions (id, "mediaId", family) VALUES (1, 10, 'audio'), (2, 11, 'audio');
        INSERT INTO media_credits ("mediaId", "editionId", "personId", role, position) VALUES (10, 1, 2, 'narrator', 0);
        INSERT INTO items (id, "mediaId", "editionId", title) VALUES (100, 10, 1, 'Placeholder Book'), (101, 11, 2, 'Secret Book');
        INSERT INTO media_files (id, "mediaId", "folderId", "relativePath", size, quality, "streamInfo") VALUES
          (1, 10, 1, 'a/part1.mp3', 4000000, 'mp3', '{"durationSeconds": 100}'),
          (2, 10, 1, 'a/part2.mp3', 5000000, 'mp3', '{"durationSeconds": 200}'),
          (3, 11, 2, 'b/part1.mp3', 1000000, 'mp3', '{"durationSeconds": 50}');
        INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", version, position) VALUES
          (100, 1, 10, 0, 0), (100, 2, 10, 0, 1), (101, 3, 11, 0, 0);
        "#,
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(r#"UPDATE users SET "passwordHash" = $1 WHERE id = 1"#)
        .bind(hash)
        .execute(&pool)
        .await
        .unwrap();
    let (alice, bob) = (password(&pool, 1).await, password(&pool, 2).await);
    let ring = st.image_keys.ring().await;
    Ctx {
        i1: ring.abs_id(1),
        i2: ring.abs_id(2),
        app: abs::router().with_state(st),
        pool,
        alice,
        bob,
    }
}

impl Ctx {
    async fn send(
        &self,
        method: &str,
        uri: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> axum::response::Response {
        let mut req = Request::builder().method(method).uri(uri);
        if let Some(t) = token {
            req = req.header("authorization", format!("Bearer {t}"));
        }
        if body.is_some() {
            req = req.header("content-type", "application/json");
        }
        let body = body.map_or_else(Body::empty, |b| Body::from(b.to_string()));
        self.app
            .clone()
            .oneshot(req.body(body).unwrap())
            .await
            .unwrap()
    }

    async fn json(&self, method: &str, uri: &str, token: &str, body: Option<Value>) -> Value {
        let res = self.send(method, uri, Some(token), body).await;
        assert_eq!(res.status(), 200, "{uri}");
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }
}

#[sqlx::test(migrations = false)]
async fn login_takes_the_account_password_or_an_app_password(pool: PgPool) {
    let c = ctx(pool).await;
    let res = c
        .send(
            "POST",
            "/abs/login",
            None,
            Some(json!({"username": "alice", "password": "nope"})),
        )
        .await;
    assert_eq!(res.status(), 401);
    let res = c
        .send(
            "POST",
            "/abs/login",
            None,
            Some(json!({"username": "alice", "password": "pw-alice"})),
        )
        .await;
    assert_eq!(res.status(), 200);
    let v: Value = serde_json::from_slice(
        &axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    let token = v["user"]["token"].as_str().unwrap().to_owned();
    assert!(device_tokens::well_formed(&token));
    assert_eq!(v["user"]["username"], "alice");
    let rows: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM device_tokens WHERE "userId" = 1 AND kind::text = 'abs'"#,
    )
    .fetch_one(&c.pool)
    .await
    .unwrap();
    assert_eq!(rows, 2, "the seeded password and the login");
    let by_password = c
        .send(
            "POST",
            "/abs/login",
            None,
            Some(json!({"username": "alice", "password": c.alice})),
        )
        .await;
    let v: Value = serde_json::from_slice(
        &axum::body::to_bytes(by_password.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(v["user"]["token"], c.alice.as_str());
    let other = c
        .send(
            "POST",
            "/abs/login",
            None,
            Some(json!({"username": "bob", "password": c.alice})),
        )
        .await;
    assert_eq!(other.status(), 401, "an app password is its owner's");
    assert_eq!(c.send("GET", "/abs/api/me", None, None).await.status(), 401);
    assert_eq!(
        c.json("GET", "/abs/api/me", &c.alice, None).await["id"],
        "1"
    );
}

#[sqlx::test(migrations = false)]
async fn a_user_lists_the_audio_books_of_their_libraries_only(pool: PgPool) {
    let c = ctx(pool).await;
    let libs = c.json("GET", "/abs/api/libraries", &c.alice, None).await;
    assert_eq!(libs["libraries"].as_array().unwrap().len(), 1);
    let items = c
        .json(
            "GET",
            "/abs/api/libraries/1/items?limit=10&page=0",
            &c.alice,
            None,
        )
        .await;
    assert_eq!(items["total"], 1);
    assert_eq!(
        items["results"][0]["media"]["metadata"]["title"],
        "Placeholder Book"
    );
    assert_eq!(items["results"][0]["media"]["duration"], 300.0);
    assert_eq!(
        c.send("GET", "/abs/api/libraries/2/items", Some(&c.alice), None)
            .await
            .status(),
        404
    );
    assert_eq!(
        c.json("GET", "/abs/api/libraries", &c.bob, None).await["libraries"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    assert_eq!(
        c.send(
            "GET",
            &format!("/abs/api/items/{}", c.i2),
            Some(&c.alice),
            None
        )
        .await
        .status(),
        404
    );
    let item = c
        .json(
            "GET",
            &format!("/abs/api/items/{}?expanded=1", c.i1),
            &c.alice,
            None,
        )
        .await;
    let tracks = item["media"]["tracks"].as_array().unwrap();
    assert_eq!(
        (tracks.len(), tracks[1]["startOffset"].as_f64()),
        (2, Some(100.0))
    );
    assert_eq!(item["media"]["metadata"]["narrators"][0], "Nat Narrator");
    let authors = c
        .json("GET", "/abs/api/libraries/1/authors", &c.alice, None)
        .await;
    assert_eq!(authors["authors"][0]["numBooks"], 1);
}

#[sqlx::test(migrations = false)]
async fn a_track_redirects_to_the_data_plane_until_the_token_is_renewed(pool: PgPool) {
    let c = ctx(pool).await;
    let session = c
        .json(
            "POST",
            &format!("/abs/api/items/{}/play", c.i1),
            &c.alice,
            Some(json!({"deviceInfo": {"deviceId": "d"}})),
        )
        .await;
    assert_eq!(session["playMethod"], 0);
    let url = session["audioTracks"][1]["contentUrl"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(url.starts_with("/public/session/"));
    let res = c.send("GET", &format!("/abs{url}"), None, None).await;
    assert_eq!(res.status(), 302);
    let location = res.headers()[LOCATION].to_str().unwrap();
    assert!(location.starts_with("/api/stream/2?token="), "{location}");
    let sid = session["id"].as_str().unwrap();
    assert_eq!(
        c.send(
            "GET",
            &format!("/abs/public/session/{sid}/track/3"),
            None,
            None
        )
        .await
        .status(),
        404
    );
    let forged = format!("{sid}0");
    assert_eq!(
        c.send(
            "GET",
            &format!("/abs/public/session/{forged}/track/1"),
            None,
            None
        )
        .await
        .status(),
        404
    );
    let (_, hash) = device_tokens::issue(Kind::Abs);
    sqlx::query(r#"UPDATE device_tokens SET hash = $1 WHERE "userId" = 1"#)
        .bind(hash)
        .execute(&c.pool)
        .await
        .unwrap();
    assert_eq!(
        c.send("GET", &format!("/abs{url}"), None, None)
            .await
            .status(),
        404,
        "a renewal ends the session"
    );
}

#[sqlx::test(migrations = false)]
async fn a_sync_records_the_position_on_the_file_that_holds_it(pool: PgPool) {
    let c = ctx(pool).await;
    let session = c
        .json(
            "POST",
            &format!("/abs/api/items/{}/play", c.i1),
            &c.alice,
            None,
        )
        .await;
    let sid = session["id"].as_str().unwrap();
    c.json(
        "POST",
        &format!("/abs/api/session/{sid}/sync"),
        &c.alice,
        Some(json!({"currentTime": 150.0, "timeListened": 10, "duration": 300.0})),
    )
    .await;
    let (file, pos): (i32, f64) = sqlx::query_as(r#"SELECT "mediaFileId", "positionSeconds" FROM playback_states WHERE "userId" = 1 AND "itemId" = 100"#)
        .fetch_one(&c.pool)
        .await
        .unwrap();
    assert_eq!((file, pos), (2, 150.0));
    let p = c
        .json(
            "GET",
            &format!("/abs/api/me/progress/{}", c.i1),
            &c.alice,
            None,
        )
        .await;
    assert_eq!(
        (p["currentTime"].as_f64(), p["isFinished"].as_bool()),
        (Some(150.0), Some(false))
    );
    let shelf = c
        .json("GET", "/abs/api/me/items-in-progress", &c.alice, None)
        .await;
    assert_eq!(shelf["libraryItems"].as_array().unwrap().len(), 1);
    c.json(
        "PATCH",
        &format!("/abs/api/me/progress/{}", c.i1),
        &c.alice,
        Some(json!({"isFinished": true})),
    )
    .await;
    assert_eq!(
        c.json(
            "GET",
            &format!("/abs/api/me/progress/{}", c.i1),
            &c.alice,
            None
        )
        .await["isFinished"],
        true
    );
    c.json(
        "PATCH",
        &format!("/abs/api/me/progress/{}", c.i1),
        &c.alice,
        Some(json!({"currentTime": 0.0, "isFinished": false})),
    )
    .await;
    assert_eq!(
        c.json(
            "GET",
            &format!("/abs/api/me/progress/{}", c.i1),
            &c.alice,
            None
        )
        .await["isFinished"],
        false
    );
    let bob_session = c
        .send(
            "POST",
            &format!("/abs/api/session/{sid}/sync"),
            Some(&c.bob),
            Some(json!({"currentTime": 1.0})),
        )
        .await;
    assert_eq!(bob_session.status(), 404, "a session is its owner's");
}

async fn login(c: &Ctx, user: &str, password: &str) -> axum::response::Response {
    c.send(
        "POST",
        "/abs/login",
        None,
        Some(json!({"username": user, "password": password})),
    )
    .await
}

async fn body(res: axum::response::Response) -> Value {
    serde_json::from_slice(
        &axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap()
}

async fn abs_rows(c: &Ctx, user: i32) -> i64 {
    sqlx::query_scalar(
        r#"SELECT count(*) FROM device_tokens WHERE "userId" = $1 AND kind::text = 'abs'"#,
    )
    .bind(user)
    .fetch_one(&c.pool)
    .await
    .unwrap()
}

#[sqlx::test(migrations = false)]
async fn a_password_login_returns_the_same_token_and_never_adds_a_row(pool: PgPool) {
    let c = ctx(pool).await;
    let first = body(login(&c, "alice", "pw-alice").await).await;
    let second = body(login(&c, "ALICE", "pw-alice").await).await;
    assert_eq!(first["user"]["token"], second["user"]["token"]);
    assert_eq!(first["user"]["type"], "user");
    assert_eq!(
        abs_rows(&c, 1).await,
        2,
        "the seeded password and one login row"
    );
    let token = first["user"]["token"].as_str().unwrap();
    assert_eq!(c.json("GET", "/abs/api/me", token, None).await["id"], "1");
}

#[sqlx::test(migrations = false)]
async fn a_login_at_the_cap_is_refused_and_a_reader_without_media_read_gets_no_row(pool: PgPool) {
    let c = ctx(pool).await;
    for _ in 0..19 {
        password(&c.pool, 1).await;
    }
    assert_eq!(abs_rows(&c, 1).await, 20);
    assert_eq!(login(&c, "alice", "pw-alice").await.status(), 400);
    assert_eq!(abs_rows(&c, 1).await, 20);
    let hash = fliks_server::auth::hash_password("pw-carol".into())
        .await
        .unwrap();
    sqlx::raw_sql(
        r#"INSERT INTO roles (id, name, permissions, "isDefault") VALUES (2, 'None', '[]', false);
           INSERT INTO users (id, username, "isAdmin", "roleId", enabled) VALUES (3, 'carol', false, 2, true);"#,
    )
    .execute(&c.pool)
    .await
    .unwrap();
    sqlx::query(r#"UPDATE users SET "passwordHash" = $1 WHERE id = 3"#)
        .bind(hash)
        .execute(&c.pool)
        .await
        .unwrap();
    assert_eq!(login(&c, "carol", "pw-carol").await.status(), 401);
    assert_eq!(abs_rows(&c, 3).await, 0);
}

#[sqlx::test(migrations = false)]
async fn another_users_item_and_session_are_not_found(pool: PgPool) {
    let c = ctx(pool).await;
    let session = c
        .json(
            "POST",
            &format!("/abs/api/items/{}/play", c.i1),
            &c.alice,
            None,
        )
        .await;
    let sid = session["id"].as_str().unwrap();
    for (method, uri) in [
        ("POST", format!("/abs/api/items/{}/play", c.i1)),
        ("GET", format!("/abs/api/items/{}", c.i1)),
        ("GET", format!("/abs/api/items/{}/file/1/download", c.i1)),
        ("GET", format!("/abs/api/me/progress/{}", c.i1)),
        ("POST", format!("/abs/api/session/{sid}/close")),
    ] {
        let res = c
            .send(
                method,
                &uri,
                Some(&c.bob),
                Some(json!({"currentTime": 5.0})),
            )
            .await;
        assert_eq!(res.status(), 404, "{method} {uri}");
    }
    let local = c
        .json(
            "POST",
            "/abs/api/session/local",
            &c.bob,
            Some(json!({"libraryItemId": c.i1, "currentTime": 5.0})),
        )
        .await;
    assert_eq!(local["success"], false);
    let none: i64 =
        sqlx::query_scalar(r#"SELECT count(*) FROM playback_states WHERE "userId" = 2"#)
            .fetch_one(&c.pool)
            .await
            .unwrap();
    assert_eq!(none, 0);
}

#[sqlx::test(migrations = false)]
async fn offline_sessions_replay_by_date_and_a_stale_one_is_not_synced(pool: PgPool) {
    let c = ctx(pool).await;
    let now = chrono::Utc::now().timestamp_millis();
    let i1 = c.i1.clone();
    let sessions = |at: i64, time: f64| json!({"sessions": [{"id": "s", "libraryItemId": i1, "currentTime": time, "updatedAt": at}]});
    let cr = &c;
    let sync = |v: Value| async move {
        let c = cr;
        c.json("POST", "/abs/api/session/local-all", &c.alice, Some(v))
            .await["results"][0]
            .clone()
    };
    let first = sync(sessions(now - 60_000, 100.0)).await;
    assert_eq!(
        (
            first["success"].as_bool(),
            first["progressSynced"].as_bool()
        ),
        (Some(true), Some(true))
    );
    let stale = sync(sessions(now - 3_600_000, 10.0)).await;
    assert_eq!(
        (
            stale["success"].as_bool(),
            stale["progressSynced"].as_bool()
        ),
        (Some(true), Some(false))
    );
    let position = |c: &Ctx| {
        let pool = c.pool.clone();
        async move {
            sqlx::query_scalar::<_, f64>(r#"SELECT "positionSeconds" FROM playback_states WHERE "userId" = 1 AND "itemId" = 100"#)
                .fetch_one(&pool)
                .await
                .unwrap()
        }
    };
    assert_eq!(
        position(&c).await,
        100.0,
        "the stale replay changed nothing"
    );
    let future = sync(sessions(now + 86_400_000 * 30, 120.0)).await;
    assert_eq!(future["progressSynced"], true);
    let played: chrono::DateTime<chrono::Utc> = sqlx::query_scalar(
        r#"SELECT "lastPlayedAt" FROM playback_states WHERE "userId" = 1 AND "itemId" = 100"#,
    )
    .fetch_one(&c.pool)
    .await
    .unwrap();
    assert!(
        played <= chrono::Utc::now(),
        "a future updatedAt reads as now"
    );
    let one = c
        .json(
            "POST",
            "/abs/api/session/local",
            &c.alice,
            Some(json!({"libraryItemId": c.i1, "currentTime": 130.0})),
        )
        .await;
    assert_eq!(one["success"], true);
    c.json(
        "PATCH",
        &format!("/abs/api/me/progress/{}", c.i1),
        &c.alice,
        Some(json!({})),
    )
    .await;
    assert_eq!(
        position(&c).await,
        130.0,
        "a PATCH without a position keeps it"
    );
    c.json(
        "PATCH",
        &format!("/abs/api/me/progress/{}", c.i1),
        &c.alice,
        Some(json!({"currentTime": 40.0})),
    )
    .await;
    assert_eq!(position(&c).await, 40.0);
}

#[sqlx::test(migrations = false)]
async fn item_ids_are_opaque_and_a_bare_or_wrong_id_is_not_found(pool: PgPool) {
    let c = ctx(pool).await;
    let wrong = format!("1-{}", "A".repeat(c.i1.len() - 2));
    for id in ["1", wrong.as_str(), "1-"] {
        for (method, uri) in [
            ("GET", format!("/abs/api/items/{id}")),
            ("POST", format!("/abs/api/items/{id}/play")),
            ("GET", format!("/abs/api/items/{id}/file/1/download")),
            ("GET", format!("/abs/api/items/{id}/cover")),
            ("GET", format!("/abs/api/me/progress/{id}")),
            ("PATCH", format!("/abs/api/me/progress/{id}")),
            ("DELETE", format!("/abs/api/me/progress/{id}")),
        ] {
            let res = c.send(method, &uri, Some(&c.alice), Some(json!({}))).await;
            assert_eq!(res.status(), 404, "{method} {uri}");
        }
    }
    let item = c
        .json("GET", &format!("/abs/api/items/{}", c.i1), &c.alice, None)
        .await;
    assert_eq!(item["id"], c.i1.as_str());
    let session = c
        .json(
            "POST",
            &format!("/abs/api/items/{}/play", c.i1),
            &c.alice,
            None,
        )
        .await;
    assert_eq!(session["libraryItemId"], c.i1.as_str());
    c.json(
        "PATCH",
        &format!("/abs/api/me/progress/{}", c.i1),
        &c.alice,
        Some(json!({"currentTime": 10.0})),
    )
    .await;
    let progress = c
        .json(
            "GET",
            &format!("/abs/api/me/progress/{}", c.i1),
            &c.alice,
            None,
        )
        .await;
    assert_eq!(progress["libraryItemId"], c.i1.as_str());
    let cover = c
        .send("GET", &format!("/abs/api/items/{}/cover", c.i1), None, None)
        .await;
    assert_eq!(cover.status(), 404, "no poster, and no credential asked");
    for path in ["/abs/api/session/local", "/abs/api/session/local-all"] {
        let session = json!({"id": "s", "libraryItemId": "1", "currentTime": 5.0});
        let body = if path.ends_with("all") {
            json!({"sessions": [session]})
        } else {
            session
        };
        let out = c.json("POST", path, &c.alice, Some(body)).await;
        let ok = if path.ends_with("all") {
            &out["results"][0]["success"]
        } else {
            &out["success"]
        };
        assert_eq!(ok, false, "{path} refuses a bare libraryItemId");
    }
}

#[sqlx::test(migrations = false)]
async fn a_keyed_cover_serves_without_a_credential_and_a_bare_id_does_not(pool: PgPool) {
    let c = ctx(pool).await;
    let file = Target::media(10, Variant::Poster).file(data_dir(), Size::Full);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, jpeg()).unwrap();
    let ok = c
        .send("GET", &format!("/abs/api/items/{}/cover", c.i1), None, None)
        .await;
    let bare = c.send("GET", "/abs/api/items/1/cover", None, None).await;
    std::fs::remove_file(&file).ok();
    assert_eq!(ok.status(), 200);
    assert_eq!(bare.status(), 404);
}
