//! The connected Gmail account (`docs/spec/email-devices.md` rules 16-22), against a fake Google.
use crate::{email_devices::smtp, session};
use axum::{
    Form, Json, Router,
    body::{Body, Bytes},
    extract::State,
    http::{HeaderMap, Request, StatusCode},
    routing::post,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use fliks_server::{config::Config, email, settings, state::AppState, sync::MutexExt};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tower::ServiceExt;

const SECRET: &str = "0123456789abcdef0123456789abcdef";
const SCOPES: &str = "openid https://www.googleapis.com/auth/gmail.send";

type Params = HashMap<String, String>;

/// What Google answers next, and what it was asked.
#[derive(Default)]
struct World {
    scope: Option<&'static str>,
    /// The `error` of the next refreshes.
    refuse: Option<(u16, &'static str)>,
    rotate: bool,
    /// Access tokens the Gmail API no longer takes.
    expired: Vec<String>,
    refreshes: Vec<String>,
    exchanges: Vec<Params>,
    revoked: Vec<String>,
    mails: Vec<String>,
}

type Shared = Arc<Mutex<World>>;

async fn token(State(w): State<Shared>, Form(f): Form<Params>) -> (StatusCode, Json<Value>) {
    assert_eq!(
        (&*f["client_id"], &*f["client_secret"]),
        ("app-id", "app-secret")
    );
    // Long enough for a second sender to ask meanwhile.
    tokio::time::sleep(std::time::Duration::from_millis(30)).await;
    let mut w = w.lock_clean();
    if f["grant_type"] == "authorization_code" {
        let bad = f["code"] != "good";
        let claims = URL_SAFE_NO_PAD.encode(json!({"email": "me@gmail.com"}).to_string());
        w.exchanges.push(f);
        if bad {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({"error": "invalid_grant"})),
            );
        }
        return (
            StatusCode::OK,
            Json(json!({
                "access_token": "first", "expires_in": 3599, "refresh_token": "refresh-1",
                "scope": w.scope.unwrap_or(SCOPES), "id_token": format!("h.{claims}.s"),
            })),
        );
    }
    w.refreshes.push(f["refresh_token"].clone());
    if let Some((status, error)) = w.refuse {
        let status = StatusCode::from_u16(status).unwrap();
        return (status, Json(json!({"error": error})));
    }
    let n = w.refreshes.len();
    let mut answer = json!({"access_token": format!("access-{n}"), "expires_in": 3599});
    if w.rotate {
        answer["refresh_token"] = json!("refresh-2");
    }
    (StatusCode::OK, Json(answer))
}

async fn send(State(w): State<Shared>, h: HeaderMap, body: Bytes) -> (StatusCode, Json<Value>) {
    let mut w = w.lock_clean();
    assert_eq!(h["content-type"], "message/rfc822");
    let bearer = h["authorization"].to_str().unwrap()[7..].to_owned();
    if w.expired.contains(&bearer) {
        return (StatusCode::UNAUTHORIZED, Json(json!({})));
    }
    w.mails.push(String::from_utf8(body.to_vec()).unwrap());
    (StatusCode::OK, Json(json!({"id": "1"})))
}

async fn revoke(State(w): State<Shared>, Form(f): Form<Params>) {
    w.lock_clean().revoked.push(f["token"].clone());
}

struct Ctx {
    st: AppState,
    app: Router,
    world: Shared,
    admin: String,
    other_admin: String,
    user: String,
}

async fn ctx(pool: PgPool) -> Ctx {
    fliks_server::db::migrate(&pool).await.unwrap();
    let world = Shared::default();
    let google = Router::new()
        .route("/token", post(token))
        .route("/send", post(send))
        .route("/revoke", post(revoke))
        .with_state(world.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, google).await });
    sqlx::raw_sql(
        r#"INSERT INTO roles (id, name, permissions, "isDefault") VALUES (1, 'R', '["settings.access"]', false);
           INSERT INTO users (id, username, "isAdmin", "roleId") VALUES
             (1, 'admin', true, NULL), (2, 'boss', true, NULL), (3, 'a', false, 1);"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let mut st = AppState::new(pool, Config::from_lookup(|_| None), SECRET);
    st.google = Arc::new(email::Google::fake(SECRET, &base));
    Ctx {
        admin: session::token(&st, 1, "admin").await,
        other_admin: session::token(&st, 2, "boss").await,
        user: session::token(&st, 3, "a").await,
        app: email::router()
            .merge(settings::router())
            .with_state(st.clone()),
        st,
        world,
    }
}

