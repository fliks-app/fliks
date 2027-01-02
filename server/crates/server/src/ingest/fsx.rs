//! Contained filesystem writes under a library root (`ingest.md` rules 1-15, W1-W16).
use crate::{engine::resolve::lexical_resolve, sync::MutexExt};
use fliks_domain::{
    media::kind::MediaKind,
    naming::{validate_folder_name, validate_folder_path},
};
use std::{
    fs, io,
    path::{Component, Path, PathBuf},
    sync::{Condvar, Mutex},
    time::{Duration, SystemTime},
};

/// `Lc`: the canonical library root; every write target is checked against it.
#[derive(Debug, Clone)]
pub struct Root(PathBuf);

impl Root {
    /// The root must exist and be a directory: nothing ever creates it here.
    pub fn open(library_path: &str) -> io::Result<Root> {
        let c = dunce::canonicalize(library_path)?;
        if !c.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::NotADirectory,
                "not a directory",
            ));
        }
        Ok(Root(c))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// `within(Lc, p)`: the realpath of `p`'s deepest existing ancestor, plus the missing tail, is under
    /// the root (equal to it only with `allow_root`).
    pub fn contains(&self, p: &Path, allow_root: bool) -> bool {
        let Some(full) = resolve_existing(p) else {
            return false;
        };
        full.starts_with(&self.0) && (allow_root || full != self.0)
    }

    /// `M`: the root for a root-level movie, else `Lc/<folderName>` once the name is one component.
    pub fn media_dir(&self, folder_name: Option<&str>) -> Result<PathBuf, String> {
        self.media_dir_of(MediaKind::Movie, folder_name)
    }

    /// [`Self::media_dir`] for a media of `kind`: a book's folder name may hold several components.
    pub fn media_dir_of(
        &self,
        kind: MediaKind,
        folder_name: Option<&str>,
    ) -> Result<PathBuf, String> {
        let valid = |f| match kind {
            MediaKind::Book | MediaKind::Comic | MediaKind::Album | MediaKind::Podcast => {
                validate_folder_path(f)
            }
            _ => validate_folder_name(f),
        };
        match folder_name.filter(|f| !f.is_empty()) {
            None => Ok(self.0.clone()),
            Some(f) => valid(f)
                .map(|f| self.0.join(f))
                .map_err(|_| format!("Invalid folder name \"{f}\"")),
        }
    }
}

/// A stored `relativePath` under a folder root, lexically; `None` when it escapes the root.
pub fn locate(folder: &str, rel: &str) -> Option<PathBuf> {
    let root = lexical_resolve(Path::new(folder), "");
    let abs = lexical_resolve(&root, rel);
    abs.starts_with(&root).then_some(abs)
}

fn fold(p: PathBuf) -> PathBuf {
    if cfg!(any(windows, target_os = "macos")) {
        PathBuf::from(p.to_string_lossy().to_lowercase())
    } else {
        p
    }
}

/// Whether two paths name one directory: same realpath (case-folded on Windows and macOS) or same inode.
pub fn same_dir(a: &Path, b: &Path) -> bool {
    if let (Some(x), Some(y)) = (resolve_existing(a), resolve_existing(b))
        && fold(x) == fold(y)
    {
        return true;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let (Ok(x), Ok(y)) = (fs::metadata(a), fs::metadata(b)) {
            return (x.dev(), x.ino()) == (y.dev(), y.ino());
        }
    }
    false
}

/// Whether two paths name one directory or one lies inside the other.
pub fn dirs_overlap(a: &Path, b: &Path) -> bool {
    if same_dir(a, b) {
        return true;
    }
    let (Some(x), Some(y)) = (resolve_existing(a), resolve_existing(b)) else {
        return false;
    };
    let (x, y) = (fold(x), fold(y));
    x.starts_with(&y) || y.starts_with(&x)
}

/// Realpath of the deepest existing ancestor joined with the rest; `None` for a relative path or a
/// tail with `.`/`..`.
fn resolve_existing(p: &Path) -> Option<PathBuf> {
    if !p.is_absolute() {
        return None;
    }
    let mut cur = p;
    loop {
        if let Ok(real) = dunce::canonicalize(cur) {
            let rest = p.strip_prefix(cur).ok()?;
            if rest
                .components()
                .any(|c| !matches!(c, Component::Normal(_)))
            {
                return None;
            }
            return Some(real.join(rest));
        }
        cur = cur.parent()?;
    }
}

