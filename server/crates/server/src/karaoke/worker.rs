//! The server's own karaoke worker (`docs/spec/karaoke.md` rule 13): it leases the karaoke steps of
//! the worker queue under the workers' lease and fence, and runs them on the main engine.
use super::jobs::{self, Step};
use super::run::{self, EngineJob, Failure, Lease};
use crate::{
    queue::{self, store as queue_store},
    settings,
    state::AppState,
    sync::MutexExt,
    tasks::{
        exec::worker::{self, FROM},
        model::engine_priority,
    },
};
use fliks_engine_core::api::JobPriority;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::Notify;

/// The `workerId` of its leases.
pub const KEY: &str = "server:karaoke";

/// Steps run at once; unattended ones share one of them (`jobs::ATTENDED`).
const SLOTS: i64 = 2;
/// Progress reaches the queue and the viewers at most this often.
const BEAT_MIN: Duration = Duration::from_secs(1);

pub fn spawn(st: &AppState) {
    tokio::spawn(work(st.clone()));
}

async fn work(st: AppState) {
    // A previous process's leases go back to the queue; the engine cancels their jobs on adoption.
    if let Err(e) = queue_store::hello(&st.db, KEY, &[]).await {
        tracing::warn!("karaoke leases of the previous run not released: {e}");
    }
    let freed = Arc::new(Notify::new());
    loop {
        if !st.engine.engine_features().is_empty()
            && st.karaoke.resume.swap(false, Ordering::Relaxed)
            && !jobs::resume(&st).await
        {
            st.karaoke.resume.store(true, Ordering::Relaxed);
        }
        let woken = st.queue.wake.notified();
        tokio::pin!(woken);
        woken.as_mut().enable();
        while let Some(t) = take(&st).await {
            let (st, freed) = (st.clone(), freed.clone());
            tokio::spawn(async move {
                run_leased(&st, t).await;
                freed.notify_one();
            });
        }
        tokio::select! {
            () = woken => {}
            () = freed.notified() => {}
            () = tokio::time::sleep(Duration::from_secs(u64::from(queue_store::HEARTBEAT_S))) => {}
        }
    }
}

async fn take(st: &AppState) -> Option<queue_store::Taken> {
    if st.engine.engine_features().is_empty()
        || !settings::flag(&st.db, "karaoke.enabled", false).await
    {
        return None;
    }
    let open = settings::flag(&st.db, "karaoke.background", true).await
        && matches!(queue::settings::load(&st.db).await, Ok(q) if !q.paused && q.open_now());
    let want = queue_store::KaraokeWant {
        key: KEY,
        slots: SLOTS,
        attended: jobs::ATTENDED,
        separate_unattended: super::background::separates_here(st).await,
        open,
    };
    queue_store::take_karaoke(&st.db, &want)
        .await
        .unwrap_or_else(|e| {
            tracing::warn!("karaoke lease failed: {e}");
            None
        })
}