impl Ctx {
    async fn call(&self, method: &str, uri: &str, token: &str, body: Value) -> (u16, Value) {
        let req = Request::builder()
            .method(method)
            .uri(uri)
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let res = self.app.clone().oneshot(req).await.unwrap();
        let status = res.status().as_u16();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or_default())
    }

    async fn start(&self) -> String {
        let (s, b) = self
            .call(
                "POST",
                "/api/email/account/connect",
                &self.admin,
                json!({"origin": "http://192.168.1.20:3000"}),
            )
            .await;
        assert_eq!(s, 200, "{b}");
        b["state"].as_str().unwrap().to_owned()
    }

    async fn finish(&self, token: &str, state: &str, code: &str) -> (u16, Value) {
        let body = json!({"state": state, "code": code});
        self.call("POST", "/api/email/account/finish", token, body)
            .await
    }

    async fn connect(&self) {
        let state = self.start().await;
        let (s, b) = self.finish(&self.admin, &state, "good").await;
        assert_eq!(
            (s, b),
            (
                200,
                json!({"googleAvailable": true, "address": "me@gmail.com", "disconnected": false})
            )
        );
    }

    async fn test_mail(&self) -> Value {
        let to = json!({"to": "you@example.com"});
        self.call("POST", "/api/email/test", &self.admin, to)
            .await
            .1
    }

    async fn account(&self) -> Value {
        self.call("GET", "/api/email/account", &self.admin, json!(null))
            .await
            .1
    }

    async fn stored(&self, key: &str) -> Option<String> {
        settings::text(&self.st.db, key).await.unwrap()
    }
}

#[sqlx::test(migrations = false)]
async fn an_admin_connects_sends_and_disconnects(pool: PgPool) {
    let c = ctx(pool).await;
    let body = json!({"origin": "http://192.168.1.20:3000"});
    let (s, b) = c
        .call("POST", "/api/email/account/connect", &c.admin, body)
        .await;
    assert_eq!(s, 200);
    let url = reqwest::Url::parse(b["url"].as_str().unwrap()).unwrap();
    let q: Params = url.query_pairs().into_owned().collect();
    assert_eq!(url.host_str(), Some("accounts.google.com"));
    assert_eq!(q["redirect_uri"], "https://fliks.media/oauth/google");
    assert_eq!(q["access_type"], "offline");
    let state: Value =
        serde_json::from_slice(&URL_SAFE_NO_PAD.decode(&q["state"]).unwrap()).unwrap();
    assert_eq!(state["origin"], "http://192.168.1.20:3000");

    let (s, _) = c.finish(&c.admin, &q["state"], " good ").await;
    assert_eq!(s, 200);
    {
        use sha2::Digest;
        let w = c.world.lock_clean();
        let verifier = &w.exchanges[0]["code_verifier"];
        let hash = URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(verifier));
        assert_eq!(hash, q["code_challenge"]);
    }
    assert!(
        !c.stored("mail_account_token")
            .await
            .unwrap()
            .contains("refresh")
    );
    let (_, all) = c.call("GET", "/api/settings", &c.admin, json!(null)).await;
    assert!(all.get("mail_account_token").is_none(), "{all}");

    assert_eq!(c.test_mail().await["ok"], true);
    {
        let w = c.world.lock_clean();
        assert!(
            w.mails[0].contains("From: Fliks <me@gmail.com>"),
            "{}",
            w.mails[0]
        );
        assert!(w.mails[0].contains("To: you@example.com"));
    }

    let (s, _) = c
        .call("DELETE", "/api/email/account", &c.admin, json!(null))
        .await;
    assert_eq!(s, 204);
    assert_eq!(c.world.lock_clean().revoked, ["refresh-1"]);
    assert_eq!(c.account().await["address"], Value::Null);
    assert_eq!(c.stored("mail_account_token").await, None);
    assert!(!email::enabled(&c.st).await.unwrap());
}

#[sqlx::test(migrations = false)]
async fn only_an_admin_and_only_through_its_own_routes(pool: PgPool) {
    let c = ctx(pool).await;
    for (m, uri, body) in [
        ("GET", "/api/email/account", json!(null)),
        ("DELETE", "/api/email/account", json!(null)),
        (
            "POST",
            "/api/email/account/connect",
            json!({"origin": "http://a.example"}),
        ),
        (
            "POST",
            "/api/email/account/finish",
            json!({"state": "s", "code": "c"}),
        ),
    ] {
        assert_eq!(c.call(m, uri, &c.user, body).await.0, 403, "{m} {uri}");
    }
    for key in ["mail_account_address", "mail_account_token"] {
        let uri = format!("/api/settings/{key}");
        let (s, _) = c.call("PUT", &uri, &c.admin, json!({"value": "x"})).await;
        assert_eq!(s, 400, "{key}");
    }
    let bad = json!({"origin": "https://a.example/path"});
    let (s, _) = c
        .call("POST", "/api/email/account/connect", &c.admin, bad)
        .await;
    assert_eq!(s, 400);
}