/// A stored `relativePath` as path components: `\` read as `/`, never absolute, `..` or NUL.
pub fn safe_rel(rel: &str) -> Option<PathBuf> {
    let rel = rel.replace('\\', "/");
    if rel.is_empty() || rel.starts_with('/') || rel.contains('\0') {
        return None;
    }
    let mut out = PathBuf::new();
    for seg in rel.split('/') {
        match seg {
            "" | "." => {}
            ".." => return None,
            s => out.push(s),
        }
    }
    let normal = out.components().all(|c| matches!(c, Component::Normal(_)));
    (normal && !out.as_os_str().is_empty()).then_some(out)
}

/// `relativePathUnderMediaRoot` on components: `None` when `abs` is not strictly below `dir`.
pub fn rel_under(dir: &Path, abs: &Path) -> Option<String> {
    let rest = abs.strip_prefix(dir).ok()?;
    let parts: Vec<_> = rest
        .components()
        .map(|c| match c {
            Component::Normal(s) => s.to_str(),
            _ => None,
        })
        .collect::<Option<_>>()?;
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// `p` in Unicode NFC, unchanged when it is not valid UTF-8.
pub fn nfc_path(p: &Path) -> PathBuf {
    use unicode_normalization::UnicodeNormalization;
    p.to_str().map_or_else(
        || p.to_path_buf(),
        |s| PathBuf::from(s.nfc().collect::<String>()),
    )
}

/// A file with a hole before its end: a preallocated or hole-filled copy. Leaves `f` at offset 0.
/// Asks `SEEK_HOLE`, not `st_blocks`, which ZFS keeps near zero until the write is synced.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn is_sparse(f: &fs::File) -> bool {
    use std::os::fd::AsRawFd;
    let len = f.metadata().map_or(0, |m| m.len());
    // SAFETY: plain lseek calls on a descriptor `f` keeps open.
    let hole = unsafe { libc::lseek(f.as_raw_fd(), 0, libc::SEEK_HOLE) };
    unsafe { libc::lseek(f.as_raw_fd(), 0, libc::SEEK_SET) };
    len > 0 && hole >= 0 && (hole as u64) < len
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn is_sparse(_: &fs::File) -> bool {
    false
}

/// `abs` resolved through symlinks, if it still sits under `folder`; the disk reads run off the runtime.
pub async fn contained(folder: &str, abs: PathBuf) -> Option<PathBuf> {
    let folder = folder.to_owned();
    tokio::task::spawn_blocking(move || {
        let real = dunce::canonicalize(abs).ok()?;
        real.starts_with(dunce::canonicalize(folder).ok()?)
            .then_some(real)
    })
    .await
    .ok()?
}

/// A source file: resolved through symlinks and required to be a regular file.
pub fn regular_source(p: &Path) -> io::Result<(PathBuf, fs::Metadata)> {
    let real = dunce::canonicalize(p)?;
    let meta = fs::metadata(&real)?;
    if !meta.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    Ok((real, meta))
}

/// `.fliks-tmp-<uuid v4>`: fixed length, invisible to the scanners.
pub fn tmp_name() -> String {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).expect("os rng");
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h = crate::hex(&b);
    format!(
        ".fliks-tmp-{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    )
}

/// `rename` that fails with `AlreadyExists` instead of replacing `to`.
pub fn rename_noreplace(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        use std::{ffi::CString, os::unix::ffi::OsStrExt};
        let cstr = |p: &Path| {
            CString::new(p.as_os_str().as_bytes())
                .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))
        };
        let (a, b) = (cstr(from)?, cstr(to)?);
        // SAFETY: both pointers are NUL-terminated strings that outlive the call.
        let r = unsafe {
            libc::syscall(
                libc::SYS_renameat2,
                libc::AT_FDCWD,
                a.as_ptr(),
                libc::AT_FDCWD,
                b.as_ptr(),
                libc::RENAME_NOREPLACE,
            )
        };
        if r == 0 {
            return Ok(());
        }
        let e = io::Error::last_os_error();
        if !matches!(e.raw_os_error(), Some(libc::EINVAL | libc::ENOSYS)) {
            return Err(e);
        }
    }
    #[cfg(target_os = "macos")]
    {
        use std::{ffi::CString, os::unix::ffi::OsStrExt};
        let cstr = |p: &Path| {
            CString::new(p.as_os_str().as_bytes())
                .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))
        };
        let (a, b) = (cstr(from)?, cstr(to)?);
        // SAFETY: both pointers are NUL-terminated strings that outlive the call.
        if unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_EXCL) } == 0 {
            return Ok(());
        }
        let e = io::Error::last_os_error();
        if e.raw_os_error() != Some(libc::ENOTSUP) {
            return Err(e);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let wide = |p: &Path| -> Vec<u16> { p.as_os_str().encode_wide().chain([0]).collect() };
        let (a, b) = (wide(from), wide(to));
        // SAFETY: both buffers are NUL-terminated and outlive the call; no flag, so no replacement.
        if unsafe {
            windows_sys::Win32::Storage::FileSystem::MoveFileExW(a.as_ptr(), b.as_ptr(), 0)
        } != 0
        {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
    // Filesystems with no atomic no-replace (FUSE without rename2, exFAT): check, then rename.
    // ponytail: a writer creating `to` between the check and the rename wins the race; nothing better exists there.
    #[cfg(not(windows))]
    {
        if fs::symlink_metadata(to).is_ok() {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        fs::rename(from, to)
    }
}

/// `rename` retried on the transient errors of a destination held open (Windows antivirus, indexers).
pub fn rename_retry(from: &Path, to: &Path) -> io::Result<()> {
    let mut last = None;
    for _ in 0..5 {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) if busy(&e) => {
                last = Some(e);
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(e) => return Err(e),
        }
    }
    Err(last.expect("one attempt"))
}

pub(crate) fn busy(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::ResourceBusy
        || (cfg!(windows) && e.kind() == io::ErrorKind::PermissionDenied)
}

thread_local! {
    static STOP: std::cell::RefCell<Option<tokio_util::sync::CancellationToken>> =
        const { std::cell::RefCell::new(None) };
}

/// Runs `f` on this thread with `stop` read by every copy it makes: a cancelled copy removes its temp file and
/// fails `Interrupted`.
pub fn cancellable<T>(
    stop: Option<tokio_util::sync::CancellationToken>,
    f: impl FnOnce() -> T,
) -> T {
    STOP.with(|s| *s.borrow_mut() = stop);
    let out = f();
    STOP.with(|s| *s.borrow_mut() = None);
    out
}

fn stopped() -> bool {
    STOP.with(|s| s.borrow().as_ref().is_some_and(|t| t.is_cancelled()))
}

/// From this size a copy waits for its turn on both disks.
const BIG_COPY: u64 = 256 << 20;

static BUSY_DISKS: (Mutex<Vec<String>>, Condvar) = (Mutex::new(Vec::new()), Condvar::new());

/// The hard disks of one big copy: two at once make a head seek more than it copies.
struct DiskTurn(Vec<String>);

impl DiskTurn {
    fn take(src: &fs::Metadata, dir: &fs::Metadata) -> io::Result<Self> {
        let big = src.len() >= BIG_COPY;
        let disks = [src, dir].into_iter().filter(|_| big);
        Self::wait(disks.filter_map(hard_disk).collect())
    }

    fn wait(disks: Vec<String>) -> io::Result<Self> {
        let mut busy = BUSY_DISKS.0.lock_clean();
        while busy.iter().any(|d| disks.contains(d)) {
            if stopped() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let tick = Duration::from_millis(500);
            busy = match BUSY_DISKS.1.wait_timeout(busy, tick) {
                Ok((b, _)) => b,
                Err(e) => e.into_inner().0,
            };
        }
        busy.extend(disks.iter().cloned());
        Ok(Self(disks))
    }
}

impl Drop for DiskTurn {
    fn drop(&mut self) {
        BUSY_DISKS.0.lock_clean().retain(|d| !self.0.contains(d));
        BUSY_DISKS.1.notify_all();
    }
}

#[cfg(unix)]
fn hard_disk(m: &fs::Metadata) -> Option<String> {
    fliks_engine_core::disk::rotational_disk(std::os::unix::fs::MetadataExt::dev(m))
}

#[cfg(not(unix))]
fn hard_disk(_: &fs::Metadata) -> Option<String> {
    None
}

/// `io::copy` in chunks, checking the stop between them.
fn copy_chunks(from: &mut fs::File, to: &mut fs::File) -> io::Result<()> {
    use io::{Read, Write};
    let mut buf = vec![0u8; 1 << 20];
    loop {
        if stopped() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let n = from.read(&mut buf)?;
        if n == 0 {
            return Ok(());
        }
        to.write_all(&buf[..n])?;
    }
}

/// Copies `src` into a new file next to `dest` under a temp name and `fsync`s it (W2 first half); the
/// new file gets the process's default mode, not the source's.
fn copy_to_tmp(src: &Path, dest: &Path) -> io::Result<PathBuf> {
    let tmp = tmp_beside(dest).ok_or(io::ErrorKind::InvalidInput)?;
    copy_into(src, &tmp).map(|()| tmp)
}

pub fn tmp_beside(dest: &Path) -> Option<PathBuf> {
    Some(dest.parent()?.join(tmp_name()))
}

/// The first half of a copy: `tmp`, a name of `tmp_beside`, is complete and durable or absent.
pub fn copy_into(src: &Path, tmp: &Path) -> io::Result<()> {
    let dir = tmp.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let mut from = fs::File::open(src)?;
    let _turn = DiskTurn::take(&from.metadata()?, &fs::metadata(dir)?)?;
    let mut to = fs::File::create_new(tmp)?;
    let r = copy_chunks(&mut from, &mut to).and_then(|()| to.sync_all());
    if r.is_err() {
        let _ = fs::remove_file(tmp);
    }
    r
}

/// W2 with a no-replace final rename: `Ok(false)` when `dest` already exists (bytes untouched).
pub fn copy_noreplace(src: &Path, dest: &Path) -> io::Result<bool> {
    let tmp = copy_to_tmp(src, dest)?;
    let r = rename_noreplace(&tmp, dest);
    if r.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    reap_later(dest);
    match r {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        Err(e) => Err(e),
    }
}

/// W2 for an asked-for overwrite: the existing file's mode is kept, readers see old or new bytes.
pub fn copy_replace(src: &Path, dest: &Path) -> io::Result<()> {
    let tmp = copy_to_tmp(src, dest)?;
    let r = (|| {
        if let Ok(m) = fs::metadata(dest) {
            fs::set_permissions(&tmp, m.permissions())?;
        }
        rename_retry(&tmp, dest)
    })();
    if r.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    reap_later(dest);
    r
}

/// Atomic write of `bytes` to `dest` (W15): temp in the same directory, mode of an existing target kept.
pub fn write_atomic(dest: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = dest.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let tmp = dir.join(tmp_name());
    let r = (|| {
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        io::Write::write_all(&mut f, bytes)?;
        f.sync_all()?;
        if let Ok(m) = fs::symlink_metadata(dest)
            && m.is_file()
        {
            fs::set_permissions(&tmp, m.permissions())?;
        }
        rename_retry(&tmp, dest)
    })();
    if r.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    r
}

/// A new file: temp in the same directory, `fsync`, no-replace rename; `Ok(false)` when `dest` exists.
pub fn write_new(dest: &Path, bytes: &[u8]) -> io::Result<bool> {
    let dir = dest.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let tmp = dir.join(tmp_name());
    let r = (|| {
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        io::Write::write_all(&mut f, bytes)?;
        f.sync_all()?;
        rename_noreplace(&tmp, dest)
    })();
    if r.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    match r {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        Err(e) => Err(e),
    }
}

/// W4: `rename`, a copy + unlink across filesystems; `Ok(false)` when a no-replace move found `dest`.
pub fn move_file(src: &Path, dest: &Path, replace: bool) -> io::Result<bool> {
    let r = if replace {
        rename_retry(src, dest)
    } else {
        rename_noreplace(src, dest)
    };
    match r {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {
            let done = if replace {
                copy_replace(src, dest).map(|()| true)?
            } else {
                copy_noreplace(src, dest)?
            };
            if done && let Err(e) = fs::remove_file(src) {
                tracing::warn!("moved by copy, source kept: {}: {e}", src.display());
            }
            Ok(done)
        }
        Err(e) => Err(e),
    }
}

/// Whether `src` can be hard linked next to `dest`, whose directory is created.
pub fn can_link(src: &Path, dest: &Path) -> io::Result<bool> {
    let probe = tmp_beside(dest).ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(probe.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    let linked = fs::hard_link(src, &probe).is_ok();
    if linked {
        fs::remove_file(&probe)?;
    }
    Ok(linked)
}

/// A hard link of `src` at `dest`: `Some(false)` when `dest` exists, `None` when the filesystem refuses
/// to link (another device, no permission) and a copy is needed.
pub fn link_new(src: &Path, dest: &Path) -> io::Result<Option<bool>> {
    fs::create_dir_all(dest.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    match fs::hard_link(src, dest) {
        Ok(()) => Ok(Some(true)),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(Some(false)),
        Err(_) => Ok(None),
    }
}

/// A hard link of `src` at `dest`, else a copy when linking is refused; `src` stays. A replacing link goes
/// through a temp name so readers see the old or new file. `Ok(false)` when a no-replace call found `dest`.
pub fn link_file(src: &Path, dest: &Path, replace: bool) -> io::Result<bool> {
    if !replace {
        return match link_new(src, dest)? {
            Some(done) => Ok(done),
            None => copy_noreplace(src, dest),
        };
    }
    let tmp = dest
        .parent()
        .ok_or(io::ErrorKind::InvalidInput)?
        .join(tmp_name());
    if fs::hard_link(src, &tmp).is_err() {
        return copy_replace(src, dest).map(|()| true);
    }
    let r = rename_retry(&tmp, dest);
    if r.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    r.map(|()| true)
}

/// The second half of a copy of `src`: `tmp` takes its mtime and the name `dest`, which it never
/// replaces. `Ok(false)` when `dest` exists.
pub fn place_copy(src: &Path, tmp: &Path, dest: &Path) -> io::Result<bool> {
    let mtime = fs::metadata(src)?.modified()?;
    let r = fs::File::options()
        .write(true)
        .open(tmp)
        .and_then(|f| f.set_modified(mtime))
        .and_then(|()| rename_noreplace(tmp, dest));
    match r {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        Err(e) => Err(e),
    }
}

/// Removes the empty directories from `dir` up to, never including, `root`.
pub fn prune_empty(root: &Path, dir: &Path) {
    let mut d = dir;
    while d != root && d.starts_with(root) && fs::remove_dir(d).is_ok() {
        match d.parent() {
            Some(p) => d = p,
            None => break,
        }
    }
}

/// W3: temps older than 24 h in `dest`'s directory, detached, regular files only.
fn reap_later(dest: &Path) {
    let Some(dir) = dest.parent().map(Path::to_path_buf) else {
        return;
    };
    std::thread::spawn(move || reap(&dir, Duration::from_secs(24 * 3600)));
}

pub fn reap(dir: &Path, older_than: Duration) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let now = SystemTime::now();
    for e in entries.flatten() {
        if !e.file_name().to_string_lossy().starts_with(".fliks-tmp-") {
            continue;
        }
        let Ok(m) = fs::symlink_metadata(e.path()) else {
            continue;
        };
        let old = m
            .modified()
            .ok()
            .and_then(|t| now.duration_since(t).ok())
            .is_some_and(|age| age > older_than);
        if m.is_file() && old {
            let _ = fs::remove_file(e.path());
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Unlinked {
    Removed,
    Missing,
}

/// The contained unlink: the parent's realpath under the root (the root
/// itself for a root-level movie), never a directory; a symlink is removed, not its target.
pub fn unlink_contained(root: &Root, path: &Path) -> io::Result<Unlinked> {
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    if !root.contains(parent, true) || path.file_name().is_none() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "outside the library root",
        ));
    }
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Unlinked::Missing),
        Err(e) => Err(e),
        Ok(m) if m.is_dir() => Err(io::Error::new(
            io::ErrorKind::IsADirectory,
            "is a directory",
        )),
        Ok(_) => match fs::remove_file(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Unlinked::Missing),
            r => r.map(|()| Unlinked::Removed),
        },
    }
}