async fn run_leased(st: &AppState, t: queue_store::Taken) {
    let fence = (t.id, KEY, t.attempt);
    let (Some(step), Some(file)) = (Step::of(&t.kind), t.media_file_id) else {
        return drop_lease(st, fence, "the job has no file").await;
    };
    let Some(meta) = jobs::meta_of(st, &t.payload, file).await else {
        return drop_lease(st, fence, "the file is no track").await;
    };
    let pct = Arc::new(AtomicU64::new(0));
    let beat = Arc::new(Notify::new());
    let engine = Arc::new(Mutex::new((false, None)));
    let progress: crate::engine::Progress = {
        let (pct, beat) = (pct.clone(), beat.clone());
        Arc::new(move |p: crate::engine::JobProgress| {
            pct.store(p.pct.to_bits(), Ordering::Relaxed);
            beat.notify_one();
        })
    };
    let lease = Lease {
        id: t.id,
        attempt: t.attempt,
        file,
        meta,
        priority: if t.priority >= jobs::ATTENDED {
            JobPriority::High
        } else {
            engine_priority(t.priority)
        },
        engine: engine.clone(),
        progress,
    };
    jobs::announce(st, meta.item, "running", Some(step.kind()), None).await;
    let attended = t.priority >= jobs::ATTENDED;
    let own = st.engine.own(t.task, lease.priority);
    let hb = tokio::spawn(heartbeat(
        st.clone(),
        (fence, t.task),
        attended,
        pct,
        beat,
        engine,
    ));
    let inner = st.clone();
    let ran = tokio::spawn(crate::tasks::within(t.task, async move {
        run::execute(&inner, &lease, step).await
    }))
    .await;
    drop(own);
    hb.abort();
    let ran = ran.unwrap_or_else(|e| Err(Failure::from(format!("the run stopped: {e}")).into()));
    // A request that joined the chain meanwhile raised the row: its next steps follow.
    let priority = current_priority(st, t.id).await.unwrap_or(t.priority);
    match ran {
        Ok(r) if r.committed => {
            if step == Step::Separate
                && t.priority < jobs::ATTENDED
                && r.provider.as_deref() == Some("cpu")
                && !settings::flag(&st.db, "karaoke.background_cpu", false).await
            {
                stop_unattended(st).await;
            }
            jobs::advance(st, file, meta, priority, (step, t.id)).await;
        }
        Ok(_) => {}
        Err(e) => {
            let chain = (file, meta, priority);
            jobs::failed(st, fence, chain, step, e.failure, e.rejected).await;
        }
    }
}

/// Rule 17: no more unattended `separate` here; queued ones no remote worker can take are dropped.
async fn stop_unattended(st: &AppState) {
    st.karaoke.stopped.store(true, Ordering::Relaxed);
    tracing::info!("karaoke background separation stopped: the engine ran on the CPU");
    if super::remote::eligible_workers(st).await > 0 {
        return;
    }
    let dropped: Vec<serde_json::Value> = sqlx::query_scalar(
        r#"DELETE FROM tasks WHERE kind = 'separate' AND state = 'queued' AND priority < $1
           RETURNING payload"#,
    )
    .bind(jobs::ATTENDED)
    .fetch_all(&st.db)
    .await
    .unwrap_or_default();
    worker::woke(st);
    for item in dropped.iter().filter_map(|p| p["karaoke"]["item"].as_i64()) {
        jobs::announce(st, item as i32, "none", None, None).await;
    }
}

/// A lease this worker cannot run: failed for good.
async fn drop_lease(st: &AppState, (id, key, attempt): (i64, &str, i32), why: &str) {
    let err = fliks_engine_core::api::JobError {
        class: fliks_engine_core::api::JobErrorClass::Unsupported,
        message: why.to_owned(),
        stderr_tail: None,
    };
    if let Err(e) = queue_store::fail(&st.db, id, key, attempt, &err).await {
        tracing::warn!("karaoke job {id} not failed: {e}");
    }
}

async fn current_priority(st: &AppState, job: i64) -> Option<i32> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT t.priority FROM {FROM} WHERE w."jobId" = $1"#
    )))
    .bind(job)
    .fetch_optional(&st.db)
    .await
    .ok()
    .flatten()
}

