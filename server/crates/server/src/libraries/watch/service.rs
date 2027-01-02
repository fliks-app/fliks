//! The watcher service: one task per watched library folder, from its walk to the `WatchSync` it enqueues.
use super::{
    body::{self, Payload},
    fstype::{self, Detector, Mode},
    notify::{self, Dirty},
    snapshot::{self, Snapshot, nfc},
    store::{self, Lib},
    track::{Burst, Config, Tracker, Unavailable, Verdict},
};
use crate::{
    events::Subject,
    libraries::Folder,
    state::AppState,
    sync::MutexExt,
    tasks::{self, NewTask, Origin, OriginKind, Outcome, TaskState},
};
use fliks_domain::media::kind::MediaKind;
use serde::Serialize;
use serde_json::json;
use std::{
    collections::{BTreeSet, HashMap},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{
    sync::{Notify, mpsc},
    task::JoinHandle,
};
use tokio_util::sync::CancellationToken;

/// A notification-mode folder is walked in full at least this often.
const SAFETY_WALK: Duration = Duration::from_secs(6 * 3600);
/// A walk that outlasts this shows the share as unavailable until it ends.
const WALK_TIMEOUT: Duration = Duration::from_secs(30);
/// Events of one burst of writes make one walk.
// ponytail: an event re-walks the whole folder (floored at 10x the last walk); a dirty-directory re-stat
// replaces it if the device pass finds a walk too slow.
const DEBOUNCE: Duration = Duration::from_secs(2);
/// A burst the queue did not take is offered again this soon.
const REOFFER: Duration = Duration::from_secs(5);
/// The walk of a slow share is spaced by this many times its duration.
const WALK_FLOOR: u32 = 10;
const WALK_GAP_MAX: Duration = Duration::from_secs(3600);

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Removal {
    pub media_id: i32,
    pub title: String,
}

#[derive(Clone, Serialize)]
pub struct Attention {
    pub removals: Vec<Removal>,
}

/// What `GET /api/libraries/{id}/watch` says of one folder.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub detector: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    /// A closed code; a platform's own text is in `detail`.
    pub reason: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    pub pending: usize,
    /// `None` until a walk ended.
    pub last_walk_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attention: Option<Attention>,
}

impl Status {
    pub(super) fn starting() -> Self {
        Self {
            detector: "unavailable",
            reason: Some("starting"),
            detail: None,
            pending: 0,
            last_walk_ms: None,
            attention: None,
        }
    }
}

struct Running {
    library: i32,
    sig: String,
    cancel: CancellationToken,
    confirm: Arc<Notify>,
    status: Arc<Mutex<Status>>,
    handle: JoinHandle<()>,
}

/// A library whose watchers are stopped while its rows change; they start again, from the rows as they are
/// then, when this is dropped, whatever the change did.
pub struct Paused {
    service: Arc<Service>,
    st: AppState,
    library: i32,
}

impl Drop for Paused {
    fn drop(&mut self) {
        self.service.refresh(&self.st, self.library);
    }
}

/// The watchers by library folder id (`AppState::watch`).
#[derive(Default)]
pub struct Service {
    running: Mutex<HashMap<i32, Running>>,
    /// Serialises the starts and stops, so two changes of one library never start a folder twice.
    sync: tokio::sync::Mutex<()>,
    /// Where the end of each watched folder's tasks is delivered: the kinds' `on_end` hook, one mechanism.
    ends: Mutex<HashMap<i32, mpsc::UnboundedSender<Heard>>>,
    /// Tests shorten every delay by this factor; the settings' minimums are too long for a test.
    #[cfg(test)]
    pub speedup: std::sync::atomic::AtomicU32,
}

/// What a watched folder's tasks tell its watcher.
pub enum Heard {
    Ended(Box<tasks::Ended>),
    /// Files a root held back with the unfinished `with` of their title: `(rel, size, mtime)`.
    Held(Vec<(String, u64, i64)>, Vec<String>),
}

/// The root's body tells the watcher at once which files it held, not when its whole tree ends.
pub fn held(st: &AppState, folder: i32, files: Vec<(String, u64, i64)>, with: Vec<String>) {
    let sender = st.watch.ends.lock_clean().get(&folder).cloned();
    if let Some(tx) = sender {
        let _ = tx.send(Heard::Held(files, with));
    }
}

