//! The queue through its SQL: fencing, restart, retries, capabilities and the cancel trigger.
use super::store::{self, Settled, Want};
use crate::sync::MutexExt;
use fliks_engine_core::api::{JobError, JobErrorClass};
use serde_json::json;
use sqlx::PgPool;

async fn job(pool: &PgPool, codec: Option<&str>, in_path: &str) -> i64 {
    let plan = json!({ "level": "reencode", "codec": codec });
    let payload = json!({ "info": { "video": [], "audio": [], "subtitles": [] }, "plan": plan });
    testing::insert(pool, "optimize", None, payload, 0, Some(in_path)).await
}

fn want<'a>(key: &'a str, codecs: &'a [String]) -> Want<'a> {
    Want {
        key,
        device: "cpu",
        hw: &[],
        sw: codecs,
        fallback: codecs,
        path_fallback: codecs,
        max_jobs: 1,
        encodes: true,
        local: false,
        karaoke: false,
        analysis: &[],
    }
}

fn err(class: JobErrorClass) -> JobError {
    JobError {
        class,
        message: "x".into(),
        stderr_tail: None,
    }
}

use super::store::testing::{self, state};

#[sqlx::test(migrations = false)]
async fn a_stale_worker_is_fenced_out_after_its_lease_expired(pool: PgPool) {
    crate::db::migrate(&pool).await.unwrap();
    let hevc = vec!["hevc".to_string()];
    let id = job(&pool, Some("hevc"), "/m/a.mkv").await;
    let first = store::take(&pool, &want("w1", &hevc))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first.attempt, 1);
    sqlx::query(r#"UPDATE worker_jobs SET "leaseUntil" = now() - interval '3 minutes'"#)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(store::expire(&pool).await.unwrap(), 1);
    let second = store::take(&pool, &want("w2", &hevc))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(second.attempt, 2);
    assert!(
        store::heartbeat(&pool, id, "w1", 1, 0.5, None, None)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        store::succeed(&pool, id, "w1", 1, 9, Some("ab"), None)
            .await
            .unwrap(),
        Settled::Stale
    );
    assert!(
        store::heartbeat(&pool, id, "w2", 2, 0.5, None, None)
            .await
            .unwrap()
            .is_some()
    );
}

