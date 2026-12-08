//! Remote workers: the resumable upload, its hash check and the grant that ends with its lease.
use super::{remote, routes::worker_router, store::testing, tokens};
use crate::sync::MutexExt;
use crate::{config::Config, state::AppState};
use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
};
use fliks_engine_core::api::{ResolveMediaId, ResolvePurpose, ResolveRequest};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use tower::ServiceExt;

const SECRET: &str = "0123456789abcdef0123456789abcdef";

async fn world(pool: &PgPool) -> (AppState, String, i64, std::path::PathBuf) {
    crate::db::migrate(pool).await.unwrap();
    let st = AppState::new(pool.clone(), Config::from_lookup(|_| None), SECRET);
    let (row, token) = tokens::create(pool, "w").await.unwrap();
    let dir = std::env::temp_dir().join(format!("fliks-remote-{}", crate::config::random_hex(6)));
    std::fs::create_dir_all(&dir).unwrap();
    let staged = dir.join(".fliks-opt-1-1.tmp");
    let payload =
        json!({"info": {"video": [], "audio": [], "subtitles": []}, "plan": {"level": "remux"}});
    let job = testing::insert(pool, "optimize", None, payload, 0, None).await;
    testing::lease(
        pool,
        job,
        &format!("t{}:w", row.id),
        Some(staged.to_string_lossy().as_ref()),
    )
    .await;
    (st, token, job, staged)
}

async fn put(
    st: &AppState,
    token: &str,
    job: i64,
    offset: u64,
    body: &str,
    last: bool,
) -> (StatusCode, String) {
    put_named(st, token, job, "", offset, body, last).await
}

