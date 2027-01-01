//! "Forgot password?" (`docs/spec/auth.md`, section R) against a fake SMTP server.
use crate::{
    email_devices::{Mails, smtp},
    session,
};
use axum::{Router, body::Body, http::Request};
use fliks_server::{auth, config::Config, settings, state::AppState, sync::MutexExt, users};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{sync::Arc, time::Duration};
use tower::ServiceExt;

const SECRET: &str = "0123456789abcdef0123456789abcdef";
const OLD: &str = "correct horse";
const NEW: &str = "battery staple";

struct Ctx {
    app: Router,
    st: AppState,
    mails: Mails,
}

/// `ana` (an address and a password) and `root`, an admin with an address too.
async fn ctx(pool: PgPool) -> Ctx {
    fliks_server::db::migrate(&pool).await.unwrap();
    let st = AppState::new(pool, Config::from_lookup(|_| None), SECRET);
    let app = Router::new()
        .merge(auth::router())
        .merge(settings::router())
        .merge(users::router())
        .with_state(st.clone());
    let (port, mails) = smtp("250 queued").await;
    let c = Ctx { app, st, mails };
    for (k, v) in [
        ("public_url", "https://fliks.test/"),
        ("smtp_host", "127.0.0.1"),
        ("smtp_port", &port.to_string()),
        ("smtp_security", "none"),
        ("smtp_from", "Fliks <fliks@example.com>"),
    ] {
        c.set(k, v).await;
    }
    c.user("ana", Some("ana@example.com"), true).await;
    let root = c.user("root", Some("root@example.com"), true).await;
    sqlx::query(r#"UPDATE users SET "isAdmin" = true WHERE id = $1"#)
        .bind(root)
        .execute(&c.st.db)
        .await
        .unwrap();
    c
}

impl Ctx {
    async fn set(&self, key: &str, value: &str) {
        sqlx::query(
            "INSERT INTO app_settings (key, value) VALUES ($1, $2)
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value",
        )
        .bind(key)
        .bind(value)
        .execute(&self.st.db)
        .await
        .unwrap();
    }

    async fn user(&self, name: &str, email: Option<&str>, password: bool) -> i32 {
        let hash = match password {
            true => Some(auth::hash_password(OLD.into()).await.unwrap()),
            false => None,
        };
        sqlx::query_scalar(
            r#"INSERT INTO users (username, email, "passwordHash") VALUES ($1, $2, $3) RETURNING id"#,
        )
        .bind(name)
        .bind(email)
        .bind(hash)
        .fetch_one(&self.st.db)
        .await
        .unwrap()
    }

    async fn id(&self, name: &str) -> i32 {
        sqlx::query_scalar("SELECT id FROM users WHERE username = $1")
            .bind(name)
            .fetch_one(&self.st.db)
            .await
            .unwrap()
    }

    async fn call(
        &self,
        method: &str,
        uri: &str,
        token: Option<&str>,
        body: Value,
    ) -> (u16, Value) {
        let mut req = Request::builder()
            .method(method)
            .uri(uri)
            .header("host", "evil.test")
            .header("x-forwarded-host", "evil.test")
            .header("content-type", "application/json");
        if let Some(t) = token {
            req = req.header("authorization", format!("Bearer {t}"));
        }
        let res = self
            .app
            .clone()
            .oneshot(req.body(Body::from(body.to_string())).unwrap())
            .await
            .unwrap();
        let status = res.status().as_u16();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or_default())
    }

    async fn ask(&self, login: &str) -> (u16, Value) {
        let body = json!({"login": login, "locale": "en"});
        self.call("POST", "/api/auth/password-reset", None, body)
            .await
    }

    async fn confirm(&self, token: &str, password: &str) -> u16 {
        let body = json!({"token": token, "password": password});
        self.call("POST", "/api/auth/password-reset/confirm", None, body)
            .await
            .0
    }

    async fn login(&self, name: &str, password: &str) -> u16 {
        let body = json!({"username": name, "password": password});
        self.call("POST", "/api/auth/login", None, body).await.0
    }

    /// The mails once `n` arrived, out of quoted-printable.
    async fn mails(&self, n: usize) -> Vec<String> {
        for _ in 0..200 {
            if self.mails.lock_clean().len() >= n {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        let decode = |m: &String| m.replace("=\r\n", "").replace("=3D", "=");
        let mails: Vec<_> = self.mails.lock_clean().iter().map(decode).collect();
        assert_eq!(mails.len(), n, "{mails:?}");
        mails
    }

    /// Asks for a link and returns its token.
    async fn link(&self, login: &str) -> String {
        let n = self.mails.lock_clean().len();
        assert_eq!(self.ask(login).await.0, 202);
        token(self.mails(n + 1).await.last().unwrap())
    }
}

fn token(mail: &str) -> String {
    let (_, t) = mail
        .split_once("https://fliks.test/reset-password#token=")
        .unwrap_or_else(|| panic!("no link in {mail}"));
    t.split_whitespace().next().unwrap().to_owned()
}

#[sqlx::test(migrations = false)]
async fn a_link_sets_a_new_password_once_and_signs_out(pool: PgPool) {
    let c = ctx(pool).await;
    let ana = c.id("ana").await;
    sqlx::query(r#"UPDATE users SET "requirePasswordChange" = true WHERE id = $1"#)
        .bind(ana)
        .execute(&c.st.db)
        .await
        .unwrap();
    let session = session::token(&c.st, ana, "ana").await;
    let t = c.link("ANA").await;
    let mail = c.mails(1).await.remove(0);
    assert!(mail.contains("To: ana@example.com"), "{mail}");
    assert!(mail.contains("Hi ana,"), "{mail}");
    assert!(!mail.contains("evil.test"), "{mail}");
    let stored: String = sqlx::query_scalar(r#"SELECT "tokenHash" FROM password_resets"#)
        .fetch_one(&c.st.db)
        .await
        .unwrap();
    assert_ne!(stored, t);

    assert_eq!(c.confirm(&t, "short").await, 400);
    assert_eq!(c.confirm("nope", NEW).await, 400);
    let (a, b) = tokio::join!(c.confirm(&t, NEW), c.confirm(&t, NEW));
    assert_eq!([a.min(b), a.max(b)], [204, 400], "one of two wins");
    assert_eq!(c.confirm(&t, NEW).await, 400, "used");

    assert_eq!(c.login("ana", OLD).await, 401);
    assert_eq!(c.login("ana", NEW).await, 201);
    let me = c
        .call("GET", "/api/auth/me", Some(&session), json!({}))
        .await;
    assert_eq!(me.0, 401, "every session ends");
    let forced: bool =
        sqlx::query_scalar(r#"SELECT "requirePasswordChange" FROM users WHERE id = $1"#)
            .bind(ana)
            .fetch_one(&c.st.db)
            .await
            .unwrap();
    assert!(!forced);
}

#[sqlx::test(migrations = false)]
async fn the_answer_never_tells_who_exists(pool: PgPool) {
    let c = ctx(pool).await;
    c.user("sso", Some("sso@example.com"), false).await;
    c.user("noaddress", None, true).await;
    let off = c.user("off", Some("off@example.com"), true).await;
    sqlx::query("UPDATE users SET enabled = false WHERE id = $1")
        .bind(off)
        .execute(&c.st.db)
        .await
        .unwrap();
    c.user("ana2", Some("Ana@Example.com"), true).await;
    for login in ["ghost", "sso", "noaddress", "off@example.com"] {
        assert_eq!(c.ask(login).await, (202, Value::Null), "{login}");
    }
    // Both accounts of a shared address, each in its own mail.
    assert_eq!(c.ask("ana@example.com").await, (202, Value::Null));
    let mails = c.mails(2).await.concat();
    assert!(mails.contains("Hi ana,") && mails.contains("Hi ana2,"));
    assert_eq!(c.ask(" ").await.0, 400);
}

#[sqlx::test(migrations = false)]
async fn a_link_expires_and_the_last_one_wins(pool: PgPool) {
    let c = ctx(pool).await;
    let first = c.link("ana").await;
    let second = c.link("ana").await;
    assert_eq!(c.confirm(&first, NEW).await, 400, "replaced");
    sqlx::query(r#"UPDATE password_resets SET "expiresAt" = now() - interval '1 second'"#)
        .execute(&c.st.db)
        .await
        .unwrap();
    assert_eq!(c.confirm(&second, NEW).await, 400, "expired");
    assert_eq!(c.login("ana", OLD).await, 201);
}

#[sqlx::test(migrations = false)]
async fn a_new_address_or_password_drops_the_link(pool: PgPool) {
    let c = ctx(pool).await;
    let (ana, root) = (c.id("ana").await, c.id("root").await);
    let root = session::token(&c.st, root, "root").await;
    let t = c.link("ana").await;
    let uri = format!("/api/users/{ana}");
    let (s, b) = c
        .call(
            "PUT",
            &uri,
            Some(&root),
            json!({"email": "new@example.com"}),
        )
        .await;
    assert_eq!(s, 200, "{b}");
    assert_eq!(c.confirm(&t, NEW).await, 400);
}

#[sqlx::test(migrations = false)]
async fn requests_are_limited(pool: PgPool) {
    let c = ctx(pool).await;
    for _ in 0..4 {
        assert_eq!(c.ask("ana").await.0, 202);
    }
    c.mails(3).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    c.mails(3).await;
    for _ in 0..6 {
        assert_eq!(c.ask("ghost").await.0, 202);
    }
    let (s, b) = c.ask("ghost").await;
    assert_eq!(
        (s, b["key"].as_str()),
        (429, Some("login.too_many_attempts"))
    );
    for _ in 0..10 {
        assert_eq!(c.confirm("guess", NEW).await, 400);
    }
    assert_eq!(c.confirm("guess", NEW).await, 429);
}

#[sqlx::test(migrations = false)]
async fn it_needs_mail_and_a_public_url(pool: PgPool) {
    let c = ctx(pool).await;
    let offered = async || {
        let (_, b) = c.call("GET", "/api/auth/oidc", None, json!({})).await;
        b["passwordReset"].as_bool().unwrap()
    };
    assert!(offered().await);
    c.set("public_url", "").await;
    assert!(!offered().await);
    assert_eq!(c.ask("ana").await.0, 409);
    c.set("public_url", "https://fliks.test").await;
    c.set("smtp_host", "").await;
    assert!(!offered().await);
}

#[sqlx::test(migrations = false)]
async fn only_admins_reset_while_passwords_are_theirs(pool: PgPool) {
    let c = ctx(pool).await;
    sqlx::query(
        r#"INSERT INTO oidc_providers (name, issuer, "clientId", enabled) VALUES ('P', 'https://idp.test', 'id', true)"#,
    )
    .execute(&c.st.db)
    .await
    .unwrap();
    c.set("password_login", "admins").await;
    assert_eq!(c.ask("ana").await.0, 202);
    c.link("root").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let mails = c.mails(1).await.remove(0);
    assert!(mails.contains("Hi root,"), "{mails}");
}

/// Runs `during` while another transaction holds the user's row, its change not committed yet.
async fn while_changing<T: Send + 'static>(
    c: &Ctx,
    change: &str,
    during: impl Future<Output = T> + Send + 'static,
) -> T {
    let mut tx = c.st.db.begin().await.unwrap();
    sqlx::query(sqlx::AssertSqlSafe(change.to_owned()))
        .execute(&mut *tx)
        .await
        .unwrap();
    let during = tokio::spawn(during);
    tokio::time::sleep(Duration::from_millis(1500)).await;
    tx.commit().await.unwrap();
    during.await.unwrap()
}

#[sqlx::test(migrations = false)]
async fn a_link_never_goes_to_an_address_being_replaced(pool: PgPool) {
    let c = Arc::new(ctx(pool).await);
    let ask = c.clone();
    let change = "UPDATE users SET email = 'new@example.com' WHERE username = 'ana'";
    let (s, _) = while_changing(&c, change, async move { ask.ask("ana").await }).await;
    assert_eq!(s, 202);
    tokio::time::sleep(Duration::from_millis(300)).await;
    let mails = c.mails.lock_clean().concat();
    assert!(!mails.contains("To: ana@example.com"), "{mails}");
}

#[sqlx::test(migrations = false)]
async fn a_sign_in_under_way_with_the_old_password_is_refused(pool: PgPool) {
    let c = Arc::new(ctx(pool).await);
    let hash = auth::hash_password(NEW.into()).await.unwrap();
    let change = format!(r#"UPDATE users SET "passwordHash" = '{hash}' WHERE username = 'ana'"#);
    let login = c.clone();
    let s = while_changing(&c, &change, async move { login.login("ana", OLD).await }).await;
    assert_eq!(s, 401);
}

#[sqlx::test(migrations = false)]
async fn a_failed_mail_is_not_counted(pool: PgPool) {
    let c = ctx(pool).await;
    let port: String = sqlx::query_scalar("SELECT value FROM app_settings WHERE key = 'smtp_port'")
        .fetch_one(&c.st.db)
        .await
        .unwrap();
    c.set("smtp_port", "1").await;
    for _ in 0..3 {
        assert_eq!(c.ask("ana").await.0, 202);
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    c.set("smtp_port", &port).await;
    c.link("ana").await;
}
