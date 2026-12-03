//! The wire gaps of the task views: the failed filter, the summary, the stop note, the worker wait reason, the
//! skipped child of a bulk root.
use crate::session;
use axum::{Router, body::Body, http::Request};
use fliks_server::{
    app,
    config::Config,
    queue::settings,
    state::AppState,
    tasks::{self, NewTask, Origin},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

const SECRET: &str = "0123456789abcdef0123456789abcdef";

struct Ctx {
    app: Router,
    st: AppState,
    admin: String,
}

async fn ctx(pool: PgPool) -> Ctx {
    fliks_server::db::migrate(&pool).await.unwrap();
    sqlx::raw_sql(r#"INSERT INTO users (id, username, "isAdmin") VALUES (1, 'admin', true)"#)
        .execute(&pool)
        .await
        .unwrap();
    let st = AppState::new(pool, Config::from_lookup(|_| None), SECRET);
    Ctx {
        admin: session::token(&st, 1, "admin").await,
        app: app::router(st.clone(), None, std::env::temp_dir(), None),
        st,
    }
}

async fn get(c: &Ctx, uri: &str) -> Value {
    let req = Request::builder()
        .uri(uri)
        .header("authorization", format!("Bearer {}", c.admin))
        .body(Body::empty())
        .unwrap();
    let res = c.app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    assert_eq!(status, 200, "{uri}: {}", String::from_utf8_lossy(&bytes));
    serde_json::from_slice(&bytes).unwrap()
}

#[sqlx::test(migrations = false)]
async fn the_failed_filter_keeps_a_done_root_with_failed_children(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    sqlx::query(
        r#"INSERT INTO tasks (id, "rootId", kind, lane, state, "originKind", result, "endedAt", position) VALUES
             (1, 1, 'RescanAll', 'RescanAll', 'failed', 'manual', NULL, now(), 1),
             (2, 2, 'RescanAll', 'RescanAll', 'done', 'manual', '{"counts": {"failed": 2}}', now(), 2),
             (3, 3, 'RescanAll', 'RescanAll', 'done', 'manual', '{"counts": {"failed": 0}}', now(), 3)"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let b = get(&c, "/api/tasks?view=history&state=failed").await;
    let mut ids: Vec<i64> = b["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_i64().unwrap())
        .collect();
    ids.sort_unstable();
    assert_eq!(ids, [1, 2]);
}

#[sqlx::test(migrations = false)]
async fn exclude_leaves_a_category_out_and_keeps_its_count(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    sqlx::query(
        r#"INSERT INTO tasks (id, "rootId", kind, lane, state, "originKind", position) VALUES
             (1, 1, 'optimize', 'optimize', 'queued', 'system', 1),
             (2, 2, 'RescanAll', 'RescanAll', 'queued', 'manual', 2)"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    for view in ["live", "flat"] {
        let b = get(&c, &format!("/api/tasks?view={view}&exclude=optimize")).await;
        let ids: Vec<i64> = b["data"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["id"].as_i64().unwrap())
            .collect();
        assert_eq!(ids, [2], "{view}");
        assert_eq!(b["total"], 1, "{view}");
        assert_eq!(b["counts"]["optimize"], 1, "{view}");
    }
}

#[sqlx::test(migrations = false)]
async fn the_summary_counts_the_downloads_waiting_for_their_import(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    sqlx::query(
        r#"INSERT INTO tasks (id, "rootId", kind, lane, state, "originKind", position) VALUES
             (1, 1, 'Import', 'import', 'queued', 'download', 1),
             (2, 2, 'Import', 'import', 'running', 'download', 2),
             (3, 3, 'Import', 'import', 'queued', 'manual', 3)"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let b = get(&c, "/api/tasks/summary").await;
    assert_eq!(b["downloadsAwaitingImport"], 1);
}

#[sqlx::test(migrations = false)]
async fn a_row_serves_its_label_stop_note_and_worker_wait_reason(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    settings::save(
        &pool,
        &settings::Settings {
            paused: true,
            ..settings::Settings::default()
        },
    )
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO tasks (id, "rootId", kind, lane, state, phase, "originKind", result, label, position) VALUES
             (1, 1, 'LibraryImport', 'library-import:1', 'running', 'children', 'library',
                '{"counts": {"total": 10}}', '{"key": "tasks.kind.Custom", "params": {"n": 1}}', 1)"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO tasks (id, "parentId", "rootId", kind, lane, state, phase, "originKind", position) VALUES
             (2, 1, 1, 'LibraryTitle', 'import', 'done', NULL, 'library', 2),
             (3, 1, 1, 'LibraryTitle', 'import', 'running', 'children', 'library', 3),
             (4, 1, 1, 'LibraryTitle', 'import', 'running', NULL, 'library', 4),
             (5, NULL, 5, 'optimize', 'optimize', 'queued', NULL, 'system', 5)"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let root = get(&c, "/api/tasks/1").await;
    assert_eq!(root["label"]["params"]["n"], 1);
    assert_eq!(
        root["stopNote"],
        json!({"key": "tasks.stop_note.LibraryImport", "params": {"done": 2, "remaining": 8}}),
        "the imports past their own body count, the finalising ones are the step"
    );
    assert_eq!(root["progress"]["current"], 2);
    assert_eq!(
        root["step"],
        json!({"key": "tasks.step.finalising", "params": {"count": 1}})
    );
    let job = get(&c, "/api/tasks/5").await;
    assert_eq!(job["waitReason"]["key"], "tasks.wait.optimize_paused");
}

#[sqlx::test(migrations = false)]
async fn a_bulk_item_held_by_another_task_is_a_skipped_child(pool: PgPool) {
    let c = ctx(pool.clone()).await;
    sqlx::raw_sql(r#"INSERT INTO media (id, title, type) VALUES (10, 'Alpha', 'movie')"#)
        .execute(&pool)
        .await
        .unwrap();
    let st = &c.st;
    tasks::spawn(st);
    let mut held = NewTask::new("Rescan")
        .media(10, None)
        .payload(json!({"mediaId": 10, "force": false}))
        .origin(Origin::manual(None));
    held.not_before = Some(chrono::Utc::now() + chrono::Duration::days(1));
    tasks::enqueue(st, held).await.unwrap();
    let root = tasks::enqueue(st, NewTask::new("RescanAll").origin(Origin::scheduled()))
        .await
        .unwrap()
        .id;
    tasks::wait_for(st, root).await.unwrap();
    let counts: Option<Value> =
        sqlx::query_scalar("SELECT result -> 'counts' FROM tasks WHERE id = $1")
            .bind(root)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(counts.unwrap()["skipped"], 1);
}
