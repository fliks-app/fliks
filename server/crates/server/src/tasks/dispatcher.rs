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
    let mut usage = st.tasks.lane_usage();
    let mut started = 0;
    for row in store::pick(&st.db, paused, PER_LANE).await? {
        let Some(kind) = kinds::lookup(&row.kind) else {
            continue;
        };
        if st.tasks.is_live(row.id)
            || usage.get(&row.lane).copied().unwrap_or(0) >= kind.limit.cap()
        {
            continue;
        }
        let Some(running) = st.tasks.gate().enter() else {
            break;
        };
        let Some(row) = store::start(&st.db, row.id).await? else {
            continue;
        };
        *usage.entry(row.lane.clone()).or_default() += 1;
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
    let rows: Vec<TaskRow> = sqlx::query_as(
        r#"SELECT * FROM tasks WHERE state = 'running' AND kind = ANY($1)
           AND phase IS DISTINCT FROM 'children'"#,
    )
    .bind(&names)
    .fetch_all(&st.db)
    .await?;
    for row in rows {
        if st.tasks.is_live(row.id) {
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
    let generation = st.tasks.register(row.id, &row.lane, cancel.clone());
    st.tasks.progress().clear(row.id);
    if kind.legacy_producer && !row.unlisted() {
        st.hub.emit_admin(SseEvent::CommandStarted {
            name: row.kind.clone(),
        });
    }
    st.tasks.changed(&st.hub);
    tokio::spawn(async move {
        let _running = running;
        let ctx = TaskCtx {
            st: st.clone(),
            row: row.clone(),
            cancel: cancel.clone(),
        };
        let out = exec::run(ctx).await;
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
            if let Some(delay) = usize::try_from(row.attempt)
                .ok()
                .and_then(|n| kind.retry_delays.get(n))
            {
                store::retry_later(db, row.id, *delay, &e.to_value()).await?;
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
pub(super) async fn complete_chain(st: &AppState, id: i64) {
    let mut next = Some(id);
    while let Some(id) = next.take() {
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
