//! Detector choice for a watched folder (plan W2): notifications only on an allowlisted local filesystem.
use std::{
    fmt, io,
    path::{Path, PathBuf},
};

/// What a path sits on: `dev` identifies the mount, `name` the filesystem type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FsInfo {
    pub dev: u64,
    pub name: String,
    /// Windows `DRIVE_FIXED` only; always false elsewhere, so Linux `ntfs`/`ntfs3` poll.
    pub fixed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Detector {
    Notifications,
    Polling,
}

impl fmt::Display for Detector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Notifications => "notifications",
            Self::Polling => "polling",
        })
    }
}

/// The `watchMode` column minus `off`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Auto,
    Notifications,
    Polling,
}

impl Mode {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "auto" => Some(Self::Auto),
            "notifications" => Some(Self::Notifications),
            "polling" => Some(Self::Polling),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub detector: Detector,
    pub reason: Option<String>,
}

#[cfg(target_os = "linux")]
fn linux_name(magic: u64) -> String {
    let known = match magic {
        0xEF53 => "ext4",
        0x5846_5342 => "xfs",
        0x9123_683E => "btrfs",
        0x2FC1_2FC1 => "zfs",
        0xF2F5_2010 => "f2fs",
        0xCA45_1A4E => "bcachefs",
        0x0102_1994 => "tmpfs",
        0x6969 => "nfs",
        0xFF53_4D42 => "cifs",
        0xFE53_4D42 => "smb2",
        0x6573_5546 => "fuse",
        0x794C_7630 => "overlayfs",
        0x0102_1997 => "9p",
        0x2011_BAB0 => "exfat",
        0x4D44 => "msdos",
        0x5346_544E => "ntfs",
        0x7366_746E => "ntfs3",
        0x00C3_6400 => "ceph",
        _ => return format!("unknown({magic:#x})"),
    };
    known.to_owned()
}

#[cfg(target_os = "linux")]
pub fn fs_info(path: &Path) -> io::Result<FsInfo> {
    use std::os::unix::{ffi::OsStrExt, fs::MetadataExt};
    let dev = std::fs::metadata(path)?.dev();
    let c = std::ffi::CString::new(path.as_os_str().as_bytes())
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    // SAFETY: `s` is fully written by a successful `statfs`, which is checked before it is read.
    let mut s: libc::statfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statfs(c.as_ptr(), &mut s) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // `f_type` is signed or 32-bit depending on the target: keep its low 32 bits.
    let name = linux_name(u64::from(s.f_type as u32));
    Ok(FsInfo {
        dev,
        name,
        fixed: false,
    })
}

#[cfg(all(unix, not(target_os = "linux")))]
pub fn fs_info(path: &Path) -> io::Result<FsInfo> {
    use std::os::unix::{ffi::OsStrExt, fs::MetadataExt};
    let dev = std::fs::metadata(path)?.dev();
    let c = std::ffi::CString::new(path.as_os_str().as_bytes())
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    // SAFETY: `s` is fully written by a successful `statfs`, which is checked before it is read.
    let mut s: libc::statfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statfs(c.as_ptr(), &mut s) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let raw: Vec<u8> = s
        .f_fstypename
        .iter()
        .take_while(|c| **c != 0)
        .map(|c| *c as u8)
        .collect();
    Ok(FsInfo {
        dev,
        name: String::from_utf8_lossy(&raw).into_owned(),
        fixed: false,
    })
}

