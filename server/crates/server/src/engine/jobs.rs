//! Background-job waiters (`engine-glue.md` section E): `run_job` resolves on `BgJobDone`.
use super::{Engine, EngineError};
use crate::sync::MutexExt;
use fliks_engine_core::api::{
    BgJobState, JobDevice, JobPriority, JobRequest, JobResult, PauseReason,
};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};
use tokio::{sync::oneshot, task::JoinSet};

/// What the engine reports of a job: its percent (0 to 100), its state and the device of its run.
#[derive(Debug, Clone, Copy)]
pub struct JobProgress {
    pub pct: f64,
    pub state: BgJobState,
    pub device: Option<JobDevice>,
    /// Present exactly when `state` is `Paused`.
    pub pause_reason: Option<PauseReason>,
}

/// Called at most about once a second, and at once when the state or the device changes.
pub type Progress = Arc<dyn Fn(JobProgress) + Send + Sync>;

struct JobEnd {
    state: BgJobState,
    result: Option<JobResult>,
    error: Option<String>,
}

static NEXT_WAITER: AtomicU64 = AtomicU64::new(0);

struct Waiter {
    token: u64,
    done: oneshot::Sender<Result<JobEnd, EngineError>>,
    progress: Option<Progress>,
}

/// Waiters by job id; several may share one (an identical request answers the same id).
#[derive(Default)]
pub(super) struct Waiters(Mutex<HashMap<String, Vec<Waiter>>>);

impl Waiters {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Vec<Waiter>>> {
        self.0.lock_clean()
    }

    /// Ids someone still waits for.
    pub(super) fn pending(&self) -> Vec<String> {
        self.lock().keys().cloned().collect()
    }

    /// Removes one waiter; true when it was the last of its job.
    fn leave(&self, id: &str, token: u64) -> bool {
        let mut jobs = self.lock();
        let Some(list) = jobs.get_mut(id) else {
            return false;
        };
        list.retain(|w| w.token != token);
        let empty = list.is_empty();
        if empty {
            jobs.remove(id);
        }
        empty
    }
}

/// What a run of a task owns on the engine: its jobs in flight, the engine priority it stands at and
/// the one it was lifted to meanwhile.
struct Owner {
    generation: u64,
    at: JobPriority,
    jobs: HashSet<String>,
    lifted: Option<JobPriority>,
}

/// The in-flight engine jobs of each running task (or leased step), by task id: what a lift raises.
#[derive(Default)]
pub(super) struct Owners {
    runs: Mutex<HashMap<i64, Owner>>,
    generation: AtomicU64,
}

impl Owners {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<i64, Owner>> {
        self.runs.lock_clean()
    }

    fn lifted(&self, task: i64) -> Option<JobPriority> {
        self.lock().get(&task).and_then(|o| o.lifted)
    }

    fn forget_job(&self, id: &str) {
        self.lock().values_mut().for_each(|o| {
            o.jobs.remove(id);
        });
    }
}

/// Ends the ownership of one run's engine jobs when dropped; a newer run of the task keeps its own.
#[must_use = "the ownership ends when the guard drops"]
pub struct OwnerGuard {
    engine: Engine,
    task: i64,
    generation: u64,
}

impl Drop for OwnerGuard {
    fn drop(&mut self) {
        let mut owners = self.engine.inner.owners.lock();
        if owners
            .get(&self.task)
            .is_some_and(|o| o.generation == self.generation)
        {
            owners.remove(&self.task);
        }
    }
}

/// A waiter that gives up (its future is dropped) leaves the job; the last one to leave cancels it (D6).
struct Leaving {
    engine: Engine,
    id: String,
    token: u64,
    armed: bool,
}

impl Drop for Leaving {
    fn drop(&mut self) {
        if self.armed && self.engine.inner.jobs.leave(&self.id, self.token) {
            let (engine, id) = (self.engine.clone(), self.id.clone());
            tokio::spawn(async move {
                if let Err(e) = engine.cancel_job(&id).await {
                    tracing::warn!("engine job {id} not cancelled: {e}");
                }
            });
        }
    }
}

/// Kinds a worker leases from the host's queue.
const LEASED: [&str; 2] = ["Optimize", "Verify"];

