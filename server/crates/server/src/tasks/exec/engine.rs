//! The engine executor: one engine job per task, on the main engine or a remote worker, reattached
//! after a restart (D5, D12).
use super::{Executor, TaskCtx};
use crate::{
    queue::offload,
    tasks::{TaskError, kinds, progress, store},
};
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
        let progress = progress::engine_progress(&ctx.st, ctx.row.id);
        let id = match open_job(&ctx, &req).await {
            Some(id) => id,
            None => {
                let made = tokio::select! {
                    r = offload::on_worker(&ctx.st, &req, Some(progress.clone()), Some(ctx.row.id)) => r,
                    () = ctx.cancel.cancelled() => return Err(TaskError::Cancelled),
                };
                if let Some(made) = made {
                    return done(ctx, made).await;
                }
                let id = crate::tasks::within(ctx.row.id, engine.submit_job(&req))
                    .await
                    .map_err(|e| TaskError::Failed(e.to_string()))?;
                store::set_engine_job(&ctx.st.db, ctx.row.id, Some(&id)).await?;
                id
            }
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

/// The engine job a previous run of this task left, when the engine still has it open; raised when
/// the row is more urgent than the job (a lift the restart lost).
async fn open_job(ctx: &TaskCtx, req: &fliks_engine_core::api::JobRequest) -> Option<String> {
    let id = ctx.row.engine_job_id.clone()?;
    match ctx.st.engine.get_job(&id).await {
        Ok(Some(s)) if !s.state.ended() => {
            if let Some(p) = req.priority.filter(|p| *p < s.priority)
                && let Err(e) = ctx.st.engine.raise_job(&id, p).await
            {
                tracing::warn!("engine job {id} not raised: {e}");
            }
            ctx.st.engine.track_job(ctx.row.id, &id).await;
            Some(id)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        config::Config,
        engine::testkit::{FEATURES, Fake, hello_body, ok, status},
        state::AppState,
        tasks::{
            self,
            model::{NewTask, band},
            store,
        },
    };
    use fliks_engine_core::api::JobPriority;
    use serde_json::json;
    use sqlx::PgPool;

    fn scan(priority: i32) -> NewTask {
        NewTask::new("SourceScan")
            .payload(json!({"fileId": 7, "path": "/m/a.mkv", "info": {"video": [], "audio": [], "subtitles": [], "durationSeconds": 2.0}}))
            .priority(priority)
    }

    #[sqlx::test(migrations = false)]
    async fn a_user_request_joining_a_running_task_raises_its_engine_job(pool: PgPool) {
        crate::db::migrate(&pool).await.unwrap();
        let fake = Fake::start().await;
        fake.hello(Some(hello_body(&FEATURES, "x")));
        fake.script("POST", "/v1/jobs/j1/priority", vec![ok(json!({}))]);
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
        let _own = st.engine.own(id, JobPriority::Normal);
        st.engine.track_job(id, "j1").await;
        let joined = tasks::enqueue(&st, scan(band::USER)).await.unwrap();
        assert!(joined.joined && joined.lifted);
        let sent = fake.seen("POST", "/v1/jobs/j1/priority");
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].body["priority"], "high");
        assert!(
            fake.seen("POST", "/v1/jobs").is_empty(),
            "nothing resubmitted"
        );
        let lifted: i32 = sqlx::query_scalar("SELECT priority FROM tasks WHERE id = $1")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(lifted, band::USER);
    }

    #[sqlx::test(migrations = false)]
    async fn a_user_request_joining_a_server_task_raises_the_jobs_its_body_runs(pool: PgPool) {
        crate::db::migrate(&pool).await.unwrap();
        let fake = Fake::start().await;
        fake.hello(Some(hello_body(&FEATURES, "x")));
        fake.script("POST", "/v1/jobs/a/priority", vec![ok(json!({}))]);
        fake.script("POST", "/v1/jobs/b/priority", vec![status(404)]);
        let env = [
            ("FLIKS_ENGINE_URL", fake.url.clone()),
            ("FLIKS_ENGINE_TOKEN", "tok".into()),
        ];
        let cfg =
            Config::from_lookup(|k| env.iter().find(|(n, _)| *n == k).map(|(_, v)| v.clone()));
        let st = AppState::new(pool.clone(), cfg, "0123456789abcdef0123456789abcdef");
        st.engine.start_with(Some(pool.clone()), 4849).await;
        let cases = [
            ("SubtitleSync", json!({"subtitleId": 5}), store::Entry::Call),
            (
                "SubtitleOcr",
                json!({"fileId": 1, "stream": 2, "placeholder": 3}),
                store::Entry::Call,
            ),
            (
                "IntroDetection",
                json!({"seasonId": 9}),
                store::Entry::Route,
            ),
        ];
        for (kind, payload, entry) in cases {
            let new = |p| NewTask::new(kind).payload(payload.clone()).priority(p);
            let id = store::insert(&pool, new(band::NORMAL), entry)
                .await
                .unwrap()
                .id;
            sqlx::query("UPDATE tasks SET state = 'running' WHERE id = $1")
                .bind(id)
                .execute(&pool)
                .await
                .unwrap();
            let own = st.engine.own(id, JobPriority::Normal);
            st.engine.track_job(id, "a").await;
            st.engine.track_job(id, "b").await;
            let joined = tasks::enqueue_as(&st, new(band::USER), entry)
                .await
                .unwrap();
            assert!(joined.joined && joined.lifted, "{kind}");
            drop(own);
        }
        assert_eq!(fake.seen("POST", "/v1/jobs/a/priority").len(), 3);
        assert_eq!(
            fake.seen("POST", "/v1/jobs/b/priority").len(),
            3,
            "404 tolerated"
        );
        assert!(fake.seen("POST", "/v1/jobs").is_empty());
    }
}
