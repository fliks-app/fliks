//! The task system (`docs/spec/tasks.md`, plan `unified-activity`): one durable queue for background work.
//! Enqueue through `enqueue`; a kind is declared once in `kinds/<family>.rs`.
use crate::{events::Hub, ingest::KeyedLocks, plugins::Claims, state::AppState, sync::MutexExt};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::{
    sync::{Notify, broadcast},
    task::JoinHandle,
};
use tokio_util::sync::CancellationToken;

pub mod activity;
pub mod boot;
pub mod control;
#[cfg(test)]
pub(crate) mod core_tests;
mod dispatcher;
pub mod exec;
pub mod gate;
pub mod kinds;
pub mod model;
pub mod pause;
pub mod progress;
mod routes;
pub mod schedules;
pub mod store;
pub(crate) mod view;

pub use exec::TaskCtx;
pub use gate::Gate;
pub use model::{NewTask, Origin, OriginKind, TaskRow, TaskState, band};
pub use routes::{Doc, router};
pub use schedules::enabled;
pub use store::{Ended, Enqueued, Entry, Outcome};

/// How a body or an enqueue fails.
#[derive(Debug)]
pub enum TaskError {
    /// The body's own error: the text becomes `error.key`.
    Failed(String),
    /// Like `Failed`, for a cause another attempt cannot change: never retried.
    Final(String),
    /// The body has nothing to do yet: the task ends `skipped` with this reason key (`tasks.skipped.*`).
    Skipped(String),
    /// The body was stopped.
    Cancelled,
    Db(sqlx::Error),
}

impl TaskError {
    pub fn to_value(&self) -> Value {
        json!({ "key": self.to_string() })
    }
}

