//! The server executor: the kind's async body runs as its own tokio task.
use super::{Executor, TaskCtx};
use crate::tasks::{TaskError, kinds};
use serde_json::Value;

pub struct Server;

impl Executor for Server {
    async fn run(&self, ctx: TaskCtx) -> Result<Option<Value>, TaskError> {
        let Some(kind) = kinds::lookup(&ctx.row.kind) else {
            return Err(TaskError::Failed(format!("unknown kind {}", ctx.row.kind)));
        };
        let Some(body) = kind.body else {
            return Err(TaskError::Failed(format!(
                "kind {} has no body",
                ctx.row.kind
            )));
        };
        let cancel = ctx.cancel.clone();
        let mut handle = tokio::spawn(crate::tasks::within(ctx.row.id, body(ctx)));
        let joined = if kind.cooperative {
            (&mut handle).await
        } else {
            tokio::select! {
                joined = &mut handle => joined,
                () = cancel.cancelled() => {
                    handle.abort();
                    return Err(TaskError::Cancelled);
                }
            }
        };
        joined.unwrap_or_else(|e| Err(TaskError::Failed(format!("task panicked: {e}"))))
    }
}
