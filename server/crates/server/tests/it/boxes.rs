//! `/api/devices/*` and pairing for someone else (`docs/spec/boxes.md`).
use crate::session;
use axum::{Router, body::Body, http::Request};
use fliks_server::{app, config::Config, state::AppState};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

const SECRET: &str = "0123456789abcdef0123456789abcdef";
const BOX: (&str, &str) = ("x-fliks-client", "fliks-tv/9.9.9");

struct Ctx {
    app: Router,
    st: AppState,
    pool: PgPool,
}

/// `admin`, `bob`, `eve`, plus `manager` whose role manages users but is not an administrator.
async fn ctx(pool: PgPool) -> Ctx {
    fliks_server::db::migrate(&pool).await.unwrap();
    let st = AppState::new(pool.clone(), Config::from_lookup(|_| None), SECRET);
    sqlx::raw_sql(
        r#"INSERT INTO roles (id, name, permissions) VALUES (900, 'managers', '["users.manage"]');
           INSERT INTO users (id, username, "isAdmin", "roleId") VALUES
             (1, 'admin', true, NULL), (2, 'bob', false, NULL), (3, 'eve', false, NULL),
             (4, 'manager', false, 900)"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    Ctx {
        app: app::router(st.clone(), None, "/nonexistent".into(), None),
        st,
        pool,
    }
}

impl Ctx {
    async fn bearer(&self, id: i32) -> String {
        let name = ["admin", "bob", "eve", "manager"][id as usize - 1];
        format!("Bearer {}", session::token(&self.st, id, name).await)
    }

    async fn call(
        &self,
        method: &str,
        uri: &str,
        headers: &[(&str, &str)],
        body: Option<Value>,
    ) -> (u16, Value) {
        let mut req = Request::builder().method(method).uri(uri);
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let body = match body {
            Some(b) => {
                req = req.header("content-type", "application/json");
                Body::from(b.to_string())
            }
            None => Body::empty(),
        };
        let res = self.app.clone().oneshot(req.body(body).unwrap()).await;
        let res = res.unwrap();
        let status = res.status().as_u16();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        let body = match bytes.is_empty() {
            true => Value::Null,
            false => serde_json::from_slice(&bytes).unwrap(),
        };
        (status, body)
    }

    /// A box asks to be signed in: its `pairingId` and code.
    async fn request(&self, device: &str) -> (String, String) {
        let (s, r) = self
            .call(
                "POST",
                "/api/auth/pairing/request",
                &[("x-device-id", device)],
                Some(json!({"deviceName": "Living room", "systemName": "Fliks OS"})),
            )
            .await;
        assert_eq!(s, 201);
        (
            r["pairingId"].as_str().unwrap().into(),
            r["code"].as_str().unwrap().into(),
        )
    }

    async fn approve(&self, who: &str, req: &(String, String), for_user: Option<i32>) -> u16 {
        let mut body = json!({"pairingId": req.0, "code": req.1});
        if let Some(id) = for_user {
            body["userId"] = id.into();
        }
        let auth = [("authorization", who)];
        self.call("POST", "/api/auth/pairing/approve", &auth, Some(body))
            .await
            .0
    }

    /// The box polls: its bearer once approved.
    async fn claim(&self, device: &str, pairing_id: &str) -> Option<String> {
        let uri = format!("/api/auth/pairing/status?pairingId={pairing_id}");
        let (_, st) = self
            .call("GET", &uri, &[("x-device-id", device), BOX], None)
            .await;
        st["accessToken"].as_str().map(|t| format!("Bearer {t}"))
    }

    /// A box signed in for `for_user` by the administrator.
    async fn paired(&self, device: &str, for_user: i32) -> String {
        let admin = self.bearer(1).await;
        let req = self.request(device).await;
        assert_eq!(self.approve(&admin, &req, Some(for_user)).await, 204);
        self.claim(device, &req.0).await.expect("signed in")
    }

    async fn get(&self, who: &str, uri: &str) -> (u16, Value) {
        self.call("GET", uri, &[("authorization", who)], None).await
    }

    async fn report(&self, who: &str, text: &str) -> u16 {
        let headers = [("authorization", who), BOX];
        let body = Some(json!({ "text": text }));
        self.call("POST", "/api/devices/reports", &headers, body)
            .await
            .0
    }

    async fn sql(&self, q: &'static str) {
        sqlx::raw_sql(q).execute(&self.pool).await.unwrap();
    }
}

#[sqlx::test(migrations = false)]
async fn only_an_administrator_signs_a_box_in_for_someone(pool: PgPool) {
    let c = ctx(pool).await;
    let (admin, bob, manager) = (c.bearer(1).await, c.bearer(2).await, c.bearer(4).await);
    let req = c.request("box").await;
    assert_eq!(c.approve(&bob, &req, Some(3)).await, 403);
    assert_eq!(c.approve(&bob, &req, Some(1)).await, 403, "never upwards");
    assert_eq!(c.approve(&manager, &req, Some(1)).await, 403);
    // A role with full access administers, but never takes an `isAdmin` account.
    c.sql(r#"UPDATE roles SET permissions = '["manage:all"]' WHERE id = 900"#)
        .await;
    assert_eq!(c.approve(&manager, &req, Some(1)).await, 403);
    let other = c.request("other").await;
    assert_eq!(c.approve(&manager, &other, Some(3)).await, 204);
    assert_eq!(c.approve(&admin, &req, Some(99)).await, 404);
    assert!(c.claim("box", &req.0).await.is_none(), "still pending");
    assert_eq!(c.approve(&admin, &req, Some(2)).await, 204);
    let tv = c.claim("box", &req.0).await.unwrap();

    let (_, me) = c.get(&tv, "/api/auth/me").await;
    assert_eq!(me["id"], 2);
    assert_eq!(c.get(&tv, "/api/devices/boxes").await.0, 403);
    let (_, sessions) = c.get(&tv, "/api/auth/sessions").await;
    let mine = sessions.as_array().unwrap();
    assert_eq!(
        mine.iter().find(|s| s["current"] == true).unwrap()["approvedBy"],
        "admin"
    );
}

#[sqlx::test(migrations = false)]
async fn naming_yourself_is_the_usual_approval(pool: PgPool) {
    let c = ctx(pool).await;
    let bob = c.bearer(2).await;
    let req = c.request("box").await;
    assert_eq!(c.approve(&bob, &req, Some(2)).await, 204);
    let tv = c.claim("box", &req.0).await.unwrap();
    let (_, sessions) = c.get(&tv, "/api/auth/sessions").await;
    assert!(
        sessions
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s.get("approvedBy").is_none())
    );
}

