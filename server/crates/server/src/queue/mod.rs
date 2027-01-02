//! The durable job queue (`library-optimize-workers.md`): workers
//! lease `jobs` rows over `/engine/workers/*` and `/engine/jobs/*`. Not `jobs/`, the cron scheduler.
pub(crate) mod api;
mod auth;
mod auto;
mod cleanup;
pub mod commit;
pub(crate) mod control;
pub(crate) mod enqueue;
mod estimate;
pub(crate) mod legacy;
pub(crate) mod node;
pub mod ocr;
pub(crate) mod offload;
pub mod priority;
pub mod recover;
pub(crate) mod remote;
pub(crate) mod routes;
pub mod settings;
pub(crate) mod store;
mod swap;
pub(crate) mod tokens;
mod trash;
pub(crate) mod watch;
mod words;

use crate::{
    optimize::codec::{Capabilities, Target},
    state::AppState,
    sync::MutexExt,
};
use fliks_engine_core::api::{PauseReason, WorkerDevice};
use std::{
    collections::{HashMap, HashSet},
    sync::Mutex,
    time::{Duration, Instant},
};
use tokio::sync::Notify;

pub use api::router;
pub use auth::{Principal, WorkerAuth};
pub use enqueue::{Outcome, queue_new};
pub use estimate::{PerLevelOpt, speeds};
pub use remote::grant_answer;
pub use routes::worker_router;
pub use store::boot;

/// A worker instance that said hello; lost at a server restart, the next lease asks it to say hello again.
#[derive(Clone)]
pub struct Worker {
    pub principal: Principal,
    pub engine_version: String,
    pub devices: Vec<WorkerDevice>,
    /// The engine's `hello.features`; empty from an older worker.
    pub features: Vec<String>,
}

#[derive(Default)]
pub struct Shared {
    /// Woken when a job is queued or comes back, so a long-poll answers at once.
    pub wake: Notify,
    workers: Mutex<HashMap<String, Worker>>,
    /// Last request of each instance; an instance silent for `LIVE` is not counted.
    seen: Mutex<HashMap<String, Instant>>,
    /// Woken after a backup restore, so `committing` jobs are reviewed at once.
    pub recover: Notify,
    downloads: Mutex<HashMap<i32, Instant>>,
    grants: Mutex<HashMap<String, remote::Grant>>,
    /// Slots by `(job, attempt, stem name)`; `""` is the output of an optimize job.
    uploads: Mutex<HashMap<(i64, i32, String), remote::Slot>>,
    /// Instances that failed a `Separate` with the `model` class, until their next hello.
    karaoke_blocked: Mutex<HashSet<String>>,
    /// Remote instances that could not open a file, leased nothing until their next hello or a token change.
    blocked: Mutex<HashSet<String>>,
    /// Instances that failed an analysis job, and when: offered none for `ANALYSIS_REST`.
    analysis_resting: Mutex<HashMap<String, Instant>>,
    /// Held while a free worker slot is looked for and its job queued.
    pub offload_turn: tokio::sync::Mutex<()>,
    /// Why a device with room by its own limit took no lease, by `(instance, device)`, and since when.
    not_ready: Mutex<HashMap<(String, String), NotReady>>,
    /// Woken when the optimize settings are saved, so the workers' settings long-polls answer.
    pub settings_changed: Notify,
    /// How long the settings long-poll holds an unchanged answer.
    pub settings_poll: PollWait,
    /// The instance each token belongs to, and the older ones it replaced, by their last refused hello.
    owners: Mutex<HashMap<i32, String>>,
    replaced: Mutex<HashMap<String, Instant>>,
    /// Files whose OCR just ended; their queueing runs in the queue's own task.
    ocr_ended: Mutex<Vec<i32>>,
    ocr_wake: Notify,
}

/// A long-poll's duration in milliseconds, `LONG_POLL_S` unless a test shortens it.
pub struct PollWait(std::sync::atomic::AtomicU64);

impl Default for PollWait {
    fn default() -> Self {
        Self((u64::from(store::LONG_POLL_S) * 1000).into())
    }
}

impl PollWait {
    pub fn get(&self) -> Duration {
        Duration::from_millis(self.0.load(std::sync::atomic::Ordering::Relaxed))
    }

    #[cfg(test)]
    pub fn set(&self, d: Duration) {
        self.0
            .store(d.as_millis() as u64, std::sync::atomic::Ordering::Relaxed);
    }
}

