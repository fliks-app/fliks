//! The dispatcher: one loop starts queued tasks per lane and settles the roots whose work is over (D3, D8, D9, D11).
use super::{
    TaskError,
    exec::{self, TaskCtx},
    gate,
    kinds::{self, Kind},
    model::{NewTask, TaskRow, TaskState},
    pause,
    store::{self, Ended, Entry},
};
use crate::{events::SseEvent, state::AppState};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// A rerun of a kind that re-arms waits this long, like the request that asked for it.
const REARM_DELAY: Duration = Duration::from_secs(60);

/// Wakes cover SQL-side changes only up to this long.
const SWEEP: Duration = Duration::from_secs(60);
/// Candidates read per lane in one pass; a busier lane is read again after its starts.
const PER_LANE: i64 = 32;

pub async fn run(st: AppState) {
    loop {
        loop {
            match pass(&st).await {
                Ok(0) => break,
                Ok(_) => {}
                Err(e) => {
                    tracing::warn!("task dispatcher pass failed: {e}");
                    break;
                }
            }
        }
        let nap = match store::next_not_before(&st.db).await {
            Ok(Some(at)) => (at - chrono::Utc::now())
                .to_std()
                .unwrap_or(Duration::ZERO)
                .min(SWEEP),
            _ => SWEEP,
        };
        tokio::select! {
            () = st.tasks.0.wake.notified() => {}
            () = st.tasks.0.gate.reopened() => {}
            () = tokio::time::sleep(nap) => {}
        }
    }
}

/// Starts what can start; returns how many tasks it started.
async fn pass(st: &AppState) -> Result<usize, TaskError> {
    if st.tasks.gate().is_closed() {
        return Ok(0);
    }
    settle(st).await?;
    reattach(st).await?;
    let paused = pause::status(&st.db).await?.active;
    let mut live = st.tasks.live_rows();
    let mut started = 0;
    for row in store::pick(&st.db, paused, PER_LANE).await? {
        let Some(kind) = kinds::lookup(&row.kind) else {
            continue;
        };
        let floor = if kind.urgency_slots {
            row.priority
        } else {
            i32::MIN
        };
        let used = live
            .iter()
            .filter(|(lane, p)| *lane == row.lane && *p >= floor)
            .count();
        if st.tasks.is_live(row.id) || used >= kind.limit.cap() as usize {
            continue;
        }
        let Some(running) = st.tasks.gate().enter() else {
            break;
        };
        let Some(row) = store::start(&st.db, row.id).await? else {
            continue;
        };
        live.push((row.lane.clone(), row.priority));
        started += 1;
        spawn_body(st.clone(), row, kind, running);
    }
    Ok(started)
}

/// D12: `engine` rows left `running` by a previous process reattach to their engine job (or resubmit it)
/// once the engine is adopted.
async fn reattach(st: &AppState) -> Result<(), TaskError> {
    if !st.engine.enabled() {
        return Ok(());
    }
    let names: Vec<&str> = kinds::all()
        .iter()
        .filter(|k| k.executor == kinds::Executor::Engine)
        .map(|k| k.name)
        .collect();
    if names.is_empty() {
        return Ok(());
    }
    // Read before the rows: a body that ends in between has left `running` but is still live here.
    let live = st.tasks.live_ids();
    let rows: Vec<TaskRow> = sqlx::query_as(
        r#"SELECT * FROM tasks WHERE state = 'running' AND kind = ANY($1)
           AND phase IS DISTINCT FROM 'children'"#,
    )
    .bind(&names)
    .fetch_all(&st.db)
    .await?;
    for row in rows {
        if live.contains(&row.id) {
            continue;
        }
        if let Some(kind) = kinds::lookup(&row.kind) {
            let Some(running) = st.tasks.gate().enter() else {
                break;
            };
            spawn_body(st.clone(), row, kind, running);
        }
    }
    Ok(())
}