#[sqlx::test(migrations = false)]
async fn a_restart_mid_job_keeps_the_lease(pool: PgPool) {
    crate::db::migrate(&pool).await.unwrap();
    let id = job(&pool, None, "/m/a.mkv").await;
    store::take(&pool, &want("w1", &[])).await.unwrap().unwrap();
    sqlx::query(r#"UPDATE worker_jobs SET "leaseUntil" = now() - interval '1 minute'"#)
        .execute(&pool)
        .await
        .unwrap();
    store::boot(&pool).await.unwrap();
    assert_eq!(store::expire(&pool).await.unwrap(), 0);
    let beat = store::heartbeat(&pool, id, "w1", 1, 0.4, None, None)
        .await
        .unwrap()
        .unwrap();
    assert!(!beat.cancel);
    assert_eq!(state(&pool, id).await, "leased");
}

#[sqlx::test(migrations = false)]
async fn a_device_only_takes_a_codec_it_encodes(pool: PgPool) {
    crate::db::migrate(&pool).await.unwrap();
    job(&pool, Some("av1"), "/m/a.mkv").await;
    let hevc = vec!["hevc".to_string()];
    assert!(
        store::take(&pool, &want("w1", &hevc))
            .await
            .unwrap()
            .is_none()
    );
    let av1 = vec!["av1".to_string()];
    assert!(
        store::take(&pool, &want("w1", &av1))
            .await
            .unwrap()
            .is_some()
    );
}

#[sqlx::test(migrations = false)]
async fn a_job_without_a_codec_is_only_leased_to_the_cpu_device(pool: PgPool) {
    crate::db::migrate(&pool).await.unwrap();
    let id = job(&pool, None, "/m/a.mkv").await;
    let hevc = vec!["hevc".to_string()];
    let gpu = Want {
        device: "gpu0",
        hw: &hevc,
        ..want("w1", &hevc)
    };
    assert!(store::take(&pool, &gpu).await.unwrap().is_none());
    let taken = store::take(&pool, &want("w1", &hevc))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(taken.id, id);
}

#[sqlx::test(migrations = false)]
async fn a_hardware_planned_encode_stays_off_the_cpu_while_a_gpu_exists(pool: PgPool) {
    crate::db::migrate(&pool).await.unwrap();
    let id = job(&pool, Some("hevc"), "/m/a.mkv").await;
    let hevc = vec!["hevc".to_string()];
    fn cpu<'a>(sw: &'a [String], fallback: &'a [String]) -> Want<'a> {
        Want {
            hw: &[],
            sw,
            fallback,
            ..want("w1", &[])
        }
    }
    // A registered device encodes hevc in hardware: the cpu has no fallback.
    assert!(
        store::take(&pool, &cpu(&hevc, &[]))
            .await
            .unwrap()
            .is_none()
    );
    let gpu = Want {
        device: "gpu0",
        hw: &hevc,
        sw: &[],
        fallback: &[],
        ..want("w1", &[])
    };
    assert!(store::take(&pool, &gpu).await.unwrap().is_some());
    testing::requeue(&pool, id).await;
    // Nobody has hardware: the cpu takes it, and a software plan goes to software devices only.
    let fallback = vec!["hevc".to_string()];
    assert!(
        store::take(&pool, &cpu(&hevc, &fallback))
            .await
            .unwrap()
            .is_some()
    );
}

#[sqlx::test(migrations = false)]
async fn a_device_capped_at_zero_takes_no_encode_but_the_other_jobs(pool: PgPool) {
    crate::db::migrate(&pool).await.unwrap();
    let hevc = vec!["hevc".to_string()];
    let encode = job(&pool, Some("hevc"), "/m/a.mkv").await;
    let off = Want {
        encodes: false,
        ..want("w1", &hevc)
    };
    let remux = job(&pool, None, "/m/b.mkv").await;
    assert_eq!(store::take(&pool, &off).await.unwrap().unwrap().id, remux);
    assert!(store::take(&pool, &off).await.unwrap().is_none());
    assert_eq!(state(&pool, encode).await, "queued");
}

#[sqlx::test(migrations = false)]
async fn a_plan_with_sidecars_falls_back_against_path_readers_only(pool: PgPool) {
    crate::db::migrate(&pool).await.unwrap();
    let hevc = vec!["hevc".to_string()];
    let plain = job(&pool, Some("hevc"), "/m/a.mkv").await;
    let sidecar = job(&pool, Some("hevc"), "/m/b.mkv").await;
    sqlx::query(r#"UPDATE tasks SET payload = jsonb_set(payload, '{plan,extraSubtitles}', '["/m/b.srt"]') WHERE id = (SELECT "taskId" FROM worker_jobs WHERE "jobId" = $1)"#)
        .bind(sidecar)
        .execute(&pool)
        .await
        .unwrap();
    // A remote GPU encodes hevc: the local cpu only takes what that GPU cannot read.
    let cpu = Want {
        local: true,
        fallback: &[],
        ..want("w", &hevc)
    };
    assert_eq!(store::take(&pool, &cpu).await.unwrap().unwrap().id, sidecar);
    assert!(store::take(&pool, &cpu).await.unwrap().is_none());
    assert_eq!(state(&pool, plain).await, "queued");
}

#[sqlx::test(migrations = false)]
async fn a_handed_back_job_is_queued_again_at_once_without_counting(pool: PgPool) {
    crate::db::migrate(&pool).await.unwrap();
    let hevc = vec!["hevc".to_string()];
    let id = job(&pool, Some("hevc"), "/m/a.mkv").await;
    store::take(&pool, &want("t1:w", &hevc))
        .await
        .unwrap()
        .unwrap();
    store::hand_back(&pool, id, "t1:w", 1, &err(JobErrorClass::Io))
        .await
        .unwrap();
    let (state, failures, worker): (String, i32, Option<String>) = sqlx::query_as(
        r#"SELECT t.state, w.failures, w."workerId" FROM tasks t JOIN worker_jobs w ON w."taskId" = t.id
           WHERE w."jobId" = $1 AND t."notBefore" <= now()"#,
    )
    .bind(id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((state.as_str(), failures, worker), ("queued", 0, None));
}

#[test]
fn a_blocked_instance_is_freed_by_its_hello_or_its_token() {
    let q = super::Shared::default();
    let w = super::Worker {
        principal: super::Principal::Token(1),
        engine_version: "1".into(),
        devices: vec![],
        features: vec![],
    };
    q.block("t1:a");
    q.block("t2:a");
    q.unblock_token(1);
    assert!(!q.blocked("t1:a") && q.blocked("t2:a"));
    q.register("t2:a".into(), w);
    assert!(!q.blocked("t2:a"));
}

#[sqlx::test(migrations = false)]
async fn a_job_running_off_its_leased_gpu_counts_on_the_device_it_runs_on(pool: PgPool) {
    crate::db::migrate(&pool).await.unwrap();
    let a = job(&pool, Some("hevc"), "/m/a.mkv").await;
    let b = job(&pool, Some("hevc"), "/m/b.mkv").await;
    let c = job(&pool, Some("hevc"), "/m/c.mkv").await;
    let hevc = vec!["hevc".to_string()];
    let gpu = Want {
        device: "gpu0",
        hw: &hevc,
        sw: &[],
        fallback: &[],
        ..want("w1", &[])
    };
    let cpu = want("w1", &hevc);
    let beat = |id, on| store::heartbeat(&pool, id, "w1", 1, 0.5, None, on);
    assert!(store::take(&pool, &gpu).await.unwrap().is_some());
    assert!(store::take(&pool, &gpu).await.unwrap().is_none());
    // The hardware encode was redone in software: the GPU is free, the CPU slot is taken.
    beat(a, Some("cpu")).await.unwrap().unwrap();
    assert!(store::take(&pool, &cpu).await.unwrap().is_none());
    assert!(store::take(&pool, &gpu).await.unwrap().is_some());
    assert_eq!(state(&pool, b).await, "leased");
    // Two leases moved off a one-slot GPU: a third waits.
    beat(b, Some("cpu")).await.unwrap().unwrap();
    assert!(store::take(&pool, &gpu).await.unwrap().is_none());
    assert_eq!(state(&pool, c).await, "queued");
}

#[sqlx::test(migrations = false)]
async fn engine_failures_retry_then_fail_and_busy_does_not_count(pool: PgPool) {
    crate::db::migrate(&pool).await.unwrap();
    let id = job(&pool, None, "/m/a.mkv").await;
    for attempt in 1..=3 {
        sqlx::query(r#"UPDATE tasks SET "notBefore" = now()"#)
            .execute(&pool)
            .await
            .unwrap();
        store::take(&pool, &want("w1", &[])).await.unwrap().unwrap();
        let e = JobError {
            message: format!("crash {attempt}"),
            ..err(JobErrorClass::Engine)
        };
        store::fail(&pool, id, "w1", attempt, &e).await.unwrap();
    }
    assert_eq!(state(&pool, id).await, "failed");
    let busy = job(&pool, None, "/m/b.mkv").await;
    store::take(&pool, &want("w1", &[])).await.unwrap().unwrap();
    store::fail(&pool, busy, "w1", 1, &err(JobErrorClass::Busy))
        .await
        .unwrap();
    let failures: i32 =
        sqlx::query_scalar(r#"SELECT failures FROM worker_jobs WHERE "jobId" = $1"#)
            .bind(busy)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!((state(&pool, busy).await.as_str(), failures), ("queued", 0));
}

#[sqlx::test(migrations = false)]
async fn hello_requeues_the_leases_the_instance_no_longer_holds(pool: PgPool) {
    crate::db::migrate(&pool).await.unwrap();
    let hevc = vec!["hevc".to_string()];
    let kept = job(&pool, Some("hevc"), "/m/a.mkv").await;
    let lost = job(&pool, Some("hevc"), "/m/b.mkv").await;
    store::take(&pool, &want("w1", &hevc))
        .await
        .unwrap()
        .unwrap();
    store::take(
        &pool,
        &Want {
            device: "gpu",
            ..want("w1", &hevc)
        },
    )
    .await
    .unwrap()
    .unwrap();
    let abandon = store::hello(&pool, "w1", &[(kept, 1), (999, 1)])
        .await
        .unwrap();
    assert_eq!(abandon, vec![999]);
    assert_eq!(state(&pool, kept).await, "leased");
    assert_eq!(state(&pool, lost).await, "queued");
}

#[sqlx::test(migrations = false)]
async fn moving_or_deleting_a_media_file_cancels_its_pending_job(pool: PgPool) {
    crate::db::migrate(&pool).await.unwrap();
    sqlx::raw_sql(
        r#"INSERT INTO libraries (id, name) VALUES (1, 'L');
           INSERT INTO library_folders (id, "libraryId", path) VALUES (1, 1, '/m');
           INSERT INTO media (id, title, type) VALUES (1, 'M', 'movie')"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    for sql in [
        r#"UPDATE media_files SET "relativePath" = 'b.mkv' WHERE id = $1"#,
        r#"DELETE FROM media_files WHERE id = $1"#,
    ] {
        let file: i32 = sqlx::query_scalar(
            r#"INSERT INTO media_files ("mediaId", "folderId", "relativePath", size, quality) VALUES (1, 1, 'a.mkv', 1, 'x') RETURNING id"#,
        )
        .fetch_one(&pool).await.unwrap();
        let id = job(&pool, None, "/m/a.mkv").await;
        sqlx::query(r#"UPDATE tasks SET "mediaFileId" = $2 WHERE id = (SELECT "taskId" FROM worker_jobs WHERE "jobId" = $1)"#)
            .bind(id)
            .bind(file)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(sql).bind(file).execute(&pool).await.unwrap();
        assert_eq!(state(&pool, id).await, "cancelled");
    }
}

#[sqlx::test(migrations = false)]
async fn a_worker_without_the_library_is_not_leased_what_needs_server_paths(pool: PgPool) {
    crate::db::migrate(&pool).await.unwrap();
    let hevc = vec!["hevc".to_string()];
    for plan in [
        json!({ "level": "metadata", "codec": null }),
        json!({ "level": "remux", "codec": null, "extraSubtitles": [{ "path": "/m/a.srt" }] }),
    ] {
        let payload =
            json!({ "info": { "video": [], "audio": [], "subtitles": [] }, "plan": plan });
        testing::insert(&pool, "optimize", None, payload, 0, Some("/m/a.mkv")).await;
    }
    assert!(
        store::take(&pool, &want("t1:w", &hevc))
            .await
            .unwrap()
            .is_none()
    );
    let local = Want {
        local: true,
        ..want("w", &hevc)
    };
    assert!(store::take(&pool, &local).await.unwrap().is_some());
}

#[test]
fn workers_lists_only_live_instances() {
    let q = super::Shared::default();
    let w = || super::Worker {
        principal: super::Principal::Local,
        engine_version: "1".into(),
        devices: vec![],
        features: vec![],
    };
    q.register("old".into(), w());
    q.register("new".into(), w());
    q.seen.lock_clean().insert(
        "old".into(),
        std::time::Instant::now() - super::LIVE - std::time::Duration::from_secs(1),
    );
    let keys: Vec<String> = q.workers().into_iter().map(|(k, ..)| k).collect();
    assert_eq!(keys, ["new"]);
}

#[sqlx::test(migrations = false)]
async fn a_lease_wakes_the_job_watcher(pool: PgPool) {
    use futures_util::FutureExt;
    crate::db::migrate(&pool).await.unwrap();
    let hevc = vec!["hevc".to_string()];
    job(&pool, Some("hevc"), "/m/a.mkv").await;
    let woken = super::watch::CHANGED.notified();
    tokio::pin!(woken);
    woken.as_mut().enable();
    store::take(&pool, &want("w1", &hevc))
        .await
        .unwrap()
        .unwrap();
    assert!(woken.as_mut().now_or_never().is_some());
}

async fn separate_job(pool: &PgPool) -> i64 {
    let payload = json!({"info": {"video": [], "audio": [], "subtitles": []}});
    testing::insert(pool, "separate", None, payload, -1, Some("/m/a.flac")).await
}

#[sqlx::test(migrations = false)]
async fn a_separate_job_goes_only_to_a_karaoke_worker_on_its_cpu_device(pool: PgPool) {
    crate::db::migrate(&pool).await.unwrap();
    separate_job(&pool).await;
    let on = |device: &'static str| Want {
        device,
        karaoke: true,
        ..want("w1", &[])
    };
    assert!(
        store::take(&pool, &want("w1", &[]))
            .await
            .unwrap()
            .is_none()
    );
    assert!(store::take(&pool, &on("gpu0")).await.unwrap().is_none());
    let t = store::take(&pool, &on("cpu")).await.unwrap().unwrap();
    assert_eq!((t.kind.as_str(), t.staged_path), ("separate", None));
}

#[sqlx::test(migrations = false)]
async fn a_model_failure_requeues_without_counting(pool: PgPool) {
    crate::db::migrate(&pool).await.unwrap();
    let id = separate_job(&pool).await;
    let w = Want {
        karaoke: true,
        ..want("w1", &[])
    };
    store::take(&pool, &w).await.unwrap().unwrap();
    store::fail(&pool, id, "w1", 1, &err(JobErrorClass::Model))
        .await
        .unwrap();
    let failures: i32 =
        sqlx::query_scalar(r#"SELECT failures FROM worker_jobs WHERE "jobId" = $1"#)
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!((state(&pool, id).await.as_str(), failures), ("queued", 0));
}

#[test]
fn a_touch_keeps_a_busy_worker_live() {
    let q = super::Shared::default();
    q.register(
        "w".into(),
        super::Worker {
            principal: super::Principal::Local,
            engine_version: "1".into(),
            devices: vec![],
            features: vec![],
        },
    );
    let stale = std::time::Instant::now() - super::LIVE - std::time::Duration::from_secs(1);
    q.seen.lock_clean().insert("w".into(), stale);
    assert!(q.workers().is_empty());
    q.touch("w");
    assert_eq!(q.workers().len(), 1);
}

#[sqlx::test(migrations = false)]
async fn a_state_change_without_a_wake_up_is_announced_by_the_fallback(pool: PgPool) {
    use crate::{config::Config, events::Bus, events::SseEvent, state::AppState};
    crate::db::migrate(&pool).await.unwrap();
    sqlx::query(
        r#"INSERT INTO users (id, username, "isAdmin", "roleId") VALUES (1, 'admin', true, NULL)"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let st = AppState::new(
        pool.clone(),
        Config::from_lookup(|_| None),
        "0123456789abcdef0123456789abcdef",
    );
    let mut rx = st.hub.subscribe();
    super::watch::spawn_with_fallback(&st, std::time::Duration::from_millis(100));
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let id = job(&pool, Some("hevc"), "/m/a.mkv").await;
    sqlx::query(r#"UPDATE tasks SET state = 'cancelled', "endedAt" = now() WHERE id = (SELECT "taskId" FROM worker_jobs WHERE "jobId" = $1)"#)
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    let seen = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            if let Ok(bus) = rx.recv().await
                && let Bus::Sse(SseEvent::OptimizeJobChanged { job_id, state }) = &*bus
                && (*job_id, state.as_str()) == (id, "cancelled")
            {
                return;
            }
        }
    })
    .await;
    assert!(seen.is_ok(), "the cancellation was announced");
}

/// A karaoke step on a fresh media file of its own (one active job per file).
async fn karaoke_job(pool: &PgPool, kind: &str, priority: i32) -> i64 {
    let file: i32 = sqlx::query_scalar(
        r#"INSERT INTO media_files ("mediaId", "folderId", "relativePath", size, quality)
           VALUES (1, 1, md5(random()::text), 1, 'FLAC') RETURNING id"#,
    )
    .fetch_one(pool)
    .await
    .unwrap();
    testing::insert(pool, kind, Some(file), json!({}), priority, None).await
}

#[sqlx::test(migrations = false)]
async fn the_server_karaoke_worker_keeps_a_slot_for_requests_and_workers_never_lease_lyrics_steps(
    pool: PgPool,
) {
    crate::db::migrate(&pool).await.unwrap();
    sqlx::raw_sql(
        r#"INSERT INTO libraries (id, name) VALUES (1, 'L');
           INSERT INTO library_folders (id, "libraryId", path) VALUES (1, 1, '/m');
           INSERT INTO media (id, title, type) VALUES (1, 'M', 'album')"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let want = |separate_unattended, open| store::KaraokeWant {
        key: "server:karaoke",
        slots: 2,
        attended: 1,
        separate_unattended,
        open,
    };
    let take = |w| {
        let pool = pool.clone();
        async move { store::take_karaoke(&pool, &w).await.unwrap().map(|t| t.id) }
    };
    let align = karaoke_job(&pool, "align", -1).await;
    let melody = karaoke_job(&pool, "melody", -1).await;
    let separate = karaoke_job(&pool, "separate", -1).await;
    // A remote worker never gets a lyrics step, even on its cpu lane with `karaoke`.
    let mut w = want_karaoke();
    w.karaoke = true;
    assert_eq!(
        store::take(&pool, &w).await.unwrap().map(|t| t.id),
        Some(separate)
    );
    testing::requeue(&pool, separate).await;
    // Unattended steps wait while the queue is closed; an unattended separate only where allowed.
    assert_eq!(take(want(false, false)).await, None);
    assert_eq!(take(want(false, true)).await, Some(align));
    // The second slot is kept for a request.
    assert_eq!(take(want(true, true)).await, None);
    let asked = karaoke_job(&pool, "separate", 2).await;
    assert_eq!(take(want(false, false)).await, Some(asked));
    assert_eq!(take(want(true, true)).await, None, "both slots held");
    assert_eq!(state(&pool, melody).await, "queued");
}

#[sqlx::test(migrations = false)]
async fn an_attended_separate_leases_before_the_stages_of_a_song_that_has_its_stems(pool: PgPool) {
    crate::db::migrate(&pool).await.unwrap();
    sqlx::raw_sql(
        r#"INSERT INTO libraries (id, name) VALUES (1, 'L');
           INSERT INTO library_folders (id, "libraryId", path) VALUES (1, 1, '/m');
           INSERT INTO media (id, title, type) VALUES (1, 'M', 'album')"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let align = karaoke_job(&pool, "align", 2).await;
    let melody = karaoke_job(&pool, "melody", 2).await;
    let programme = karaoke_job(&pool, "separate", 1).await;
    let asked = karaoke_job(&pool, "separate", 2).await;
    let want = store::KaraokeWant {
        key: "server:karaoke",
        slots: 1,
        attended: 1,
        separate_unattended: true,
        open: true,
    };
    for next in [asked, programme, align, melody] {
        let t = store::take_karaoke(&pool, &want).await.unwrap().unwrap();
        assert_eq!(t.id, next);
        testing::requeue(&pool, t.id).await;
        sqlx::query(r#"UPDATE tasks SET state = 'done' WHERE id = $1"#)
            .bind(t.task)
            .execute(&pool)
            .await
            .unwrap();
    }
}

#[sqlx::test(migrations = false)]
async fn a_taken_karaoke_step_carries_its_task_row_beside_the_worker_wire_id(pool: PgPool) {
    crate::db::migrate(&pool).await.unwrap();
    sqlx::raw_sql(
        r#"INSERT INTO libraries (id, name) VALUES (1, 'L');
           INSERT INTO library_folders (id, "libraryId", path) VALUES (1, 1, '/m');
           INSERT INTO media (id, title, type) VALUES (1, 'M', 'album');
           SELECT setval(pg_get_serial_sequence('worker_jobs', 'jobId'), 5000)"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    karaoke_job(&pool, "align", 1).await;
    let want = store::KaraokeWant {
        key: "server:karaoke",
        slots: 2,
        attended: 1,
        separate_unattended: true,
        open: true,
    };
    let t = store::take_karaoke(&pool, &want).await.unwrap().unwrap();
    let task: i64 = sqlx::query_scalar(r#"SELECT "taskId" FROM worker_jobs WHERE "jobId" = $1"#)
        .bind(t.id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(t.id >= 5000 && t.task < 5000);
    assert_eq!(t.task, task);
}

fn want_karaoke() -> Want<'static> {
    Want {
        key: "w",
        device: "cpu",
        hw: &[],
        sw: &[],
        fallback: &[],
        path_fallback: &[],
        max_jobs: 4,
        encodes: true,
        local: true,
        karaoke: false,
        analysis: &[],
    }
}

async fn fail_again(pool: &PgPool, id: i64, attempt: i32, e: &JobError) {
    sqlx::query(r#"UPDATE tasks SET "notBefore" = now()"#)
        .execute(pool)
        .await
        .unwrap();
    store::take(pool, &want("w1", &[])).await.unwrap().unwrap();
    store::fail(pool, id, "w1", attempt, e).await.unwrap();
}

#[sqlx::test(migrations = false)]
async fn a_job_without_room_is_marked_and_does_not_starve_the_queue(pool: PgPool) {
    crate::db::migrate(&pool).await.unwrap();
    let dir = std::env::temp_dir().join("fliks-nospace.mkv");
    let path = dir.to_string_lossy().into_owned();
    let mut big = Vec::new();
    for _ in 0..16 {
        big.push(job(&pool, None, &path).await);
    }
    let small = job(&pool, None, &path).await;
    sqlx::query(r#"UPDATE worker_jobs SET "inSize" = 4611686018427387904 WHERE "jobId" <> $1"#)
        .bind(small)
        .execute(&pool)
        .await
        .unwrap();
    assert!(
        store::take(&pool, &want("w1", &[]))
            .await
            .unwrap()
            .is_none()
    );
    let error: serde_json::Value = sqlx::query_scalar(
        r#"SELECT t.error FROM tasks t JOIN worker_jobs w ON w."taskId" = t.id WHERE w."jobId" = $1"#,
    )
    .bind(big[0])
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(error["class"], "nospace");
    let t = store::take(&pool, &want("w1", &[])).await.unwrap().unwrap();
    assert_eq!(t.id, small);
}

#[sqlx::test(migrations = false)]
async fn an_identical_engine_failure_fails_at_once_and_a_different_one_retries(pool: PgPool) {
    crate::db::migrate(&pool).await.unwrap();
    let same = job(&pool, None, "/m/a.mkv").await;
    fail_again(&pool, same, 1, &err(JobErrorClass::Engine)).await;
    assert_eq!(state(&pool, same).await, "queued");
    fail_again(&pool, same, 2, &err(JobErrorClass::Engine)).await;
    assert_eq!(state(&pool, same).await, "failed");
    let other = job(&pool, None, "/m/b.mkv").await;
    fail_again(&pool, other, 1, &err(JobErrorClass::Engine)).await;
    let different = JobError {
        message: "y".into(),
        ..err(JobErrorClass::Engine)
    };
    fail_again(&pool, other, 2, &different).await;
    assert_eq!(state(&pool, other).await, "queued");
}

#[sqlx::test(migrations = false)]
async fn the_24th_consecutive_busy_fails_the_job(pool: PgPool) {
    crate::db::migrate(&pool).await.unwrap();
    let id = job(&pool, None, "/m/a.mkv").await;
    for attempt in 1..store::BUSY_MAX as i32 {
        fail_again(&pool, id, attempt, &err(JobErrorClass::Busy)).await;
        assert_eq!(state(&pool, id).await, "queued");
    }
    fail_again(&pool, id, store::BUSY_MAX as i32, &err(JobErrorClass::Busy)).await;
    assert_eq!(state(&pool, id).await, "failed");
}

#[sqlx::test(migrations = false)]
async fn an_expired_lease_keeps_a_lease_lost_error_with_its_worker_and_device(pool: PgPool) {
    crate::db::migrate(&pool).await.unwrap();
    let id = job(&pool, None, "/m/a.mkv").await;
    store::take(&pool, &want("w1", &[])).await.unwrap().unwrap();
    sqlx::query(r#"UPDATE worker_jobs SET "leaseUntil" = now() - interval '3 minutes'"#)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(store::expire(&pool).await.unwrap(), 1);
    let error: serde_json::Value = sqlx::query_scalar(
        r#"SELECT t.error FROM tasks t JOIN worker_jobs w ON w."taskId" = t.id WHERE w."jobId" = $1"#,
    )
    .bind(id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(error["class"], "lease_lost");
    assert_eq!(
        (error["worker"].as_str(), error["device"].as_str()),
        (Some("w1"), Some("cpu"))
    );
}

#[sqlx::test(migrations = false)]
async fn a_job_that_keeps_losing_its_worker_fails(pool: PgPool) {
    crate::db::migrate(&pool).await.unwrap();
    let id = job(&pool, None, "/m/a.mkv").await;
    for _ in 1..store::LOST_MAX {
        store::take(&pool, &want("w1", &[])).await.unwrap().unwrap();
        sqlx::query(r#"UPDATE worker_jobs SET "leaseUntil" = now() - interval '3 minutes'"#)
            .execute(&pool)
            .await
            .unwrap();
        store::expire(&pool).await.unwrap();
        assert_eq!(state(&pool, id).await, "queued");
    }
    store::take(&pool, &want("w1", &[])).await.unwrap().unwrap();
    sqlx::query(r#"UPDATE worker_jobs SET "leaseUntil" = now() - interval '3 minutes'"#)
        .execute(&pool)
        .await
        .unwrap();
    store::expire(&pool).await.unwrap();
    assert_eq!(state(&pool, id).await, "failed");
}

#[test]
fn a_new_local_instance_replaces_the_old_ones() {
    let q = super::Shared::default();
    let w = |p| super::Worker {
        principal: p,
        engine_version: "1".into(),
        devices: vec![],
        features: vec![],
    };
    q.register("old".into(), w(super::Principal::Local));
    q.register("t1:x".into(), w(super::Principal::Token(1)));
    q.register("new".into(), w(super::Principal::Local));
    assert_eq!(q.replace_locals("new"), vec!["old".to_owned()]);
    assert!(q.worker("old").is_none() && q.worker("new").is_some() && q.worker("t1:x").is_some());
}

#[sqlx::test(migrations = false)]
async fn a_hardware_failure_redoes_the_job_in_software_on_the_cpu_only(pool: PgPool) {
    crate::db::migrate(&pool).await.unwrap();
    let hevc = vec!["hevc".to_string()];
    let id = job(&pool, Some("hevc"), "/m/a.mkv").await;
    let gpu = Want {
        device: "gpu0",
        hw: &hevc,
        sw: &[],
        fallback: &[],
        ..want("w1", &[])
    };
    store::take(&pool, &gpu).await.unwrap().unwrap();
    store::fail(&pool, id, "w1", 1, &err(JobErrorClass::Hardware))
        .await
        .unwrap();
    let (state, failures, software, fallback): (String, i32, Option<String>, Option<bool>) =
        sqlx::query_as(
            r#"SELECT t.state, w.failures, t.payload #>> '{plan,software}',
                      (t.result ->> 'cpuFallback')::boolean
               FROM tasks t JOIN worker_jobs w ON w."taskId" = t.id WHERE w."jobId" = $1"#,
        )
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        (state.as_str(), failures, software.as_deref(), fallback),
        ("queued", 0, Some("true"), Some(true))
    );
    // The GPU does not get it back, a CPU device does.
    let hw_again = Want {
        hw: &hevc,
        sw: &hevc,
        ..gpu
    };
    assert!(store::take(&pool, &hw_again).await.unwrap().is_none());
    store::take(&pool, &want("w2", &hevc))
        .await
        .unwrap()
        .unwrap();
    store::succeed(
        &pool,
        id,
        "w2",
        2,
        9,
        Some("ab"),
        Some(json!({ "level": "reencode" })),
    )
    .await
    .unwrap();
    let kept: Option<String> = sqlx::query_scalar(
        r#"SELECT result ->> 'cpuFallbackReason' FROM tasks WHERE kind = 'optimize'"#,
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(kept.as_deref(), Some("x"));
}

#[sqlx::test(migrations = false)]
async fn a_hardware_failure_of_a_software_plan_fails_the_job(pool: PgPool) {
    crate::db::migrate(&pool).await.unwrap();
    let hevc = vec!["hevc".to_string()];
    let id = job(&pool, Some("hevc"), "/m/a.mkv").await;
    sqlx::query(r#"UPDATE tasks SET payload = jsonb_set(payload, '{plan,software}', 'true')"#)
        .execute(&pool)
        .await
        .unwrap();
    store::take(&pool, &want("w1", &hevc))
        .await
        .unwrap()
        .unwrap();
    store::fail(&pool, id, "w1", 1, &err(JobErrorClass::Hardware))
        .await
        .unwrap();
    assert_eq!(state(&pool, id).await, "failed");
}

#[sqlx::test(migrations = false)]
async fn a_lease_inside_the_grace_is_kept_and_a_heartbeat_carries_the_pause_reason(pool: PgPool) {
    crate::db::migrate(&pool).await.unwrap();
    let id = job(&pool, None, "/m/a.mkv").await;
    store::take(&pool, &want("w1", &[])).await.unwrap().unwrap();
    sqlx::query(r#"UPDATE worker_jobs SET "leaseUntil" = now() - interval '90 seconds'"#)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(store::expire(&pool).await.unwrap(), 0);
    store::heartbeat(&pool, id, "w1", 1, 0.5, Some("gpu_playback"), None)
        .await
        .unwrap()
        .unwrap();
    let load = store::device_load(&pool, "w1").await.unwrap();
    assert_eq!(load["cpu"].paused, 1);
    sqlx::query(r#"UPDATE worker_jobs SET "leaseUntil" = now() - interval '3 minutes'"#)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(store::expire(&pool).await.unwrap(), 1);
}

#[test]
fn a_not_ready_report_expires_and_a_hello_clears_it() {
    use fliks_engine_core::api::PauseReason;
    let q = super::Shared::default();
    q.set_not_ready("w", "gpu0", PauseReason::GpuPlayback);
    assert_eq!(q.not_ready("w")["gpu0"].reason, PauseReason::GpuPlayback);
    q.clear_not_ready("w", "gpu0");
    assert!(q.not_ready("w").is_empty());
    q.set_not_ready("w", "gpu0", PauseReason::Session);
    q.register(
        "w".into(),
        super::Worker {
            principal: super::Principal::Local,
            engine_version: "1".into(),
            devices: vec![],
            features: vec![],
        },
    );
    assert!(q.not_ready("w").is_empty());
}

#[sqlx::test(migrations = false)]
async fn a_retry_after_a_hardware_hand_back_plans_the_gpu_again(pool: PgPool) {
    use crate::{config::Config, state::AppState};
    crate::db::migrate(&pool).await.unwrap();
    let dir = std::env::temp_dir().join(format!("fliks-retry-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("a.mkv");
    std::fs::write(&src, b"x").unwrap();
    let snap = super::enqueue::snapshot(src.clone()).await.unwrap();
    sqlx::raw_sql(
        r#"INSERT INTO libraries (id, name) VALUES (1, 'L');
           INSERT INTO library_folders (id, "libraryId", path) VALUES (1, 1, '/m');
           INSERT INTO media (id, title, type) VALUES (1, 'M', 'movie');
           INSERT INTO media_files (id, "mediaId", "folderId", "relativePath", size, quality)
             VALUES (1, 1, 1, 'a.mkv', 1, 'HD')"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let insert = |job: i64, result: serde_json::Value, software: bool| {
        let payload = json!({ "info": {}, "plan": { "level": "reencode", "codec": "hevc", "software": software } });
        sqlx::query(
            r#"INSERT INTO optimize_encodes ("jobId", kind, outcome, "mediaFileId", payload, "profileHash",
                 result, "inPath", "inSize", "inMtimeMs") VALUES ($1, 'optimize', 'failed', 1, $2, 'h', $3, $4, $5, $6)"#,
        )
        .bind(job)
        .bind(payload)
        .bind(result)
        .bind(src.to_string_lossy().into_owned())
        .bind(snap.size)
        .bind(snap.mtime_ms)
        .execute(&pool)
    };
    let st = AppState::new(
        pool.clone(),
        Config::from_lookup(|_| None),
        "0123456789abcdef0123456789abcdef",
    );
    let software = || async {
        sqlx::query_scalar::<_, Option<String>>(
            r#"SELECT payload #>> '{plan,software}' FROM tasks WHERE kind = 'optimize' AND state = 'queued'"#,
        )
        .fetch_one(&pool)
        .await
        .unwrap()
    };
    insert(900, json!({ "cpuFallback": true }), true)
        .await
        .unwrap();
    super::enqueue::retry(&st, 900).await.unwrap().unwrap();
    assert_eq!(software().await.as_deref(), Some("false"));
    // A profile that prefers software keeps it.
    sqlx::query("DELETE FROM tasks")
        .execute(&pool)
        .await
        .unwrap();
    insert(901, json!({}), true).await.unwrap();
    super::enqueue::retry(&st, 901).await.unwrap().unwrap();
    assert_eq!(software().await.as_deref(), Some("true"));
    std::fs::remove_dir_all(&dir).unwrap();
}