/// A device's last `notReady` report: its reason, when it started and when it was last repeated.
#[derive(Clone, Copy)]
pub struct NotReady {
    pub reason: PauseReason,
    pub since: chrono::DateTime<chrono::Utc>,
    pub at: Instant,
}

pub enum Claim {
    Kept,
    /// The previous instance of the token, forgotten.
    Replaced(String),
    Refused,
}

/// A `notReady` report is repeated every heartbeat: older than two of them, it no longer holds.
fn not_ready_fresh() -> Duration {
    Duration::from_secs(u64::from(2 * store::HEARTBEAT_S))
}

/// A `download` resolve younger than this may be a client still reading the file.
const DOWNLOAD_HOLD: Duration = Duration::from_secs(600);

const ANALYSIS_REST: Duration = Duration::from_secs(600);

/// An instance that has not said hello, leased or beaten for this long is offline.
pub const LIVE: Duration = Duration::from_secs(180);

impl Shared {
    /// The registered instance; the call counts as a sign of life.
    pub fn worker(&self, key: &str) -> Option<Worker> {
        let w = self.workers.lock_clean().get(key).cloned()?;
        self.seen
            .lock_clean()
            .insert(key.to_owned(), Instant::now());
        Some(w)
    }

    /// A request of the instance that is not a hello or a lease: still a sign of life.
    pub fn touch(&self, key: &str) {
        self.seen
            .lock_clean()
            .insert(key.to_owned(), Instant::now());
    }

    pub fn set_not_ready(&self, key: &str, device: &str, reason: PauseReason) {
        let mut g = self.not_ready.lock_clean();
        let id = (key.to_owned(), device.to_owned());
        let since = g
            .get(&id)
            .filter(|n| n.reason == reason && n.at.elapsed() < not_ready_fresh())
            .map_or_else(chrono::Utc::now, |n| n.since);
        g.insert(
            id,
            NotReady {
                reason,
                since,
                at: Instant::now(),
            },
        );
    }

    pub fn clear_not_ready(&self, key: &str, device: &str) {
        self.not_ready
            .lock_clean()
            .remove(&(key.to_owned(), device.to_owned()));
    }

    /// The reports of the instance's devices; those not repeated within the window are dropped.
    pub fn not_ready(&self, key: &str) -> HashMap<String, NotReady> {
        let mut g = self.not_ready.lock_clean();
        g.retain(|_, n| n.at.elapsed() < not_ready_fresh());
        g.iter()
            .filter(|((k, _), _)| k == key)
            .map(|((_, d), n)| (d.clone(), *n))
            .collect()
    }

    pub fn register(&self, key: String, w: Worker) {
        self.not_ready.lock_clean().retain(|(k, _), _| *k != key);
        self.karaoke_blocked.lock_clean().remove(&key);
        self.analysis_resting.lock_clean().remove(&key);
        self.blocked.lock_clean().remove(&key);
        self.seen.lock_clean().insert(key.clone(), Instant::now());
        self.workers.lock_clean().insert(key, w);
    }

    /// Makes `key` the token's instance, unless a newer instance already replaced it.
    pub fn claim(&self, id: i32, key: &str) -> Claim {
        let now = Instant::now();
        let mut replaced = self.replaced.lock_clean();
        replaced.retain(|_, at| now.duration_since(*at) < LIVE);
        if let Some(at) = replaced.get_mut(key) {
            *at = now;
            return Claim::Refused;
        }
        let old = self.owners.lock_clean().insert(id, key.to_owned());
        let Some(old) = old.filter(|o| o != key) else {
            return Claim::Kept;
        };
        replaced.insert(old.clone(), now);
        drop(replaced);
        self.workers.lock_clean().remove(&old);
        self.seen.lock_clean().remove(&old);
        self.blocked.lock_clean().remove(&old);
        self.karaoke_blocked.lock_clean().remove(&old);
        Claim::Replaced(old)
    }

    /// Forgets the other local instances: the engine beside the server is one, a restart makes a new
    /// instance and the old one's leases go back at once.
    pub fn replace_locals(&self, key: &str) -> Vec<String> {
        let mut workers = self.workers.lock_clean();
        let old: Vec<String> = workers
            .iter()
            .filter(|(k, w)| w.principal == Principal::Local && *k != key)
            .map(|(k, _)| k.clone())
            .collect();
        for k in &old {
            workers.remove(k);
            self.seen.lock_clean().remove(k);
            self.blocked.lock_clean().remove(k);
            self.karaoke_blocked.lock_clean().remove(k);
        }
        old
    }