/// Renews the lease and reports the progress; a cancel or a lost lease stops the engine job.
async fn heartbeat(
    st: AppState,
    ((id, key, attempt), task): ((i64, &'static str, i32), i64),
    attended: bool,
    pct: Arc<AtomicU64>,
    beat: Arc<Notify>,
    engine: EngineJob,
) {
    let every = Duration::from_secs(u64::from(queue_store::HEARTBEAT_S));
    let mut last = Instant::now();
    let mut lifted = false;
    loop {
        tokio::select! {
            () = tokio::time::sleep(every) => {}
            () = beat.notified() => {}
        }
        tokio::time::sleep(BEAT_MIN.saturating_sub(last.elapsed())).await;
        last = Instant::now();
        let p = f64::from_bits(pct.load(Ordering::Relaxed)) / 100.0;
        match queue_store::heartbeat(&st.db, id, key, attempt, p, None, None).await {
            Ok(Some(b)) if !b.cancel => {
                queue::beat_events(&st, id, p, queue::BeatInfo::default()).await;
                if !lifted
                    && !attended
                    && current_priority(&st, id)
                        .await
                        .is_some_and(|n| n >= jobs::ATTENDED)
                {
                    lifted = true;
                    st.engine.lift_task(task, JobPriority::High).await;
                }
            }
            Ok(_) => {
                let job = {
                    let mut g = engine.lock_clean();
                    g.0 = true;
                    g.1.clone()
                };
                if let Some(job) = job
                    && let Err(e) = st.engine.cancel_job(&job).await
                {
                    tracing::warn!("karaoke engine job {job} not cancelled: {e}");
                }
                return;
            }
            Err(e) => tracing::warn!("karaoke job {id} heartbeat failed: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::testkit::{FEATURES, Fake, hello_body, ok};
    use serde_json::json;

    #[sqlx::test(migrations = false)]
    async fn the_heartbeat_lifts_the_task_row_not_the_worker_wire_id(pool: sqlx::PgPool) {
        crate::db::migrate(&pool).await.unwrap();
        sqlx::raw_sql(
            r#"INSERT INTO libraries (id, name) VALUES (1, 'L');
               INSERT INTO library_folders (id, "libraryId", path) VALUES (1, 1, '/m');
               INSERT INTO media (id, title, type) VALUES (1, 'M', 'album');
               INSERT INTO media_files ("mediaId", "folderId", "relativePath", size, quality)
               VALUES (1, 1, 'a.flac', 1, 'FLAC');
               SELECT setval(pg_get_serial_sequence('worker_jobs', 'jobId'), 5000)"#,
        )
        .execute(&pool)
        .await
        .unwrap();
        let fake = Fake::start().await;
        fake.hello(Some(hello_body(&FEATURES, "x")));
        fake.script("POST", "/v1/jobs/j1/priority", vec![ok(json!({}))]);
        let env = [
            ("FLIKS_ENGINE_URL", fake.url.clone()),
            ("FLIKS_ENGINE_TOKEN", "tok".into()),
        ];
        let cfg = crate::config::Config::from_lookup(|k| {
            env.iter().find(|(n, _)| *n == k).map(|(_, v)| v.clone())
        });
        let st = AppState::new(pool.clone(), cfg, "0123456789abcdef0123456789abcdef");
        st.engine.start_with(Some(pool.clone()), 4849).await;
        let file: i32 = sqlx::query_scalar("SELECT id FROM media_files LIMIT 1")
            .fetch_one(&pool)
            .await
            .unwrap();
        let mut job = crate::tasks::exec::worker::NewWorkerJob::new("align", json!({}), "h");
        job.media_file_id = Some(file);
        job.priority = jobs::BACKGROUND;
        let mut tx = pool.begin().await.unwrap();
        crate::tasks::exec::worker::enqueue_in(&mut tx, &job)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let want = queue_store::KaraokeWant {
            key: KEY,
            slots: 2,
            attended: jobs::ATTENDED,
            separate_unattended: true,
            open: true,
        };
        let t = queue_store::take_karaoke(&pool, &want)
            .await
            .unwrap()
            .unwrap();
        assert_ne!(t.id, t.task);
        let _own = st.engine.own(t.task, JobPriority::Low);
        st.engine.track_job(t.task, "j1").await;
        sqlx::query("UPDATE tasks SET priority = $2 WHERE id = $1")
            .bind(t.task)
            .bind(jobs::ATTENDED)
            .execute(&pool)
            .await
            .unwrap();
        let beat = Arc::new(Notify::new());
        beat.notify_one();
        let hb = tokio::spawn(heartbeat(
            st.clone(),
            ((t.id, KEY, t.attempt), t.task),
            false,
            Arc::new(AtomicU64::new(0)),
            beat,
            Arc::new(Mutex::new((false, None))),
        ));
        let seen = async {
            while fake.seen("POST", "/v1/jobs/j1/priority").is_empty() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(10), seen)
            .await
            .unwrap();
        hb.abort();
        assert_eq!(
            fake.seen("POST", "/v1/jobs/j1/priority")[0].body["priority"],
            "high"
        );
    }
}