/// The `on_end` hook of the watch kinds: hands the end to the watcher of its folder, whatever the load.
pub fn ended(st: AppState, ended: tasks::Ended) -> futures_util::future::BoxFuture<'static, ()> {
    Box::pin(async move {
        let row = &ended.row;
        let folder = match row.kind.as_str() {
            "LibraryTitle" => row.payload["watch"]["folderId"].as_i64(),
            _ if row.origin_kind == OriginKind::Watch => row.payload["folderId"].as_i64(),
            _ => None,
        };
        let sender = folder
            .and_then(|f| i32::try_from(f).ok())
            .and_then(|f| st.watch.ends.lock_clean().get(&f).cloned());
        if let Some(tx) = sender {
            let _ = tx.send(Heard::Ended(Box::new(ended)));
        }
    })
}

/// Unregisters a watcher's channel when its task returns, whichever way.
struct Listening<'a>(&'a Service, i32);

impl Drop for Listening<'_> {
    fn drop(&mut self) {
        self.0.ends.lock_clean().remove(&self.1);
    }
}

fn signature(lib: &Lib, folder: &Folder) -> String {
    format!(
        "{}|{}|{}|{:?}|{}|{:?}",
        lib.mode, lib.poll_seconds, lib.settle_seconds, lib.user_id, folder.path, lib.types
    )
}

impl Service {
    /// Brings the watchers of a library in line with its row, in the background.
    pub fn refresh(self: &Arc<Self>, st: &AppState, library: i32) {
        if crate::jobs::cron_disabled() {
            return;
        }
        let (me, st) = (self.clone(), st.clone());
        tokio::spawn(async move {
            if let Err(e) = me.sync_library(&st, library).await {
                tracing::warn!("watch of library #{library} not updated: {e}");
            }
        });
    }

    async fn sync_library(self: &Arc<Self>, st: &AppState, library: i32) -> sqlx::Result<()> {
        let _serial = self.sync.lock().await;
        let lib = store::library(st, library).await?.map(Arc::new);
        let wanted: Vec<(Folder, String)> = lib
            .as_ref()
            .filter(|l| l.mode != "off")
            .map(|l| {
                l.folders
                    .iter()
                    .map(|f| (f.clone(), signature(l, f)))
                    .collect()
            })
            .unwrap_or_default();
        let stale: Vec<Running> = {
            let mut running = self.running.lock_clean();
            let drop: Vec<i32> = running
                .iter()
                .filter(|(id, r)| {
                    r.library == library
                        && !wanted.iter().any(|(f, sig)| f.id == **id && *sig == r.sig)
                })
                .map(|(id, _)| *id)
                .collect();
            drop.iter().filter_map(|id| running.remove(id)).collect()
        };
        for r in stale {
            r.cancel.cancel();
            let _ = r.handle.await;
        }
        let Some(lib) = lib else { return Ok(()) };
        for (folder, sig) in wanted {
            if self.running.lock_clean().contains_key(&folder.id) {
                continue;
            }
            let cancel = CancellationToken::new();
            let confirm = Arc::new(Notify::new());
            let status = Arc::new(Mutex::new(Status::starting()));
            let handle = tokio::spawn(run(
                st.clone(),
                lib.clone(),
                folder.clone(),
                cancel.clone(),
                confirm.clone(),
                status.clone(),
            ));
            self.running.lock_clean().insert(
                folder.id,
                Running {
                    library: lib.id,
                    sig,
                    cancel,
                    confirm,
                    status,
                    handle,
                },
            );
        }
        Ok(())
    }