    pub fn block(&self, key: &str) {
        self.blocked.lock_clean().insert(key.to_owned());
    }

    pub fn blocked(&self, key: &str) -> bool {
        self.blocked.lock_clean().contains(key)
    }

    pub fn unblock_token(&self, id: i32) {
        let prefix = Principal::Token(id).owner_key("");
        self.blocked
            .lock_clean()
            .retain(|k| !k.starts_with(&prefix));
    }

    /// Forgets the instances of a token: their next lease answers `unknown worker` and they say hello again.
    pub fn drop_token(&self, id: i32) {
        let prefix = Principal::Token(id).owner_key("");
        self.workers
            .lock_clean()
            .retain(|k, _| !k.starts_with(&prefix));
        self.seen
            .lock_clean()
            .retain(|k, _| !k.starts_with(&prefix));
        self.not_ready
            .lock_clean()
            .retain(|(k, _), _| !k.starts_with(&prefix));
        self.unblock_token(id);
    }

    pub fn block_karaoke(&self, key: &str) {
        self.karaoke_blocked.lock_clean().insert(key.to_owned());
    }

    pub fn karaoke_blocked(&self, key: &str) -> bool {
        self.karaoke_blocked.lock_clean().contains(key)
    }

    pub fn rest_analysis(&self, key: &str) {
        let mut g = self.analysis_resting.lock_clean();
        g.retain(|_, at| at.elapsed() < ANALYSIS_REST);
        g.insert(key.to_owned(), Instant::now());
    }

    pub fn analysis_resting(&self, key: &str) -> bool {
        self.analysis_resting
            .lock_clean()
            .get(key)
            .is_some_and(|at| at.elapsed() < ANALYSIS_REST)
    }

    /// The local instances seen recently: the main engine's own devices.
    fn live_local(&self) -> Vec<Worker> {
        let seen = self.seen.lock_clean();
        self.workers
            .lock_clean()
            .iter()
            .filter(|(k, w)| {
                w.principal == Principal::Local && seen.get(*k).is_some_and(|t| t.elapsed() < LIVE)
            })
            .map(|(_, w)| w.clone())
            .collect()
    }

    pub fn note_ocr_ended(&self, file: i32) {
        self.ocr_ended.lock_clean().push(file);
        self.ocr_wake.notify_one();
    }

    pub fn note_download(&self, file: i32) {
        let mut g = self.downloads.lock_clean();
        g.retain(|_, t| t.elapsed() < DOWNLOAD_HOLD);
        g.insert(file, Instant::now());
    }

    pub fn recent_download(&self, file: i32) -> bool {
        self.downloads
            .lock_clean()
            .get(&file)
            .is_some_and(|t| t.elapsed() < DOWNLOAD_HOLD)
    }

    /// What the registered workers can encode; the main engine decodes AV1 in hardware when a local worker device does.
    pub fn capabilities(&self) -> Capabilities {
        let g = self.live_local();
        let mut encodable = Vec::new();
        for t in [Target::Hevc, Target::Av1] {
            let any = g.iter().any(|w| {
                w.devices.iter().any(|d| {
                    routes::codecs_of(&d.encoders)
                        .iter()
                        .any(|c| c == t.as_str())
                })
            });
            if any {
                encodable.push(t);
            }
        }
        let hw = [
            "cuvid",
            "nvdec",
            "qsv",
            "vaapi",
            "d3d11va",
            "amf",
            "videotoolbox",
        ];
        let main_decodes_av1_hw = g.iter().any(|w| {
            w.devices.iter().any(|d| {
                d.decoders.iter().any(|n| {
                    let n = n.to_lowercase();
                    n.contains("av1") && hw.iter().any(|h| n.contains(h))
                })
            })
        });
        Capabilities {
            encodable,
            main_decodes_av1_hw,
        }
    }

    /// The latest instance of each scope, live or not, for the workers page; a restarted engine is
    /// one scope's newer instance, not another worker.
    pub fn known(&self) -> Vec<(String, Worker, Duration)> {
        let g = self.workers.lock_clean();
        let seen = self.seen.lock_clean();
        let mut latest: HashMap<String, (String, Worker, Duration)> = HashMap::new();
        for (k, w) in g.iter() {
            let silent = seen.get(k).map_or(LIVE, Instant::elapsed);
            let scope = w.principal.scope();
            if latest.get(&scope).is_none_or(|(_, _, s)| silent < *s) {
                latest.insert(scope, (k.clone(), w.clone(), silent));
            }
        }
        let mut v: Vec<_> = latest.into_values().collect();
        v.sort_by(|a, b| a.0.cmp(&b.0));
        v
    }

