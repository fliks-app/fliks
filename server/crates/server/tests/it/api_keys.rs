//! API keys (`device-tokens.md` rules 17-24, `auth.md` rules 88-91): scopes, owner bound, refusals.
use crate::session;
use axum::routing::get;
use axum::{Router, body::Body, http::Request};
use fliks_engine_core::api::ResolveCredentialSource as Source;
use fliks_server::{
    config::Config,
    device_tokens,
    http::auth::{FileBoundAuthed, OptionalAuthed, StreamAuthed},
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

    /// A key of the user holding `jwt` with `scopes`; returns its id and token.
    async fn key(&self, jwt: &str, scopes: Value) -> (i64, String) {
        let (s, made) = self
            .session(
                "POST",
                "/api/device-tokens",
                jwt,
                Some(json!({"name": "k", "kind": "api", "scopes": scopes})),
            )
            .await;
        assert_eq!(s, 201, "{made}");
        (
            made["id"].as_i64().unwrap(),
            made["token"].as_str().unwrap().to_owned(),
        )
    }
}

async fn stream_route(_: StreamAuthed) {}
async fn bound_route(_: FileBoundAuthed) {}
async fn optional_route(_: OptionalAuthed) {}

const COUNTS: &str = "/api/media/counts";

#[sqlx::test(migrations = false)]
async fn a_key_needs_the_scope_and_the_owner_to_keep_it(pool: PgPool) {
    let c = ctx(pool).await;
    let (uid, jwt) = c
        .user("a", json!(["media.read", "requests.create"]), false)
        .await;
    let (_, bare) = c.key(&jwt, json!(["requests.create"])).await;
    assert_eq!(c.key_call(COUNTS, &bare).await, 403, "no scope");
    let (_, key) = c.key(&jwt, json!(["media.read"])).await;
    assert_eq!(c.key_call(COUNTS, &key).await, 200);
    let demoted = c.role("none", json!([])).await;
    sqlx::query(r#"UPDATE users SET "roleId" = $2 WHERE id = $1"#)
        .bind(uid)
        .bind(demoted)
        .execute(&c.pool)
        .await
        .unwrap();
    assert_eq!(c.key_call(COUNTS, &key).await, 403, "owner demoted");
}

#[sqlx::test(migrations = false)]
async fn an_expired_deleted_or_disabled_key_is_401(pool: PgPool) {
    let c = ctx(pool).await;
    let (uid, jwt) = c.user("a", json!(["media.read"]), false).await;
    let (id, key) = c.key(&jwt, json!(["media.read"])).await;
    assert_eq!(c.key_call(COUNTS, &key).await, 200);
    sqlx::query(r#"UPDATE device_tokens SET "expiresAt" = now() - interval '1 minute'"#)
        .execute(&c.pool)
        .await
        .unwrap();
    assert_eq!(c.key_call(COUNTS, &key).await, 401, "expired");
    sqlx::query(r#"UPDATE device_tokens SET "expiresAt" = NULL"#)
        .execute(&c.pool)
        .await
        .unwrap();
    sqlx::query(r#"UPDATE users SET enabled = false WHERE id = $1"#)
        .bind(uid)
        .execute(&c.pool)
        .await
        .unwrap();
    assert_eq!(c.key_call(COUNTS, &key).await, 401, "disabled owner");
    sqlx::query(r#"UPDATE users SET enabled = true WHERE id = $1"#)
        .bind(uid)
        .execute(&c.pool)
        .await
        .unwrap();
    let (s, _) = c
        .session("DELETE", &format!("/api/device-tokens/{id}"), &jwt, None)
        .await;
    assert_eq!(s, 204);
    assert_eq!(c.key_call(COUNTS, &key).await, 401, "deleted");
}

#[sqlx::test(migrations = false)]
async fn a_key_reaches_only_the_routes_that_opted_in(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, jwt) = c.user("a", json!(["media.read"]), false).await;
    let (_, key) = c.key(&jwt, json!(["media.read"])).await;
    let bearer = [("authorization", format!("Bearer {key}"))];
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
        200,
        "no permission needed"
    );
}

#[sqlx::test(migrations = false)]
async fn a_key_travels_in_a_header_never_in_the_url(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, jwt) = c.user("a", json!(["media.read"]), false).await;
    let (_, key) = c.key(&jwt, json!(["media.read"])).await;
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
        ("authorization", format!("Bearer {jwt}")),
    ];
    assert_eq!(
        c.send("GET", COUNTS, &other, None).await.0,
        401,
        "two different credentials"
    );
    assert_eq!(
        c.send("GET", COUNTS, &[("x-api-key", jwt)], None).await.0,
        401,
        "a JWT is no key"
    );
}

#[sqlx::test(migrations = false)]
async fn scopes_are_checked_against_the_owner_and_the_catalogue(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, jwt) = c.user("a", json!(["media.read"]), false).await;
    let (_, admin) = c.user("root", json!([]), true).await;
    for scopes in [
        json!(["media.edit"]),
        json!(["manage:all"]),
        json!(["nope"]),
    ] {
        let (s, body) = c
            .session(
                "POST",
                "/api/device-tokens",
                &jwt,
                Some(json!({"name": "k", "kind": "api", "scopes": scopes})),
            )
            .await;
        assert_eq!(
            (s, body["message"].as_str()),
            (400, Some("device_tokens.error_scope")),
            "{scopes}"
        );
    }
    let (s, _) = c
        .session(
            "POST",
            "/api/device-tokens",
            &jwt,
            Some(json!({"name": "k", "kind": "opds", "scopes": ["media.read"]})),
        )
        .await;
    assert_eq!(s, 400, "scopes only for api");
    let (s, _) = c
        .session(
            "POST",
            "/api/device-tokens",
            &jwt,
            Some(json!({"name": "k", "kind": "api"})),
        )
        .await;
    assert_eq!(s, 400, "scopes required for api");
    let (_, full) = c.key(&admin, json!(["manage:all"])).await;
    assert_eq!(c.key_call(COUNTS, &full).await, 200);
}

