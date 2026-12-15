//! Health checks (`docs/spec/system.md` section H) and system problem reports through the real router.
use crate::session;
use axum::{
    Json, Router,
    body::Body,
    extract::State,
    http::{Request, StatusCode},
    routing::post,
};
use fliks_server::sync::MutexExt;
use fliks_server::{app, config::Config, health, problems, queue::settings, state::AppState};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tower::ServiceExt;

const SECRET: &str = "0123456789abcdef0123456789abcdef";

struct Ctx {
    app: Router,
    st: AppState,
    admin: String,
    hook: Arc<Mutex<Vec<Value>>>,
}

async fn capture(State(h): State<Arc<Mutex<Vec<Value>>>>, Json(b): Json<Value>) -> StatusCode {
    h.lock_clean().push(b);
    StatusCode::OK
}

/// Library 1 holds `folder`; the free-space floor is off so a small CI disk raises nothing.
async fn ctx(pool: PgPool, folder: &str) -> Ctx {
    fliks_server::db::migrate(&pool).await.unwrap();
    settings::save(
        &pool,
        &settings::Settings {
            trash_min_free_gb: 0,
            ..settings::Settings::default()
        },
    )
    .await
    .unwrap();
    let hook: Arc<Mutex<Vec<Value>>> = Arc::default();
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/hook", l.local_addr().unwrap());
    let router = Router::new()
        .route("/hook", post(capture))
        .with_state(hook.clone());
    tokio::spawn(async { axum::serve(l, router).await.unwrap() });
    sqlx::query(
        r#"INSERT INTO notification_connections (name, type, settings, events, enabled)
           VALUES ('hook', 'webhook', $1, $2, true)"#,
    )
    .bind(json!({"url": url}))
    .bind(json!(["health.issue"]))
    .execute(&pool)
    .await
    .unwrap();
    sqlx::raw_sql(
        r#"
        INSERT INTO users (id, username, "isAdmin") VALUES (1, 'admin', true), (2, 'rep', false);
        INSERT INTO libraries (id, name) VALUES (1, 'L1');
        INSERT INTO media (id, title, type, "libraryId", "folderName") VALUES (10, 'Alpha', 'movie', 1, 'a');
        INSERT INTO editions (id, "mediaId", family) VALUES (1, 10, 'video');
        INSERT INTO items (id, "mediaId", "editionId") VALUES (1, 10, 1);
        "#,
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(r#"INSERT INTO library_folders (id, "libraryId", path) VALUES (1, 1, $1)"#)
        .bind(folder)
        .execute(&pool)
        .await
        .unwrap();
    let st = AppState::new(pool, Config::from_lookup(|_| None), SECRET);
    Ctx {
        admin: session::token(&st, 1, "admin").await,
        app: app::router(st.clone(), None, std::env::temp_dir(), None),
        st,
        hook,
    }
}

async fn call(c: &Ctx, method: &str, uri: &str) -> (u16, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {}", c.admin))
        .header("content-type", "application/json")
        .body(Body::from("{}"))
        .unwrap();
    let res = c.app.clone().oneshot(req).await.unwrap();
    let status = res.status().as_u16();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

/// The webhook is fed by a spawned task: waits for `n` bodies, then a beat to catch a surplus one.
async fn sent(c: &Ctx, n: usize) -> Vec<Value> {
    for _ in 0..100 {
        if c.hook.lock_clean().len() >= n {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    c.hook.lock_clean().clone()
}

async fn folder_checks(c: &Ctx) -> Vec<Value> {
    let (_, b) = call(c, "GET", "/api/system/checks").await;
    b["checks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|k| k["key"].as_str().unwrap().starts_with("folder:"))
        .cloned()
        .collect()
}

#[sqlx::test(migrations = false)]
async fn an_unreachable_folder_is_announced_once_and_survives_runs(pool: PgPool) {
    let dir = std::env::temp_dir().join(format!("fliks-health-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let c = ctx(pool, dir.to_str().unwrap()).await;

    health::run(&c.st).await.unwrap();
    let open = folder_checks(&c).await;
    assert_eq!(open.len(), 1);
    assert_eq!(open[0]["state"], "error");
    assert_eq!(open[0]["code"], "library_unmounted");
    assert_eq!(open[0]["link"], "/admin/settings/libraries/1");
    let (_, counts) = call(&c, "GET", "/api/counts").await;
    assert_eq!(counts["systemAttention"], 1);
    let since = open[0]["since"].clone();
    assert_eq!(sent(&c, 1).await.len(), 1);

    let (s, b) = call(&c, "POST", "/api/system/checks/run").await;
    assert_eq!(s, 201);
    assert!(b["checkedAt"].is_string());
    let again = folder_checks(&c).await;
    assert_eq!(again[0]["since"], since);
    assert_eq!(c.hook.lock_clean().len(), 1);

    std::fs::create_dir_all(&dir).unwrap();
    health::run(&c.st).await.unwrap();
    assert!(folder_checks(&c).await.is_empty());
    let (_, counts) = call(&c, "GET", "/api/counts").await;
    assert_eq!(counts["systemAttention"], 0);
    let seen = sent(&c, 2).await;
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[0]["event"], "health.issue");
    assert!(
        seen[1]["message"]
            .as_str()
            .unwrap()
            .starts_with("Resolved: ")
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[sqlx::test(migrations = false)]
async fn an_empty_folder_that_holds_files_is_an_unmounted_share(pool: PgPool) {
    let dir = std::env::temp_dir().join(format!("fliks-health-empty-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let c = ctx(pool.clone(), dir.to_str().unwrap()).await;
    health::run(&c.st).await.unwrap();
    assert!(folder_checks(&c).await.is_empty());

    sqlx::query(
        r#"INSERT INTO media_files (id, "mediaId", "folderId", "relativePath", size, quality)
           VALUES (1, 10, 1, 'a/a.mkv', 100, 'q')"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    health::run(&c.st).await.unwrap();
    let open = folder_checks(&c).await;
    assert_eq!(open[0]["code"], "library_unmounted");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[sqlx::test(migrations = false)]
async fn a_system_problem_has_no_reporter_and_outlives_users(pool: PgPool) {
    let c = ctx(pool.clone(), "/tmp").await;
    sqlx::query(
        r#"INSERT INTO media_files (id, "mediaId", "folderId", "relativePath", size, quality)
           VALUES (1, 10, 1, 'a/a.mkv', 100, 'q')"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO media_issues ("userId", "mediaId", "issueKind") VALUES (2, 10, 'video')"#,
    )
    .execute(&pool)
    .await
    .unwrap();

    let id = problems::open_system(&pool, 1, "invalid data")
        .await
        .unwrap()
        .unwrap();
    assert!(
        problems::open_system(&pool, 1, "invalid data")
            .await
            .unwrap()
            .is_none()
    );

    sqlx::query("DELETE FROM users WHERE id = 2")
        .execute(&pool)
        .await
        .unwrap();
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM media_issues")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 1);

    let (s, b) = call(&c, "GET", "/api/problems?status=active").await;
    assert_eq!(s, 200);
    assert_eq!(b["total"], 1);
    assert_eq!(b["data"][0]["source"], "health");
    assert!(b["data"][0]["user"].is_null());
    assert_eq!(b["data"][0]["file"]["id"], 1);
    assert_eq!(b["data"][0]["kind"], "corrupt");
    assert_eq!(b["data"][0]["commentCount"], 1);

    let (s, b) = call(&c, "GET", &format!("/api/problems/{id}")).await;
    assert_eq!(s, 200);
    assert_eq!(b["id"], id);
    assert_eq!(b["comments"][0]["message"], "invalid data");
    assert!(b["comments"][0]["user"].is_null());
    let (s, b) = call(&c, "POST", &format!("/api/problems/{id}/resolve")).await;
    assert_eq!((s, b["status"].as_str()), (201, Some("resolved")));
}

#[sqlx::test(migrations = false)]
async fn only_a_health_row_may_lack_a_reporter(pool: PgPool) {
    fliks_server::db::migrate(&pool).await.unwrap();
    sqlx::raw_sql(
        r#"INSERT INTO libraries (id, name) VALUES (1, 'L1');
           INSERT INTO media (id, title, type, "libraryId", "folderName") VALUES (10, 'Alpha', 'movie', 1, 'a');"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let user_row =
        sqlx::query(r#"INSERT INTO media_issues ("mediaId", "issueKind") VALUES (10, 'video')"#)
            .execute(&pool)
            .await;
    assert!(user_row.is_err());
    sqlx::query(
        r#"INSERT INTO media_issues ("source", "mediaId", "issueKind") VALUES ('health', 10, 'other')"#,
    )
    .execute(&pool)
    .await
    .unwrap();
}

#[sqlx::test(migrations = false)]
async fn accounts_differing_by_case_are_one_warning_that_links_to_the_users(pool: PgPool) {
    let tmp = std::env::temp_dir();
    let c = ctx(pool.clone(), tmp.to_str().unwrap()).await;
    health::run(&c.st).await.unwrap();
    let case = |b: &Value| {
        b["checks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|k| k["code"] == "accounts_differ_by_case")
            .cloned()
    };
    assert!(case(&call(&c, "GET", "/api/system/checks").await.1).is_none());

    sqlx::query(r#"INSERT INTO users (id, username) VALUES (91, 'Rob'), (92, 'rob')"#)
        .execute(&pool)
        .await
        .unwrap();
    health::run(&c.st).await.unwrap();
    let k = case(&call(&c, "GET", "/api/system/checks").await.1).unwrap();
    assert_eq!(k["state"], "warn");
    assert_eq!(k["params"]["names"], "Rob, rob");
    assert_eq!(k["link"], "/admin/settings/users");
    assert!(c.hook.lock_clean().is_empty(), "a warning notifies nobody");
}

#[sqlx::test(migrations = false)]
async fn a_disabled_backup_schedule_is_a_warning(pool: PgPool) {
    let tmp = std::env::temp_dir();
    let c = ctx(pool.clone(), tmp.to_str().unwrap()).await;
    let backup = |b: &Value| {
        b["checks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|k| k["code"] == "backup_disabled")
    };
    health::run(&c.st).await.unwrap();
    assert!(!backup(&call(&c, "GET", "/api/system/checks").await.1));

    sqlx::query(
        r#"INSERT INTO app_settings (key, value) VALUES ('scheduler.Backup.enabled', 'false')"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    health::run(&c.st).await.unwrap();
    assert!(backup(&call(&c, "GET", "/api/system/checks").await.1));
}

async fn check_levels(c: &Ctx) -> Vec<(String, String)> {
    let (_, b) = call(c, "GET", "/api/system/checks").await;
    b["checks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| {
            (
                k["key"].as_str().unwrap().to_owned(),
                k["state"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

async fn backup_done(pool: &PgPool, days: i32) {
    sqlx::query(
        r#"WITH n AS (SELECT nextval(pg_get_serial_sequence('tasks', 'id')) AS id)
           INSERT INTO tasks (id, "rootId", kind, lane, state, position, "originKind", "notBefore", "endedAt")
           SELECT id, id, 'Backup', 'backup', 'done', id, 'system', now(), now() - make_interval(days => $1) FROM n"#,
    )
    .bind(days)
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrations = false)]
async fn a_stale_backup_is_a_warning_that_clears_and_is_skipped_when_off_or_paused(pool: PgPool) {
    let tmp = std::env::temp_dir();
    let c = ctx(pool.clone(), tmp.to_str().unwrap()).await;
    let stale = |l: &[(String, String)]| l.iter().any(|k| k.0 == "backup:stale" && k.1 == "warn");
    health::run(&c.st).await.unwrap();
    assert!(!stale(&check_levels(&c).await), "no backup yet");

    backup_done(&pool, 8).await;
    health::run(&c.st).await.unwrap();
    assert!(stale(&check_levels(&c).await));

    sqlx::query(
        r#"UPDATE task_control SET "pausedSince" = now() - interval '2 days' WHERE id = 1"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    health::run(&c.st).await.unwrap();
    assert!(!stale(&check_levels(&c).await), "skipped while paused");
    sqlx::query(r#"UPDATE task_control SET "pausedSince" = NULL WHERE id = 1"#)
        .execute(&pool)
        .await
        .unwrap();

    sqlx::query(
        r#"INSERT INTO app_settings ("key", "value") VALUES ('scheduler.Backup.enabled', 'false')"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    health::run(&c.st).await.unwrap();
    assert!(
        !stale(&check_levels(&c).await),
        "skipped when the schedule is off"
    );
    sqlx::query(r#"DELETE FROM app_settings WHERE "key" = 'scheduler.Backup.enabled'"#)
        .execute(&pool)
        .await
        .unwrap();

    health::run(&c.st).await.unwrap();
    assert!(stale(&check_levels(&c).await));
    backup_done(&pool, 1).await;
    health::run(&c.st).await.unwrap();
    assert!(!stale(&check_levels(&c).await), "a fresh backup clears it");
}

#[sqlx::test(migrations = false)]
async fn a_device_that_stalls_in_most_playbacks_is_a_warning_that_clears(pool: PgPool) {
    let tmp = std::env::temp_dir();
    let c = ctx(pool.clone(), tmp.to_str().unwrap()).await;
    for i in 0..5 {
        sqlx::query(
            r#"INSERT INTO playback_qoe_sessions ("sessionId", "playbackId", "userId", "deviceLabel", "startedAt", "lastSeenAt", "stallCount", "playbackVerdict")
               VALUES ($1, $1, 1, 'Living room TV', now(), now(), 2, 'device')"#,
        )
        .bind(format!("s{i}"))
        .execute(&pool)
        .await
        .unwrap();
    }
    health::run(&c.st).await.unwrap();
    let (_, b) = call(&c, "GET", "/api/system/checks").await;
    let k = b["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|k| k["code"] == "playback_device_struggling")
        .unwrap()
        .clone();
    assert_eq!(
        (
            k["state"].as_str(),
            k["params"]["stallPct"].as_i64(),
            k["params"]["verdict"].as_str()
        ),
        (Some("warn"), Some(100), Some("device"))
    );
    sqlx::query("UPDATE playback_qoe_sessions SET \"stallCount\" = 0")
        .execute(&pool)
        .await
        .unwrap();
    health::run(&c.st).await.unwrap();
    assert!(
        check_levels(&c)
            .await
            .iter()
            .all(|k| !k.0.starts_with("device:"))
    );
}

#[sqlx::test(migrations = false)]
async fn the_health_route_times_the_database_and_counts_the_log_ring(pool: PgPool) {
    let tmp = std::env::temp_dir();
    let c = ctx(pool, tmp.to_str().unwrap()).await;
    let (s, b) = call(&c, "GET", "/api/system/health").await;
    assert_eq!(s, 200);
    assert!(
        b["database"]["latencyMs"]
            .as_f64()
            .is_some_and(|l| l >= 0.0)
    );
    assert!(b["logs"]["errors24h"].is_u64() && b["logs"]["warnings24h"].is_u64());
    assert!(b["logs"]["errorsCapped"].is_boolean() && b["logs"]["warningsCapped"].is_boolean());
    assert!(
        b["logs"]["since"].is_string(),
        "a fresh process is under a day old"
    );
}

#[sqlx::test(migrations = false)]
async fn folders_on_one_filesystem_are_one_entry_with_the_bytes_added(pool: PgPool) {
    let tmp = std::env::temp_dir();
    let sub = tmp.join(format!("fliks-fs-{}", std::process::id()));
    std::fs::create_dir_all(&sub).unwrap();
    let c = ctx(pool.clone(), tmp.to_str().unwrap()).await;
    sqlx::raw_sql("INSERT INTO libraries (id, name) VALUES (2, 'L2')")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(r#"INSERT INTO library_folders (id, "libraryId", path) VALUES (2, 2, $1)"#)
        .bind(sub.to_str().unwrap())
        .execute(&pool)
        .await
        .unwrap();
    sqlx::raw_sql(
        r#"INSERT INTO library_folders (id, "libraryId", path) VALUES (3, 2, '/nonexistent/fs');
           INSERT INTO media (id, title, type, "libraryId", "folderName") VALUES (11, 'Beta', 'movie', 2, 'b');
           INSERT INTO media_files ("mediaId", "folderId", "relativePath", size, quality, "createdAt")
             VALUES (10, 1, 'a.mkv', 100, 'q', now()), (11, 2, 'b.mkv', 50, 'q', now()), (11, 3, 'c.mkv', 7, 'q', now()),
                    (10, 1, 'old.mkv', 999, 'q', now() - interval '40 days');"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let (s, b) = call(&c, "GET", "/api/system/stats").await;
    assert_eq!(s, 200);
    let fs = b["filesystems"].as_array().unwrap();
    assert_eq!(fs.len(), 2, "{fs:?}");
    assert_eq!(fs[0]["label"], "L1, L2");
    assert_eq!(fs[0]["addedBytes30d"], 150);
    assert_eq!(fs[1]["addedBytes30d"], 7);
    assert!(fs[0]["totalSpace"].as_i64().unwrap() > 0);
}