#[sqlx::test(migrations = false)]
async fn a_removed_or_disabled_account_gets_no_session(pool: PgPool) {
    let c = ctx(pool).await;
    let admin = c.bearer(1).await;
    let disabled = c.request("a").await;
    let removed = c.request("b").await;
    assert_eq!(c.approve(&admin, &disabled, Some(2)).await, 204);
    assert_eq!(c.approve(&admin, &removed, Some(3)).await, 204);
    c.sql("UPDATE users SET enabled = false WHERE id = 2; DELETE FROM users WHERE id = 3")
        .await;
    assert!(c.claim("a", &disabled.0).await.is_none());
    assert!(c.claim("b", &removed.0).await.is_none());
    let again = c.request("c").await;
    assert_eq!(c.approve(&admin, &again, Some(2)).await, 404);
}

#[sqlx::test(migrations = false)]
async fn only_a_box_says_how_it_is(pool: PgPool) {
    let c = ctx(pool).await;
    let tv = c.paired("box", 2).await;
    let web = c.bearer(2).await;
    let put = async |who: &str, client: (&str, &str), body: Value| {
        let headers = [("authorization", who), client];
        c.call("PUT", "/api/devices/boxes/health", &headers, Some(body))
            .await
            .0
    };
    let ok = json!({"update": "returned", "updateReason": "did not start", "card": "worn",
        "power": false, "diskFull": true, "remoteBattery": 100});
    assert_eq!(put(&tv, BOX, ok.clone()).await, 204);
    assert_eq!(
        put(&web, ("x-fliks-client", "web/9.9.9"), ok.clone()).await,
        403
    );
    let report = Some(json!({"text": "x"}));
    let headers = [("authorization", web.as_str())];
    let (s, _) = c
        .call("POST", "/api/devices/reports", &headers, report)
        .await;
    assert_eq!(s, 403, "not a box");
    for bad in [
        json!({"update": "broken"}),
        json!({"card": "gone"}),
        json!({"remoteBattery": 101}),
        json!({"updateReason": "a".repeat(201)}),
    ] {
        assert_eq!(put(&tv, BOX, bad.clone()).await, 400, "{bad}");
    }
    let mut newer = ok.clone();
    newer["watching"] = json!("a film");
    assert_eq!(
        put(&tv, BOX, newer).await,
        204,
        "an unknown field is dropped"
    );

    let admin = c.bearer(1).await;
    let (s, boxes) = c.get(&admin, "/api/devices/boxes").await;
    assert_eq!(s, 200);
    let b = &boxes[0];
    assert_eq!(boxes.as_array().unwrap().len(), 1);
    assert_eq!(
        (&b["name"], &b["account"], &b["clientVersion"], &b["health"]),
        (&json!("Living room"), &json!("bob"), &json!("9.9.9"), &ok)
    );
}

#[sqlx::test(migrations = false)]
async fn reports_are_bounded(pool: PgPool) {
    let c = ctx(pool).await;
    let tv = c.paired("box", 2).await;
    assert_eq!(c.report(&tv, "").await, 400);
    assert_eq!(c.report(&tv, &"a".repeat(64 * 1024 + 1)).await, 400);
    assert_eq!(c.report(&tv, &"a".repeat(64 * 1024)).await, 201);
    assert_eq!(c.report(&tv, "too soon").await, 429);
    for i in 0..6 {
        c.sql(r#"UPDATE box_reports SET "createdAt" = "createdAt" - interval '2 minutes'"#)
            .await;
        assert_eq!(c.report(&tv, &format!("report {i}")).await, 201);
    }
    // The limit and the kept reports are the session's: another account neither waits nor pushes out.
    let other = c.paired("box", 3).await;
    assert_eq!(c.report(&other, "same box, other account").await, 201);
    let admin = c.bearer(1).await;
    let (_, boxes) = c.get(&admin, "/api/devices/boxes").await;
    assert_eq!(boxes.as_array().unwrap().len(), 1, "one box, two accounts");
    let reports = boxes[0]["reports"].as_array().unwrap();
    assert_eq!(reports.len(), 6);
    assert_eq!(
        (&reports[0]["account"], &reports[1]["text"]),
        (&json!("eve"), &json!("report 5"))
    );

    c.sql("DELETE FROM users WHERE id IN (2, 3)").await;
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM box_reports")
        .fetch_one(&c.pool)
        .await
        .unwrap();
    assert_eq!(left, 0, "gone with the device");
}