fn state_name(s: BgJobState) -> &'static str {
    match s {
        BgJobState::Queued => "queued",
        BgJobState::Running => "running",
        BgJobState::Paused => "paused",
        BgJobState::Done => "done",
        BgJobState::Failed => "failed",
        BgJobState::Cancelled => "cancelled",
    }
}

impl Engine {
    /// Submits and resolves with the result on `BgJobDone`; a job that fails or is cancelled is
    /// `EngineError::Job`. No timeout; an events reconnect re-checks it (`resync_jobs`).
    pub async fn run_job(
        &self,
        req: &JobRequest,
        on_progress: Option<Progress>,
    ) -> Result<JobResult, EngineError> {
        let id = self.submit_job(req).await?;
        self.wait_job(id, req, on_progress).await
    }

    /// Waits for a job already submitted (`submit_job`), for callers that need its id to cancel it.
    pub async fn wait_job(
        &self,
        id: String,
        req: &JobRequest,
        on_progress: Option<Progress>,
    ) -> Result<JobResult, EngineError> {
        let (done, ended) = oneshot::channel();
        let token = NEXT_WAITER.fetch_add(1, Ordering::Relaxed);
        self.inner
            .jobs
            .lock()
            .entry(id.clone())
            .or_default()
            .push(Waiter {
                token,
                done,
                progress: on_progress,
            });
        let mut leaving = Leaving {
            engine: self.clone(),
            id: id.clone(),
            token,
            armed: true,
        };
        // It may have ended between the POST and the registration above.
        let engine = self.clone();
        tokio::spawn(async move { engine.check_job(&id).await });
        let end = ended
            .await
            .map_err(|_| EngineError::Other("engine job waiter dropped".into()));
        leaving.armed = false;
        let end = end??;
        match (end.state, end.result) {
            (BgJobState::Done, Some(result)) => Ok(result),
            (state, _) => Err(EngineError::Job {
                state: state_name(state).to_owned(),
                what: end.error.unwrap_or_else(|| req.kind.name().to_owned()),
            }),
        }
    }

    /// Starts owning engine jobs for a run of `task` at the engine priority of its band; the guard
    /// ends it (a panic included).
    #[must_use = "the ownership ends when the guard drops"]
    pub fn own(&self, task: i64, at: JobPriority) -> OwnerGuard {
        let generation = self.inner.owners.generation.fetch_add(1, Ordering::Relaxed);
        self.inner.owners.lock().insert(
            task,
            Owner {
                generation,
                at,
                jobs: HashSet::new(),
                lifted: None,
            },
        );
        OwnerGuard {
            engine: self.clone(),
            task,
            generation,
        }
    }