#[cfg(windows)]
pub fn fs_info(path: &Path) -> io::Result<FsInfo> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        GetDriveTypeW, GetVolumeInformationW, GetVolumePathNameW,
    };
    const DRIVE_FIXED: u32 = 3;
    let w: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut root = [0u16; 260];
    // SAFETY: `w` is NUL-terminated and `root` holds the length passed.
    if unsafe { GetVolumePathNameW(w.as_ptr(), root.as_mut_ptr(), root.len() as u32) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut name = [0u16; 64];
    let mut serial = 0u32;
    // SAFETY: `root` is NUL-terminated by the call above; the out-pointers are valid, the null ones optional.
    let ok = unsafe {
        GetVolumeInformationW(
            root.as_ptr(),
            std::ptr::null_mut(),
            0,
            &mut serial,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            name.as_mut_ptr(),
            name.len() as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    let len = name.iter().position(|c| *c == 0).unwrap_or(name.len());
    // SAFETY: `root` is NUL-terminated.
    let fixed = unsafe { GetDriveTypeW(root.as_ptr()) } == DRIVE_FIXED;
    Ok(FsInfo {
        dev: u64::from(serial),
        name: String::from_utf16_lossy(&name[..len]).to_lowercase(),
        fixed,
    })
}

/// Local filesystems whose change notifications are reliable.
pub fn allowlisted(info: &FsInfo) -> bool {
    match info.name.as_str() {
        "ext2" | "ext3" | "ext4" | "xfs" | "btrfs" | "zfs" | "f2fs" | "bcachefs" | "tmpfs"
        | "apfs" | "hfs" => true,
        "ntfs" | "refs" => info.fixed,
        _ => false,
    }
}

/// The decision over one `FsInfo` per distinct mount (root first, then the nested ones).
pub fn choose_with(mode: Mode, entries: &[(PathBuf, FsInfo)]) -> Choice {
    let (detector, reason) = match mode {
        Mode::Notifications => (Detector::Notifications, None),
        Mode::Polling => (Detector::Polling, None),
        Mode::Auto => match entries.iter().find(|(_, i)| !allowlisted(i)) {
            Some((p, i)) => (
                Detector::Polling,
                Some(format!(
                    "{}: filesystem {} is not allowlisted",
                    p.display(),
                    i.name
                )),
            ),
            None if entries.is_empty() => {
                (Detector::Polling, Some("filesystem unknown".to_owned()))
            }
            None => (Detector::Notifications, None),
        },
    };
    Choice { detector, reason }
}

/// Stats the root and every directory on another mount; an unreadable one counts as unknown.
pub fn choose(mode: Mode, root: &Path, dirs: &[PathBuf]) -> Choice {
    if mode != Mode::Auto {
        return choose_with(mode, &[]);
    }
    let mut seen = std::collections::HashSet::new();
    let mut entries = vec![];
    for p in std::iter::once(root).chain(dirs.iter().map(PathBuf::as_path)) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if let Ok(m) = std::fs::metadata(p)
                && !seen.insert(m.dev())
            {
                continue;
            }
        }
        let info = fs_info(p).unwrap_or_else(|e| FsInfo {
            dev: 0,
            name: format!("unknown({e})"),
            fixed: false,
        });
        #[cfg(not(unix))]
        if !seen.insert(info.dev) {
            continue;
        }
        entries.push((p.to_path_buf(), info));
    }
    choose_with(mode, &entries)
}

/// The root and every directory that sits on another `st_dev` than its parent, with that device.
pub fn mount_points(root: &Path, devs: &[(PathBuf, u64)]) -> Vec<(PathBuf, u64)> {
    let dev_of: std::collections::HashMap<&Path, u64> =
        devs.iter().map(|(p, d)| (p.as_path(), *d)).collect();
    let mut points: Vec<(PathBuf, u64)> = devs
        .iter()
        .filter(|(p, d)| {
            p == root
                || p.parent()
                    .and_then(|up| dev_of.get(up))
                    .is_some_and(|pd| pd != d)
        })
        .cloned()
        .collect();
    points.sort();
    points
}

/// What a late or lost mount changes: the root's device and filesystem name and the nested mount points.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mounts {
    pub root_fs: Option<(u64, String)>,
    pub points: Vec<(PathBuf, u64)>,
}