#[sqlx::test(migrations = false)]
async fn patch_and_renew_keep_the_key_narrow(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, jwt) = c
        .user("a", json!(["media.read", "media.edit"]), false)
        .await;
    let (id, key) = c.key(&jwt, json!(["media.read"])).await;
    let uri = format!("/api/device-tokens/{id}");
    let (s, row) = c
        .session(
            "PATCH",
            &uri,
            &jwt,
            Some(json!({"name": "n", "scopes": ["media.edit"]})),
        )
        .await;
    assert_eq!((s, row["name"].as_str()), (200, Some("n")));
    assert_eq!(c.key_call(COUNTS, &key).await, 403, "same secret, narrowed");
    let (s, row) = c
        .session(
            "PATCH",
            &uri,
            &jwt,
            Some(json!({"expiresAt": "2999-01-01T00:00:00.000Z"})),
        )
        .await;
    assert_eq!(
        (s, row["expiresAt"].as_str()),
        (200, Some("2999-01-01T00:00:00.000Z"))
    );
    let (s, renewed) = c.session("POST", &format!("{uri}/renew"), &jwt, None).await;
    assert_eq!(s, 201);
    assert_eq!(renewed["scopes"], json!(["media.edit"]));
    assert_eq!(renewed["expiresAt"], "2999-01-01T00:00:00.000Z");
    assert_eq!(
        c.key_call(COUNTS, &key).await,
        401,
        "the old secret is gone"
    );
    let (s, _) = c
        .session(
            "PATCH",
            &uri,
            &jwt,
            Some(json!({"expiresAt": "2000-01-01T00:00:00.000Z"})),
        )
        .await;
    assert_eq!(s, 400, "past expiry");
}

