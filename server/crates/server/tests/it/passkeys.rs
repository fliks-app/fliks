//! Passkey registration and sign-in against a software authenticator (P-256, `fmt: none`).
use crate::session;
use axum::{
    Router,
    body::Body,
    http::{HeaderMap, Request},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use fliks_server::{auth, config::Config, settings, state::AppState};
use rcgen::{KeyPair, PKCS_ECDSA_P256_SHA256, SigningKey};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use tower::ServiceExt;

const SECRET: &str = "0123456789abcdef0123456789abcdef";
const ORIGIN: &str = "https://fliks.test";
const PASSWORD: &str = "correct horse";

type Res = (u16, HeaderMap, Value);

struct Ctx {
    app: Router,
    pool: PgPool,
    user: i32,
    token: String,
}

async fn ctx(pool: PgPool) -> Ctx {
    fliks_server::db::migrate(&pool).await.unwrap();
    let st = AppState::new(pool.clone(), Config::from_lookup(|_| None), SECRET);
    let app = Router::new()
        .merge(auth::router())
        .merge(settings::router())
        .with_state(st.clone());
    set(&pool, "public_url", ORIGIN).await;
    let hash = auth::hash_password(PASSWORD.into()).await.unwrap();
    let user: i32 = sqlx::query_scalar(
        r#"INSERT INTO users (username, "passwordHash") VALUES ('ana', $1) RETURNING id"#,
    )
    .bind(hash)
    .fetch_one(&pool)
    .await
    .unwrap();
    let token = format!("Bearer {}", session::token(&st, user, "ana").await);
    Ctx {
        app,
        pool,
        user,
        token,
    }
}

async fn set(pool: &PgPool, key: &str, value: &str) {
    sqlx::query(
        "INSERT INTO app_settings (key, value) VALUES ($1, $2)
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value",
    )
    .bind(key)
    .bind(value)
    .execute(pool)
    .await
    .unwrap();
}

impl Ctx {
    async fn call(&self, method: &str, uri: &str, auth: bool, body: Option<Value>) -> Res {
        let mut req = Request::builder().method(method).uri(uri);
        if auth {
            req = req.header("authorization", &self.token);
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
        let (status, h) = (res.status().as_u16(), res.headers().clone());
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        (
            status,
            h,
            if bytes.is_empty() {
                Value::Null
            } else {
                serde_json::from_slice(&bytes).unwrap()
            },
        )
    }

    /// Registers `key` in the page; returns the finish response.
    async fn register(&self, key: &mut Authenticator) -> Res {
        let (s, _, b) = self
            .call(
                "POST",
                "/api/auth/passkeys/register/start",
                true,
                Some(json!({"currentPassword": PASSWORD})),
            )
            .await;
        assert_eq!(s, 201, "{b}");
        assert_eq!(
            b["publicKey"]["authenticatorSelection"]["residentKey"],
            "required"
        );
        let cred = key.create(&b["publicKey"]);
        self.finish(&b["state"], json!({"credential": cred, "name": "Laptop"}))
            .await
    }

    async fn finish(&self, state: &Value, mut body: Value) -> Res {
        body["state"] = state.clone();
        self.call(
            "POST",
            "/api/auth/passkeys/ceremony/finish",
            false,
            Some(body),
        )
        .await
    }

    /// Starts an in-page login and signs it with `key`; returns the finish response.
    async fn login(&self, key: &Authenticator) -> Res {
        let (s, _, b) = self
            .call(
                "POST",
                "/api/auth/passkeys/login/start",
                false,
                Some(json!({})),
            )
            .await;
        assert_eq!(s, 201, "{b}");
        let cred = key.get(&b["publicKey"]);
        self.finish(&b["state"], json!({"credential": cred})).await
    }
}

/// A platform authenticator: one P-256 key, one credential.
struct Authenticator {
    kp: KeyPair,
    id: Vec<u8>,
    handle: String,
}

fn cbor_bytes(b: &[u8]) -> Vec<u8> {
    let mut out = match b.len() {
        n if n < 24 => vec![0x40 | n as u8],
        n if n < 256 => vec![0x58, n as u8],
        n => vec![0x59, (n >> 8) as u8, n as u8],
    };
    out.extend_from_slice(b);
    out
}

fn cbor_text(s: &str) -> Vec<u8> {
    let mut out = vec![0x60 | s.len() as u8];
    out.extend_from_slice(s.as_bytes());
    out
}

fn client_data(kind: &str, options: &Value) -> Vec<u8> {
    json!({"type": kind, "challenge": options["challenge"], "origin": ORIGIN, "crossOrigin": false})
        .to_string()
        .into_bytes()
}

impl Authenticator {
    fn new() -> Self {
        let mut id = vec![0u8; 16];
        getrandom::fill(&mut id).unwrap();
        Self {
            kp: KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap(),
            id,
            handle: String::new(),
        }
    }

    fn auth_data(&self, rp_id: &str, attested: bool) -> Vec<u8> {
        let mut d = Sha256::digest(rp_id.as_bytes()).to_vec();
        // UP | UV, plus AT when the credential is attached.
        d.push(if attested { 0x45 } else { 0x05 });
        d.extend_from_slice(&0u32.to_be_bytes());
        if attested {
            let raw = self.kp.public_key_raw();
            d.extend_from_slice(&[0u8; 16]);
            d.extend_from_slice(&(self.id.len() as u16).to_be_bytes());
            d.extend_from_slice(&self.id);
            d.extend_from_slice(&[0xa5, 0x01, 0x02, 0x03, 0x26, 0x20, 0x01, 0x21]);
            d.extend(cbor_bytes(&raw[1..33]));
            d.push(0x22);
            d.extend(cbor_bytes(&raw[33..65]));
        }
        d
    }

    fn create(&mut self, options: &Value) -> Value {
        self.handle = options["user"]["id"].as_str().unwrap().into();
        let auth_data = self.auth_data(options["rp"]["id"].as_str().unwrap(), true);
        let mut att = vec![0xa3];
        att.extend(cbor_text("fmt"));
        att.extend(cbor_text("none"));
        att.extend(cbor_text("attStmt"));
        att.push(0xa0);
        att.extend(cbor_text("authData"));
        att.extend(cbor_bytes(&auth_data));
        json!({
            "id": B64.encode(&self.id), "rawId": B64.encode(&self.id), "type": "public-key",
            "response": {
                "clientDataJSON": B64.encode(client_data("webauthn.create", options)),
                "attestationObject": B64.encode(att),
            },
            "clientExtensionResults": {},
        })
    }

    fn get(&self, options: &Value) -> Value {
        let auth_data = self.auth_data(options["rpId"].as_str().unwrap(), false);
        let cd = client_data("webauthn.get", options);
        let mut signed = auth_data.clone();
        signed.extend_from_slice(&Sha256::digest(&cd));
        json!({
            "id": B64.encode(&self.id), "rawId": B64.encode(&self.id), "type": "public-key",
            "response": {
                "authenticatorData": B64.encode(&auth_data),
                "clientDataJSON": B64.encode(&cd),
                "signature": B64.encode(self.kp.sign(&signed).unwrap()),
                "userHandle": self.handle,
            },
            "clientExtensionResults": {},
        })
    }
}

#[sqlx::test]
async fn a_registered_passkey_signs_in_without_a_password(pool: PgPool) {
    let c = ctx(pool).await;
    let (_, _, info) = c.call("GET", "/api/auth/oidc", false, None).await;
    assert_eq!(info["passkeys"], true);
    let mut key = Authenticator::new();
    let (s, _, row) = c.register(&mut key).await;
    assert_eq!(s, 201, "{row}");
    assert_eq!(row["name"], "Laptop");
    assert_eq!(c.register(&mut key).await.0, 401, "an excluded credential");

    let (s, h, body) = c.login(&key).await;
    assert_eq!(s, 201, "{body}");
    assert_eq!(body["user"]["username"], "ana");
    assert!(h.get("set-cookie").is_some());
    let method: String = sqlx::query_scalar(
        r#"SELECT method FROM sessions WHERE "userId" = $1 ORDER BY id DESC LIMIT 1"#,
    )
    .bind(c.user)
    .fetch_one(&c.pool)
    .await
    .unwrap();
    assert_eq!(method, "passkey");
    let (_, _, list) = c.call("GET", "/api/auth/passkeys", true, None).await;
    assert!(list[0]["lastUsedAt"].is_string(), "{list}");

    // A stranger's key under the same credential id fails the signature.
    let forged = Authenticator {
        id: key.id.clone(),
        handle: key.handle.clone(),
        ..Authenticator::new()
    };
    assert_eq!(c.login(&forged).await.0, 401);

    let id = row["id"].as_i64().unwrap();
    let (s, _, _) = c
        .call(
            "PATCH",
            &format!("/api/auth/passkeys/{id}"),
            true,
            Some(json!({"name": " "})),
        )
        .await;
    assert_eq!(s, 400);
    let uri = format!("/api/auth/passkeys/{id}");
    assert_eq!(c.call("DELETE", &uri, true, None).await.0, 204);
    let (s, _, b) = c.login(&key).await;
    assert_eq!((s, b["key"].as_str()), (401, Some("passkey.invalid")));
}

#[sqlx::test]
async fn the_app_signs_in_through_the_handoff_page(pool: PgPool) {
    let c = ctx(pool).await;
    let mut key = Authenticator::new();
    assert_eq!(c.register(&mut key).await.0, 201);
    let verifier = B64.encode([7u8; 32]);
    let challenge = B64.encode(Sha256::digest(verifier.as_bytes()));
    let (s, _, b) = c
        .call(
            "POST",
            "/api/auth/passkeys/login/start",
            false,
            Some(json!({"returnTo": "app", "challenge": challenge})),
        )
        .await;
    assert_eq!(s, 201, "{b}");
    let state = b["state"].as_str().unwrap().to_owned();
    assert_eq!(b["url"], format!("{ORIGIN}/passkey#state={state}"));

    let (_, _, page) = c
        .call(
            "POST",
            "/api/auth/passkeys/ceremony",
            false,
            Some(json!({"state": state})),
        )
        .await;
    assert_eq!(page["kind"], "login");
    let stranger = Authenticator::new();
    let refused = c
        .finish(
            &json!(state),
            json!({"credential": stranger.get(&page["publicKey"])}),
        )
        .await;
    assert_eq!(
        refused.0, 401,
        "a refused passkey leaves the handoff to try again"
    );
    let (s, _, b) = c
        .finish(
            &json!(state),
            json!({"credential": key.get(&page["publicKey"])}),
        )
        .await;
    assert_eq!(s, 200, "{b}");
    let redirect = url::Url::parse(b["redirect"].as_str().unwrap()).unwrap();
    assert_eq!(redirect.scheme(), "media.fliks.app");
    let code = redirect
        .query_pairs()
        .find(|(k, _)| k == "code")
        .unwrap()
        .1
        .into_owned();

    let again = c
        .finish(
            &json!(state),
            json!({"credential": key.get(&page["publicKey"])}),
        )
        .await;
    assert_eq!(again.0, 400, "a verified handoff cannot be finished twice");

    let exchange = |verifier: &str| json!({"state": state, "code": code, "verifier": verifier});
    let path = "/api/auth/passkeys/login/exchange";
    let (s, _, b) = c.call("POST", path, false, Some(exchange(&verifier))).await;
    assert_eq!(s, 201, "{b}");
    assert_eq!(b["user"]["username"], "ana");
    assert_eq!(
        c.call("POST", path, false, Some(exchange(&verifier)))
            .await
            .0,
        400
    );
}

#[sqlx::test]
async fn a_wrong_verifier_ends_the_handoff(pool: PgPool) {
    let c = ctx(pool).await;
    let mut key = Authenticator::new();
    assert_eq!(c.register(&mut key).await.0, 201);
    let challenge = B64.encode(Sha256::digest(B64.encode([7u8; 32]).as_bytes()));
    let (_, _, b) = c
        .call(
            "POST",
            "/api/auth/passkeys/login/start",
            false,
            Some(json!({"returnTo": "app", "challenge": challenge})),
        )
        .await;
    let state = b["state"].clone();
    let (_, _, b) = c
        .finish(&state, json!({"credential": key.get(&b["publicKey"])}))
        .await;
    let redirect = url::Url::parse(b["redirect"].as_str().unwrap()).unwrap();
    let code = redirect.query_pairs().find(|(k, _)| k == "code").unwrap().1;
    let body = json!({"state": state, "code": code, "verifier": B64.encode([8u8; 32])});
    let path = "/api/auth/passkeys/login/exchange";
    assert_eq!(c.call("POST", path, false, Some(body.clone())).await.0, 401);
    assert_eq!(c.call("POST", path, false, Some(body)).await.0, 400);
}

#[sqlx::test]
async fn policies_close_passkey_sign_in(pool: PgPool) {
    let c = ctx(pool).await;
    let mut key = Authenticator::new();
    let (s, _, _) = c
        .call(
            "POST",
            "/api/auth/passkeys/register/start",
            true,
            Some(json!({})),
        )
        .await;
    assert_eq!(s, 400, "the current password is required");
    assert_eq!(c.register(&mut key).await.0, 201);

    set(&c.pool, "password_login", "admins").await;
    let (s, _, b) = c.login(&key).await;
    assert_eq!((s, b["key"].as_str()), (401, Some("passkey.disabled")));
    set(&c.pool, "password_login", "everyone").await;

    set(&c.pool, "passkey_login", "false").await;
    let (_, _, info) = c.call("GET", "/api/auth/oidc", false, None).await;
    assert_eq!(info["passkeys"], false);
    let (s, _, b) = c
        .call(
            "POST",
            "/api/auth/passkeys/login/start",
            false,
            Some(json!({})),
        )
        .await;
    assert_eq!((s, b["key"].as_str()), (403, Some("passkey.disabled")));
    let (_, _, list) = c.call("GET", "/api/auth/passkeys", true, None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);

    set(&c.pool, "passkey_login", "true").await;
    set(&c.pool, "public_url", "http://192.168.1.10:3000").await;
    let (s, _, _) = c
        .call(
            "POST",
            "/api/auth/passkeys/login/start",
            false,
            Some(json!({})),
        )
        .await;
    assert_eq!(s, 403);
}

#[sqlx::test]
async fn the_app_adds_a_passkey_through_the_handoff_page(pool: PgPool) {
    let c = ctx(pool).await;
    let mut key = Authenticator::new();
    let start = |return_to: &str| json!({"currentPassword": PASSWORD, "returnTo": return_to});
    let path = "/api/auth/passkeys/register/start";
    assert_eq!(c.call("POST", path, true, Some(start("web"))).await.0, 400);
    let (_, _, first) = c.call("POST", path, true, Some(start("app"))).await;
    let (s, _, b) = c.call("POST", path, true, Some(start("app"))).await;
    assert_eq!(s, 201, "{b}");
    let stale = c
        .finish(
            &first["state"],
            json!({"credential": key.create(&first["publicKey"])}),
        )
        .await;
    assert_eq!(stale.0, 400, "one pending registration per user");

    let (s, _, done) = c
        .finish(
            &b["state"],
            json!({"credential": key.create(&b["publicKey"])}),
        )
        .await;
    assert_eq!(s, 200, "{done}");
    assert!(
        done["redirect"]
            .as_str()
            .unwrap()
            .starts_with("media.fliks.app:/oidc/complete?")
    );
    let (_, _, list) = c.call("GET", "/api/auth/passkeys", true, None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);

    let body = json!({"state": b["state"], "code": "x", "verifier": B64.encode([7u8; 32])});
    let (s, _, _) = c
        .call(
            "POST",
            "/api/auth/passkeys/login/exchange",
            false,
            Some(body),
        )
        .await;
    assert_eq!(s, 400, "a registration state never signs in");
}

#[sqlx::test]
async fn only_the_owner_or_an_admin_removes_a_passkey(pool: PgPool) {
    let c = ctx(pool).await;
    let mut key = Authenticator::new();
    let (_, _, row) = c.register(&mut key).await;
    let id = row["id"].as_i64().unwrap();

    let st = AppState::new(c.pool.clone(), Config::from_lookup(|_| None), SECRET);
    let other: i32 =
        sqlx::query_scalar(r#"INSERT INTO users (username) VALUES ('bo') RETURNING id"#)
            .fetch_one(&c.pool)
            .await
            .unwrap();
    let bo = format!("Bearer {}", session::token(&st, other, "bo").await);
    let as_bo = |method: &str, uri: String| {
        Request::builder()
            .method(method)
            .uri(uri)
            .header("authorization", &bo)
            .body(Body::empty())
            .unwrap()
    };
    let app = c.app.clone();
    let status = |req: Request<Body>| {
        let app = app.clone();
        async move { app.oneshot(req).await.unwrap().status().as_u16() }
    };
    assert_eq!(
        status(as_bo("DELETE", format!("/api/auth/passkeys/{id}"))).await,
        404
    );
    let admin_uri = format!("/api/users/{}/passkeys/{id}", c.user);
    assert_eq!(status(as_bo("DELETE", admin_uri.clone())).await, 403);

    let admin: i32 = sqlx::query_scalar(
        r#"INSERT INTO users (username, "isAdmin") VALUES ('root', true) RETURNING id"#,
    )
    .fetch_one(&c.pool)
    .await
    .unwrap();
    let root = format!("Bearer {}", session::token(&st, admin, "root").await);
    let as_root = |method: &str, uri: String| {
        Request::builder()
            .method(method)
            .uri(uri)
            .header("authorization", &root)
            .body(Body::empty())
            .unwrap()
    };
    let res = c
        .app
        .clone()
        .oneshot(as_root("GET", format!("/api/users/{}/passkeys", c.user)))
        .await
        .unwrap();
    assert_eq!(res.status().as_u16(), 200);
    assert_eq!(status(as_root("DELETE", admin_uri)).await, 204);

    let mut again = Authenticator::new();
    assert_eq!(c.register(&mut again).await.0, 201);
    sqlx::query("UPDATE users SET enabled = false WHERE id = $1")
        .bind(c.user)
        .execute(&c.pool)
        .await
        .unwrap();
    let (s, _, b) = c.login(&again).await;
    assert_eq!(
        (s, b["key"].as_str()),
        (401, Some("login.account_disabled"))
    );
}