    /// The live instances with the time since their last sign of life; a restarted engine is a new instance.
    pub fn workers(&self) -> Vec<(String, Worker, Duration)> {
        let g = self.workers.lock_clean();
        let seen = self.seen.lock_clean();
        let mut v: Vec<_> = g
            .iter()
            .filter_map(|(k, w)| {
                let silent = seen.get(k).map_or(LIVE, Instant::elapsed);
                (silent < LIVE).then(|| (k.clone(), w.clone(), silent))
            })
            .collect();
        v.sort_by(|a, b| a.0.cmp(&b.0));
        v
    }
}

/// The optimizer's events go to the users who manage libraries, not to every connection.
pub(crate) async fn emit_managers(st: &AppState, ev: crate::events::SseEvent) {
    let ids = sqlx::query_scalar::<_, i32>(
        r#"SELECT u.id FROM users u LEFT JOIN roles r ON r.id = u."roleId"
           WHERE u.enabled AND (u."isAdmin" OR r.permissions ? 'manage:all'
             OR r.permissions ? 'settings.access')"#,
    )
    .fetch_all(&st.db)
    .await
    .unwrap_or_default();
    if !ids.is_empty() {
        st.hub.emit_to_users(&ids, ev);
    }
}

/// What a heartbeat says besides the progress.
#[derive(Default)]
pub(crate) struct BeatInfo {
    pub pause_reason: Option<String>,
    pub runs_on: Option<String>,
    pub stage: Option<String>,
    /// Fraction of the output uploaded while `stage` is `upload`.
    pub uploaded: Option<f64>,
}

/// A leased job's heartbeat, from a worker or the server's karaoke worker: the tracking page and a
/// karaoke step's viewers see its progress.
pub(crate) async fn beat_events(st: &AppState, id: i64, progress: f64, info: BeatInfo) {
    emit_managers(
        st,
        crate::events::SseEvent::OptimizeJobProgress {
            job_id: id,
            progress: progress.into(),
            paused: info.pause_reason.is_some(),
            pause_reason: info.pause_reason,
            runs_on: info.runs_on,
            stage: info.stage,
            uploaded: info.uploaded.map(Into::into),
        },
    )
    .await;
    crate::karaoke::jobs::on_beat(st, id, progress).await;
}

/// Recovery of `committing` jobs at boot, the lease sweep, the commits, the cleanup and the trash purge.
pub fn spawn(st: &AppState) {
    watch::spawn(st);
    node::spawn(st);
    let st2 = st.clone();
    let st = st.clone();
    tokio::spawn(async move {
        recover::recover(&st, 0.0).await;
        let mut tick = tokio::time::interval(Duration::from_secs(15));
        let mut n: u32 = 0;
        loop {
            tokio::select! {
                _ = tick.tick() => {}
                () = st.queue.recover.notified() => recover::recover(&st, 0.0).await,
            }
            match store::expire(&st.db).await {
                Ok(0) => {}
                Ok(_) => st.queue.wake.notify_waiters(),
                Err(e) => tracing::warn!("job lease sweep failed: {e}"),
            }
            remote::sweep(&st).await;
            commit::run(&st).await;
            cleanup::staged(&st.db).await;
            n = n.wrapping_add(1);
            if n.is_multiple_of(4) {
                recover::recover(&st, 120.0).await;
            }
            if n.is_multiple_of(240) {
                trash::purge(&st.db).await;
            }
        }
    });
    let st3 = st2.clone();
    tokio::spawn(async move {
        loop {
            st3.queue.ocr_wake.notified().await;
            let files = std::mem::take(&mut *st3.queue.ocr_ended.lock_clean());
            for f in files {
                enqueue::after_ocr(&st3, f).await;
            }
        }
    });
    let st = st2;
    tokio::spawn(async move {
        let mut hour = tokio::time::interval(Duration::from_secs(3600));
        loop {
            hour.tick().await;
            auto::hourly(&st).await;
        }
    });
}

#[cfg(test)]
mod auto_tests;
#[cfg(test)]
mod commit_tests;
#[cfg(test)]
mod remote_tests;
#[cfg(test)]
mod tests;