/// Skips dependents of a failed predecessor and ends the roots whose children all ended.
async fn settle(st: &AppState) -> Result<(), TaskError> {
    for parent in store::skip_unmet(&st.db).await?.into_iter().flatten() {
        complete_chain(st, parent).await;
    }
    for id in store::settled(&st.db).await? {
        complete_chain(st, id).await;
    }
    Ok(())
}

fn spawn_body(st: AppState, row: TaskRow, kind: &'static Kind, running: gate::Running) {
    let cancel = CancellationToken::new();
    let generation = st
        .tasks
        .register(row.id, &row.lane, row.priority, cancel.clone());
    st.tasks.progress().clear(row.id);
    if kind.legacy_producer && !row.unlisted() {
        st.hub.emit_admin(SseEvent::CommandStarted {
            name: row.kind.clone(),
        });
    }
    st.tasks.changed(&st.hub);
    let owned = st
        .engine
        .own(row.id, super::model::engine_priority(row.priority));
    tokio::spawn(async move {
        let _running = running;
        let ctx = TaskCtx {
            st: st.clone(),
            row: row.clone(),
            cancel: cancel.clone(),
        };
        let out = {
            let _owned = owned;
            exec::run(ctx).await
        };
        if let Err(e) = body_ended(&st, &row, kind, &cancel, out).await {
            tracing::error!("task {} ({}): cannot record its end: {e}", row.id, row.kind);
        }
        st.tasks.unregister(row.id, generation);
        st.tasks.wake();
    });
}

async fn body_ended(
    st: &AppState,
    row: &TaskRow,
    kind: &Kind,
    cancel: &CancellationToken,
    out: Result<Option<serde_json::Value>, TaskError>,
) -> Result<(), TaskError> {
    let db = &st.db;
    let recorded = match out {
        Ok(result) => store::body_done(db, row.id, result, kind.release_key_at_children).await?,
        Err(TaskError::Cancelled) => store::body_stopped(db, row.id).await?,
        Err(e @ TaskError::Skipped(_)) => store::body_failed(db, row.id, &e.to_value()).await?,
        Err(_) if cancel.is_cancelled() => store::body_stopped(db, row.id).await?,
        Err(e) => {
            tracing::error!("Task {} {} failed: {e}", row.id, row.kind);
            if let Some(delay) = kind.next_attempt(row, &e) {
                store::retry_later(db, row.id, delay, &e.to_value()).await?;
                return Ok(());
            }
            let marked = store::body_failed(db, row.id, &e.to_value()).await?;
            if marked {
                signal_all(st, store::cancel_descendants(db, row.id, None).await?);
            }
            marked
        }
    };
    if recorded {
        complete_chain(st, row.id).await;
    }
    Ok(())
}

pub(super) fn signal_all(st: &AppState, ids: impl IntoIterator<Item = i64>) {
    for id in ids {
        st.tasks.signal(id);
    }
}

/// Ends the task if its work is over, then each ancestor that was only waiting for it.
/// Returns once the end hook ran, even when another caller ended the task.
pub(super) async fn complete_chain(st: &AppState, id: i64) {
    let mut next = Some(id);
    while let Some(id) = next.take() {
        let _ending = st.tasks.0.ending.lock(id).await;
        match store::try_complete(&st.db, id).await {
            Ok(Some(ended)) => {
                next = ended.row.parent_id;
                on_ended(st, ended).await;
            }
            Ok(None) => {}
            Err(e) => tracing::error!("task {id}: cannot complete: {e}"),
        }
    }
}

