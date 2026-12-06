//! The engine executor: one engine job per task, reattached after a restart (D5, D12).
use super::{Executor, TaskCtx};
use crate::tasks::{TaskError, kinds, progress, store};
use serde_json::Value;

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
                // A lift that landed before the id was written found nothing to raise.
                if store::get(&ctx.st.db, ctx.row.id)
                    .await?
                    .is_some_and(|now| now.priority > ctx.row.priority)
                {
                    raise(&ctx.st, ctx.row.id).await;
                }
                id
            }
        };
        let progress = progress::engine_progress(&ctx.st, ctx.row.id);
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

/// Resubmits the engine job of a running `engine` task at the priority its row now carries: the engine
/// raises a begun job on an identical request of a higher priority. An answer naming another job is a
/// stranger the engine made meanwhile, cancelled.
pub async fn raise(st: &crate::state::AppState, id: i64) {
    let Ok(Some(row)) = store::get(&st.db, id).await else {
        return;
    };
    if row.state != crate::tasks::TaskState::Running {
        return;
    }
    let kind = kinds::lookup(&row.kind).filter(|k| k.executor == kinds::Executor::Engine);
    let (Some(request), Some(tracked)) = (kind.and_then(|k| k.request), row.engine_job_id.clone())
    else {
        return;
    };
    let req = match request(&row) {
        Ok(req) => req,
        Err(e) => return tracing::warn!("engine job of task {id} not raised: {e}"),
    };
    match st.engine.submit_job(&req).await {
        Ok(job) if job != tracked => {
            if let Err(e) = st.engine.cancel_job(&job).await {
                tracing::warn!("engine job {job} of task {id} not cancelled: {e}");
            }
        }
        Ok(_) => {}
        Err(e) => tracing::warn!("engine job of task {id} not raised: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        config::Config,
        engine::testkit::{FEATURES, Fake, hello_body, ok},
        state::AppState,
        tasks::{
            self,
            model::{NewTask, band},
            store,
        },
    };
    use serde_json::json;
    use sqlx::PgPool;

    fn scan(priority: i32) -> NewTask {
        NewTask::new("SourceScan")
            .payload(json!({"fileId": 7, "path": "/m/a.mkv", "info": {"video": [], "audio": [], "subtitles": [], "durationSeconds": 2.0}}))
            .priority(priority)
    }

    #[sqlx::test(migrations = false)]
    async fn a_user_request_joining_a_running_task_resubmits_its_engine_job_high(pool: PgPool) {
        crate::db::migrate(&pool).await.unwrap();
        let fake = Fake::start().await;
        fake.hello(Some(hello_body(&FEATURES, "x")));
        fake.script("POST", "/v1/jobs", vec![ok(json!({"jobId": "j1"}))]);
        let env = [
            ("FLIKS_ENGINE_URL", fake.url.clone()),
            ("FLIKS_ENGINE_TOKEN", "tok".into()),
        ];
        let cfg =
            Config::from_lookup(|k| env.iter().find(|(n, _)| *n == k).map(|(_, v)| v.clone()));
        let st = AppState::new(pool.clone(), cfg, "0123456789abcdef0123456789abcdef");
        st.engine.start_with(Some(pool.clone()), 4849).await;
        let id = store::insert(&pool, scan(band::NORMAL), store::Entry::Call)
            .await
            .unwrap()
            .id;
        sqlx::query(r#"UPDATE tasks SET state = 'running', "engineJobId" = 'j1' WHERE id = $1"#)
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
        let joined = tasks::enqueue(&st, scan(band::USER)).await.unwrap();
        assert!(joined.joined && joined.lifted);
        let sent = fake.seen("POST", "/v1/jobs");
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].body["priority"], "high");
        let lifted: i32 = sqlx::query_scalar("SELECT priority FROM tasks WHERE id = $1")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(lifted, band::USER);
    }

    #[sqlx::test(migrations = false)]
    async fn a_raise_answered_by_another_job_cancels_the_stranger(pool: PgPool) {
        crate::db::migrate(&pool).await.unwrap();
        let fake = Fake::start().await;
        fake.hello(Some(hello_body(&FEATURES, "x")));
        fake.script("POST", "/v1/jobs", vec![ok(json!({"jobId": "j2"}))]);
        fake.script(
            "DELETE",
            "/v1/jobs/j2",
            vec![crate::engine::testkit::status(204)],
        );
        let env = [
            ("FLIKS_ENGINE_URL", fake.url.clone()),
            ("FLIKS_ENGINE_TOKEN", "tok".into()),
        ];
        let cfg =
            Config::from_lookup(|k| env.iter().find(|(n, _)| *n == k).map(|(_, v)| v.clone()));
        let st = AppState::new(pool.clone(), cfg, "0123456789abcdef0123456789abcdef");
        st.engine.start_with(Some(pool.clone()), 4849).await;
        let id = store::insert(&pool, scan(band::USER), store::Entry::Call)
            .await
            .unwrap()
            .id;
        sqlx::query(r#"UPDATE tasks SET state = 'running', "engineJobId" = 'j1' WHERE id = $1"#)
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
        super::raise(&st, id).await;
        assert_eq!(fake.seen("DELETE", "/v1/jobs/j2").len(), 1);
        sqlx::query("UPDATE tasks SET state = 'done' WHERE id = $1")
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
        super::raise(&st, id).await;
        assert_eq!(
            fake.seen("POST", "/v1/jobs").len(),
            1,
            "an ended task is not raised"
        );
    }
}