    /// The job at the priority its task was lifted to, when that is more urgent than its own.
    pub(super) fn at_task_priority<'a>(
        &self,
        task: Option<i64>,
        req: &'a JobRequest,
    ) -> Cow<'a, JobRequest> {
        match task.and_then(|t| self.inner.owners.lifted(t)) {
            Some(p) if p < req.priority.unwrap_or_default() => {
                let mut lifted = req.clone();
                lifted.priority = Some(p);
                Cow::Owned(lifted)
            }
            _ => Cow::Borrowed(req),
        }
    }

    /// Records `job` as in flight for an owned `task`; the priority it was lifted to, if any.
    fn record(&self, task: i64, job: &str) -> Option<JobPriority> {
        let mut owners = self.inner.owners.lock();
        let o = owners.get_mut(&task)?;
        o.jobs.insert(job.to_owned());
        o.lifted
    }

    /// Tracks a job for `task`; a lifted task has it raised at once.
    pub(crate) async fn track_job(&self, task: i64, job: &str) {
        if let Some(p) = self.record(task, job) {
            self.raise_logged(job, p).await;
        }
    }

    /// Tracks a job just submitted at `req`'s priority: raised only when a lift landed after.
    pub(super) async fn track_submitted(&self, task: i64, job: &str, req: &JobRequest) {
        if let Some(p) = self.record(task, job)
            && p < req.priority.unwrap_or_default()
        {
            self.raise_logged(job, p).await;
        }
    }

    /// Raises an owned task's jobs in flight and its later submits to `priority`; raise only, an
    /// unowned task is left alone.
    pub async fn lift_task(&self, task: i64, priority: JobPriority) {
        let jobs: Vec<String> = {
            let mut owners = self.inner.owners.lock();
            let Some(o) = owners.get_mut(&task) else {
                return;
            };
            if priority >= o.at {
                return;
            }
            o.at = priority;
            o.lifted = Some(priority);
            o.jobs.iter().cloned().collect()
        };
        for job in jobs {
            self.raise_logged(&job, priority).await;
        }
    }

    async fn raise_logged(&self, job: &str, priority: JobPriority) {
        if let Err(e) = self.raise_job(job, priority).await {
            tracing::warn!("engine job {job} not raised: {e}");
        }
    }

    pub(super) fn job_progress(&self, id: &str, p: JobProgress) {
        let callbacks: Vec<Progress> = self
            .inner
            .jobs
            .lock()
            .get(id)
            .into_iter()
            .flatten()
            .filter_map(|w| w.progress.clone())
            .collect();
        callbacks.iter().for_each(|f| f(p));
    }

    pub(super) fn job_ended(
        &self,
        id: &str,
        state: BgJobState,
        result: Option<JobResult>,
        error: Option<String>,
    ) {
        self.inner.owners.forget_job(id);
        let waiters = self.inner.jobs.lock().remove(id).unwrap_or_default();
        for w in waiters {
            let _ = w.done.send(Ok(JobEnd {
                state,
                result: result.clone(),
                error: error.clone(),
            }));
        }
    }

    /// On adoption: cancels the open jobs a previous host left behind. Its results have no reader and
    /// its work is requeued from the host's markers. Leased kinds belong to the worker protocol.
    pub(super) async fn cancel_orphans(&self) {
        let jobs = match self.list_jobs().await {
            Ok(jobs) => jobs,
            Err(e) => return tracing::warn!("engine jobs not listed on adoption: {e}"),
        };
        let mut owned = self.inner.jobs.pending();
        owned.extend(self.task_job_ids().await);
        for j in jobs {
            if j.state.ended()
                || j.created_ms >= self.inner.boot_ms
                || LEASED.contains(&j.kind.as_str())
                || owned.contains(&j.job_id)
            {
                continue;
            }
            tracing::info!("Cancelling orphan engine job {} ({})", j.job_id, j.kind);
            if let Err(e) = self.cancel_job(&j.job_id).await {
                tracing::warn!("orphan engine job {} not cancelled: {e}", j.job_id);
            }
        }
    }

    /// The jobs the task table still tracks: a restarted host reattaches to them (D12).
    async fn task_job_ids(&self) -> Vec<String> {
        let Some(Some(db)) = self.inner.db.get() else {
            return vec![];
        };
        sqlx::query_scalar(
            r#"SELECT "engineJobId" FROM tasks WHERE "engineJobId" IS NOT NULL AND state = 'running'"#,
        )
        .fetch_all(db)
        .await
        .unwrap_or_else(|e| {
            tracing::warn!("task engine jobs not listed on adoption: {e}");
            vec![]
        })
    }

    /// After an events (re)connect: a `BgJobDone` may have been missed while disconnected.
    pub(super) async fn resync_jobs(&self) {
        let mut checks = JoinSet::new();
        for id in self.inner.jobs.pending() {
            let engine = self.clone();
            checks.spawn(async move { engine.check_job(&id).await });
        }
        while checks.join_next().await.is_some() {}
    }

    /// 404 rejects every waiter of the job; an ended state settles them; anything else (a thrown
    /// error included) leaves them for the next resync.
    pub(super) async fn check_job(&self, id: &str) {
        match self.get_job(id).await {
            Ok(None) => {
                self.inner.owners.forget_job(id);
                let lost = self.inner.jobs.lock().remove(id).unwrap_or_default();
                for w in lost {
                    let _ = w
                        .done
                        .send(Err(EngineError::Other(format!("engine lost job {id}"))));
                }
            }
            Ok(Some(s)) if s.state.ended() => self.job_ended(id, s.state, s.result, s.error),
            _ => {}
        }
    }
}
