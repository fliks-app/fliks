//! `GET /api/system/qoe/history` (`docs/spec/qoe.md`) through the real router.
use crate::session;
use axum::{Router, body::Body, http::Request};
use fliks_server::{app, config::Config, state::AppState};
use serde_json::Value;
use sqlx::PgPool;
use tower::ServiceExt;

const SECRET: &str = "0123456789abcdef0123456789abcdef";

struct Ctx {
    app: Router,
    admin: String,
    user: String,
}

async fn ctx(pool: PgPool) -> Ctx {
    fliks_server::db::migrate(&pool).await.unwrap();
    sqlx::raw_sql(
        r#"INSERT INTO users (id, username, "isAdmin") VALUES (1, 'admin', true), (2, 'plain', false);"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let st = AppState::new(pool, Config::from_lookup(|_| None), SECRET);
    st.qoe.reload_enabled().await;
    Ctx {
        admin: session::token(&st, 1, "admin").await,
        user: session::token(&st, 2, "plain").await,
        app: app::router(st, None, std::env::temp_dir(), None),
    }
}

async fn get(c: &Ctx, token: &str, uri: &str) -> (u16, Value) {
    let req = Request::builder()
        .uri(uri)
        .header("authorization", format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap();
    let res = c.app.clone().oneshot(req).await.unwrap();
    let status = res.status().as_u16();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

async fn row(pool: &PgPool, sid: &str, pid: &str, method: &str, reasons: &str, mins_ago: i32) {
    sqlx::query(
        r#"INSERT INTO playback_qoe_sessions ("sessionId", "playbackId", "userId", "playMethod", "transcodeReasons",
                                              "mediaTitle", "watchedMs", "startedAt", "lastSeenAt")
           VALUES ($1, $2, 1, $3, $4::jsonb, 'Some title', 60000,
                   now() - make_interval(mins => $5), now() - make_interval(mins => $5))"#,
    )
    .bind(sid)
    .bind(pid)
    .bind(method)
    .bind(reasons)
    .bind(mins_ago)
    .execute(pool)
    .await
    .unwrap();
}

fn total(b: &Value, key: &str) -> i64 {
    b["buckets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k[key].as_i64().unwrap())
        .sum()
}

#[sqlx::test(migrations = false)]
async fn history_counts_playbacks_not_sessions_and_leaves_live_tv_out(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    row(&pool, "a", "p1", "directplay", "[]", 30).await;
    row(&pool, "b", "p1", "remux", "[]", 20).await;
    row(
        &pool,
        "c",
        "p1",
        "transcode",
        r#"[{"flag": "AudioCodecNotSupported", "message": "m"}]"#,
        10,
    )
    .await;
    row(&pool, "d", "p2", "directplay", "[]", 5).await;
    row(&pool, "e", "p3", "live", "[]", 5).await;
    let (s, b) = get(
        &c,
        &c.admin,
        "/api/system/qoe/history?range=24h&tz=Europe/Paris",
    )
    .await;
    assert_eq!(s, 200);
    assert_eq!(b["collecting"], true);
    assert_eq!(
        (
            total(&b, "transcode"),
            total(&b, "remux"),
            total(&b, "directPlay")
        ),
        (1, 0, 1)
    );
    assert_eq!(total(&b, "watchedMs"), 240_000);
    assert_eq!(
        b["reasons"],
        serde_json::json!([{"group": "audio", "count": 1}])
    );
    assert_eq!(b["users"][0]["name"], "admin");
    assert_eq!(b["users"][0]["lastTitle"], "Some title");
    assert!(
        b.get("optimizable").is_none(),
        "no library has an optimize profile"
    );
}

#[sqlx::test(migrations = false)]
async fn history_range_tz_retention_and_permission(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    let len = |b: &Value| b["buckets"].as_array().unwrap().len();
    let (_, day) = get(&c, &c.admin, "/api/system/qoe/history?range=24h").await;
    let (_, week) = get(&c, &c.admin, "/api/system/qoe/history").await;
    let (_, month) = get(
        &c,
        &c.admin,
        "/api/system/qoe/history?range=30d&tz=Nowhere/Land",
    )
    .await;
    assert_eq!((len(&day), len(&week), len(&month)), (24, 7, 30));
    let (_, utc) = get(&c, &c.admin, "/api/system/qoe/history?range=7d&tz=UTC").await;
    assert_eq!(
        week["buckets"], utc["buckets"],
        "an unknown or absent tz is UTC"
    );

    sqlx::query(r#"INSERT INTO app_settings ("key", "value") VALUES ('qoe_retention_days', '3')"#)
        .execute(&pool)
        .await
        .unwrap();
    let (_, capped) = get(&c, &c.admin, "/api/system/qoe/history?range=30d").await;
    assert_eq!(len(&capped), 3);

    assert_eq!(
        get(&c, &c.admin, "/api/system/qoe/history?range=1y")
            .await
            .0,
        400
    );
    assert_eq!(get(&c, &c.user, "/api/system/qoe/history").await.0, 403);
}

#[sqlx::test(migrations = false)]
async fn history_reports_collection_off(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    sqlx::query(r#"INSERT INTO app_settings ("key", "value") VALUES ('qoe_enabled', 'false')"#)
        .execute(&pool)
        .await
        .unwrap();
    let st = AppState::new(pool, Config::from_lookup(|_| None), SECRET);
    st.qoe.reload_enabled().await;
    let app = app::router(st, None, std::env::temp_dir(), None);
    let off = Ctx {
        app,
        admin: c.admin,
        user: c.user,
    };
    let (s, b) = get(&off, &off.admin, "/api/system/qoe/history").await;
    assert_eq!((s, &b["collecting"]), (200, &Value::Bool(false)));
}
