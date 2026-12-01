//! The server executor: the kind's async body runs as its own tokio task.
use super::{Executor, TaskCtx};
use crate::tasks::{TaskError, kinds};
use serde_json::Value;

pub struct Server;

impl Executor for Server {
    async fn run(&self, ctx: TaskCtx) -> Result<Option<Value>, TaskError> {
        let Some(body) = kinds::lookup(&ctx.row.kind).and_then(|k| k.body) else {
            return Err(TaskError::Failed(format!(
                "kind {} has no body",
                ctx.row.kind
            )));
        };
        let cancel = ctx.cancel.clone();
        let mut handle = tokio::spawn(crate::tasks::within(ctx.row.id, body(ctx)));
        tokio::select! {
            joined = &mut handle => match joined {
                Ok(out) => out,
                Err(e) => Err(TaskError::Failed(format!("task panicked: {e}"))),
            },
            () = cancel.cancelled() => {
                handle.abort();
                Err(TaskError::Cancelled)
            }
        }
    }
}
