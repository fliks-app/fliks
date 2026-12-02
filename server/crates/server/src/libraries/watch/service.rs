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
    sync::{Notify, broadcast::error::RecvError, mpsc},
    task::JoinHandle,
};
use tokio_util::sync::CancellationToken;

/// A notification-mode folder is walked in full at least this often.
const SAFETY_WALK: Duration = Duration::from_secs(6 * 3600);
/// A walk that outlasts this finds the share unavailable.
const WALK_TIMEOUT: Duration = Duration::from_secs(30);
/// Events of one burst of writes make one walk.
// ponytail: an event re-walks the whole folder (floored at 10x the last walk); a dirty-directory re-stat
// replaces it if the device pass finds a walk too slow.
const DEBOUNCE: Duration = Duration::from_secs(2);
/// A burst the queue did not take is offered again this soon.
const REOFFER: Duration = Duration::from_secs(5);
/// The walk of a slow share is spaced by this many times its duration.
const WALK_FLOOR: u32 = 10;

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
    pub last_walk_ms: u64,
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
            last_walk_ms: 0,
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

/// The watchers by library folder id (`AppState::watch`).
#[derive(Default)]
pub struct Service {
    running: Mutex<HashMap<i32, Running>>,
    /// Serialises the starts and stops, so two changes of one library never start a folder twice.
    sync: tokio::sync::Mutex<()>,
    /// Tests shorten every delay by this factor; the settings' minimums are too long for a test.
    #[cfg(test)]
    pub speedup: std::sync::atomic::AtomicU32,
}