/// Stats `root` and `dirs` (blocking): compared between walks, a difference rebuilds the detector.
pub fn mounts(root: &Path, dirs: &[PathBuf]) -> Mounts {
    #[cfg(unix)]
    let devs: Vec<(PathBuf, u64)> = {
        use std::os::unix::fs::MetadataExt;
        std::iter::once(root.to_path_buf())
            .chain(dirs.iter().cloned())
            .filter_map(|p| Some((p.clone(), std::fs::metadata(&p).ok()?.dev())))
            .collect()
    };
    #[cfg(not(unix))]
    let devs: Vec<(PathBuf, u64)> = {
        let _ = dirs;
        vec![(root.to_path_buf(), 0)]
    };
    Mounts {
        root_fs: fs_info(root).ok().map(|i| (i.dev, i.name)),
        points: mount_points(root, &devs),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(dev: u64, name: &str, fixed: bool) -> FsInfo {
        FsInfo {
            dev,
            name: name.into(),
            fixed,
        }
    }

    #[test]
    fn a_nested_mount_is_a_mount_point_until_it_goes_away() {
        let root = PathBuf::from("/lib");
        let dir = |p: &str, d: u64| (PathBuf::from(p), d);
        let with = [
            dir("/lib", 1),
            dir("/lib/a", 1),
            dir("/lib/b", 2),
            dir("/lib/b/c", 2),
        ];
        assert_eq!(
            mount_points(&root, &with),
            [dir("/lib", 1), dir("/lib/b", 2)]
        );
        let gone = [dir("/lib", 1), dir("/lib/a", 1), dir("/lib/b", 1)];
        assert_eq!(mount_points(&root, &gone), [dir("/lib", 1)]);
    }

    #[test]
    fn allowlist_by_filesystem_name() {
        for n in [
            "ext4", "xfs", "btrfs", "zfs", "f2fs", "bcachefs", "tmpfs", "apfs", "hfs",
        ] {
            assert!(allowlisted(&info(1, n, false)), "{n}");
        }
        for n in [
            "nfs",
            "cifs",
            "smb2",
            "fuse",
            "overlayfs",
            "9p",
            "exfat",
            "shfs",
            "mergerfs",
            "ntfs3",
            "unknown(0x1)",
        ] {
            assert!(!allowlisted(&info(1, n, true)), "{n}");
        }
        assert!(allowlisted(&info(1, "ntfs", true)));
        assert!(allowlisted(&info(1, "refs", true)));
        assert!(!allowlisted(&info(1, "ntfs", false)));
        assert!(!allowlisted(&info(1, "refs", false)));
    }

    #[test]
    fn auto_follows_every_mount_and_forced_modes_ignore_them() {
        let e = |p: &str, i: FsInfo| (PathBuf::from(p), i);
        let local = vec![
            e("/lib", info(1, "ext4", false)),
            e("/lib/a", info(2, "xfs", false)),
        ];
        assert_eq!(
            choose_with(Mode::Auto, &local).detector,
            Detector::Notifications
        );
        let nested = vec![
            e("/lib", info(1, "ext4", false)),
            e("/lib/nas", info(2, "nfs", false)),
        ];
        let c = choose_with(Mode::Auto, &nested);
        assert_eq!(c.detector, Detector::Polling);
        let reason = c.reason.unwrap();
        assert!(
            reason.contains("/lib/nas") && reason.contains("nfs"),
            "{reason}"
        );
        let root = vec![e("/lib", info(1, "overlayfs", false))];
        assert_eq!(choose_with(Mode::Auto, &root).detector, Detector::Polling);
        assert_eq!(choose_with(Mode::Auto, &[]).detector, Detector::Polling);
        assert_eq!(
            choose_with(Mode::Notifications, &nested),
            Choice {
                detector: Detector::Notifications,
                reason: None
            }
        );
        assert_eq!(
            choose_with(Mode::Polling, &local).detector,
            Detector::Polling
        );
    }

    #[test]
    fn display_and_parse() {
        assert_eq!(Detector::Polling.to_string(), "polling");
        assert_eq!(Mode::parse("auto"), Some(Mode::Auto));
        assert_eq!(Mode::parse("off"), None);
    }

    #[cfg(unix)]
    #[test]
    fn the_temp_dir_reports_a_filesystem_and_a_fingerprint() {
        let dir = std::env::temp_dir();
        let i = fs_info(&dir).unwrap();
        assert!(!i.name.is_empty());
        assert_eq!(mounts(&dir, &[]).root_fs, Some((i.dev, i.name)));
        assert!(fs_info(Path::new("/nonexistent-fliks-dir")).is_err());
    }
}
