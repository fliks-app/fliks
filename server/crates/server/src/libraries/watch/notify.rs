//! Directory-level change notifications for a watched folder (plan W1, W2): a hint to re-stat, never a source of truth.
use notify::{
    EventKind, RecommendedWatcher, RecursiveMode, Watcher,
    event::{AccessKind, AccessMode},
};
use std::path::{Path, PathBuf};
use tokio::sync::mpsc::UnboundedSender;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dirty {
    Dir(PathBuf),
    All,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Dirty(Dirty),
    Failed(String),
}

/// Keeps the watches alive; dropping it releases every one of them.
pub struct Watch {
    watcher: RecommendedWatcher,
}

/// FSEvents reports canonical paths: put them back under the root as configured.
fn remap(root: &Path, canon: Option<&Path>, p: &Path) -> PathBuf {
    match canon.and_then(|c| p.strip_prefix(c).ok()) {
        Some(rest) => root.join(rest),
        None => p.to_path_buf(),
    }
}

fn dirty(ev: &notify::Event, root: &Path, canon: Option<&Path>) -> Vec<Dirty> {
    if ev.need_rescan() {
        return vec![Dirty::All];
    }
    match ev.kind {
        // A write that was closed is the one access that says a file is finished.
        EventKind::Access(AccessKind::Close(AccessMode::Write)) => {}
        EventKind::Access(_) => return vec![],
        EventKind::Any | EventKind::Other => return vec![Dirty::All],
        _ => {}
    }
    if ev.paths.is_empty() {
        return vec![Dirty::All];
    }
    ev.paths
        .iter()
        .map(|p| match remap(root, canon, p).parent() {
            Some(d) => Dirty::Dir(d.to_path_buf()),
            None => Dirty::All,
        })
        .collect()
}

/// Non-recursive watch on `root` and each of `dirs`; a directory that vanished meanwhile is skipped.
pub fn start(root: &Path, dirs: &[PathBuf], tx: UnboundedSender<Event>) -> Result<Watch, String> {
    let (root_owned, canon) = (root.to_path_buf(), root.canonicalize().ok());
    let handler = move |res: notify::Result<notify::Event>| match res {
        Ok(ev) => {
            for d in dirty(&ev, &root_owned, canon.as_deref()) {
                let _ = tx.send(Event::Dirty(d));
            }
        }
        Err(e) => {
            let _ = tx.send(Event::Failed(e.to_string()));
        }
    };
    let watcher = notify::recommended_watcher(handler).map_err(|e| e.to_string())?;
    let mut w = Watch { watcher };
    let rest = dirs.iter().map(PathBuf::as_path).filter(|d| *d != root);
    for d in std::iter::once(root).chain(rest) {
        w.add(d)?;
    }
    Ok(w)
}

impl Watch {
    /// Watches a directory created after the start.
    pub fn add(&mut self, dir: &Path) -> Result<(), String> {
        match self.watcher.watch(dir, RecursiveMode::NonRecursive) {
            Err(e) if matches!(&e.kind, notify::ErrorKind::PathNotFound) => Ok(()),
            r => r.map_err(|e| format!("{}: {e}", dir.display())),
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::time::Duration;
    use tokio::{sync::mpsc, time::timeout};

    #[tokio::test]
    async fn a_new_file_dirties_its_directory_and_dropping_releases_the_watch() {
        let dir = std::env::temp_dir().join(format!("fliks-notify-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let watch = start(&dir, &[], tx).unwrap();
        std::fs::write(dir.join("a.mkv"), "x").unwrap();
        let ev = timeout(Duration::from_secs(5), rx.recv()).await.unwrap();
        assert_eq!(ev, Some(Event::Dirty(Dirty::Dir(dir.clone()))));
        drop(watch);
        // The handler, and with it the sender, goes away with the watcher.
        let closed = timeout(Duration::from_secs(5), async {
            while rx.recv().await.is_some() {}
        });
        assert!(closed.await.is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