    /// Starts the watcher of every library that has one switched on (boot, after a restore).
    pub async fn start_all(self: &Arc<Self>, st: &AppState) {
        if crate::jobs::cron_disabled() {
            return;
        }
        let ids: Vec<i32> =
            match sqlx::query_scalar(r#"SELECT id FROM libraries WHERE "watchMode" <> 'off'"#)
                .fetch_all(&st.db)
                .await
            {
                Ok(ids) => ids,
                Err(e) => {
                    tracing::warn!("watched libraries not read: {e}");
                    return;
                }
            };
        for id in ids {
            if let Err(e) = self.sync_library(st, id).await {
                tracing::warn!("watch of library #{id} not started: {e}");
            }
        }
    }

    /// Stops every watcher and waits for them (a restore replaces the rows they read).
    pub async fn stop_all(&self) {
        let _serial = self.sync.lock().await;
        let all: Vec<Running> = self.running.lock_clean().drain().map(|(_, r)| r).collect();
        for r in all {
            r.cancel.cancel();
            let _ = r.handle.await;
        }
    }

    /// Stops the watchers of one library and waits for them; `Paused` brings them back.
    pub async fn pause_library(self: &Arc<Self>, st: &AppState, library: i32) -> Paused {
        self.stop_library(library).await;
        Paused {
            service: self.clone(),
            st: st.clone(),
            library,
        }
    }

    async fn stop_library(&self, library: i32) {
        let _serial = self.sync.lock().await;
        let mine: Vec<Running> = {
            let mut running = self.running.lock_clean();
            let ids: Vec<i32> = running
                .iter()
                .filter(|(_, r)| r.library == library)
                .map(|(id, _)| *id)
                .collect();
            ids.iter().filter_map(|id| running.remove(id)).collect()
        };
        for r in mine {
            r.cancel.cancel();
            let _ = r.handle.await;
        }
    }

    fn scaled(&self, d: Duration) -> Duration {
        #[cfg(test)]
        return d / self
            .speedup
            .load(std::sync::atomic::Ordering::Relaxed)
            .max(1);
        #[cfg(not(test))]
        d
    }

    pub fn status(&self, folder: i32) -> Option<Status> {
        let running = self.running.lock_clean();
        let status = running.get(&folder)?.status.lock_clean().clone();
        Some(status)
    }

    /// Releases the mass removal held in every folder of the library; the folders confirmed.
    pub fn confirm(&self, library: i32) -> usize {
        let running = self.running.lock_clean();
        let held: Vec<&Running> = running
            .values()
            .filter(|r| {
                r.library == library
                    && r.status
                        .lock_clean()
                        .attention
                        .as_ref()
                        .is_some_and(|a| !a.removals.is_empty())
            })
            .collect();
        for r in &held {
            r.confirm.notify_one();
        }
        held.len()
    }
}

/// How the folder is noticed now.
struct Detection {
    detector: Detector,
    reason: Option<&'static str>,
    detail: Option<String>,
    /// Whether `(dev, ino)` of this filesystem name a file for good.
    ids: bool,
    mounts: fstype::Mounts,
    watch: Option<notify::Watch>,
    watched: BTreeSet<PathBuf>,
}

/// The filesystem check and the watches, blocking: a hung mount must not stall the runtime.
fn detect(
    mode: Mode,
    root: &Path,
    dirs: &[PathBuf],
    tx: &mpsc::UnboundedSender<notify::Event>,
    mounts: fstype::Mounts,
) -> Detection {
    let choice = fstype::choose(mode, root, dirs);
    let ids =
        snapshot::IDS && fstype::choose(Mode::Auto, root, dirs).detector == Detector::Notifications;
    let mut detector = choice.detector;
    let mut reason = choice.reason.as_ref().map(|_| "unsupported_filesystem");
    let mut detail = choice.reason;
    let mut watch = None;
    if detector == Detector::Notifications {
        match notify::start(root, dirs, tx.clone()) {
            Ok(w) => watch = Some(w),
            Err(e) => {
                detector = Detector::Polling;
                reason = Some("watch_failed");
                detail = Some(e);
            }
        }
    }
    Detection {
        detector,
        reason,
        detail,
        ids,
        mounts,
        watch,
        watched: dirs.iter().cloned().collect(),
    }
}

/// One walk, its mount points and, when they changed, the detector: a single blocking job, so that a hung
/// mount holds one thread and is never asked again until it answers.
struct Walked {
    snap: Snapshot,
    mounts: fstype::Mounts,
    detection: Option<Detection>,
}

fn walk_job(
    root: &Path,
    types: &[MediaKind],
    mode: Mode,
    known: Option<fstype::Mounts>,
    tx: &mpsc::UnboundedSender<notify::Event>,
) -> Walked {
    let snap = snapshot::take(root, types);
    let mounts = fstype::mounts(root, &snap.dirs);
    let detection = (known.as_ref() != Some(&mounts))
        .then(|| detect(mode, root, &snap.dirs, tx, mounts.clone()));
    Walked {
        snap,
        mounts,
        detection,
    }
}

/// Adds a watch on each directory the walk read that has none yet (rule 11: every directory visited).
fn extend(det: &mut Detection, snap: &Snapshot) {
    let Some(w) = det.watch.as_mut() else { return };
    for d in &snap.dirs {
        if det.watched.insert(d.clone())
            && let Err(e) = w.add(d)
        {
            tracing::warn!("watch of \"{}\" not added: {e}", d.display());
        }
    }
}

fn unavailable_reason(u: Unavailable) -> &'static str {
    match u {
        Unavailable::Unreadable => "unreadable",
        Unavailable::EmptyAgainstDb => "empty",
        Unavailable::Timeout => "timeout",
        Unavailable::DanglingLinks => "dangling_links",
        Unavailable::MountLost => "mount_lost",
    }
}