/// `p` and `q` are equal or one contains the other.
fn overlaps(p: &Path, q: &Path) -> bool {
    p.starts_with(q) || q.starts_with(p)
}

/// Why a media folder is kept on a media delete (`media-write.md` rule 70).
pub fn removable_media_dir(
    root: &Root,
    folder_name: &str,
    library_roots: &[PathBuf],
    other_media_dirs: &[PathBuf],
) -> Result<Option<PathBuf>, String> {
    removable_dir_of(
        root,
        MediaKind::Movie,
        folder_name,
        library_roots,
        other_media_dirs,
    )
}

/// [`removable_media_dir`] for a media of `kind`.
pub fn removable_dir_of(
    root: &Root,
    kind: MediaKind,
    folder_name: &str,
    library_roots: &[PathBuf],
    other_media_dirs: &[PathBuf],
) -> Result<Option<PathBuf>, String> {
    if folder_name.is_empty() {
        return Ok(None);
    }
    let dir = root.media_dir_of(kind, Some(folder_name))?;
    let meta = match fs::symlink_metadata(&dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
        Ok(m) => m,
    };
    // A link or a file at `D` is unlinked itself; its target is never looked at.
    if !meta.is_dir() {
        return Ok(Some(dir));
    }
    let real = dunce::canonicalize(&dir).map_err(|e| e.to_string())?;
    if !real.starts_with(root.path()) || real == root.path() {
        return Err("folder outside the library root".into());
    }
    let hit = |list: &[PathBuf]| {
        list.iter()
            .filter_map(|p| dunce::canonicalize(p).ok().or_else(|| Some(p.clone())))
            .any(|p| overlaps(&real, &p))
    };
    // Roots at or above our own root contain every media folder of it by construction.
    let others: Vec<PathBuf> = library_roots
        .iter()
        .filter_map(|p| dunce::canonicalize(p).ok())
        .filter(|p| !root.path().starts_with(p))
        .collect();
    if hit(&others) {
        return Err("folder overlaps a library root".into());
    }
    if hit(other_media_dirs) {
        return Err("folder is shared with another media".into());
    }
    Ok(Some(dir))
}

