//! The engine executor: one engine job per task, reattached after a restart (D5, D12).
use super::{Executor, TaskCtx};
use crate::tasks::{TaskError, kinds, progress::Counter, store};
use serde_json::Value;
use std::sync::Arc;

pub struct Engine;

impl Executor for Engine {
    async fn run(&self, ctx: TaskCtx) -> Result<Option<Value>, TaskError> {
        let kind = kinds::lookup(&ctx.row.kind);
        let (Some(request), Some(done)) = (kind.and_then(|k| k.request), kind.and_then(|k| k.done))
        else {
            return Err(TaskError::Failed(format!(
                "kind {} has no engine job",
                ctx.row.kind
            )));
        };
        let req = request(&ctx.row).map_err(TaskError::Failed)?;
        let engine = &ctx.st.engine;
        let id = match open_job(&ctx).await {
            Some(id) => id,
            None => {
                let id = engine
                    .submit_job(&req)
                    .await
                    .map_err(|e| TaskError::Failed(e.to_string()))?;
                store::set_engine_job(&ctx.st.db, ctx.row.id, Some(&id)).await?;
                id
            }
        };
        let progress = {
            let (st, task) = (ctx.st.clone(), ctx.row.id);
            Arc::new(move |pct: f64| {
                let counter = Counter {
                    current: pct.round().max(0.0) as u64,
                    total: Some(100),
                    step: None,
                };
                st.tasks.progress().set(task, counter);
                st.tasks.progress().ping(&st.hub);
            })
        };
        let result = tokio::select! {
            r = engine.wait_job(id, &req, Some(progress)) => {
                r.map_err(|e| TaskError::Failed(e.to_string()))?
            }
            () = ctx.cancel.cancelled() => return Err(TaskError::Cancelled),
        };
        store::set_engine_job(&ctx.st.db, ctx.row.id, None).await?;
        done(ctx, result).await
    }
}

/// The engine job a previous run of this task left, when the engine still has it open.
async fn open_job(ctx: &TaskCtx) -> Option<String> {
    let id = ctx.row.engine_job_id.clone()?;
    match ctx.st.engine.get_job(&id).await {
        Ok(Some(s)) if !s.state.ended() => Some(id),
        _ => None,
    }
}