async fn put_named(
    st: &AppState,
    token: &str,
    job: i64,
    name: &str,
    offset: u64,
    body: &str,
    last: bool,
) -> (StatusCode, String) {
    let query = if name.is_empty() {
        String::new()
    } else {
        format!("?name={name}")
    };
    let req = Request::builder()
        .method(Method::PUT)
        .uri(format!("/engine/jobs/{job}/output{query}"))
        .header("authorization", format!("Bearer {token}"))
        .header("upload-offset", offset.to_string())
        .header("x-fliks-attempt", "1")
        .header("x-fliks-worker-id", "w")
        .header("upload-complete", if last { "?1" } else { "?0" })
        .body(Body::from(body.to_owned()))
        .unwrap();
    let res = worker_router()
        .with_state(st.clone())
        .oneshot(req)
        .await
        .unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
        .await
        .unwrap();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

#[sqlx::test(migrations = false)]
async fn an_upload_is_resumable_and_checked_against_its_hash(pool: PgPool) {
    let (st, token, job, staged) = world(&pool).await;
    assert_eq!(
        put(&st, &token, job, 0, "abcd", false).await.0,
        StatusCode::OK
    );
    let (status, body) = put(&st, &token, job, 2, "cdef", false).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(body.contains(r#""receivedBytes":4"#), "{body}");
    assert_eq!(put(&st, &token, job, 4, "ef", true).await.0, StatusCode::OK);
    assert_eq!(std::fs::read(&staged).unwrap(), b"abcdef");
    let sha: String = Sha256::digest(b"abcdef")
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let at = staged.to_string_lossy().into_owned();
    let key = (job, 1, "");
    assert!(remote::output_error(&st, key, &at, 6, &sha).await.is_none());
    assert!(remote::output_error(&st, key, &at, 6, "00").await.is_some());
    assert!(remote::output_error(&st, key, &at, 5, &sha).await.is_some());
    // Another worker's token cannot write to this lease.
    let (_, other) = tokens::create(&pool, "o").await.unwrap();
    assert_eq!(
        put(&st, &other, job, 6, "x", false).await.0,
        StatusCode::CONFLICT
    );
    let _ = std::fs::remove_dir_all(staged.parent().unwrap());
}

#[sqlx::test(migrations = false)]
async fn a_grant_ends_with_its_lease(pool: PgPool) {
    let (st, _, job, staged) = world(&pool).await;
    let token = st.queue.mint(&st.grant_key, job, 1, 7);
    let req = |file| ResolveRequest {
        media_id: ResolveMediaId::File(file),
        credential: format!("Bearer {token}"),
        purpose: ResolvePurpose::Download,
        subtitle_id: None,
        stream_index: None,
        credential_source: None,
    };
    // Bound to its file: another one is refused.
    assert!(
        !remote::grant_answer(&st, &req(8))
            .await
            .unwrap()
            .unwrap()
            .allow
    );
    // The file row does not exist here: refused too, but the credential is recognised.
    assert!(remote::grant_answer(&st, &req(7)).await.unwrap().is_some());
    testing::requeue(&pool, job).await;
    remote::sweep(&st).await;
    assert!(
        !remote::grant_answer(&st, &req(7))
            .await
            .unwrap()
            .unwrap()
            .allow
    );
    let _ = std::fs::remove_dir_all(staged.parent().unwrap());
}

#[sqlx::test(migrations = false)]
async fn a_grant_survives_a_restart_and_a_forged_one_is_refused(pool: PgPool) {
    let (st, _, job, staged) = world(&pool).await;
    let token = st.queue.mint(&st.grant_key, job, 1, 7);
    // A new process holds no grant map: the signature and the leased row carry the answer.
    let restarted = AppState::new(pool.clone(), Config::from_lookup(|_| None), SECRET);
    let req = |token: &str| ResolveRequest {
        media_id: ResolveMediaId::File(7),
        credential: format!("Bearer {token}"),
        purpose: ResolvePurpose::Download,
        subtitle_id: None,
        stream_index: None,
        credential_source: None,
    };
    let mut parts: Vec<_> = token.split('.').map(str::to_owned).collect();
    let live = |t: String| {
        let st = restarted.clone();
        async move { remote::grant_answer(&st, &req(&t)).await.unwrap() }
    };
    // The file row is missing here, so a valid grant answers deny but is recognised as one.
    assert!(live(token.clone()).await.is_some());
    parts[1] = "2".into();
    let forged = parts.join(".");
    assert!(!live(forged).await.unwrap().allow);
    assert!(super::remote::parse_grant(&restarted.grant_key, &token).is_some());
    assert!(super::remote::parse_grant(b"another key", &token).is_none());
    let _ = std::fs::remove_dir_all(staged.parent().unwrap());
}

#[sqlx::test(migrations = false)]
async fn an_upload_cuts_leftovers_renews_the_lease_and_has_a_ceiling(pool: PgPool) {
    let (st, token, job, staged) = world(&pool).await;
    assert_eq!(
        put(&st, &token, job, 0, "abcd", false).await.0,
        StatusCode::OK
    );
    // Bytes a failed write left past the counted length are overwritten, not kept.
    std::fs::write(&staged, b"abcdXX").unwrap();
    sqlx::query(r#"UPDATE worker_jobs SET "leaseUntil" = now() + interval '1 second'"#)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(put(&st, &token, job, 4, "ef", true).await.0, StatusCode::OK);
    assert_eq!(std::fs::read(&staged).unwrap(), b"abcdef");
    let left: f64 = sqlx::query_scalar(
        r#"SELECT extract(epoch FROM "leaseUntil" - now())::float8 FROM worker_jobs WHERE "jobId" = $1"#,
    )
    .bind(job)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(left > 30.0, "{left}");
    assert_eq!(
        put(&st, &token, job, 1 << 40, "x", false).await.0,
        StatusCode::PAYLOAD_TOO_LARGE
    );
    let _ = std::fs::remove_dir_all(staged.parent().unwrap());
}

#[sqlx::test(migrations = false)]
async fn a_failed_hash_leaves_the_upload_unloaded(pool: PgPool) {
    let (st, token, job, staged) = world(&pool).await;
    // A directory cannot be hashed: the upload stays unloaded and the call fails instead of counting 0.
    std::fs::create_dir(&staged).unwrap();
    assert_eq!(
        put(&st, &token, job, 0, "ab", false).await.0,
        StatusCode::INTERNAL_SERVER_ERROR
    );
    std::fs::remove_dir(&staged).unwrap();
    assert_eq!(put(&st, &token, job, 0, "ab", true).await.0, StatusCode::OK);
    let _ = std::fs::remove_dir_all(staged.parent().unwrap());
}

#[sqlx::test(migrations = false)]
async fn a_stale_result_does_not_touch_the_live_upload(pool: PgPool) {
    let (st, token, job, staged) = world(&pool).await;
    assert_eq!(
        put(&st, &token, job, 0, "abcd", false).await.0,
        StatusCode::OK
    );
    let req = Request::builder()
        .method(Method::POST)
        .uri(format!("/engine/jobs/{job}/result"))
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(Body::from(
            json!({"workerId": "w", "attempt": 0, "ok": true, "outSize": 4, "outSha256": "00"})
                .to_string(),
        ))
        .unwrap();
    let res = worker_router()
        .with_state(st.clone())
        .oneshot(req)
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CONFLICT);
    assert_eq!(st.queue.uploads.lock_clean().len(), 1);
    assert!(
        st.queue
            .uploads
            .lock_clean()
            .contains_key(&(job, 1, String::new()))
    );
    let _ = std::fs::remove_dir_all(staged.parent().unwrap());
}

#[sqlx::test(migrations = false)]
async fn a_rename_keeps_the_leases_of_a_token(pool: PgPool) {
    crate::db::migrate(&pool).await.unwrap();
    let (row, _) = tokens::create(&pool, "w").await.unwrap();
    let patch = |v: serde_json::Value| serde_json::from_value::<tokens::Patch>(v).unwrap();
    let changed = |v| async {
        tokens::update(&pool, row.id, &patch(v))
            .await
            .unwrap()
            .unwrap()
    };
    let ended = |v| async { changed(v).await.ended };
    assert!(!ended(json!({"name": "renamed"})).await);
    assert!(ended(json!({"pathAccess": "shared"})).await);
    assert!(!ended(json!({"pathAccess": "shared"})).await);
    assert!(ended(json!({"enabled": false})).await);
}

#[sqlx::test(migrations = false)]
async fn a_node_patch_drops_the_instances_only_when_the_node_changes(pool: PgPool) {
    crate::db::migrate(&pool).await.unwrap();
    let (row, _) = tokens::create(&pool, "w").await.unwrap();
    let patch = |v: serde_json::Value| serde_json::from_value::<tokens::Patch>(v).unwrap();
    let node = |v| async {
        tokens::update(&pool, row.id, &patch(v))
            .await
            .unwrap()
            .unwrap()
            .node
    };
    assert!(!node(json!({"name": "renamed", "maxSessions": 2})).await);
    let url = "https://n.example.com";
    assert!(node(json!({"role": "both", "playbackUrl": url})).await);
    assert!(!node(json!({"role": "both", "playbackUrl": url})).await);
    assert!(node(json!({"playbackUrl": "https://m.example.com"})).await);
    assert!(node(json!({"enabled": false})).await);
    let t = tokens::list(&pool).await.unwrap().remove(0);
    assert_eq!(
        (t.role.as_str(), t.max_sessions, t.max_transcodes),
        ("both", Some(2), None)
    );
    // A patch that slips past the handler's check meets the constraint it is named after.
    let bad = tokens::update(&pool, row.id, &patch(json!({"playbackUrl": null}))).await;
    assert!(matches!(
        bad,
        Err(sqlx::Error::Database(e)) if e.constraint() == Some("worker_tokens_playback_url")
    ));
    // `null` clears a cap, an absent key keeps it.
    node(json!({"maxSessions": null})).await;
    assert_eq!(tokens::list(&pool).await.unwrap()[0].max_sessions, None);
}

#[sqlx::test(migrations = false)]
async fn stems_of_one_attempt_are_independent_uploads(pool: PgPool) {
    let (st, token, job, staged) = world(&pool).await;
    sqlx::query(
        r#"UPDATE tasks SET kind = 'separate' WHERE id = (SELECT "taskId" FROM worker_jobs WHERE "jobId" = $1)"#,
    )
    .bind(job)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(r#"UPDATE worker_jobs SET "stagedPath" = NULL WHERE "jobId" = $1"#)
        .bind(job)
        .execute(&pool)
        .await
        .unwrap();
    let up = |name, offset, body, last| put_named(&st, &token, job, name, offset, body, last);
    assert_eq!(up("vocals", 0, "abcd", false).await.0, StatusCode::OK);
    assert_eq!(up("guide", 0, "xy", true).await.0, StatusCode::OK);
    assert_eq!(up("vocals", 4, "ef", true).await.0, StatusCode::OK);
    let read = |name| std::fs::read(remote::upload_path(job, 1, name)).unwrap();
    assert_eq!(
        (read("vocals"), read("guide")),
        (b"abcdef".to_vec(), b"xy".to_vec())
    );
    assert_eq!(up("drums", 0, "x", false).await.0, StatusCode::BAD_REQUEST);
    // An unnamed chunk is the optimize output: refused on a separate job.
    assert_eq!(
        put(&st, &token, job, 0, "x", false).await.0,
        StatusCode::CONFLICT
    );
    for name in ["vocals", "guide"] {
        let _ = std::fs::remove_file(remote::upload_path(job, 1, name));
    }
    let _ = std::fs::remove_dir_all(staged.parent().unwrap());
}

#[sqlx::test(migrations = false)]
async fn a_named_chunk_on_an_optimize_job_is_fenced(pool: PgPool) {
    let (st, token, job, staged) = world(&pool).await;
    assert_eq!(
        put_named(&st, &token, job, "vocals", 0, "x", false).await.0,
        StatusCode::CONFLICT
    );
    let _ = std::fs::remove_dir_all(staged.parent().unwrap());
}

#[sqlx::test(migrations = false)]
async fn a_revoked_token_ends_a_long_poll_in_flight(pool: PgPool) {
    let (st, token, _, staged) = world(&pool).await;
    sqlx::query("DELETE FROM tasks")
        .execute(&pool)
        .await
        .unwrap();
    let tid: i32 = sqlx::query_scalar("SELECT id FROM worker_tokens")
        .fetch_one(&pool)
        .await
        .unwrap();
    let device = serde_json::from_value(
        json!({"id": "cpu", "encoders": [], "decoders": [], "maxJobs": 1, "pause": "suspend"}),
    )
    .unwrap();
    st.queue.register(
        format!("t{tid}:w"),
        super::Worker {
            principal: super::Principal::Token(tid),
            engine_version: "1".into(),
            devices: vec![device],
            features: vec![],
        },
    );
    let req = Request::builder()
        .method(Method::POST)
        .uri("/engine/jobs/lease")
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(Body::from(
            json!({"workerId": "w", "deviceId": "cpu"}).to_string(),
        ))
        .unwrap();
    let app = worker_router().with_state(st.clone());
    let poll = tokio::spawn(async move { app.oneshot(req).await.unwrap().status() });
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    sqlx::query(r#"UPDATE worker_tokens SET "revokedAt" = now()"#)
        .execute(&pool)
        .await
        .unwrap();
    st.queue.wake.notify_waiters();
    let status = tokio::time::timeout(std::time::Duration::from_secs(5), poll)
        .await
        .expect("the poll ended")
        .unwrap();
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let _ = std::fs::remove_dir_all(staged.parent().unwrap());
}

#[sqlx::test(migrations = false)]
async fn the_settings_feed_answers_changed_settings_and_holds_equal_ones(pool: PgPool) {
    let (st, token, _, staged) = world(&pool).await;
    let tid: i32 = sqlx::query_scalar("SELECT id FROM worker_tokens")
        .fetch_one(&pool)
        .await
        .unwrap();
    let device: fliks_engine_core::api::WorkerDevice = serde_json::from_value(
        json!({"id": "cpu", "encoders": [], "decoders": [], "maxJobs": 1, "pause": "suspend"}),
    )
    .unwrap();
    let call = |settings: serde_json::Value| {
        let req = Request::builder()
            .method(Method::POST)
            .uri("/engine/workers/settings")
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json")
            .body(Body::from(
                json!({"workerId": "w", "settings": settings}).to_string(),
            ))
            .unwrap();
        worker_router().with_state(st.clone()).oneshot(req)
    };
    let stale = json!({"leaseS": 1, "heartbeatS": 1, "longPollS": 1, "uploadChunkBytes": 1});
    assert_eq!(
        call(stale.clone()).await.unwrap().status(),
        StatusCode::NOT_FOUND
    );
    st.queue.register(
        format!("t{tid}:w"),
        super::Worker {
            principal: super::Principal::Token(tid),
            engine_version: "1".into(),
            devices: vec![device],
            features: vec![],
        },
    );
    let res = call(stale).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = axum::body::to_bytes(res.into_body(), 1 << 20)
        .await
        .unwrap();
    let current: serde_json::Value = serde_json::from_slice(&body).unwrap();
    st.queue
        .settings_poll
        .set(std::time::Duration::from_millis(300));
    let held = call(current).await.unwrap();
    assert_eq!(held.status(), StatusCode::NO_CONTENT);
    let _ = std::fs::remove_dir_all(staged.parent().unwrap());
}

fn token_worker(tid: i32, encoders: &[&str]) -> super::Worker {
    let device: fliks_engine_core::api::WorkerDevice = serde_json::from_value(json!({
        "id": "cpu", "encoders": encoders, "decoders": [], "maxJobs": 1, "pause": "suspend"
    }))
    .unwrap();
    super::Worker {
        principal: super::Principal::Token(tid),
        engine_version: "1".into(),
        devices: vec![device],
        features: vec![super::routes::RELATIVE_INPUT.into()],
    }
}

async fn post(
    st: &AppState,
    token: &str,
    uri: &str,
    body: serde_json::Value,
) -> axum::response::Response {
    let req = Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    worker_router()
        .with_state(st.clone())
        .oneshot(req)
        .await
        .unwrap()
}

#[sqlx::test(migrations = false)]
async fn a_not_ready_lease_answers_204_at_once_and_is_recorded(pool: PgPool) {
    let (st, token, _, staged) = world(&pool).await;
    let tid: i32 = sqlx::query_scalar("SELECT id FROM worker_tokens")
        .fetch_one(&pool)
        .await
        .unwrap();
    let key = format!("t{tid}:w");
    st.queue.register(key.clone(), token_worker(tid, &[]));
    let started = std::time::Instant::now();
    let res = post(
        &st,
        &token,
        "/engine/jobs/lease",
        json!({"workerId": "w", "deviceId": "cpu", "notReady": "gpu_playback"}),
    )
    .await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
    assert_eq!(
        st.queue.not_ready(&key)["cpu"].reason,
        fliks_engine_core::api::PauseReason::GpuPlayback
    );
    let _ = std::fs::remove_dir_all(staged.parent().unwrap());
}

#[sqlx::test(migrations = false)]
async fn a_hardware_failure_fails_the_job_when_no_cpu_can_redo_it(pool: PgPool) {
    let (st, token, job, staged) = world(&pool).await;
    let tid: i32 = sqlx::query_scalar("SELECT id FROM worker_tokens")
        .fetch_one(&pool)
        .await
        .unwrap();
    sqlx::query(r#"UPDATE tasks SET payload = jsonb_set(payload, '{plan,codec}', '"hevc"')"#)
        .execute(&pool)
        .await
        .unwrap();
    let result = json!({"workerId": "w", "attempt": 1, "ok": false, "outSize": 0,
        "error": {"class": "hardware", "message": "nvenc failed"}});
    st.queue
        .register(format!("t{tid}:w"), token_worker(tid, &["hevc_nvenc"]));
    let res = post(
        &st,
        &token,
        &format!("/engine/jobs/{job}/result"),
        result.clone(),
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(testing::state(&pool, job).await, "failed");
    let _ = std::fs::remove_dir_all(staged.parent().unwrap());
}

#[test]
fn a_token_worker_on_another_engine_version_needs_an_update() {
    let w = super::Worker {
        features: vec![super::routes::RELATIVE_INPUT.into()],
        ..token_worker(1, &[])
    };
    let http = super::routes::Reach::Http;
    assert!(!super::routes::outdated(&w, &http, Some("1")));
    assert!(!super::routes::outdated(&w, &http, None));
    assert!(super::routes::outdated(&w, &http, Some("2")));
    let local = super::Worker {
        principal: super::Principal::Local,
        ..w
    };
    assert!(!super::routes::outdated(&local, &http, Some("2")));
}

#[sqlx::test(migrations = false)]
async fn a_hardware_failure_is_redone_when_a_cpu_can_encode_the_codec(pool: PgPool) {
    let (st, token, job, staged) = world(&pool).await;
    let tid: i32 = sqlx::query_scalar("SELECT id FROM worker_tokens")
        .fetch_one(&pool)
        .await
        .unwrap();
    sqlx::query(r#"UPDATE tasks SET payload = jsonb_set(payload, '{plan,codec}', '"hevc"')"#)
        .execute(&pool)
        .await
        .unwrap();
    st.queue.register(
        format!("t{tid}:w"),
        token_worker(tid, &["hevc_nvenc", "libx265"]),
    );
    let body = json!({"workerId": "w", "attempt": 1, "ok": false, "outSize": 0,
        "error": {"class": "hardware", "message": "nvenc failed"}});
    let res = post(&st, &token, &format!("/engine/jobs/{job}/result"), body).await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(testing::state(&pool, job).await, "queued");
    let _ = std::fs::remove_dir_all(staged.parent().unwrap());
}