/// Removes what [`removable_media_dir`] returned: a link or file is unlinked, a directory removed
/// with its contents (links inside are unlinked, never followed); already gone is success.
pub fn remove_media_dir(dir: &Path) -> io::Result<()> {
    let r = match fs::symlink_metadata(dir) {
        Ok(m) if m.is_dir() => fs::remove_dir_all(dir),
        Ok(_) => fs::remove_file(dir),
        Err(e) => Err(e),
    };
    match r {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        r => r,
    }
}

/// Removes everything in the library folder `path` (links are unlinked, never followed), then the
/// folder itself, which stays, empty, when it is a mount point. A missing folder is success.
pub fn remove_library_dir(path: &str) -> io::Result<()> {
    let root = match Root::open(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        r => r?,
    };
    let mut done = Ok(());
    for e in fs::read_dir(root.path())? {
        if let Err(e) = e.and_then(|e| remove_media_dir(&e.path())) {
            done = Err(e);
        }
    }
    if done.is_ok()
        && let Err(e) = fs::remove_dir(root.path())
    {
        tracing::info!("Empty library folder \"{path}\" kept: {e}");
    }
    done
}

/// What a media delete takes off disk under `dir`: all of it, or for a book only the files it owns.
#[derive(Debug)]
pub struct Removal {
    pub dir: PathBuf,
    pub owned: Option<Vec<PathBuf>>,
}