fn status_of(
    det: Option<&Detection>,
    verdict: &Verdict,
    tracker: &Tracker,
    walk: Option<Duration>,
    actor: Option<&'static str>,
    held: Vec<Removal>,
) -> Status {
    let none = Some(Attention { removals: vec![] });
    let (detector, reason, detail, attention) = match (verdict, actor) {
        (_, Some(_)) => ("attention", Some("no_actor"), None, none),
        (Verdict::Unavailable(u), _) => ("unavailable", Some(unavailable_reason(*u)), None, None),
        (Verdict::Attention { .. }, _) => (
            "attention",
            Some("mass_removal"),
            None,
            Some(Attention { removals: held }),
        ),
        (Verdict::Ok, _) => {
            // Titles kept for a lost share do not stop the folder: the status names them.
            let shields = tracker.shielded();
            let note = shields.first().map(|(_, why)| unavailable_reason(*why));
            let names = shields
                .iter()
                .take(3)
                .map(|(d, _)| d.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            (
                if det.is_some_and(|d| d.detector == Detector::Notifications) {
                    "notifications"
                } else {
                    "polling"
                },
                note.or(det.and_then(|d| d.reason)),
                if shields.is_empty() {
                    det.and_then(|d| d.detail.clone())
                } else {
                    Some(names)
                },
                None,
            )
        }
    };
    Status {
        detector,
        reason,
        detail,
        pending: tracker.pending() + tracker.candidates(),
        last_walk_ms: walk.map(|w| w.as_millis() as u64),
        attention,
    }
}

/// The payload of a burst: files with the stat they were seen with, moves, and the media to rescan.
async fn payload_of(
    st: &AppState,
    lib: &Lib,
    folder: &Folder,
    snap: &Snapshot,
    burst: &Burst,
    boot: bool,
) -> sqlx::Result<Payload> {
    let seen = burst
        .files
        .iter()
        .filter_map(|rel| {
            let s = snap.files.get(&nfc(rel))?;
            Some((rel.clone(), (s.size, s.mtime_ms)))
        })
        .collect();
    let removed: BTreeSet<i32> = burst.removals.iter().map(|r| r.1).collect();
    let ids: Vec<i32> = removed.iter().copied().collect();
    let mut gone = vec![];
    if snap.readable {
        for (media, name) in store::folder_names(st, &ids).await? {
            let on_disk = tokio::fs::symlink_metadata(Path::new(&folder.path).join(&name)).await;
            if !name.is_empty() && on_disk.is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
            {
                gone.push(media);
            }
        }
    }
    Ok(Payload {
        library_id: lib.id,
        folder_id: folder.id,
        path: folder.path.clone(),
        files: burst.files.clone(),
        moves: burst
            .moves
            .iter()
            .map(|m| body::Move {
                file_id: m.file_id,
                from: m.from.clone(),
                to: m.to.clone(),
            })
            .collect(),
        missing: ids,
        removed: burst.removals.iter().map(|r| r.2.clone()).collect(),
        gone_folders: gone,
        changed: burst.changed.clone(),
        waiting: burst.waiting.clone(),
        seen,
        boot,
    })
}

fn root_task(p: &Payload, folder: &Folder) -> NewTask {
    let name = crate::libraries::folders::name_of(&folder.path);
    NewTask::new("WatchSync")
        .origin(
            Origin::new(OriginKind::Watch).with_ref(
                json!({"libraryId": p.library_id, "folderId": p.folder_id, "path": p.path}),
            ),
        )
        .subject(json!(Subject::titled(&name)))
        .payload(serde_json::to_value(p).unwrap_or_default())
}

/// The payload of a watch task of `folder`: the root by its own folder, an import by its watch stamp (an import
/// that joined a manual batch child carries the stamp too, whatever its origin).
fn watch_of<'a>(row: &'a tasks::TaskRow, kind: &str, folder: i32) -> Option<&'a serde_json::Value> {
    if row.kind != kind {
        return None;
    }
    let p = &row.payload;
    let id = if kind == "LibraryTitle" {
        &p["watch"]["folderId"]
    } else {
        (row.origin_kind == OriginKind::Watch).then_some(())?;
        &p["folderId"]
    };
    (id.as_i64() == Some(i64::from(folder))).then_some(p)
}