fn video_types(lib: &Lib) -> Vec<MediaKind> {
    lib.types
        .iter()
        .copied()
        .filter(|k| matches!(k, MediaKind::Movie | MediaKind::Series))
        .collect()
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

    /// Stops the watchers of one library and waits for them (before its rows are removed).
    pub async fn stop_library(&self, library: i32) {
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
    fingerprint: Option<(u64, String)>,
    watch: Option<notify::Watch>,
    watched: BTreeSet<PathBuf>,
}

fn dirs_of(root: &Path, snap: &Snapshot) -> Vec<PathBuf> {
    let mut dirs: BTreeSet<PathBuf> = BTreeSet::from([root.to_path_buf()]);
    for rel in snap.raw.values() {
        let mut p = root.join(rel);
        while p.pop() && p.starts_with(root) && dirs.insert(p.clone()) {}
    }
    dirs.into_iter().collect()
}

fn detect(
    mode: Mode,
    root: &Path,
    snap: &Snapshot,
    tx: &mpsc::UnboundedSender<notify::Event>,
) -> Detection {
    let dirs = dirs_of(root, snap);
    let choice = fstype::choose(mode, root, &dirs);
    let ids = snapshot::IDS
        && fstype::choose(Mode::Auto, root, &dirs).detector == Detector::Notifications;
    let mut detector = choice.detector;
    let mut reason = choice.reason.as_ref().map(|_| "unsupported_filesystem");
    let mut detail = choice.reason;
    let mut watch = None;
    if detector == Detector::Notifications {
        match notify::start(root, &dirs, tx.clone()) {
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
        fingerprint: fstype::fingerprint(root),
        watch,
        watched: dirs.into_iter().collect(),
    }
}

/// Adds a watch on each directory of the last walk that has none yet.
fn extend(det: &mut Detection, root: &Path, snap: &Snapshot) {
    let Some(w) = det.watch.as_mut() else { return };
    for d in dirs_of(root, snap) {
        if det.watched.insert(d.clone())
            && let Err(e) = w.add(&d)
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
    }
}

fn status_of(
    det: &Detection,
    verdict: &Verdict,
    tracker: &Tracker,
    walk: Duration,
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
        (Verdict::Ok, _) => (
            if det.detector == Detector::Notifications {
                "notifications"
            } else {
                "polling"
            },
            det.reason,
            det.detail.clone(),
            None,
        ),
    };
    Status {
        detector,
        reason,
        detail,
        pending: tracker.pending() + tracker.candidates(),
        last_walk_ms: walk.as_millis() as u64,
        attention,
    }
}

/// The payload of a burst: files with the stat they were seen with, moves, and the media to rescan.
async fn payload_of(
    st: &AppState,
    lib: &Lib,
    folder: &Folder,
    snap: &Snapshot,
    burst: Burst,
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
        files: burst.files,
        moves: burst
            .moves
            .into_iter()
            .map(|m| body::Move {
                file_id: m.file_id,
                from: m.from,
                to: m.to,
            })
            .collect(),
        missing: ids,
        gone_folders: gone,
        changed: burst.changed,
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

/// What the end of a watch import tells the tracker: unfinished files come back later, failed ones wait.
fn learn(tracker: &mut Tracker, ended: &tasks::Ended, root: &str, folder: i32, now: Duration) {
    let row = &ended.row;
    if row.kind != "Import" || row.origin_kind != OriginKind::Watch {
        return;
    }
    let w = &row.payload["watch"];
    if w["folderId"].as_i64() != Some(i64::from(folder)) {
        return;
    }
    let seen: Vec<(String, u64, i64)> = w["files"]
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
    for (rel, size, mtime) in &seen {
        match ended.state {
            TaskState::Skipped => tracker.incomplete(rel, *size, *mtime, now),
            TaskState::Failed => tracker.hold(rel, *size, *mtime),
            _ if unfinished.contains(&nfc(rel)) => tracker.incomplete(rel, *size, *mtime, now),
            _ => {}
        }
    }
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
    let types = video_types(&lib);
    let mode = Mode::parse(&lib.mode).unwrap_or(Mode::Auto);
    let sc = |d: Duration| st.watch.scaled(d);
    let settle = sc(Duration::from_secs(lib.settle_seconds.max(1) as u64));
    let poll = sc(Duration::from_secs(lib.poll_seconds.max(1) as u64));
    let defaults = Config::default();
    let mut tracker = Tracker::new(Config {
        settle,
        grace: sc(defaults.grace),
        burst_cap: sc(defaults.burst_cap),
        backoff_minute: sc(defaults.backoff_minute),
        ..defaults
    });
    match store::failed_history(&st, folder.id).await {
        Ok(rows) => rows.iter().for_each(|(r, s, m)| tracker.hold(r, *s, *m)),
        Err(e) => tracing::warn!("history of watch imports not read: {e}"),
    }
    let (tx, mut events) = mpsc::unbounded_channel();
    let mut ended = st.tasks.subscribe();
    let mut det: Option<Detection> = None;
    let mut offer: Option<Payload> = None;
    let (mut boot, mut took, mut last_end) = (true, Duration::ZERO, Instant::now());
    let mut safety = Instant::now();
    loop {
        let gap = sc(took * WALK_FLOOR).saturating_sub(last_end.elapsed());
        if !gap.is_zero() && sleep_or_stop(&cancel, gap).await {
            return;
        }
        let snap = snapshot::take_timeout(PathBuf::from(&root), types.clone(), WALK_TIMEOUT).await;
        let now = t0.elapsed();
        let actor = store::actor(&st, &lib).await.ok().and_then(Result::err);
        let (verdict, walk) = match &snap {
            None => (Verdict::Unavailable(Unavailable::Timeout), WALK_TIMEOUT),
            Some(snap) => {
                let moved = det
                    .as_ref()
                    .is_some_and(|d| fstype::fingerprint(Path::new(&root)) != d.fingerprint);
                if det.is_none() || moved || safety.elapsed() >= sc(SAFETY_WALK) {
                    safety = Instant::now();
                    if det.is_none() || moved {
                        det = Some(detect(mode, Path::new(&root), snap, &tx));
                    }
                }
                let Some(d) = det.as_mut() else { return };
                extend(d, Path::new(&root), snap);
                let linked = match store::linked(&st, folder.id).await {
                    Ok(l) => l,
                    Err(e) => {
                        tracing::warn!("linked files of folder #{} not read: {e}", folder.id);
                        if sleep_or_stop(&cancel, sc(REOFFER)).await {
                            return;
                        }
                        continue;
                    }
                };
                (tracker.observe(now, snap, &linked, d.ids), snap.took)
            }
        };
        took = walk;
        last_end = Instant::now();
        if let (Some(snap), None) = (&snap, actor)
            && !matches!(verdict, Verdict::Unavailable(Unavailable::Unreadable))
            && let Some(burst) = tracker.due(now)
        {
            match payload_of(&st, &lib, &folder, snap, burst, boot).await {
                Ok(p) => {
                    boot = false;
                    offer = Some(match offer.take() {
                        Some(old) => serde_json::from_value(body::merge(
                            &serde_json::to_value(old).unwrap_or_default(),
                            &serde_json::to_value(&p).unwrap_or_default(),
                        ))
                        .unwrap_or(p),
                        None => p,
                    });
                }
                Err(e) => tracing::warn!("burst of folder #{} not built: {e}", folder.id),
            }
        }
        if let Some(p) = offer.take() {
            match tasks::enqueue(&st, root_task(&p, &folder)).await {
                Ok(e) if matches!(e.outcome, Outcome::Created | Outcome::Joined) => {}
                _ => offer = Some(p),
            }
        }
        let held = if matches!(verdict, Verdict::Attention { .. }) {
            let by = tracker.attention_removals();
            let ids: Vec<i32> = by.iter().map(|(m, _)| *m).collect();
            store::titles(&st, &ids)
                .await
                .unwrap_or_default()
                .into_iter()
                .map(|(media_id, title)| Removal { media_id, title })
                .collect()
        } else {
            vec![]
        };
        if let Some(d) = det.as_ref() {
            *status.lock_clean() = status_of(d, &verdict, &tracker, walk, actor, held);
        }
        let busy = offer.is_some();
        let active = tracker.pending() > 0 || tracker.candidates() > 0;
        let notifying = det
            .as_ref()
            .is_some_and(|d| d.detector == Detector::Notifications);
        let wait = if busy {
            sc(REOFFER)
        } else if active {
            settle
        } else if notifying {
            sc(SAFETY_WALK).saturating_sub(safety.elapsed())
        } else {
            poll
        };
        tokio::select! {
            () = cancel.cancelled() => return,
            () = tokio::time::sleep(wait) => {}
            () = confirm.notified() => tracker.confirm_removals(),
            ev = events.recv() => match ev {
                Some(notify::Event::Dirty(Dirty::Dir(_) | Dirty::All)) => {
                    if sleep_or_stop(&cancel, sc(DEBOUNCE)).await {
                        return;
                    }
                    while events.try_recv().is_ok() {}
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
            e = ended.recv() => match e {
                Ok(e) => learn(&mut tracker, &e, &root, folder.id, t0.elapsed()),
                Err(RecvError::Lagged(n)) => {
                    tracing::warn!("watch of folder #{} missed {n} task ends", folder.id);
                }
                Err(RecvError::Closed) => return,
            },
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
