//! System API keys (`api-keys.md`, `auth.md` rules 88-91): admin managed, scopes, libraries, refusals.
use crate::session;
use axum::routing::get;
use axum::{Router, body::Body, http::Request};
use fliks_server::{
    api_keys,
    config::Config,
    device_tokens, events,
    http::auth::{FileBoundAuthed, OptionalAuthed, StreamAuthed},
    requests,
    state::AppState,
    system,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

const SECRET: &str = "0123456789abcdef0123456789abcdef";

struct Ctx {
    app: Router,
    st: AppState,
    pool: PgPool,
}

async fn ctx(pool: PgPool) -> Ctx {
    fliks_server::db::migrate(&pool).await.unwrap();
    let st = AppState::new(pool.clone(), Config::from_lookup(|_| None), SECRET);
    let app = system::api()
        .merge(fliks_server::media::router())
        .merge(device_tokens::router())
        .merge(api_keys::router())
        .merge(requests::router())
        .merge(events::router())
        .route("/t/stream", get(stream_route))
        .route("/t/bound", get(bound_route))
        .route("/t/optional", get(optional_route))
        .with_state(st.clone());
    Ctx { app, st, pool }
}

impl Ctx {
    async fn role(&self, name: &str, perms: Value) -> i32 {
        sqlx::query_scalar(r#"INSERT INTO roles (name, permissions) VALUES ($1, $2) RETURNING id"#)
            .bind(name)
            .bind(perms)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    /// A user with `perms` (an admin when `admin`), and a session token of it.
    async fn user(&self, name: &str, perms: Value, admin: bool) -> (i32, String) {
        let role = self.role(&format!("r-{name}"), perms).await;
        let id: i32 = sqlx::query_scalar(
            r#"INSERT INTO users (username, "roleId", "isAdmin") VALUES ($1, $2, $3) RETURNING id"#,
        )
        .bind(name)
        .bind(role)
        .bind(admin)
        .fetch_one(&self.pool)
        .await
        .unwrap();
        (id, session::token(&self.st, id, name).await)
    }

    async fn send(
        &self,
        method: &str,
        uri: &str,
        headers: &[(&str, String)],
        body: Option<Value>,
    ) -> (u16, Value) {
        let mut req = Request::builder().method(method).uri(uri);
        for (k, v) in headers {
            req = req.header(*k, v);
        }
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

    async fn session(
        &self,
        method: &str,
        uri: &str,
        jwt: &str,
        body: Option<Value>,
    ) -> (u16, Value) {
        self.send(
            method,
            uri,
            &[("authorization", format!("Bearer {jwt}"))],
            body,
        )
        .await
    }

    async fn key_call(&self, uri: &str, key: &str) -> u16 {
        self.send(
            "GET",
            uri,
            &[("authorization", format!("Bearer {key}"))],
            None,
        )
        .await
        .0
    }

    /// A key made by the admin session `jwt` with `scopes` over `libraries`; returns its id and token.
    async fn key(&self, jwt: &str, scopes: Value, libraries: Value) -> (i64, String) {
        let (s, made) = self
            .session(
                "POST",
                KEYS,
                jwt,
                Some(json!({"name": "k", "scopes": scopes, "libraryIds": libraries})),
            )
            .await;
        assert_eq!(s, 201, "{made}");
        (
            made["id"].as_i64().unwrap(),
            made["token"].as_str().unwrap().to_owned(),
        )
    }

    /// Libraries 1 and 2 holding media 10 and 11.
    async fn media(&self) {
        sqlx::raw_sql(
            r#"INSERT INTO libraries (id, name) VALUES (1, 'L1'), (2, 'L2');
               INSERT INTO media (id, title, type, "libraryId", "folderName")
                 VALUES (10, 'Alpha', 'movie', 1, 'a'), (11, 'Beta', 'movie', 2, 'b');"#,
        )
        .execute(&self.pool)
        .await
        .unwrap();
    }
}

async fn stream_route(_: StreamAuthed) {}
async fn bound_route(_: FileBoundAuthed) {}
async fn optional_route(_: OptionalAuthed) {}

const COUNTS: &str = "/api/media/counts";
const KEYS: &str = "/api/admin/api-keys";

#[sqlx::test(migrations = false)]
async fn only_an_unlimited_admin_manages_keys(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, manager) = c
        .user("m", json!(["users.manage", "settings.access"]), false)
        .await;
    let (_, root) = c.user("root", json!([]), true).await;
    let (_, full) = c.user("full", json!(["manage:all"]), false).await;
    let body = json!({"name": "k", "scopes": ["media.read"], "libraryIds": []});
    assert_eq!(c.session("GET", KEYS, &manager, None).await.0, 403);
    assert_eq!(
        c.session("POST", KEYS, &manager, Some(body.clone()))
            .await
            .0,
        403
    );
    assert_eq!(c.session("POST", KEYS, &full, Some(body)).await.0, 201);
    let (s, list) = c.session("GET", KEYS, &root, None).await;
    assert_eq!(s, 200);
    assert_eq!(list[0]["scopes"], json!(["media.read"]));
    assert_eq!(list[0]["libraryIds"], json!([]));
    assert!(list[0].get("owner").is_none() && list[0].get("token").is_none());
}

#[sqlx::test(migrations = false)]
async fn scopes_come_from_the_catalogue_and_libraries_must_exist(pool: PgPool) {
    let c = ctx(pool).await;
    c.media().await;
    let (_, root) = c.user("root", json!([]), true).await;
    let (s, body) = c
        .session(
            "POST",
            KEYS,
            &root,
            Some(json!({"name": "k", "scopes": ["nope"], "libraryIds": []})),
        )
        .await;
    assert_eq!(
        (s, body["message"].as_str()),
        (400, Some("api_keys.error_scope"))
    );
    let (s, body) = c
        .session(
            "POST",
            KEYS,
            &root,
            Some(json!({"name": "k", "scopes": ["media.read"], "libraryIds": [9]})),
        )
        .await;
    assert_eq!(
        (s, body["message"].as_str()),
        (400, Some("api_keys.error_library"))
    );
    let (s, _) = c
        .session(
            "POST",
            KEYS,
            &root,
            Some(json!({"name": "k", "scopes": [], "libraryIds": []})),
        )
        .await;
    assert_eq!(s, 400, "scopes required");
    let (s, _) = c
        .session(
            "POST",
            KEYS,
            &root,
            Some(json!({"name": "k", "scopes": ["media.read"], "libraryIds": [], "expiresAt": "2000-01-01T00:00:00.000Z"})),
        )
        .await;
    assert_eq!(s, 400, "past expiry");
    let (_, key) = c
        .key(&root, json!(["manage:all", "manage:all"]), json!([1, 1]))
        .await;
    let (_, list) = c.session("GET", KEYS, &root, None).await;
    assert_eq!(list[0]["scopes"], json!(["manage:all"]));
    assert_eq!(list[0]["libraryIds"], json!([1]));
    assert_eq!(c.key_call(COUNTS, &key).await, 200);
}

#[sqlx::test(migrations = false)]
async fn a_key_holds_its_scopes_only_and_outlives_its_creator(pool: PgPool) {
    let c = ctx(pool).await;
    let (uid, root) = c.user("root", json!([]), true).await;
    let (_, bare) = c.key(&root, json!(["requests.create"]), json!([])).await;
    assert_eq!(c.key_call(COUNTS, &bare).await, 403, "no scope");
    let (_, key) = c.key(&root, json!(["media.read"]), json!([])).await;
    assert_eq!(c.key_call(COUNTS, &key).await, 200);
    assert_eq!(
        c.key_call("/api/system/health", &key).await,
        403,
        "no settings scope"
    );
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(uid)
        .execute(&c.pool)
        .await
        .unwrap();
    assert_eq!(c.key_call(COUNTS, &key).await, 200, "no owner");
}

#[sqlx::test(migrations = false)]
async fn a_key_sees_the_media_of_its_libraries_only(pool: PgPool) {
    let c = ctx(pool).await;
    c.media().await;
    let (_, root) = c.user("root", json!([]), true).await;
    let (_, key) = c.key(&root, json!(["media.read"]), json!([1])).await;
    assert_eq!(c.key_call("/api/media/10", &key).await, 200);
    assert_eq!(c.key_call("/api/media/11", &key).await, 404);
    let bearer = [("authorization", format!("Bearer {key}"))];
    let (s, page) = c.send("GET", "/api/media", &bearer, None).await;
    assert_eq!(s, 200);
    let ids: Vec<i64> = page["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_i64().unwrap())
        .collect();
    assert_eq!(ids, [10]);
    let (s, page) = c
        .send("GET", "/api/media?onlyWatched=true", &bearer, None)
        .await;
    assert_eq!(
        (s, page["total"].as_i64()),
        (200, Some(0)),
        "a key has watched nothing"
    );
    let (_, none) = c.key(&root, json!(["media.read"]), json!([])).await;
    assert_eq!(c.key_call("/api/media/10", &none).await, 404);
}

#[sqlx::test(migrations = false)]
async fn an_expired_or_deleted_key_is_401(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, root) = c.user("root", json!([]), true).await;
    let (id, key) = c.key(&root, json!(["media.read"]), json!([])).await;
    assert_eq!(c.key_call(COUNTS, &key).await, 200);
    sqlx::query(r#"UPDATE api_keys SET "expiresAt" = now() - interval '1 minute'"#)
        .execute(&c.pool)
        .await
        .unwrap();
    assert_eq!(c.key_call(COUNTS, &key).await, 401, "expired");
    let (_, list) = c.session("GET", KEYS, &root, None).await;
    assert_eq!(list.as_array().unwrap().len(), 1, "still listed");
    let uri = format!("{KEYS}/{id}");
    assert_eq!(c.session("DELETE", &uri, &root, None).await.0, 204);
    assert_eq!(c.session("DELETE", &uri, &root, None).await.0, 404);
    assert_eq!(c.key_call(COUNTS, &key).await, 401, "deleted");
}

#[sqlx::test(migrations = false)]
async fn patch_and_renew_change_the_key_in_place(pool: PgPool) {
    let c = ctx(pool).await;
    c.media().await;
    let (_, root) = c.user("root", json!([]), true).await;
    let (id, key) = c.key(&root, json!(["media.read"]), json!([1])).await;
    let uri = format!("{KEYS}/{id}");
    let (s, row) = c
        .session(
            "PATCH",
            &uri,
            &root,
            Some(json!({"name": "n", "libraryIds": [2]})),
        )
        .await;
    assert_eq!(
        (s, row["name"].as_str(), &row["libraryIds"]),
        (200, Some("n"), &json!([2]))
    );
    assert_eq!(
        c.key_call("/api/media/10", &key).await,
        404,
        "same secret, moved"
    );
    assert_eq!(c.key_call("/api/media/11", &key).await, 200);
    let (s, _) = c
        .session(
            "PATCH",
            &uri,
            &root,
            Some(json!({"scopes": ["media.edit"]})),
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(c.key_call(COUNTS, &key).await, 403, "narrowed");
    let (s, row) = c
        .session(
            "PATCH",
            &uri,
            &root,
            Some(json!({"expiresAt": "2999-01-01T00:00:00.000Z"})),
        )
        .await;
    assert_eq!(
        (s, row["expiresAt"].as_str()),
        (200, Some("2999-01-01T00:00:00.000Z"))
    );
    let (s, renewed) = c
        .session("POST", &format!("{uri}/renew"), &root, None)
        .await;
    assert_eq!(s, 201);
    assert_eq!(renewed["scopes"], json!(["media.edit"]));
    assert_eq!(renewed["libraryIds"], json!([2]));
    assert_eq!(renewed["expiresAt"], "2999-01-01T00:00:00.000Z");
    assert!(renewed["token"].as_str().unwrap().starts_with("fka_"));
    assert_eq!(
        c.key_call(COUNTS, &key).await,
        401,
        "the old secret is gone"
    );
    let (s, row) = c
        .session("PATCH", &uri, &root, Some(json!({"expiresAt": null})))
        .await;
    assert_eq!((s, &row["expiresAt"]), (200, &Value::Null));
    assert_eq!(
        c.session(
            "PATCH",
            &format!("{KEYS}/999"),
            &root,
            Some(json!({"name": "x"}))
        )
        .await
        .0,
        404
    );
}

#[sqlx::test(migrations = false)]
async fn a_key_reaches_only_the_routes_that_opted_in(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, root) = c.user("root", json!([]), true).await;
    let (_, key) = c.key(&root, json!(["manage:all"]), json!([])).await;
    let bearer = [("authorization", format!("Bearer {key}"))];
    let (s, body) = c.send("GET", KEYS, &bearer, None).await;
    assert_eq!(
        (s, body["message"].as_str()),
        (403, Some("session_token_required")),
        "keys never manage keys"
    );
    let (s, body) = c.send("GET", "/api/device-tokens", &bearer, None).await;
    assert_eq!(
        (s, body["message"].as_str()),
        (403, Some("session_token_required"))
    );
    assert_eq!(
        c.send("GET", "/api/counts", &bearer, None).await.0,
        401,
        "Authed route"
    );
    assert_eq!(
        c.send("GET", "/api/system/version", &bearer, None).await.0,
        200
    );
}

#[sqlx::test(migrations = false)]
async fn a_key_travels_in_a_header_never_in_the_url(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, root) = c.user("root", json!([]), true).await;
    let (_, key) = c.key(&root, json!(["media.read"]), json!([])).await;
    assert_eq!(
        c.send("GET", COUNTS, &[("x-api-key", key.clone())], None)
            .await
            .0,
        200
    );
    assert_eq!(
        c.send("GET", &format!("{COUNTS}?token={key}"), &[], None)
            .await
            .0,
        401
    );
    let other = [
        ("x-api-key", key.clone()),
        ("authorization", format!("Bearer {root}")),
    ];
    assert_eq!(
        c.send("GET", COUNTS, &other, None).await.0,
        401,
        "two different credentials"
    );
    assert_eq!(
        c.send("GET", COUNTS, &[("x-api-key", root)], None).await.0,
        401,
        "a JWT is no key"
    );
}

#[sqlx::test(migrations = false)]
async fn a_key_in_the_cookie_or_on_a_media_extractor_is_401(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, root) = c.user("root", json!([]), true).await;
    let (_, key) = c.key(&root, json!(["media.read"]), json!([])).await;
    let cookie = [("cookie", format!("fliks_access={key}"))];
    assert_eq!(c.send("GET", COUNTS, &cookie, None).await.0, 401, "cookie");
    for uri in ["/t/stream", "/t/bound", "/t/optional", "/api/counts"] {
        let bearer = [("authorization", format!("Bearer {key}"))];
        assert_eq!(c.send("GET", uri, &bearer, None).await.0, 401, "{uri}");
        let header = [("x-api-key", key.clone())];
        assert_eq!(c.send("GET", uri, &header, None).await.0, 401, "{uri}");
    }
}

#[sqlx::test(migrations = false)]
async fn failed_keys_are_throttled_with_a_retry_after(pool: PgPool) {
    let c = ctx(pool).await;
    let bad = format!("fka_{}", "0".repeat(64));
    for _ in 0..5 {
        assert_eq!(c.key_call(COUNTS, &bad).await, 401);
    }
    assert_eq!(c.key_call(COUNTS, &bad).await, 429);
}

#[sqlx::test(migrations = false)]
async fn a_device_token_is_no_api_key(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, root) = c.user("root", json!([]), true).await;
    let (s, opds) = c
        .session(
            "POST",
            "/api/device-tokens",
            &root,
            Some(json!({"name": "o", "kind": "opds"})),
        )
        .await;
    assert_eq!(s, 201);
    let token = opds["token"].as_str().unwrap();
    assert_eq!(c.key_call(COUNTS, token).await, 401);
    assert_eq!(
        c.send("GET", COUNTS, &[("x-api-key", token.to_owned())], None)
            .await
            .0,
        401
    );
    let (s, _) = c
        .session(
            "POST",
            "/api/device-tokens",
            &root,
            Some(json!({"name": "a", "kind": "api"})),
        )
        .await;
    assert_eq!(s, 400, "no api kind");
}

/// Requests of `root` on libraries 1, 1 and 2; the second names media 11 of library 2.
async fn requests_fixture(c: &Ctx) {
    sqlx::raw_sql(
        r#"INSERT INTO media_external_ids ("mediaId", kind, provider, value) VALUES (11, 'movie', 'tmdb', '71');
           INSERT INTO requests ("userId", kind, "mediaType", provider, "externalId", title, status, "libraryId")
             SELECT u.id, 'add', 'movie', 'tmdb', r.ext, r.title, 'pending', r.lib
             FROM users u, (VALUES ('70', 'R1', 1), ('71', 'R1b', 1), ('72', 'R2', 2)) AS r(ext, title, lib)
             WHERE u.username = 'root';"#,
    )
    .execute(&c.pool)
    .await
    .unwrap();
}

#[sqlx::test(migrations = false)]
async fn a_key_lists_the_requests_of_its_libraries_only(pool: PgPool) {
    let c = ctx(pool).await;
    c.media().await;
    let (_, root) = c.user("root", json!([]), true).await;
    requests_fixture(&c).await;
    let (_, body) = c.session("GET", "/api/requests", &root, None).await;
    assert_eq!(body["total"], 3);
    assert_eq!(
        body["data"][1]["media"]["id"], 11,
        "a session sees every media"
    );
    for scopes in [json!(["manage:all"]), json!(["requests.manage"])] {
        let (_, key) = c.key(&root, scopes.clone(), json!([1])).await;
        let bearer = [("authorization", format!("Bearer {key}"))];
        let (s, body) = c.send("GET", "/api/requests", &bearer, None).await;
        let rows = body["data"].as_array().unwrap();
        let titles: Vec<&str> = rows.iter().map(|r| r["title"].as_str().unwrap()).collect();
        assert_eq!(
            (s, titles, &body["total"]),
            (200, vec!["R1", "R1b"], &json!(2)),
            "{scopes}"
        );
        assert_eq!(
            rows[1]["media"],
            Value::Null,
            "media 11 is outside the key's libraries"
        );
    }
    let (_, key) = c.key(&root, json!(["requests.create"]), json!([1])).await;
    assert_eq!(c.key_call("/api/requests", &key).await, 403);
}

#[sqlx::test(migrations = false)]
async fn a_key_reads_the_status_of_its_libraries_only(pool: PgPool) {
    let c = ctx(pool).await;
    c.media().await;
    let (_, root) = c.user("root", json!([]), true).await;
    requests_fixture(&c).await;
    sqlx::raw_sql(
        r#"INSERT INTO library_folders ("libraryId", path) VALUES (1, '/nonexistent/one'), (2, '/nonexistent/two')"#,
    )
    .execute(&c.pool)
    .await
    .unwrap();
    let (_, key) = c.key(&root, json!(["settings.access"]), json!([1])).await;
    let bearer = [("authorization", format!("Bearer {key}"))];
    let labels = |b: &Value| -> Vec<String> {
        b["diskSpace"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| d["label"].as_str().unwrap().to_owned())
            .collect()
    };
    let (_, all) = c.session("GET", "/api/system/stats", &root, None).await;
    assert_eq!(
        (&all["movies"], &all["pendingRequests"], labels(&all)),
        (&json!(2), &json!(3), vec!["L1".to_owned(), "L2".to_owned()])
    );
    let (s, mine) = c.send("GET", "/api/system/stats", &bearer, None).await;
    assert_eq!(
        (s, &mine["movies"], &mine["pendingRequests"], labels(&mine)),
        (200, &json!(1), &json!(2), vec!["L1".to_owned()])
    );
    let fs_labels = |b: &Value| -> Vec<String> {
        b["filesystems"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| d["label"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(fs_labels(&all), ["L1", "L2"]);
    assert_eq!(fs_labels(&mine), ["L1"]);

    for (kind, media, subject) in [
        (
            "Identify",
            Some(10),
            Some(json!({"title": "t", "mediaId": 10})),
        ),
        (
            "Identify",
            Some(11),
            Some(json!({"title": "t", "mediaId": 11})),
        ),
        ("Rescan", None, None),
        ("MediaMove", None, Some(json!({"title": "t"}))),
    ] {
        sqlx::query(
            r#"WITH n AS (SELECT nextval(pg_get_serial_sequence('tasks', 'id')) AS id)
               INSERT INTO tasks (id, "rootId", kind, lane, "mediaId", subject, state, position, "originKind", "notBefore")
               SELECT id, id, $1, $1 || id, $2, $3, 'queued', id, 'system', now() + interval '1 hour' FROM n"#,
        )
        .bind(kind)
        .bind(media)
        .bind(subject)
        .execute(&c.st.db)
        .await
        .unwrap();
    }
    let ids = |b: &Value| -> Vec<String> {
        b["data"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["id"].as_str().unwrap().to_owned())
            .collect()
    };
    let (_, all) = c.session("GET", "/api/system/activity", &root, None).await;
    assert_eq!(
        ids(&all),
        ["Identify:10", "Identify:11", "Rescan:0", "MediaMove:0"]
    );
    let (s, mine) = c.send("GET", "/api/system/activity", &bearer, None).await;
    assert_eq!(
        (s, ids(&mine), &mine["total"]),
        (200, vec!["Identify:10".to_owned()], &json!(1))
    );
}