#[sqlx::test(migrations = false)]
async fn the_admin_lists_and_revokes_every_key(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, jwt) = c.user("a", json!(["media.read"]), false).await;
    let (_, admin) = c.user("root", json!(["users.manage"]), false).await;
    let (id, key) = c.key(&jwt, json!(["media.read"])).await;
    assert_eq!(
        c.session("GET", "/api/admin/api-keys", &jwt, None).await.0,
        403
    );
    let (s, list) = c.session("GET", "/api/admin/api-keys", &admin, None).await;
    assert_eq!((s, list[0]["owner"]["username"].as_str()), (200, Some("a")));
    assert_eq!(list[0]["scopes"], json!(["media.read"]));
    let uri = format!("/api/admin/api-keys/{id}");
    assert_eq!(c.session("DELETE", &uri, &admin, None).await.0, 204);
    assert_eq!(c.session("DELETE", &uri, &admin, None).await.0, 404);
    assert_eq!(c.key_call(COUNTS, &key).await, 401);
}

#[sqlx::test(migrations = false)]
async fn a_key_in_the_cookie_or_on_a_media_extractor_is_401(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, jwt) = c.user("a", json!(["media.read"]), false).await;
    let (_, key) = c.key(&jwt, json!(["media.read"])).await;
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
async fn a_demoted_admin_loses_the_manage_all_key(pool: PgPool) {
    let c = ctx(pool).await;
    let (uid, jwt) = c.user("root", json!([]), true).await;
    let (_, key) = c.key(&jwt, json!(["manage:all"])).await;
    assert_eq!(c.key_call(COUNTS, &key).await, 200);
    sqlx::query(r#"UPDATE users SET "isAdmin" = false WHERE id = $1"#)
        .bind(uid)
        .execute(&c.pool)
        .await
        .unwrap();
    assert_eq!(c.key_call(COUNTS, &key).await, 403);
}

#[sqlx::test(migrations = false)]
async fn failed_keys_are_throttled_with_a_retry_after(pool: PgPool) {
    let c = ctx(pool).await;
    let bad = format!("fkd_{}", "0".repeat(64));
    for _ in 0..5 {
        assert_eq!(c.key_call(COUNTS, &bad).await, 401);
    }
    assert_eq!(c.key_call(COUNTS, &bad).await, 429);
}

#[sqlx::test(migrations = false)]
async fn an_api_key_never_opens_the_data_plane(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, jwt) = c.user("a", json!(["media.read"]), false).await;
    let (_, key) = c.key(&jwt, json!(["media.read"])).await;
    for source in [
        Source::Basic,
        Source::Bearer,
        Source::Cookie,
        Source::Path,
        Source::Query,
    ] {
        assert!(
            device_tokens::lookup(&c.pool, &key, source)
                .await
                .unwrap()
                .is_none(),
            "{source:?}"
        );
    }
}

#[sqlx::test(migrations = false)]
async fn scopes_and_expiry_are_for_api_rows_and_the_admin_route_for_api_ids(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, jwt) = c.user("a", json!(["media.read"]), false).await;
    let (_, admin) = c.user("root", json!(["users.manage"]), false).await;
    let (s, opds) = c
        .session(
            "POST",
            "/api/device-tokens",
            &jwt,
            Some(json!({"name": "o", "kind": "opds"})),
        )
        .await;
    assert_eq!(s, 201);
    let id = opds["id"].as_i64().unwrap();
    let (s, _) = c
        .session(
            "PATCH",
            &format!("/api/device-tokens/{id}"),
            &jwt,
            Some(json!({"scopes": ["media.read"]})),
        )
        .await;
    assert_eq!(s, 400);
    let (s, _) = c
        .session(
            "PATCH",
            &format!("/api/device-tokens/{id}"),
            &jwt,
            Some(json!({"expiresAt": null})),
        )
        .await;
    assert_eq!(s, 400);
    let (s, _) = c
        .session("DELETE", &format!("/api/admin/api-keys/{id}"), &admin, None)
        .await;
    assert_eq!(s, 404);
}