/// What the end of a watch task tells the tracker: unfinished files come back later, failed ones wait,
/// and a root that failed offers its burst again.
fn learn(tracker: &mut Tracker, ended: &tasks::Ended, root: &str, folder: i32, now: Duration) {
    let row = &ended.row;
    if let Some(p) = watch_of(row, "WatchSync", folder) {
        if ended.state == TaskState::Failed
            && let Ok(p) = serde_json::from_value::<Payload>(p.clone())
        {
            let from: Vec<String> = p.moves.iter().map(|m| m.from.clone()).collect();
            let to: Vec<String> = p.moves.iter().map(|m| m.to.clone()).collect();
            tracker.forget(&[p.files, to].concat(), &from, &p.removed);
        }
        return;
    }
    let Some(p) = watch_of(row, "LibraryTitle", folder) else {
        return;
    };
    let seen: Vec<(String, u64, i64)> = p["watch"]["files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| {
            Some((
                f["rel"].as_str()?.to_owned(),
                f["size"].as_u64()?,
                f["mtimeMs"].as_i64()?,
            ))
        })
        .collect();
    let rel_of = |abs: &str| {
        let rel = Path::new(abs).strip_prefix(root).ok()?.to_str()?;
        Some(nfc(rel))
    };
    let unfinished: Vec<String> = ended
        .result
        .as_ref()
        .and_then(|r| r["incomplete"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|p| rel_of(p.as_str()?))
        .collect();
    let held: Vec<String> = ended
        .result
        .as_ref()
        .and_then(|r| r["held"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|p| rel_of(p.as_str()?))
        .collect();
    for (rel, size, mtime) in &seen {
        match ended.state {
            TaskState::Skipped => tracker.incomplete(rel, *size, *mtime, now),
            TaskState::Failed => tracker.hold(rel, *size, *mtime),
            _ if unfinished.contains(&nfc(rel)) => tracker.incomplete(rel, *size, *mtime, now),
            _ => {}
        }
    }
    for (rel, size, mtime) in seen.iter().filter(|(rel, ..)| held.contains(&nfc(rel))) {
        tracker.held(rel, *size, *mtime, now, &unfinished);
    }
}

fn new_tracker(cfg: Config, held: &[(String, u64, i64)]) -> Tracker {
    let mut t = Tracker::new(cfg);
    held.iter().for_each(|(r, s, m)| t.hold(r, *s, *m));
    t
}

/// What the walk found, however long it takes; `late` is told once when it outlasts `WALK_TIMEOUT`.
async fn walked<T>(mut job: JoinHandle<T>, late: impl FnOnce()) -> Option<T> {
    if let Ok(r) = tokio::time::timeout(WALK_TIMEOUT, &mut job).await {
        return r.ok();
    }
    late();
    job.await.ok()
}

async fn run(
    st: AppState,
    lib: Arc<Lib>,
    folder: Folder,
    cancel: CancellationToken,
    confirm: Arc<Notify>,
    status: Arc<Mutex<Status>>,
) {
    let t0 = Instant::now();
    let root = folder.path.clone();
    let mode = Mode::parse(&lib.mode).unwrap_or(Mode::Auto);
    let sc = |d: Duration| st.watch.scaled(d);
    let settle = sc(Duration::from_secs(lib.settle_seconds.max(1) as u64));
    let poll = sc(Duration::from_secs(lib.poll_seconds.max(1) as u64));
    let defaults = Config::default();
    let cfg = Config {
        settle,
        grace: sc(defaults.grace),
        burst_cap: sc(defaults.burst_cap),
        backoff_minute: sc(defaults.backoff_minute),
        ..defaults
    };
    let history = store::failed_history(&st, folder.id)
        .await
        .unwrap_or_else(|e| {
            tracing::warn!("history of watch imports not read: {e}");
            vec![]
        });
    let mut tracker = new_tracker(cfg, &history);
    let (tx, mut events) = mpsc::unbounded_channel();
    let (ends_tx, mut ends) = mpsc::unbounded_channel();
    st.watch.ends.lock_clean().insert(folder.id, ends_tx);
    let _listening = Listening(&st.watch, folder.id);
    let mut det: Option<Detection> = None;
    // Bursts the tracker handed out and the queue has not taken yet: none is dropped before it is.
    let mut bursts: Vec<Burst> = vec![];
    let mut offer: Option<Payload> = None;
    // Nested mount points seen so far: one that is no longer a mount freezes the rows below it.
    let mut known_mounts: BTreeSet<PathBuf> = BTreeSet::new();
    let (mut boot, mut took, mut last_end) = (true, Duration::ZERO, Instant::now());
    loop {
        let gap = sc((took * WALK_FLOOR).min(WALK_GAP_MAX)).saturating_sub(last_end.elapsed());
        if !gap.is_zero() && sleep_or_stop(&cancel, gap).await {
            return;
        }
        let (r, ty, tx2) = (PathBuf::from(&root), lib.types.clone(), tx.clone());
        let known = det.as_ref().map(|d| d.mounts.clone());
        let job = tokio::task::spawn_blocking(move || walk_job(&r, &ty, mode, known, &tx2));
        let late = || {
            let late = Verdict::Unavailable(Unavailable::Timeout);
            let shown = status_of(det.as_ref(), &late, &tracker, None, None, vec![]);
            *status.lock_clean() = shown;
        };
        let walked = tokio::select! {
            () = cancel.cancelled() => return,
            w = walked(job, late) => w,
        };
        let now = t0.elapsed();
        let actor = store::actor(&st, &lib).await.ok().and_then(Result::err);
        let mut remounted = false;
        let mut snap = None;
        let (verdict, took_now) = match walked {
            None => (Verdict::Unavailable(Unavailable::Unreadable), None),
            Some(w) => {
                let Walked {
                    snap: mut s,
                    mounts,
                    detection,
                } = w;
                if let Some(d) = detection {
                    remounted = det.is_some();
                    if remounted {
                        // A late or lost mount: what was learned of the old one is not carried over.
                        tracker = new_tracker(cfg, &history);
                    }
                    det = Some(d);
                }
                let r = Path::new(&root);
                let nested: BTreeSet<PathBuf> = mounts
                    .points
                    .iter()
                    .map(|(p, _)| p.clone())
                    .filter(|p| p != r)
                    .collect();
                s.frozen = known_mounts
                    .difference(&nested)
                    .map(|p| snapshot::key_of(r, p))
                    .collect();
                known_mounts.extend(nested);
                let linked = match store::linked(&st, folder.id, &lib.types).await {
                    Ok(l) => l,
                    Err(e) => {
                        tracing::warn!("linked files of folder #{} not read: {e}", folder.id);
                        if sleep_or_stop(&cancel, sc(REOFFER)).await {
                            return;
                        }
                        continue;
                    }
                };
                if let Some(d) = det.as_mut() {
                    extend(d, &s);
                }
                let ids = det.as_ref().is_some_and(|d| d.ids);
                let verdict = tracker.observe(now, &s, &linked, ids);
                let walk = s.took;
                snap = Some(s);
                (verdict, Some(walk))
            }
        };
        took = took_now.unwrap_or(WALK_TIMEOUT);
        last_end = Instant::now();
        // An unavailable folder, a remount or a missing actor produces no removal, move or import.
        let flush = actor.is_none() && !remounted && !matches!(verdict, Verdict::Unavailable(_));
        if flush && let Some(burst) = tracker.due(now) {
            bursts.push(burst);
        }
        if let Some(snap) = snap.as_ref().filter(|_| flush) {
            while let Some(burst) = bursts.first() {
                match payload_of(&st, &lib, &folder, snap, burst, boot).await {
                    Ok(p) => {
                        boot = false;
                        offer = Some(match offer.take() {
                            Some(old) => old.merged(p),
                            None => p,
                        });
                        bursts.remove(0);
                    }
                    Err(e) => {
                        tracing::warn!("burst of folder #{} not built, kept: {e}", folder.id);
                        break;
                    }
                }
            }
        }
        if flush && let Some(p) = offer.take() {
            match tasks::enqueue(&st, root_task(&p, &folder)).await {
                Ok(e) if matches!(e.outcome, Outcome::Created | Outcome::Joined) => {}
                _ => offer = Some(p),
            }
        }
        let held = if matches!(verdict, Verdict::Attention { .. }) {
            let ids: Vec<i32> = tracker
                .attention_removals()
                .iter()
                .map(|(m, _)| *m)
                .collect();
            store::titles(&st, &ids)
                .await
                .unwrap_or_default()
                .into_iter()
                .map(|(media_id, title)| Removal { media_id, title })
                .collect()
        } else {
            vec![]
        };
        *status.lock_clean() = status_of(det.as_ref(), &verdict, &tracker, took_now, actor, held);
        // What wakes the next walk: the clock, a debounced change, an admin's confirmation. A task that ended
        // is only learned from; it never walks.
        let waiting = Instant::now();
        loop {
            let busy = offer.is_some() || !bursts.is_empty();
            let active = tracker.pending() > 0 || tracker.candidates() > 0;
            let notifying = det
                .as_ref()
                .is_some_and(|d| d.detector == Detector::Notifications);
            let mut wait = if busy {
                sc(REOFFER)
            } else if active {
                settle
            } else if notifying {
                sc(SAFETY_WALK)
            } else {
                poll
            };
            if let Some(retry) = tracker.next_retry(t0.elapsed()) {
                wait = wait.min(retry);
            }
            tokio::select! {
                () = cancel.cancelled() => return,
                () = tokio::time::sleep_until((waiting + wait).into()) => break,
                () = confirm.notified() => {
                    tracker.confirm_removals();
                    break;
                }
                ev = events.recv() => match ev {
                    Some(notify::Event::Dirty(Dirty::Dir(_) | Dirty::All)) => {
                        if sleep_or_stop(&cancel, sc(DEBOUNCE)).await {
                            return;
                        }
                        while events.try_recv().is_ok() {}
                        break;
                    }
                    Some(notify::Event::Failed(why)) => {
                        if let Some(d) = det.as_mut() {
                            d.detector = Detector::Polling;
                            d.reason = Some("watch_failed");
                            d.detail = Some(why);
                            d.watch = None;
                        }
                    }
                    None => {}
                },
                Some(h) = ends.recv() => match h {
                    Heard::Ended(e) => learn(&mut tracker, &e, &root, folder.id, t0.elapsed()),
                    Heard::Held(files, with) => {
                        for (rel, size, mtime) in files {
                            tracker.held(&rel, size, mtime, t0.elapsed(), &with);
                        }
                    }
                },
            }
        }
    }
}

/// Sleeps; true when the watcher was stopped meanwhile.
async fn sleep_or_stop(cancel: &CancellationToken, d: Duration) -> bool {
    tokio::select! {
        () = cancel.cancelled() => true,
        () = tokio::time::sleep(d) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a_late_walk_is_told_and_still_used() {
        for (secs, told) in [(5, false), (90, true)] {
            let job = tokio::spawn(async move {
                tokio::time::sleep(Duration::from_secs(secs)).await;
                7
            });
            let mut late = false;
            assert_eq!(walked(job, || late = true).await, Some(7));
            assert_eq!(late, told, "{secs} s");
        }
    }
}
