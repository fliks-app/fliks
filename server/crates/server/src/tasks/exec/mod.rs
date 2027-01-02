//! Executors (D5): how a started task's work runs. Each lives in its own file.
use super::{
    Enqueued, NewTask, TaskError,
    kinds::{self, Executor as ExecutorKind},
    model::TaskRow,
    progress::Counter,
    store,
};
use crate::state::AppState;
use serde_json::Value;
use std::future::Future;
use tokio_util::sync::CancellationToken;

pub mod engine;
pub mod server;
pub mod worker;

/// What a body receives: the row, the state, the stop signal and the reporters.
pub struct TaskCtx {
    pub st: AppState,
    pub row: TaskRow,
    pub cancel: CancellationToken,
}

impl TaskCtx {
    /// An `i32` of the task's payload.
    pub fn int(&self, key: &str) -> Result<i32, TaskError> {
        self.row.payload[key]
            .as_i64()
            .and_then(|v| i32::try_from(v).ok())
            .ok_or_else(|| TaskError::Failed(format!("payload has no {key}")))
    }

    /// Whether the dispatcher runs the body again after `e`: a failure it must not announce yet.
    pub fn will_retry(&self, e: &TaskError) -> bool {
        kinds::lookup(&self.row.kind).is_some_and(|k| k.next_attempt(&self.row, e).is_some())
    }

    pub fn report(&self, current: u64, total: Option<u64>) {
        let kept = self
            .st
            .tasks
            .progress()
            .get(self.row.id)
            .unwrap_or_default();
        self.set_counter(Counter {
            current,
            total,
            ..kept
        });
    }

    pub fn step(&self, key: impl Into<String>) {
        let mut c = self
            .st
            .tasks
            .progress()
            .get(self.row.id)
            .unwrap_or_default();
        c.step = Some(key.into());
        self.set_counter(c);
    }

    fn set_counter(&self, c: Counter) {
        self.st.tasks.progress().set(self.row.id, c);
        self.st.tasks.progress().ping(&self.st.hub);
    }

    /// Records the body's own phase (D3: `body`, then `children` once the body ended).
    pub async fn set_phase(&self, phase: &str) -> Result<(), TaskError> {
        store::set_phase(&self.st.db, self.row.id, phase).await?;
        self.st.tasks.progress().ping(&self.st.hub);
        Ok(())
    }

    /// A body that made progress is no crash loop (D12).
    pub async fn reset_recoveries(&self) -> Result<(), TaskError> {
        store::reset_recoveries(&self.st.db, self.row.id).await?;
        Ok(())
    }

    /// A child under this task; it copies the origin and the exemption and resets `recoveries`.
    pub async fn enqueue_child(&self, child: NewTask) -> Result<Enqueued, TaskError> {
        self.reset_recoveries().await?;
        super::enqueue(&self.st, child.parent(self.row.id)).await
    }
}

pub trait Executor {
    fn run(&self, ctx: TaskCtx) -> impl Future<Output = Result<Option<Value>, TaskError>> + Send;
}

/// Runs the task through the executor of its kind.
pub async fn run(ctx: TaskCtx) -> Result<Option<Value>, TaskError> {
    match kinds::lookup(&ctx.row.kind).map(|k| k.executor) {
        Some(ExecutorKind::Server) => server::Server.run(ctx).await,
        Some(ExecutorKind::Engine) => engine::Engine.run(ctx).await,
        Some(ExecutorKind::Worker) => Err(TaskError::Failed(format!(
            "worker job {} is leased by a worker, never dispatched",
            ctx.row.kind
        ))),
        None => Err(TaskError::Failed(format!(
            "task kind {} has no executor",
            ctx.row.kind
        ))),
    }
}