#[sqlx::test(migrations = false)]
async fn a_sign_in_works_once_for_its_own_admin(pool: PgPool) {
    let c = ctx(pool).await;
    let expired = |(s, b): (u16, Value)| {
        assert_eq!(
            (s, &b["errorKey"]),
            (400, &json!("settings.email.google_expired")),
            "{b}"
        );
    };
    let old = c.start().await;
    let state = c.start().await;
    expired(c.finish(&c.admin, &old, "good").await);
    expired(c.finish(&c.other_admin, &state, "good").await);
    assert!(c.world.lock_clean().exchanges.is_empty());

    let (s, b) = c.finish(&c.admin, &state, "wrong").await;
    assert_eq!(
        (s, &b["errorKey"]),
        (400, &json!("settings.email.google_failed"))
    );
    expired(c.finish(&c.admin, &state, "good").await);

    c.world.lock_clean().scope = Some("openid");
    let state = c.start().await;
    let (s, b) = c.finish(&c.admin, &state, "good").await;
    assert_eq!(
        (s, &b["errorKey"]),
        (400, &json!("settings.email.google_scope"))
    );
    assert_eq!(c.account().await["address"], Value::Null);
}

#[sqlx::test(migrations = false)]
async fn mails_share_one_refresh_and_keep_a_replaced_token(pool: PgPool) {
    let c = ctx(pool).await;
    c.connect().await;
    c.world.lock_clean().rotate = true;
    let (a, b) = tokio::join!(c.test_mail(), c.test_mail());
    assert_eq!((&a["ok"], &b["ok"]), (&json!(true), &json!(true)));
    assert_eq!(c.world.lock_clean().refreshes, ["refresh-1"]);

    // The Gmail API refuses the held token: one refresh, with the replaced one, then the mail leaves.
    c.world.lock_clean().expired = vec!["access-1".into()];
    assert_eq!(c.test_mail().await["ok"], true);
    assert_eq!(c.world.lock_clean().refreshes, ["refresh-1", "refresh-2"]);

    email::keep_alive(&c.st).await;
    assert_eq!(c.world.lock_clean().refreshes.len(), 3);
}

#[sqlx::test(migrations = false)]
async fn only_a_refused_sign_in_disconnects_the_account(pool: PgPool) {
    let c = ctx(pool).await;
    let (port, mails) = smtp("250 ok").await;
    for (k, v) in [
        ("smtp_host", "127.0.0.1"),
        ("smtp_port", &port.to_string()),
        ("smtp_security", "none"),
        ("smtp_from", "books@example.com"),
    ] {
        settings::write(&c.st, &[(k.into(), Some(v.into()))], None)
            .await
            .unwrap();
    }
    c.connect().await;
    c.world.lock_clean().refuse = Some((503, "backend_error"));
    assert_eq!(c.test_mail().await["ok"], false);
    assert_eq!(c.account().await["disconnected"], false);

    c.world.lock_clean().refuse = Some((401, "unauthorized_client"));
    assert_eq!(c.test_mail().await["ok"], false);
    assert_eq!(c.account().await["disconnected"], true);

    c.connect().await;
    c.world.lock_clean().refuse = Some((400, "invalid_grant"));
    assert_eq!(c.test_mail().await["ok"], false);
    assert_eq!(
        c.account().await,
        json!({"googleAvailable": true, "address": "me@gmail.com", "disconnected": true})
    );
    assert!(email::disconnected(&c.st).await.unwrap());
    assert!(
        !email::enabled(&c.st).await.unwrap(),
        "no silent move to SMTP"
    );
    assert!(mails.lock_clean().is_empty());

    c.world.lock_clean().refuse = None;
    c.connect().await;
    assert_eq!(c.test_mail().await["ok"], true);

    // Another JWT secret cannot open the stored token.
    let mut other = c.st.clone();
    other.google = Arc::new(email::Google::fake("another-secret", "http://127.0.0.1:1"));
    assert!(email::disconnected(&other).await.unwrap());

    c.call("DELETE", "/api/email/account", &c.admin, json!(null))
        .await;
    assert_eq!(c.test_mail().await["ok"], true);
    assert_eq!(mails.lock_clean().len(), 1, "back to SMTP");
}