impl Removal {
    pub fn remove(&self) -> io::Result<()> {
        match &self.owned {
            Some(files) if fs::symlink_metadata(&self.dir).is_ok_and(|m| m.is_dir()) => {
                remove_owned(&self.dir, files)
            }
            Some(_) => Ok(()),
            None => remove_media_dir(&self.dir),
        }
    }
}

/// Unlinks `files`, then every directory from theirs up to `dir` that is left empty; anything
/// else in there stays.
fn remove_owned(dir: &Path, files: &[PathBuf]) -> io::Result<()> {
    let mut dirs = vec![dir.to_path_buf()];
    for f in files.iter().filter(|f| f.starts_with(dir)) {
        match fs::symlink_metadata(f) {
            Ok(m) if !m.is_dir() => match fs::remove_file(f) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            },
            _ => {}
        }
        dirs.extend(
            f.ancestors()
                .skip(1)
                .take_while(|a| *a != dir)
                .map(Path::to_path_buf),
        );
    }
    dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
    dirs.dedup();
    for d in dirs {
        match fs::remove_dir(&d) {
            Err(e)
                if !matches!(
                    e.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::DirectoryNotEmpty
                ) =>
            {
                return Err(e);
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn only_a_file_with_a_hole_is_sparse() {
        use std::io::{Read, Write};
        let d = std::env::temp_dir().join(format!("fliks-fsx-sparse-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let open = |n: &str| fs::File::open(d.join(n)).unwrap();
        fs::File::create(d.join("empty")).unwrap();
        fs::File::create(d.join("written"))
            .unwrap()
            .write_all(&[7; 1 << 20])
            .unwrap();
        fs::File::create(d.join("holed"))
            .unwrap()
            .set_len(1 << 30)
            .unwrap();
        assert!(!is_sparse(&open("empty")));
        assert!(is_sparse(&open("holed")));
        let mut f = open("written");
        assert!(!is_sparse(&f));
        let mut first = [0; 1];
        f.read_exact(&mut first).unwrap();
        assert_eq!(first, [7], "read from the start after the check");
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn a_staged_copy_keeps_the_mtime_and_replaces_nothing() {
        let d = std::env::temp_dir().join(tmp_name());
        fs::create_dir_all(&d).unwrap();
        let (src, dest) = (d.join("src"), d.join("dest"));
        fs::write(&src, b"film").unwrap();
        let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let f = fs::File::options().write(true).open(&src).unwrap();
        f.set_modified(old).unwrap();
        let tmp = tmp_beside(&dest).unwrap();
        for first in [true, false] {
            copy_into(&src, &tmp).unwrap();
            assert_eq!(dest.exists(), !first, "no name before it is placed");
            assert_eq!(place_copy(&src, &tmp, &dest).unwrap(), first);
        }
        assert_eq!(fs::metadata(&dest).unwrap().modified().unwrap(), old);
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn big_copies_of_one_disk_take_turns() {
        let on = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        let (ab, bc) = (on(&["a", "b"]), on(&["b", "c"]));
        let first = DiskTurn::wait(ab).unwrap();
        drop(DiskTurn::wait(on(&["c", "c"])).unwrap());
        drop(DiskTurn::wait(vec![]).unwrap());
        let second = std::thread::spawn(move || drop(DiskTurn::wait(bc).unwrap()));
        std::thread::sleep(Duration::from_millis(100));
        assert!(!second.is_finished(), "two copies read one disk");
        drop(first);
        second.join().unwrap();
    }

    #[test]
    fn rel_paths_are_components() {
        assert_eq!(safe_rel("a\\b.mkv"), Some(PathBuf::from("a/b.mkv")));
        for bad in ["", "/etc/hosts", "../x", "a/../../b", "a\0b", ".", "./"] {
            assert_eq!(safe_rel(bad), None, "{bad:?}");
        }
        assert_eq!(
            rel_under(Path::new("/m"), Path::new("/m/a/..foo.mkv")),
            Some("a/..foo.mkv".into())
        );
        assert_eq!(rel_under(Path::new("/m"), Path::new("/m")), None);
        assert_eq!(rel_under(Path::new("/m"), Path::new("/n/a")), None);
    }

    #[test]
    fn locate_stays_under_the_folder() {
        assert_eq!(
            locate("/m/a/", "x/../y/z.mkv"),
            Some(PathBuf::from("/m/a/y/z.mkv"))
        );
        for bad in ["../b.mkv", "/etc/hosts", "x/../../b"] {
            assert_eq!(locate("/m/a", bad), None, "{bad}");
        }
    }

    #[test]
    fn same_dir_follows_links_and_missing_tails() {
        let d = std::env::temp_dir().join(format!("fliks-samedir-{}", std::process::id()));
        let real = d.join("real");
        fs::create_dir_all(&real).unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&real, d.join("link")).unwrap();
            assert!(same_dir(&real, &d.join("link")));
            assert!(same_dir(&real.join("new"), &d.join("link/new")));
        }
        assert!(!same_dir(&real, &d.join("other")));
        assert!(dirs_overlap(&d, &real.join("deeper")) && dirs_overlap(&real.join("deeper"), &d));
        assert!(!dirs_overlap(&real, &d.join("real2")));
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn tmp_name_has_fixed_length() {
        let n = tmp_name();
        assert_eq!(n.len(), ".fliks-tmp-".len() + 36);
        assert_eq!(&n[11 + 14..11 + 15], "4");
    }

    #[cfg(unix)]
    mod unix_transfer {
        use super::*;
        use std::os::unix::fs::{MetadataExt, PermissionsExt};

        fn scratch(base: &Path, tag: &str) -> PathBuf {
            let d = base.join(format!("fliks-fsx-{tag}-{}", tmp_name()));
            fs::create_dir_all(&d).unwrap();
            d
        }

        #[test]
        fn a_link_shares_the_inode_on_one_device() {
            let d = scratch(&std::env::temp_dir(), "link");
            let src = d.join("src.mkv");
            fs::write(&src, b"bytes").unwrap();
            assert!(link_file(&src, &d.join("a.mkv"), false).unwrap());
            assert_eq!(
                fs::metadata(&src).unwrap().ino(),
                fs::metadata(d.join("a.mkv")).unwrap().ino()
            );
            assert!(
                !link_file(&src, &d.join("a.mkv"), false).unwrap(),
                "no replace"
            );
            fs::write(d.join("b.mkv"), b"old").unwrap();
            assert!(link_file(&src, &d.join("b.mkv"), true).unwrap());
            assert_eq!(
                fs::metadata(&src).unwrap().ino(),
                fs::metadata(d.join("b.mkv")).unwrap().ino()
            );
            assert_eq!(fs::read(&src).unwrap(), b"bytes", "the source stays");
            assert_eq!(fs::read_dir(&d).unwrap().count(), 3, "no temp left");
            fs::remove_dir_all(&d).unwrap();
        }

        #[test]
        fn a_link_across_devices_copies() {
            let (shm, tmp) = (Path::new("/dev/shm"), std::env::temp_dir());
            if !shm.is_dir()
                || fs::metadata(shm).unwrap().dev() == fs::metadata(&tmp).unwrap().dev()
            {
                return;
            }
            let (from, to) = (scratch(shm, "from"), scratch(&tmp, "to"));
            let src = from.join("src.mkv");
            fs::write(&src, b"bytes").unwrap();
            assert!(link_file(&src, &to.join("a.mkv"), false).unwrap());
            let (a, s) = (
                fs::metadata(to.join("a.mkv")).unwrap(),
                fs::metadata(&src).unwrap(),
            );
            assert_ne!(a.ino(), s.ino());
            assert_eq!(fs::read(to.join("a.mkv")).unwrap(), b"bytes");
            assert!(link_file(&src, &to.join("a.mkv"), true).unwrap());
            assert_eq!(fs::read(&src).unwrap(), b"bytes", "the source stays");
            fs::remove_dir_all(&from).unwrap();
            fs::remove_dir_all(&to).unwrap();
        }

        #[test]
        fn a_copy_takes_the_default_mode_not_the_sources() {
            let d = scratch(&std::env::temp_dir(), "mode");
            let (src, fresh) = (d.join("src.mkv"), d.join("fresh"));
            fs::write(&src, b"x").unwrap();
            fs::set_permissions(&src, fs::Permissions::from_mode(0o600)).unwrap();
            fs::write(&fresh, b"x").unwrap();
            let default = fs::metadata(&fresh).unwrap().mode() & 0o777;
            assert!(copy_noreplace(&src, &d.join("a.mkv")).unwrap());
            assert_eq!(
                fs::metadata(d.join("a.mkv")).unwrap().mode() & 0o777,
                default
            );
            fs::set_permissions(d.join("a.mkv"), fs::Permissions::from_mode(0o640)).unwrap();
            copy_replace(&src, &d.join("a.mkv")).unwrap();
            assert_eq!(fs::metadata(d.join("a.mkv")).unwrap().mode() & 0o777, 0o640);
            fs::remove_dir_all(&d).unwrap();
        }
    }
}
