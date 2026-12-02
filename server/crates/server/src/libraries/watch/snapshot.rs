//! One walk of a watched folder as a map of video files (plan W1, W3, W12).
use crate::ingest::disk::collect_checked;
use fliks_domain::media::kind::MediaKind;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use unicode_normalization::UnicodeNormalization;

/// Whether `Stat::dev` and `Stat::ino` carry file ids on this platform.
pub const IDS: bool = cfg!(unix);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stat {
    pub size: u64,
    pub mtime_ms: i64,
    pub dev: u64,
    pub ino: u64,
}

#[derive(Debug, Default)]
pub struct Snapshot {
    /// Keyed by the NFC-normalised path relative to the root, `/` separated.
    pub files: BTreeMap<String, Stat>,
    /// NFC key to the relative path as the filesystem returned it.
    pub raw: HashMap<String, String>,
    pub complete: bool,
    /// NFC keys of video links whose target cannot be read.
    pub dangling: BTreeSet<String>,
    /// The root itself could be listed.
    pub readable: bool,
    pub took: Duration,
}

pub fn nfc(s: &str) -> String {
    s.nfc().collect()
}

fn rel_of(root: &Path, p: &Path) -> String {
    let rel = p.strip_prefix(root).unwrap_or(p);
    let parts: Vec<_> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect();
    parts.join("/")
}

#[cfg(unix)]
fn ids(m: &fs::Metadata) -> (u64, u64) {
    use std::os::unix::fs::MetadataExt;
    (m.dev(), m.ino())
}

#[cfg(not(unix))]
fn ids(_: &fs::Metadata) -> (u64, u64) {
    (0, 0)
}

/// Blocking: lists with the shared walker, then stats every file by path.
pub fn take(root: &Path, types: &[MediaKind]) -> Snapshot {
    let t0 = Instant::now();
    let mut paths = vec![];
    let listing = collect_checked(root, 0, types, &mut paths);
    let readable = fs::read_dir(root).is_ok();
    let mut snap = Snapshot {
        complete: listing.complete && readable,
        readable,
        ..Snapshot::default()
    };
    for p in paths {
        // A name that is not UTF-8 cannot travel in a task payload or a row: it is never imported.
        if p.to_str().is_none() {
            tracing::warn!("watch: \"{}\" is not a UTF-8 name, skipped", p.display());
            continue;
        }
        let rel = rel_of(root, &p);
        // By path: `DirEntry::metadata` is stale on Windows while a file is open.
        let Ok(m) = fs::metadata(&p) else {
            snap.complete = false;
            continue;
        };
        let key = nfc(&rel);
        let (dev, ino) = ids(&m);
        let mtime = crate::ingest::rescan::mtime_ms(&m).unwrap_or(0);
        snap.files.insert(
            key.clone(),
            Stat {
                size: m.len(),
                mtime_ms: mtime,
                dev,
                ino,
            },
        );
        snap.raw.insert(key, rel);
    }
    snap.dangling = listing
        .dangling
        .iter()
        .map(|p| nfc(&rel_of(root, p)))
        .collect();
    snap.took = t0.elapsed();
    snap
}

/// `None` when the walk outlasts `limit` (a hung NFS stat): the folder is unavailable.
pub async fn take_timeout(
    root: PathBuf,
    types: Vec<MediaKind>,
    limit: Duration,
) -> Option<Snapshot> {
    let job = tokio::task::spawn_blocking(move || take(&root, &types));
    tokio::time::timeout(limit, job).await.ok()?.ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    struct Tmp(PathBuf);

    impl Tmp {
        fn new() -> Self {
            static N: AtomicU32 = AtomicU32::new(0);
            let p = std::env::temp_dir().join(format!(
                "fliks-snap-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&p).unwrap();
            Self(p)
        }

        fn file(&self, rel: &str, body: &str) {
            let p = self.0.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, body).unwrap();
        }
    }

    impl Drop for Tmp {
        fn drop(&mut self) {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ =
                    fs::set_permissions(self.0.join("locked"), fs::Permissions::from_mode(0o755));
            }
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const MOVIE: &[MediaKind] = &[MediaKind::Movie];

    #[test]
    fn lists_video_files_and_skips_temporaries() {
        let t = Tmp::new();
        t.file("Alpha (2001)/alpha.mkv", "12345");
        t.file("Alpha (2001)/notes.txt", "x");
        t.file("Alpha (2001)/.fliks-tmp-x.mkv", "x");
        t.file("Alpha (2001)/._alpha.mkv", "x");
        t.file("Alpha (2001)/.alpha.mkv.AbC123", "x");
        t.file("top.mp4", "123");
        let s = take(&t.0, MOVIE);
        assert!(s.complete && s.readable);
        let keys: Vec<_> = s.files.keys().cloned().collect();
        assert_eq!(keys, ["Alpha (2001)/alpha.mkv", "top.mp4"]);
        assert_eq!(s.files["top.mp4"].size, 3);
        assert_eq!(s.raw["top.mp4"], "top.mp4");
        assert!(s.dangling.is_empty());
        #[cfg(unix)]
        assert!(s.files["top.mp4"].ino != 0);
    }

    #[test]
    fn an_unreadable_root_is_not_readable() {
        let s = take(Path::new("/nonexistent-fliks-root"), MOVIE);
        assert!(!s.readable && !s.complete && s.files.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_dangling_link_is_listed_apart() {
        let t = Tmp::new();
        t.file("ok.mkv", "1");
        std::os::unix::fs::symlink(t.0.join("gone-target.mkv"), t.0.join("link.mkv")).unwrap();
        let s = take(&t.0, MOVIE);
        assert!(s.complete);
        assert!(s.files.contains_key("ok.mkv") && !s.files.contains_key("link.mkv"));
        assert_eq!(s.dangling.iter().collect::<Vec<_>>(), ["link.mkv"]);
    }

    #[cfg(unix)]
    #[test]
    fn an_unreadable_subdirectory_makes_the_walk_incomplete() {
        use std::os::unix::fs::PermissionsExt;
        let t = Tmp::new();
        t.file("ok.mkv", "1");
        t.file("locked/hidden.mkv", "1");
        let dir = t.0.join("locked");
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o000)).unwrap();
        if fs::read_dir(&dir).is_ok() {
            return; // running as root
        }
        let s = take(&t.0, MOVIE);
        assert!(s.readable && !s.complete);
        assert!(s.files.contains_key("ok.mkv"));
    }

    #[test]
    fn nfc_and_nfd_names_key_alike() {
        let t = Tmp::new();
        let nfd = "Cafe\u{301}.mkv";
        t.file(nfd, "1");
        let s = take(&t.0, MOVIE);
        let key = nfc(nfd);
        assert_eq!(key, "Caf\u{e9}.mkv");
        assert!(s.files.contains_key(&key));
        assert_eq!(nfc(&s.raw[&key]), key);
    }

    #[tokio::test]
    async fn take_timeout_returns_a_snapshot() {
        let t = Tmp::new();
        t.file("a.mkv", "1");
        let s = take_timeout(t.0.clone(), vec![MediaKind::Movie], Duration::from_secs(30))
            .await
            .unwrap();
        assert_eq!(s.files.len(), 1);
    }
}
