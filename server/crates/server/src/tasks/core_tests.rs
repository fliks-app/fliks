//! Boot, restore, stop, interrupt, retry and resume through the task rows (`docs/spec/tasks.md` rules 18-32).
use super::{
    TaskError, boot,
    control::{self, ControlError},
    exec::worker::{self, NewWorkerJob, enqueue_in},
    model::{NewTask, Origin, OriginKind},
};
use crate::{config::Config, plugins::RESTORE, queue::store as queue_store, state::AppState};
use serde_json::json;
use sqlx::PgPool;

const SECRET: &str = "0123456789abcdef0123456789abcdef";

async fn state(pool: &PgPool) -> AppState {
    crate::db::migrate(pool).await.unwrap();
    AppState::new(pool.clone(), Config::from_lookup(|_| None), SECRET)
}

/// Makes every automatic retry due at once, until the test's runtime ends.
pub(crate) fn hurry_retries(st: &AppState) {
    let st = st.clone();
    tokio::spawn(async move {
        loop {
            let due = sqlx::query(
                r#"UPDATE tasks SET "notBefore" = now()
                   WHERE state = 'queued' AND attempt > 0 AND "notBefore" > now()"#,
            )
            .execute(&st.db)
            .await;
            if due.is_ok_and(|n| n.rows_affected() > 0) {
                st.tasks.wake();
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    });
}

async fn put(
    pool: &PgPool,
    parent: Option<i64>,
    kind: &str,
    state: &str,
    phase: Option<&str>,
) -> i64 {
    let id: i64 = sqlx::query_scalar("SELECT nextval(pg_get_serial_sequence('tasks', 'id'))")
        .fetch_one(pool)
        .await
        .unwrap();
    sqlx::query(
        r#"INSERT INTO tasks (id, "parentId", "rootId", kind, lane, state, phase, position, "originKind", payload)
           VALUES ($1, $2, COALESCE((SELECT "rootId" FROM tasks WHERE id = $2), $1), $3, $3, $4, $5, $1, 'manual',
                   '{"source": "library", "item": {"transfer": "copy"}}')"#,
    )
    .bind(id)
    .bind(parent)
    .bind(kind)
    .bind(state)
    .bind(phase)
    .execute(pool)
    .await
    .unwrap();
    id
}

async fn row(pool: &PgPool, id: i64) -> (String, Option<String>) {
    sqlx::query_as("SELECT state, phase FROM tasks WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn user(pool: &PgPool) -> i32 {
    sqlx::query_scalar(
        r#"INSERT INTO users (username, "isAdmin") VALUES ('admin', true) RETURNING id"#,
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

/// A worker job through the real enqueue, `leased` (or `staged`, `committing`) to worker `w`.
async fn job(st: &AppState, phase: Option<&str>) -> (i64, i64) {
    let j = NewWorkerJob::new("optimize", json!({}), "h");
    let mut tx = st.db.begin().await.unwrap();
    let out = enqueue_in(&mut tx, &j).await.unwrap();
    tx.commit().await.unwrap();
    if let Some(phase) = phase {
        sqlx::query(r#"UPDATE tasks SET state = 'running', phase = $2, attempt = 1 WHERE id = $1"#)
            .bind(out.task_id)
            .bind(phase)
            .execute(&st.db)
            .await
            .unwrap();
        sqlx::query(r#"UPDATE worker_jobs SET "workerId" = 'w', "leaseUntil" = now() + interval '1 minute' WHERE "taskId" = $1"#)
            .bind(out.task_id)
            .execute(&st.db)
            .await
            .unwrap();
    }
    (out.task_id, out.job_id)
}

#[sqlx::test(migrations = false)]
async fn boot_keeps_an_import_waiting_for_its_follow_ups(pool: PgPool) {
    state(&pool).await;
    let root = put(&pool, None, "Import", "running", Some("children")).await;
    let queued = put(&pool, Some(root), "Enrich", "queued", None).await;
    let running = put(&pool, Some(root), "Import", "running", None).await;
    boot::recover(&pool).await.unwrap();
    assert_eq!(
        row(&pool, root).await,
        ("running".into(), Some("children".into()))
    );
    assert_eq!(row(&pool, queued).await.0, "queued");
    assert_eq!(row(&pool, running).await.0, "failed");
}

#[sqlx::test(migrations = false)]
async fn a_restored_root_waiting_for_its_children_keeps_its_queued_children(pool: PgPool) {
    state(&pool).await;
    let waiting = put(&pool, None, "Import", "running", Some("children")).await;
    let queued = put(&pool, Some(waiting), "Enrich", "queued", None).await;
    let body = put(&pool, None, "Import", "running", Some("body")).await;
    let orphan = put(&pool, Some(body), "Enrich", "queued", None).await;
    boot::after_restore(&pool).await.unwrap();
    assert_eq!(row(&pool, waiting).await.0, "running");
    assert_eq!(row(&pool, queued).await.0, "queued");
    assert_eq!(row(&pool, body).await.0, "failed");
    assert_eq!(row(&pool, orphan).await.0, "cancelled");
}

#[sqlx::test(migrations = false)]
async fn boot_leaves_a_committing_job_with_a_stop_mark_to_the_queue_recovery(pool: PgPool) {
    let st = state(&pool).await;
    let who = user(&pool).await;
    let (task, _) = job(&st, Some("committing")).await;
    sqlx::query(r#"UPDATE tasks SET "stoppedBy" = $2 WHERE id = $1"#)
        .bind(task)
        .bind(who)
        .execute(&pool)
        .await
        .unwrap();
    boot::recover(&pool).await.unwrap();
    assert_eq!(
        row(&pool, task).await,
        ("running".into(), Some("committing".into()))
    );
}

#[sqlx::test(migrations = false)]
async fn a_root_requeued_by_boot_resumes_with_a_body_after_a_pause(pool: PgPool) {
    let st = state(&pool).await;
    let root = put(&pool, None, "RescanAll", "running", Some("body")).await;
    put(&pool, Some(root), "Rescan", "queued", None).await;
    boot::recover(&pool).await.unwrap();
    assert_eq!(row(&pool, root).await, ("queued".into(), None));
    control::pause(&st, root).await.unwrap();
    assert_eq!(row(&pool, root).await.0, "paused");
    control::resume(&st, root).await.unwrap();
    assert_eq!(row(&pool, root).await.0, "queued");
}

#[sqlx::test(migrations = false)]
async fn only_a_root_resumes(pool: PgPool) {
    let st = state(&pool).await;
    let root = put(&pool, None, "RescanAll", "running", Some("children")).await;
    let child = put(&pool, Some(root), "Rescan", "paused", None).await;
    assert!(matches!(
        control::resume(&st, child).await,
        Err(ControlError::Conflict("tasks.resume.not_paused"))
    ));
}

#[sqlx::test(migrations = false)]
async fn stop_reaches_a_worker_job_where_its_worker_reads_it(pool: PgPool) {
    let st = state(&pool).await;
    for phase in [None, Some("leased"), Some("staged")] {
        let (task, job_id) = job(&st, phase).await;
        control::stop(&st, task, None).await.unwrap();
        assert_eq!(row(&pool, task).await.0, "cancelled");
        if phase == Some("leased") {
            let beat = queue_store::heartbeat(&pool, job_id, "w", 1, 0.5, None, None)
                .await
                .unwrap()
                .unwrap();
            assert!(beat.cancel);
        }
    }
}

#[sqlx::test(migrations = false)]
async fn a_committing_job_is_neither_stoppable_nor_interruptible(pool: PgPool) {
    let st = state(&pool).await;
    sqlx::query(r#"UPDATE task_control SET "pausedSince" = now() WHERE id = 1"#)
        .execute(&pool)
        .await
        .unwrap();
    let (task, _) = job(&st, Some("committing")).await;
    assert!(matches!(
        control::stop(&st, task, None).await,
        Err(ControlError::Conflict("tasks.stop.unavailable"))
    ));
    assert!(matches!(
        control::interrupt(&st, task).await,
        Err(ControlError::Conflict("tasks.interrupt.not_interruptible"))
    ));
    assert_eq!(row(&pool, task).await.0, "running");
}

#[sqlx::test(migrations = false)]
async fn interrupting_a_leased_job_fences_its_old_worker_out(pool: PgPool) {
    let st = state(&pool).await;
    sqlx::query(r#"UPDATE task_control SET "pausedSince" = now() WHERE id = 1"#)
        .execute(&pool)
        .await
        .unwrap();
    let (task, job_id) = job(&st, Some("leased")).await;
    control::interrupt(&st, task).await.unwrap();
    assert_eq!(row(&pool, task).await, ("queued".into(), None));
    assert!(!queue_store::holds(&pool, job_id, "w", 1).await.unwrap());
    assert!(
        queue_store::heartbeat(&pool, job_id, "w", 1, 0.5, None, None)
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrations = false)]
async fn stopping_a_root_cancels_its_leased_worker_children(pool: PgPool) {
    let st = state(&pool).await;
    let who = user(&pool).await;
    let root = put(&pool, None, "OptimizeBatch", "running", Some("children")).await;
    let (task, job_id) = {
        let mut j = NewWorkerJob::new("optimize", json!({}), "h");
        j.parent = Some(root);
        let mut tx = pool.begin().await.unwrap();
        let out = enqueue_in(&mut tx, &j).await.unwrap();
        tx.commit().await.unwrap();
        sqlx::query(
            r#"UPDATE tasks SET state = 'running', phase = 'leased', attempt = 1 WHERE id = $1"#,
        )
        .bind(out.task_id)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(r#"UPDATE worker_jobs SET "workerId" = 'w' WHERE "taskId" = $1"#)
            .bind(out.task_id)
            .execute(&pool)
            .await
            .unwrap();
        (out.task_id, out.job_id)
    };
    control::stop(&st, root, Some(who)).await.unwrap();
    // The stopped batch drops its cancelled children; the worker is told either way.
    let left: Option<String> = sqlx::query_scalar("SELECT state FROM tasks WHERE id = $1")
        .bind(task)
        .fetch_optional(&pool)
        .await
        .unwrap();
    assert!(left.is_none_or(|s| s == "cancelled"));
    let beat = queue_store::heartbeat(&pool, job_id, "w", 1, 0.5, None, None)
        .await
        .unwrap();
    assert!(beat.is_none_or(|b| b.cancel));
}

#[sqlx::test(migrations = false)]
async fn a_failed_worker_job_retries_through_the_worker_enqueue(pool: PgPool) {
    let st = state(&pool).await;
    let (task, _) = job(&st, Some("leased")).await;
    let job_id: i64 = sqlx::query_scalar(r#"SELECT "jobId" FROM worker_jobs WHERE "taskId" = $1"#)
        .bind(task)
        .fetch_one(&pool)
        .await
        .unwrap();
    let mut tx = pool.begin().await.unwrap();
    let ended = worker::end_in(
        &mut tx,
        job_id,
        &worker::Finish::failed(json!({"class": "engine"}), None, true),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    worker::defer(ended);
    worker::drain(&st).await;
    let made = control::retry(&st, task, None).await.unwrap();
    assert_ne!(made, task);
    let leased: bool =
        sqlx::query_scalar(r#"SELECT EXISTS (SELECT 1 FROM worker_jobs WHERE "taskId" = $1)"#)
            .bind(made)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(leased, "the retry carries a lease row");
    let retried: Option<i64> = sqlx::query_scalar(r#"SELECT "retriedBy" FROM tasks WHERE id = $1"#)
        .bind(task)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(retried, Some(made));
    assert!(matches!(
        control::retry(&st, task, None).await,
        Err(ControlError::Conflict("tasks.error.cannot_retry"))
    ));
}

/// A media file the facts of a worker job can name.
async fn file(pool: &PgPool) -> i32 {
    sqlx::raw_sql(
        r#"INSERT INTO libraries (id, name) VALUES (1, 'L');
           INSERT INTO library_folders (id, "libraryId", path) VALUES (1, 1, '/m');
           INSERT INTO media (id, title, type, "libraryId", "folderName") VALUES (1, 'M', 'movie', 1, 'm');
           INSERT INTO media_files (id, "mediaId", "folderId", "relativePath", size, quality, "streamInfo")
             VALUES (1, 1, 1, 'f.mkv', 1, 'x', '{}')"#,
    )
    .execute(pool)
    .await
    .unwrap();
    1
}

/// A leased job of `kind` on `file`, ended with `fin`; its task and wire ids.
async fn ended(st: &AppState, kind: &str, file: i32, fin: worker::Finish) -> (i64, i64) {
    let mut j = NewWorkerJob::new(kind, json!({"profile": "p"}), "p");
    j.media_file_id = Some(file);
    let mut tx = st.db.begin().await.unwrap();
    let out = enqueue_in(&mut tx, &j).await.unwrap();
    tx.commit().await.unwrap();
    sqlx::query(
        r#"UPDATE tasks SET state = 'running', phase = 'leased', attempt = 1 WHERE id = $1"#,
    )
    .bind(out.task_id)
    .execute(&st.db)
    .await
    .unwrap();
    let mut tx = st.db.begin().await.unwrap();
    let e = worker::end_in(&mut tx, out.job_id, &fin).await.unwrap();
    tx.commit().await.unwrap();
    worker::defer(e);
    worker::drain(st).await;
    (out.task_id, out.job_id)
}

async fn count(pool: &PgPool, sql: &str, id: i64) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_owned()))
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrations = false)]
async fn a_generic_retry_of_an_optimize_job_deletes_its_fact(pool: PgPool) {
    let st = state(&pool).await;
    let f = file(&pool).await;
    let fin = worker::Finish::failed(json!({"class": "engine"}), None, true);
    let (task, job_id) = ended(&st, "optimize", f, fin).await;
    let fact = r#"SELECT count(*) FROM optimize_encodes WHERE "jobId" = $1"#;
    assert_eq!(count(&pool, fact, job_id).await, 1);
    control::retry(&st, task, None).await.unwrap();
    assert_eq!(count(&pool, fact, job_id).await, 0);
}

#[sqlx::test(migrations = false)]
async fn a_generic_retry_of_a_karaoke_step_deletes_its_failure(pool: PgPool) {
    let st = state(&pool).await;
    let f = file(&pool).await;
    let fin = worker::Finish::failed(json!({"class": "model", "message": "m"}), None, true);
    let (task, _) = ended(&st, "separate", f, fin).await;
    let fact = r#"SELECT count(*) FROM karaoke_steps WHERE "mediaFileId" = $1"#;
    assert_eq!(count(&pool, fact, i64::from(f)).await, 1);
    assert!(
        crate::karaoke::jobs::failures(&pool, f)
            .await
            .unwrap()
            .separate
            .is_some()
    );
    control::retry(&st, task, None).await.unwrap();
    assert_eq!(count(&pool, fact, i64::from(f)).await, 0);
    assert!(
        crate::karaoke::jobs::failures(&pool, f)
            .await
            .unwrap()
            .separate
            .is_none()
    );
}

#[sqlx::test(migrations = false)]
async fn a_cancelled_karaoke_step_leaves_a_failed_fact_for_the_background_pass(pool: PgPool) {
    let st = state(&pool).await;
    let f = file(&pool).await;
    let error = json!({"class": "cancelled", "message": "cancelled by an admin"});
    let (_, job_id) = ended(&st, "separate", f, worker::Finish::cancelled(error)).await;
    let row: (String, Option<String>) = sqlx::query_as(
        r#"SELECT outcome, payload ->> 'profile' FROM karaoke_steps WHERE "jobId" = $1"#,
    )
    .bind(job_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(row, ("failed".into(), Some("p".into())));
    let failure = crate::karaoke::jobs::failures(&pool, f)
        .await
        .unwrap()
        .separate;
    assert_eq!(failure, Some(crate::karaoke::run::Failure::Cancelled));
}

#[sqlx::test(migrations = false)]
async fn a_cancelled_optimize_job_leaves_no_fact(pool: PgPool) {
    let st = state(&pool).await;
    let f = file(&pool).await;
    let error = json!({"class": "cancelled", "message": "cancelled by an admin"});
    let (_, job_id) = ended(&st, "optimize", f, worker::Finish::cancelled(error)).await;
    let fact = r#"SELECT count(*) FROM optimize_encodes WHERE "jobId" = $1"#;
    assert_eq!(count(&pool, fact, job_id).await, 0);
}

#[sqlx::test(migrations = false)]
async fn a_child_cannot_be_added_to_a_stopped_task(pool: PgPool) {
    let st = state(&pool).await;
    let who = user(&pool).await;
    let root = put(&pool, None, "RescanAll", "running", Some("body")).await;
    control::stop(&st, root, Some(who)).await.unwrap();
    let new = NewTask::new("Rescan")
        .parent(root)
        .origin(Origin::new(OriginKind::Manual));
    let out: Result<_, TaskError> = super::enqueue(&st, new).await;
    assert!(matches!(out, Err(TaskError::Cancelled)));
}

#[sqlx::test(migrations = false)]
async fn nothing_starts_while_a_restore_holds_the_gate(pool: PgPool) {
    let st = state(&pool).await;
    let claim = st.jobs.claim(RESTORE).unwrap();
    assert!(st.tasks.gate().enter().is_none());
    assert!(st.tasks.gate().is_closed());
    drop(claim);
    assert!(st.tasks.gate().enter().is_some());
}

#[sqlx::test(migrations = false)]
async fn a_title_joined_while_running_is_rerun_with_the_merged_files_when_it_ends(pool: PgPool) {
    use super::dispatcher;
    let st = state(&pool).await;
    let title = |file: &str| {
        NewTask::new("LibraryTitle").payload(json!({
            "source": "library", "index": 0, "total": 1, "key": "k", "lane": "l", "userId": 1,
            "item": {"files": [{"filePath": file}]},
        }))
    };
    let first = super::enqueue(&st, title("/a")).await.unwrap().id;
    sqlx::query("UPDATE tasks SET state = 'running', phase = 'body' WHERE id = $1")
        .bind(first)
        .execute(&pool)
        .await
        .unwrap();
    let joined = super::enqueue(&st, title("/b")).await.unwrap();
    assert_eq!((joined.id, joined.outcome), (first, super::Outcome::Rerun));
    sqlx::query("UPDATE tasks SET phase = 'children' WHERE id = $1")
        .bind(first)
        .execute(&pool)
        .await
        .unwrap();
    dispatcher::complete_chain(&st, first).await;
    let fresh: Vec<serde_json::Value> = sqlx::query_scalar(
        "SELECT payload #> '{item,files}' FROM tasks WHERE kind = 'LibraryTitle' AND state = 'queued'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(fresh.len(), 1);
    assert_eq!(fresh[0].as_array().unwrap().len(), 2);
}

#[sqlx::test(migrations = false)]
async fn a_task_another_caller_is_ending_is_over_only_after_its_hook(pool: PgPool) {
    use super::dispatcher::complete_chain;
    let st = state(&pool).await;
    let task =
        NewTask::new("SubtitleOcr").payload(json!({"fileId": 1, "stream": 2, "placeholder": 1}));
    let id = super::enqueue(&st, task).await.unwrap().id;
    sqlx::query(
        r#"UPDATE tasks SET state = 'running', phase = 'children', error = '{"key": "k"}' WHERE id = $1"#,
    )
    .bind(id)
    .execute(&pool)
    .await
    .unwrap();
    // The hook writes this table, so it waits here.
    let mut held = pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE subtitle_files")
        .execute(&mut *held)
        .await
        .unwrap();
    let end = || {
        let st = st.clone();
        tokio::spawn(async move { complete_chain(&st, id).await })
    };
    let first = end();
    while super::store::get(&pool, id)
        .await
        .unwrap()
        .is_some_and(|r| r.state.is_active())
    {
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    let mut second = end();
    let early = tokio::time::timeout(std::time::Duration::from_millis(300), &mut second).await;
    assert!(early.is_err(), "the second caller returned before the hook");
    held.rollback().await.unwrap();
    first.await.unwrap();
    second.await.unwrap();
}

#[sqlx::test(migrations = false)]
async fn a_queued_worker_job_waits_on_the_global_pause_and_on_a_full_disk(pool: PgPool) {
    let st = state(&pool).await;
    st.queue.register(
        "w".into(),
        crate::queue::Worker {
            principal: crate::queue::Principal::Local,
            engine_version: "1".into(),
            devices: vec![],
            features: vec![],
        },
    );
    let payload =
        json!({"info": {"video": [], "audio": [], "subtitles": []}, "plan": {"level": "remux"}});
    let mut tx = pool.begin().await.unwrap();
    let id = enqueue_in(&mut tx, &NewWorkerJob::new("optimize", payload, "h"))
        .await
        .unwrap()
        .job_id;
    tx.commit().await.unwrap();
    sqlx::query(
        r#"UPDATE tasks SET error = '{"class": "nospace", "message": "x"}', "notBefore" = now() + interval '1 hour'"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let key = |w: &std::collections::HashMap<i64, (serde_json::Value, Option<String>)>| {
        w[&id].0["key"].as_str().unwrap().to_owned()
    };
    let waits = super::view::worker_waits(&st, &[id]).await.unwrap();
    assert_eq!(key(&waits), "tasks.wait.no_space");
    sqlx::query(r#"UPDATE task_control SET "pausedSince" = now() WHERE id = 1"#)
        .execute(&pool)
        .await
        .unwrap();
    let waits = super::view::worker_waits(&st, &[id]).await.unwrap();
    assert_eq!(key(&waits), "tasks.wait.paused");
}

#[sqlx::test(migrations = false)]
async fn a_paused_leased_task_shows_its_pause_reason(pool: PgPool) {
    let st = state(&pool).await;
    let (task, job_id) = job(&st, Some("leased")).await;
    queue_store::heartbeat(&pool, job_id, "w", 1, 0.5, Some("gpu_playback"), None)
        .await
        .unwrap()
        .unwrap();
    let row = super::store::get(&pool, task).await.unwrap().unwrap();
    let out = super::view::rows(&st, &[row], false).await.unwrap();
    assert_eq!(
        out[0]["waitReason"]["key"],
        "tasks.pause_reason.gpu_playback"
    );
}

#[sqlx::test(migrations = false)]
async fn a_child_insert_does_not_deadlock_with_the_delete_of_its_file(pool: PgPool) {
    let st = state(&pool).await;
    let f = file(&pool).await;
    let parent = put(&pool, None, "Enrich", "running", None).await;
    sqlx::query(r#"UPDATE tasks SET "mediaFileId" = $2 WHERE id = $1"#)
        .bind(parent)
        .bind(f)
        .execute(&pool)
        .await
        .unwrap();
    let mut delete = pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM media_files FOR UPDATE")
        .execute(&mut *delete)
        .await
        .unwrap();
    let child = NewTask::new("SubtitleSearchFile")
        .media(1, Some(f))
        .payload(json!({"fileId": f, "mediaId": 1}))
        .parent(parent);
    let insert = tokio::spawn(async move { super::enqueue(&st, child).await });
    let blocked = "SELECT EXISTS (SELECT 1 FROM pg_stat_activity
        WHERE datname = current_database() AND wait_event_type = 'Lock')";
    while !sqlx::query_scalar::<_, bool>(blocked)
        .fetch_one(&pool)
        .await
        .unwrap()
    {
        tokio::task::yield_now().await;
    }
    sqlx::query("DELETE FROM media_files")
        .execute(&mut *delete)
        .await
        .unwrap();
    delete.commit().await.unwrap();
    // The file is gone, so the child is refused for that, not killed as a deadlock victim.
    let Err(TaskError::Db(e)) = insert.await.unwrap() else {
        panic!("the child of a deleted file was inserted");
    };
    let code = e.as_database_error().and_then(|d| d.code());
    assert_eq!(code.as_deref(), Some("23503"), "{e}");
}