impl std::fmt::Display for TaskError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Failed(m) | Self::Final(m) | Self::Skipped(m) => f.write_str(m),
            Self::Cancelled => f.write_str("cancelled"),
            Self::Db(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for TaskError {}

impl From<sqlx::Error> for TaskError {
    fn from(e: sqlx::Error) -> Self {
        Self::Db(e)
    }
}

impl From<crate::engine::EngineError> for TaskError {
    /// A request the engine refuses is refused again; anything else may pass on another attempt.
    fn from(e: crate::engine::EngineError) -> Self {
        let text = e.to_string();
        match e.status() {
            Some(400) => Self::Final(text),
            _ => Self::Failed(text),
        }
    }
}

impl From<String> for TaskError {
    fn from(m: String) -> Self {
        Self::Failed(m)
    }
}

tokio::task_local! {
    static CURRENT: i64;
}

/// The id of the task whose body runs this future: what its follow-ups attach to.
pub fn current() -> Option<i64> {
    CURRENT.try_with(|id| *id).ok()
}

/// Runs `fut` as the body of task `id`, so the work it enqueues becomes that task's children.
pub fn within<F: std::future::Future>(
    id: i64,
    fut: F,
) -> impl std::future::Future<Output = F::Output> {
    CURRENT.scope(id, fut)
}

struct Live {
    lane: String,
    priority: i32,
    cancel: CancellationToken,
    generation: u64,
}

struct Inner {
    wake: Notify,
    gate: Gate,
    progress: progress::ProgressHub,
    live: Mutex<HashMap<i64, Live>>,
    generation: AtomicU64,
    ended: broadcast::Sender<Arc<Ended>>,
    recent: Mutex<VecDeque<Arc<Ended>>>,
    /// Held from the end of a row to the end of its hook.
    ending: KeyedLocks<i64>,
    timer: Mutex<Option<JoinHandle<()>>>,
}

/// The dispatcher's handle (`AppState::tasks`): wake-ups, running bodies, progress, the restore gate.
#[derive(Clone)]
pub struct Tasks(Arc<Inner>);

/// Ends kept for a waiter that missed its event.
const RECENT: usize = 512;

impl Tasks {
    /// `claims` is the set a restore claims to close the gate.
    pub fn new(claims: Arc<Claims>) -> Self {
        Self(Arc::new(Inner {
            wake: Notify::new(),
            gate: Gate::new(claims),
            progress: progress::ProgressHub::default(),
            live: Mutex::default(),
            generation: AtomicU64::new(0),
            ended: broadcast::channel(64).0,
            recent: Mutex::default(),
            ending: KeyedLocks::default(),
            timer: Mutex::default(),
        }))
    }
}

impl Tasks {
    /// The gate restore owns a clone of.
    pub fn gate(&self) -> Gate {
        self.0.gate.clone()
    }

    pub fn progress(&self) -> &progress::ProgressHub {
        &self.0.progress
    }

    /// Asks the dispatcher for a pass.
    pub fn wake(&self) {
        self.0.wake.notify_one();
    }

    /// The coalesced `task.changed` ping.
    pub fn changed(&self, hub: &Hub) {
        self.0.progress.ping(hub);
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Arc<Ended>> {
        self.0.ended.subscribe()
    }

    pub(crate) fn is_live(&self, id: i64) -> bool {
        self.0.live.lock_clean().contains_key(&id)
    }

    /// The ids of every live task.
    pub(crate) fn live_ids(&self) -> std::collections::HashSet<i64> {
        self.0.live.lock_clean().keys().copied().collect()
    }

    /// Signals a running body to stop; `false` when it is not running here.
    pub(crate) fn signal(&self, id: i64) -> bool {
        self.0
            .live
            .lock_clean()
            .get(&id)
            .map(|l| l.cancel.cancel())
            .is_some()
    }

    fn register(&self, id: i64, lane: &str, priority: i32, cancel: CancellationToken) -> u64 {
        let generation = self.0.generation.fetch_add(1, Ordering::Relaxed);
        self.0.live.lock_clean().insert(
            id,
            Live {
                lane: lane.to_owned(),
                priority,
                cancel,
                generation,
            },
        );
        generation
    }

    fn unregister(&self, id: i64, generation: u64) {
        let mut live = self.0.live.lock_clean();
        if live.get(&id).is_some_and(|l| l.generation == generation) {
            live.remove(&id);
        }
    }

    /// Frees the lane slot of a live task while a remote worker does its work; dropping takes it back.
    pub fn away(&self, id: i64) -> Away {
        let lane = self
            .0
            .live
            .lock_clean()
            .get_mut(&id)
            .map(|l| std::mem::take(&mut l.lane));
        self.wake();
        Away {
            tasks: self.clone(),
            id,
            lane,
        }
    }

    /// The `(lane, priority)` of every live task.
    fn live_rows(&self) -> Vec<(String, i32)> {
        let live = self.0.live.lock_clean();
        live.values()
            .map(|l| (l.lane.clone(), l.priority))
            .collect()
    }

    fn announce(&self, ended: Ended) {
        let ended = Arc::new(ended);
        let mut recent = self.0.recent.lock_clean();
        if recent.len() == RECENT {
            recent.pop_front();
        }
        recent.push_back(ended.clone());
        drop(recent);
        let _ = self.0.ended.send(ended);
    }

    fn recent(&self, id: i64) -> Option<Arc<Ended>> {
        let recent = self.0.recent.lock_clean();
        recent.iter().rev().find(|e| e.row.id == id).cloned()
    }

    pub(crate) fn replace_timer(&self, handle: JoinHandle<()>) {
        if let Some(old) = self.0.timer.lock_clean().replace(handle) {
            old.abort();
        }
    }

    pub(crate) fn cancel_timer(&self) {
        if let Some(old) = self.0.timer.lock_clean().take() {
            old.abort();
        }
    }
}

/// See [`Tasks::away`].
pub struct Away {
    tasks: Tasks,
    id: i64,
    lane: Option<String>,
}

impl Drop for Away {
    fn drop(&mut self) {
        let mut live = self.tasks.0.live.lock_clean();
        if let (Some(lane), Some(l)) = (self.lane.take(), live.get_mut(&self.id)) {
            l.lane = lane;
        }
    }
}

/// Starts the dispatcher and the pause's end timer.
pub fn spawn(st: &AppState) {
    tokio::spawn(dispatcher::run(st.clone()));
    let st = st.clone();
    tokio::spawn(async move {
        if let Err(e) = pause::boot(&st).await {
            tracing::warn!("global pause not restored: {e}");
        }
    });
}

/// Enqueues a task, or joins the active one with the same key (D6).
pub async fn enqueue(st: &AppState, new: NewTask) -> Result<Enqueued, TaskError> {
    enqueue_as(st, new, Entry::Call).await
}

/// As `enqueue`, for a duplicate policy of a given entry point.
pub async fn enqueue_as(st: &AppState, new: NewTask, entry: Entry) -> Result<Enqueued, TaskError> {
    let out = store::insert(&st.db, new, entry).await?;
    if out.lifted
        && let Ok(Some(row)) = store::get(&st.db, out.id).await
    {
        st.engine
            .lift_task(out.id, model::engine_priority(row.priority))
            .await;
    }
    if matches!(
        out.outcome,
        Outcome::Created | Outcome::Joined | Outcome::Rerun
    ) {
        st.tasks.wake();
        st.tasks.changed(&st.hub);
    }
    Ok(out)
}

/// Whether a task of this kind and payload is active (a route's gate before work that must not start twice).
pub async fn is_active(st: &AppState, kind: &str, payload: &Value) -> Result<bool, TaskError> {
    match kinds::lookup(kind).and_then(|k| (k.dedupe)(payload)) {
        Some(k) => Ok(store::key_active(&st.db, &k).await?),
        None => Ok(false),
    }
}

/// A schedule's tick: one root, ignored while the kind is active.
pub async fn scheduled_tick(st: &AppState, kind: &str) -> Result<Enqueued, TaskError> {
    let new = NewTask::new(kind).origin(Origin::scheduled());
    enqueue_as(st, new, Entry::Tick).await
}

/// Enqueues and awaits the end of the task (the synchronous backup route).
pub async fn run_now_and_wait(st: &AppState, new: NewTask) -> Result<Arc<Ended>, TaskError> {
    let mut ended = st.tasks.subscribe();
    let id = enqueue(st, new).await?.id;
    wait_ended(st, id, &mut ended).await
}

/// Awaits the end of a task a caller enqueued or joined; a caller that gives up leaves the task running.
pub async fn wait_for(st: &AppState, id: i64) -> Result<Arc<Ended>, TaskError> {
    let mut ended = st.tasks.subscribe();
    wait_ended(st, id, &mut ended).await
}

async fn wait_ended(
    st: &AppState,
    id: i64,
    ended: &mut broadcast::Receiver<Arc<Ended>>,
) -> Result<Arc<Ended>, TaskError> {
    loop {
        tokio::select! {
            got = ended.recv() => match got {
                Ok(e) if e.row.id == id => return Ok(e),
                Ok(_) => {}
                Err(broadcast::error::RecvError::Lagged(n)) => {
                    tracing::debug!("task end events lagged by {n}, rereading the row");
                }
                Err(broadcast::error::RecvError::Closed) => {
                    return Err(TaskError::Failed("task events closed".into()));
                }
            },
            () = tokio::time::sleep(Duration::from_secs(5)) => {}
        }
        match store::get(&st.db, id).await? {
            None => {
                return st
                    .tasks
                    .recent(id)
                    .ok_or_else(|| TaskError::Failed(format!("task {id} is gone")));
            }
            Some(row) if !row.state.is_active() => {
                return Ok(Arc::new(Ended {
                    state: row.state,
                    error: row.error.clone(),
                    result: row.result.clone(),
                    deleted: false,
                    row,
                }));
            }
            Some(_) => {}
        }
    }
}

/// The 03:00 maintenance tick: roots older than 30 days.
pub async fn maintenance_prune(db: &PgPool) -> sqlx::Result<u64> {
    store::prune(db).await
}