pub(super) async fn on_ended(st: &AppState, ended: Ended) {
    let row = &ended.row;
    st.tasks.progress().clear(row.id);
    if let Some(hook) = kinds::lookup(&row.kind).and_then(|k| k.on_end) {
        hook(st.clone(), ended.clone()).await;
    }
    if kinds::lookup(&row.kind).is_some_and(|k| k.legacy_producer) && !row.unlisted() {
        let status = match ended.state {
            TaskState::Done | TaskState::Skipped => "completed",
            _ => "failed",
        };
        st.hub.emit_admin(SseEvent::CommandCompleted {
            name: row.kind.clone(),
            status: status.into(),
        });
    }
    if row.rerun_requested {
        rerun(st, row).await;
    }
    st.tasks.announce(ended);
    st.tasks.wake();
    st.tasks.changed(&st.hub);
}

/// D6: a duplicate asked for a rerun while this ran; the fresh task keeps the parent while it is active.
async fn rerun(st: &AppState, row: &TaskRow) {
    let parent = match row.parent_id {
        Some(p) => match store::get(&st.db, p).await {
            Ok(Some(p)) if p.state.is_active() => Some(p.id),
            _ => None,
        },
        None => None,
    };
    let mut again: NewTask = row.again(row.origin(), parent);
    if kinds::lookup(&row.kind).is_some_and(|k| k.rearms) {
        again = again.not_before(chrono::Utc::now() + REARM_DELAY);
    }
    if let Err(e) = store::insert(&st.db, again, Entry::Call).await {
        tracing::error!("task {}: cannot rerun: {e}", row.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        config::Config,
        tasks::model::{NewTask, band},
    };
    use sqlx::PgPool;
    use tokio_util::sync::CancellationToken;

    async fn queue(st: &AppState, file: i64, priority: i32) {
        let new = NewTask::new("SourceScan")
            .payload(serde_json::json!({"fileId": file}))
            .priority(priority);
        store::insert(&st.db, new, store::Entry::Call)
            .await
            .unwrap();
    }

    #[sqlx::test(migrations = false)]
    async fn held_engine_tasks_do_not_fill_the_lane_for_a_more_urgent_one(pool: PgPool) {
        crate::db::migrate(&pool).await.unwrap();
        let st = AppState::new(
            pool,
            Config::from_lookup(|_| None),
            "0123456789abcdef0123456789abcdef",
        );
        for id in [1, 2] {
            st.tasks
                .register(id, "engine", band::NORMAL, CancellationToken::new());
        }
        queue(&st, 10, band::NORMAL).await;
        assert_eq!(
            pass(&st).await.unwrap(),
            0,
            "an equal task waits for a slot"
        );
        queue(&st, 11, band::USER).await;
        assert_eq!(
            pass(&st).await.unwrap(),
            1,
            "a user task starts past the held ones"
        );
    }

    fn scan(priority: i32) -> NewTask {
        NewTask::new("SourceScan")
            .payload(serde_json::json!({"fileId": 7, "path": "/m/a.mkv", "info": {"video": [], "audio": [], "subtitles": [], "durationSeconds": 2.0}}))
            .priority(priority)
    }

    /// An engine whose job `j1` runs at `engine_priority`, and the state over it.
    async fn engine_at(
        pool: &PgPool,
        engine_priority: &str,
    ) -> (crate::engine::testkit::Fake, AppState) {
        use crate::engine::testkit::{FEATURES, Fake, hello_body, ok};
        use serde_json::json;
        crate::db::migrate(pool).await.unwrap();
        let fake = Fake::start().await;
        fake.hello(Some(hello_body(&FEATURES, "x")));
        fake.script("POST", "/v1/jobs", vec![ok(json!({"jobId": "j1"}))]);
        fake.script("POST", "/v1/jobs/j1/priority", vec![ok(json!({}))]);
        fake.script(
            "GET",
            "/v1/jobs/j1",
            vec![ok(
                json!({"jobId": "j1", "kind": "SourceScan", "mediaFileId": 7,
                "priority": engine_priority, "state": "running", "pct": 0.0, "createdMs": 1.0}),
            )],
        );
        let env = [
            ("FLIKS_ENGINE_URL", fake.url.clone()),
            ("FLIKS_ENGINE_TOKEN", "tok".into()),
        ];
        let cfg =
            Config::from_lookup(|k| env.iter().find(|(n, _)| *n == k).map(|(_, v)| v.clone()));
        let st = AppState::new(pool.clone(), cfg, "0123456789abcdef0123456789abcdef");
        st.engine.start_with(Some(pool.clone()), 4849).await;
        (fake, st)
    }

    async fn until<F: std::future::Future<Output = bool>>(mut cond: impl FnMut() -> F) {
        let wait = async {
            while !cond().await {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(5), wait)
            .await
            .unwrap();
    }

    async fn has_job(pool: &PgPool, id: i64) -> bool {
        sqlx::query_scalar::<_, Option<String>>(r#"SELECT "engineJobId" FROM tasks WHERE id = $1"#)
            .bind(id)
            .fetch_one(pool)
            .await
            .unwrap()
            .is_some()
    }

    #[sqlx::test(migrations = false)]
    async fn a_join_raises_the_job_of_a_started_task_until_it_ends(pool: PgPool) {
        let (fake, st) = engine_at(&pool, "normal").await;
        let id = store::insert(&pool, scan(band::NORMAL), store::Entry::Call)
            .await
            .unwrap()
            .id;
        assert_eq!(pass(&st).await.unwrap(), 1);
        until(|| has_job(&pool, id)).await;
        let joined = crate::tasks::enqueue(&st, scan(band::USER)).await.unwrap();
        assert!(joined.lifted);
        let raised = fake.seen("POST", "/v1/jobs/j1/priority");
        assert_eq!(raised.len(), 1);
        assert_eq!(raised[0].body["priority"], "high");
        st.tasks.signal(id);
        until(|| async { !st.tasks.is_live(id) }).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        st.engine
            .lift_task(id, fliks_engine_core::api::JobPriority::High)
            .await;
        assert_eq!(fake.seen("POST", "/v1/jobs/j1/priority").len(), 1);
    }

    #[sqlx::test(migrations = false)]
    async fn a_join_at_programme_raises_a_background_job_to_normal_only(pool: PgPool) {
        let (fake, st) = engine_at(&pool, "low").await;
        let id = store::insert(&pool, scan(band::BACKGROUND), store::Entry::Call)
            .await
            .unwrap()
            .id;
        assert_eq!(pass(&st).await.unwrap(), 1);
        until(|| has_job(&pool, id)).await;
        let joined = crate::tasks::enqueue(&st, scan(band::PROGRAMME))
            .await
            .unwrap();
        assert!(joined.lifted);
        let raised = fake.seen("POST", "/v1/jobs/j1/priority");
        assert_eq!(raised.len(), 1);
        assert_eq!(raised[0].body["priority"], "normal");
        let again = crate::tasks::enqueue(&st, scan(band::USER)).await.unwrap();
        assert!(again.lifted);
        assert_eq!(fake.seen("POST", "/v1/jobs/j1/priority").len(), 2);
        st.tasks.signal(id);
    }

    #[sqlx::test(migrations = false)]
    async fn a_reattached_job_less_urgent_than_its_row_is_raised(pool: PgPool) {
        let (fake, st) = engine_at(&pool, "low").await;
        let id = store::insert(&pool, scan(band::USER), store::Entry::Call)
            .await
            .unwrap()
            .id;
        sqlx::query(r#"UPDATE tasks SET state = 'running', "engineJobId" = 'j1' WHERE id = $1"#)
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(pass(&st).await.unwrap(), 0, "a running row reattaches");
        until(|| async { !fake.seen("POST", "/v1/jobs/j1/priority").is_empty() }).await;
        let raised = fake.seen("POST", "/v1/jobs/j1/priority");
        assert_eq!(raised[0].body["priority"], "high");
        assert!(
            fake.seen("POST", "/v1/jobs").is_empty(),
            "nothing resubmitted"
        );
        st.tasks.signal(id);
    }
}
