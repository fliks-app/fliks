//! State machine of one watched folder (plan W3, W4, W5): pure, the clock is injected as time since the watcher start.
use super::snapshot::{Snapshot, nfc};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    time::Duration,
};

#[derive(Debug, Clone, Copy)]
pub struct Config {
    pub settle: Duration,
    pub grace: Duration,
    pub burst_cap: Duration,
    pub guard_titles: usize,
    pub guard_ratio: f64,
    /// One minute of the back-off of an incomplete file.
    pub backoff_minute: Duration,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            settle: Duration::from_secs(60),
            grace: Duration::from_secs(300),
            burst_cap: Duration::from_secs(600),
            guard_titles: 20,
            guard_ratio: 0.10,
            backoff_minute: Duration::from_secs(60),
        }
    }
}

/// One `media_files` row of the folder.
#[derive(Debug, Clone)]
pub struct LinkedFile {
    pub file_id: i32,
    pub media_id: i32,
    /// The row's `relativePath` as stored (the map key is its NFC form).
    pub rel: String,
    pub size: i64,
    pub mtime_ms: Option<i64>,
}

#[derive(Debug, Default)]
pub struct Linked {
    pub files: HashMap<String, LinkedFile>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unavailable {
    Unreadable,
    EmptyAgainstDb,
    /// A nested mount seen earlier is gone: the rows below it wait for it.
    MountLost,
    /// Never produced here: the caller reports a walk that outlasted its limit.
    Timeout,
    DanglingLinks,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Move {
    pub file_id: i32,
    pub media_id: i32,
    /// The DB form (`LinkedFile::rel`).
    pub from: String,
    /// As the filesystem returned it.
    pub to: String,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Burst {
    /// New stable files, raw relative paths.
    pub files: Vec<String>,
    pub moves: Vec<Move>,
    /// `(file_id, media_id, DB rel path)`.
    pub removals: Vec<(i32, i32, String)>,
    pub changed: Vec<i32>,
    /// Files still settling or waiting for a retry: a title that has one is not imported whole yet.
    pub waiting: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Ok,
    Unavailable(Unavailable),
    /// Confirmed removals held by the mass-removal guard, in distinct titles.
    Attention {
        removals: usize,
    },
}

struct Cand {
    raw: String,
    size: u64,
    mtime_ms: i64,
    since: Duration,
    ready: bool,
    /// Set for a linked file whose size or mtime moved away from its row.
    changed: Option<i32>,
}

struct Miss {
    lf: LinkedFile,
    id: Option<(u64, u64)>,
    first: Duration,
    walks: u32,
    ripe: bool,
    offered: bool,
}

struct PMove {
    mv: Move,
    to: String,
    taken: bool,
}

struct Retry {
    raw: String,
    size: u64,
    mtime_ms: i64,
    attempt: u32,
    at: Option<Duration>,
    /// Held back for its title's unfinished file: it flushes with the next burst, and blocks nothing.
    held: bool,
}

const BACKOFF_MIN: [u64; 4] = [1, 5, 15, 60];
const BACKOFF_LAST_MIN: u32 = 6 * 60;
/// After this many tries a file that never proves whole waits for a change of its size or mtime.
const MAX_TRIES: u32 = 6;

pub struct Tracker {
    cfg: Config,
    cands: BTreeMap<String, Cand>,
    /// Handed out, held or reported incomplete: not offered again while the stat is unchanged.
    offered: HashMap<String, (u64, i64)>,
    retry: HashMap<String, Retry>,
    miss: BTreeMap<String, Miss>,
    moves: BTreeMap<String, PMove>,
    /// `(dev, ino)` of linked files at their last sighting, for the move by id.
    ids: HashMap<String, (u64, u64)>,
    first: Option<Duration>,
    active: Duration,
    held: Option<usize>,
    /// Titles the admin confirmed: their ripe removals flush at once, whatever the guard says of the others.
    released: BTreeSet<i32>,
    /// The directories whose rows the last walk kept: what shielded them, for the status.
    shields: BTreeMap<String, Unavailable>,
}

fn delay(minute: Duration, attempt: u32) -> Duration {
    let minutes = BACKOFF_MIN
        .get(attempt as usize)
        .map_or(BACKOFF_LAST_MIN, |m| *m as u32);
    minute * minutes
}

/// Why a missing row must not count as removed, and the directory that says so: it is empty (an unmounted share
/// leaves an empty mount point) or sits under a mount that was there before and is gone. Only that title's rows
/// wait; the rest of the folder goes on.
fn shield<'a>(snap: &'a Snapshot, key: &'a str) -> Option<(Unavailable, &'a str)> {
    if let Some(f) = snap.frozen.iter().find(|f| {
        key.strip_prefix(f.as_str())
            .is_some_and(|r| r.starts_with('/'))
    }) {
        return Some((Unavailable::MountLost, f.as_str()));
    }
    let mut dir = key;
    while let Some((up, _)) = dir.rsplit_once('/') {
        if snap.empty_dirs.contains(up) {
            return Some((Unavailable::EmptyAgainstDb, up));
        }
        dir = up;
    }
    None
}

impl Tracker {
    pub fn new(cfg: Config) -> Self {
        Self {
            cfg,
            cands: BTreeMap::new(),
            offered: HashMap::new(),
            retry: HashMap::new(),
            miss: BTreeMap::new(),
            moves: BTreeMap::new(),
            ids: HashMap::new(),
            first: None,
            active: Duration::ZERO,
            held: None,
            released: BTreeSet::new(),
            shields: BTreeMap::new(),
        }
    }

    /// One completed walk. `ids` says whether `(dev, ino)` of the snapshot are trustworthy.
    pub fn observe(
        &mut self,
        now: Duration,
        snap: &Snapshot,
        linked: &Linked,
        ids: bool,
    ) -> Verdict {
        if !snap.readable {
            self.reset_misses();
            return Verdict::Unavailable(Unavailable::Unreadable);
        }
        // A walk with no file while rows are linked is a lost mount; a clean-up goes through the guard.
        if snap.files.is_empty() && !linked.files.is_empty() {
            self.reset_misses();
            return Verdict::Unavailable(Unavailable::EmptyAgainstDb);
        }
        self.shields = linked
            .files
            .keys()
            .filter(|k| !snap.files.contains_key(*k))
            .filter_map(|k| shield(snap, k))
            .map(|(why, dir)| (dir.to_owned(), why))
            .collect();
        self.scan_files(now, snap, linked);
        if snap.complete {
            self.cands.retain(|k, _| snap.files.contains_key(k));
            let same = |k: &String, size: u64, mtime: i64| {
                snap.files
                    .get(k)
                    .is_some_and(|s| s.size == size && s.mtime_ms == mtime)
            };
            self.offered.retain(|k, s| same(k, s.0, s.1));
            self.retry.retain(|k, r| same(k, r.size, r.mtime_ms));
            self.ids.retain(|k, _| linked.files.contains_key(k));
            self.track_removals(now, snap, linked, ids);
        } else {
            for m in self.miss.values_mut() {
                m.walks = 0;
                m.ripe = false;
            }
        }
        self.refresh_guard(linked);
        if snap.dangling.iter().any(|k| linked.files.contains_key(k)) {
            Verdict::Unavailable(Unavailable::DanglingLinks)
        } else if let Some(removals) = self.held {
            Verdict::Attention { removals }
        } else {
            Verdict::Ok
        }
    }

    fn reset_misses(&mut self) {
        self.miss.clear();
        self.held = None;
        self.released.clear();
    }

    fn touch(&mut self, now: Duration) {
        self.active = now;
        self.first.get_or_insert(now);
    }

    /// New and changed files: a candidate is ready once its stat held for `settle` across walks.
    fn scan_files(&mut self, now: Duration, snap: &Snapshot, linked: &Linked) {
        let to: HashSet<String> = self.moves.values().map(|m| m.to.clone()).collect();
        for (key, st) in &snap.files {
            let changed = match linked.files.get(key) {
                Some(lf)
                    if lf.size == st.size as i64
                        && lf.mtime_ms.is_none_or(|m| m == st.mtime_ms) =>
                {
                    self.cands.remove(key);
                    self.offered.remove(key);
                    self.retry.remove(key);
                    self.ids.insert(key.clone(), (st.dev, st.ino));
                    continue;
                }
                Some(lf) => Some(lf.media_id),
                None if to.contains(key) => continue,
                None => None,
            };
            let stamp = (st.size, st.mtime_ms);
            if self.offered.get(key) == Some(&stamp) {
                continue;
            }
            self.offered.remove(key);
            match self.cands.get_mut(key) {
                Some(c) if (c.size, c.mtime_ms) == stamp => {
                    c.changed = changed;
                    if now.saturating_sub(c.since) >= self.cfg.settle {
                        c.ready = true;
                    }
                }
                _ => {
                    let raw = snap.raw.get(key).unwrap_or(key).clone();
                    let cand = Cand {
                        raw,
                        size: st.size,
                        mtime_ms: st.mtime_ms,
                        since: now,
                        ready: false,
                        changed,
                    };
                    self.cands.insert(key.clone(), cand);
                    self.touch(now);
                }
            }
        }
    }

    /// Complete walks only: counts misses, pairs moves, marks the removals that ripened.
    fn track_removals(&mut self, now: Duration, snap: &Snapshot, linked: &Linked, ids: bool) {
        self.moves.retain(|from, m| {
            linked.files.contains_key(from)
                && !snap.files.contains_key(from)
                && snap.files.contains_key(&m.to)
                && !linked.files.contains_key(&m.to)
        });
        self.miss.retain(|k, _| {
            linked.files.contains_key(k)
                && !snap.files.contains_key(k)
                && !snap.dangling.contains(k)
                && !self.moves.contains_key(k)
                && shield(snap, k).is_none()
        });
        let mut created = false;
        for (k, lf) in &linked.files {
            if snap.files.contains_key(k)
                || snap.dangling.contains(k)
                || self.moves.contains_key(k)
                || shield(snap, k).is_some()
            {
                continue;
            }
            let id = self.ids.get(k).copied();
            let m = self.miss.entry(k.clone()).or_insert_with(|| {
                created = true;
                Miss {
                    lf: lf.clone(),
                    id,
                    first: now,
                    walks: 0,
                    ripe: false,
                    offered: false,
                }
            });
            m.walks += 1;
        }
        if created {
            self.touch(now);
        }
        self.pair_moves(now, snap, linked, ids);
        let grace = self.cfg.grace;
        for m in self.miss.values_mut() {
            m.ripe = m.walks >= 2 && now.saturating_sub(m.first) >= grace;
        }
    }

    /// Same size and mtime, then the same `(dev, ino)`, else the only candidate on both sides.
    fn pair_moves(&mut self, now: Duration, snap: &Snapshot, linked: &Linked, ids: bool) {
        let to: HashSet<&String> = self.moves.values().map(|m| &m.to).collect();
        let mut new_by: HashMap<(u64, i64), Vec<&String>> = HashMap::new();
        for (k, s) in &snap.files {
            if !linked.files.contains_key(k) && !to.contains(k) {
                new_by.entry((s.size, s.mtime_ms)).or_default().push(k);
            }
        }
        let stamp = |m: &Miss| m.lf.mtime_ms.map(|t| (m.lf.size as u64, t));
        let mut gone_by: HashMap<(u64, i64), usize> = HashMap::new();
        for m in self.miss.values().filter(|m| !m.offered) {
            if let Some(s) = stamp(m) {
                *gone_by.entry(s).or_default() += 1;
            }
        }
        let mut used: HashSet<&String> = HashSet::new();
        let mut found: Vec<(String, String)> = vec![];
        for (from, m) in self.miss.iter().filter(|(_, m)| !m.offered) {
            let Some(s) = stamp(m) else { continue };
            let Some(news) = new_by.get(&s) else { continue };
            let by_id = match m.id {
                Some((dev, ino)) if ids && ino != 0 => news.iter().copied().find(|n| {
                    let st = &snap.files[*n];
                    !used.contains(*n) && st.dev == dev && st.ino == ino
                }),
                _ => None,
            };
            let only =
                (news.len() == 1 && gone_by[&s] == 1 && !used.contains(news[0])).then(|| news[0]);
            if let Some(n) = by_id.or(only) {
                used.insert(n);
                found.push((from.clone(), n.clone()));
            }
        }
        for (from, to) in found {
            let Some(m) = self.miss.remove(&from) else {
                continue;
            };
            self.cands.remove(&to);
            let raw = snap.raw.get(&to).unwrap_or(&to).clone();
            let mv = Move {
                file_id: m.lf.file_id,
                media_id: m.lf.media_id,
                from: m.lf.rel,
                to: raw,
            };
            self.moves.insert(
                from,
                PMove {
                    mv,
                    to,
                    taken: false,
                },
            );
            self.touch(now);
        }
    }

    fn refresh_guard(&mut self, linked: &Linked) {
        let ripe: BTreeSet<i32> = self
            .miss
            .values()
            .filter(|m| m.ripe && !m.offered)
            .map(|m| m.lf.media_id)
            .collect();
        self.released.retain(|m| ripe.contains(m));
        let total: BTreeSet<i32> = linked.files.values().map(|f| f.media_id).collect();
        let fresh = ripe.difference(&self.released).count();
        let over = fresh > self.cfg.guard_titles
            || fresh as f64 > self.cfg.guard_ratio * total.len() as f64;
        self.held = (fresh > 0 && over).then_some(fresh);
    }

    /// A ripe removal leaves in the next burst unless the guard holds its title.
    fn flushable(&self, m: &Miss) -> bool {
        m.ripe && !m.offered && (self.held.is_none() || self.released.contains(&m.lf.media_id))
    }

    /// The directories whose rows are kept for now (empty, or under a mount that is gone), with why.
    pub fn shielded(&self) -> Vec<(String, Unavailable)> {
        self.shields.iter().map(|(d, w)| (d.clone(), *w)).collect()
    }

    /// Items the next burst would carry (ready files, moves, released removals).
    pub fn pending(&self) -> usize {
        let removals = self.miss.values().filter(|m| self.flushable(m)).count();
        self.cands.values().filter(|c| c.ready).count()
            + self.moves.values().filter(|m| !m.taken).count()
            + removals
    }

    /// New files not yet stable.
    pub fn candidates(&self) -> usize {
        self.cands.values().filter(|c| !c.ready).count()
    }

    pub fn attention(&self) -> Option<usize> {
        self.held
    }

    /// `(media_id, files)` of the removals held by the guard, for the status route.
    pub fn attention_removals(&self) -> Vec<(i32, usize)> {
        if self.held.is_none() {
            return vec![];
        }
        let mut by: BTreeMap<i32, usize> = BTreeMap::new();
        for m in self.miss.values().filter(|m| m.ripe && !m.offered) {
            if !self.released.contains(&m.lf.media_id) {
                *by.entry(m.lf.media_id).or_default() += 1;
            }
        }
        by.into_iter().collect()
    }

    /// The admin confirmed the titles held now, and only those.
    pub fn confirm_removals(&mut self) {
        if self.held.take().is_some() {
            let held: Vec<i32> = self.attention_titles();
            self.released.extend(held);
        }
    }

    fn attention_titles(&self) -> Vec<i32> {
        self.miss
            .values()
            .filter(|m| m.ripe && !m.offered && !self.released.contains(&m.lf.media_id))
            .map(|m| m.lf.media_id)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    /// A burst whose root failed: what it carried is offered again by the next walks.
    pub fn forget(&mut self, files: &[String], moves: &[String], removals: &[String]) {
        for f in files {
            self.offered.remove(&nfc(f));
        }
        for from in moves {
            self.moves.remove(&nfc(from));
        }
        for rel in removals {
            if let Some(m) = self.miss.get_mut(&nfc(rel)) {
                m.offered = false;
            }
        }
    }

    /// Time until the earliest incomplete file comes back for another try.
    pub fn next_retry(&self, now: Duration) -> Option<Duration> {
        self.retry
            .values()
            .filter_map(|r| r.at)
            .map(|at| at.saturating_sub(now))
            .min()
    }

    /// A failed import: the file is not offered again while its size and mtime stay as given.
    pub fn hold(&mut self, rel: &str, size: u64, mtime_ms: i64) {
        let key = nfc(rel);
        self.cands.remove(&key);
        self.retry.remove(&key);
        self.offered.insert(key, (size, mtime_ms));
    }

    /// An `incomplete` skip: re-offered after 1, 5, 15, 60 min, then every 6 h, while the stat holds.
    pub fn incomplete(&mut self, rel: &str, size: u64, mtime_ms: i64, now: Duration) {
        let key = nfc(rel);
        self.cands.remove(&key);
        self.offered.insert(key.clone(), (size, mtime_ms));
        let attempt = match self.retry.get(&key) {
            Some(r) if r.size == size && r.mtime_ms == mtime_ms => r.attempt + 1,
            _ => 0,
        };
        if attempt >= MAX_TRIES {
            self.retry.remove(&key);
            return;
        }
        let retry = Retry {
            raw: rel.to_owned(),
            size,
            mtime_ms,
            attempt,
            at: Some(now + delay(self.cfg.backoff_minute, attempt)),
            held: false,
        };
        self.retry.insert(key, retry);
    }

    /// A file held back with the unfinished files `with` of its title: offered again when the first of them
    /// is, or as a fresh candidate when none is waiting for a retry (it settles with the others).
    pub fn held(&mut self, rel: &str, size: u64, mtime_ms: i64, now: Duration, with: &[String]) {
        let key = nfc(rel);
        self.cands.remove(&key);
        let after = with
            .iter()
            .filter_map(|w| self.retry.get(&nfc(w)))
            .filter(|r| !r.held)
            .filter_map(|r| r.at)
            .map(|at| at.saturating_sub(now))
            .min();
        if let Some(after) = after {
            self.offered.insert(key.clone(), (size, mtime_ms));
            let retry = Retry {
                raw: rel.to_owned(),
                size,
                mtime_ms,
                attempt: 0,
                at: Some(now + after),
                held: true,
            };
            self.retry.insert(key, retry);
        } else {
            self.offered.remove(&key);
            self.retry.remove(&key);
            let cand = Cand {
                raw: rel.to_owned(),
                size,
                mtime_ms,
                since: now,
                ready: false,
                changed: None,
            };
            self.cands.insert(key, cand);
        }
    }

    /// The burst, once quiet for `settle` or `burst_cap` after the first pending item.
    pub fn due(&mut self, now: Duration) -> Option<Burst> {
        let mut again: Vec<String> = self
            .retry
            .iter()
            .filter(|(_, r)| r.at.is_some_and(|a| a <= now))
            .map(|(k, _)| k.clone())
            .collect();
        if !again.is_empty() || !self.cands.is_empty() {
            let more = self
                .retry
                .iter()
                .filter(|(k, r)| r.held && r.at.is_some() && !again.contains(k))
                .map(|(k, _)| k.clone())
                .collect::<Vec<_>>();
            again.extend(more);
        }
        for k in again {
            let Some(r) = self.retry.get_mut(&k) else {
                continue;
            };
            r.at = None;
            let cand = Cand {
                raw: r.raw.clone(),
                size: r.size,
                mtime_ms: r.mtime_ms,
                since: now,
                ready: true,
                changed: None,
            };
            self.offered.remove(&k);
            self.cands.insert(k, cand);
            self.first.get_or_insert(now);
        }
        if self.pending() == 0 {
            return None;
        }
        let quiet = now.saturating_sub(self.active) >= self.cfg.settle;
        let capped = self
            .first
            .is_some_and(|f| now.saturating_sub(f) >= self.cfg.burst_cap);
        if !(quiet || capped || !self.released.is_empty()) {
            return None;
        }
        let mut burst = Burst::default();
        let mut changed = BTreeSet::new();
        let ready: Vec<String> = self
            .cands
            .iter()
            .filter(|(_, c)| c.ready)
            .map(|(k, _)| k.clone())
            .collect();
        for k in ready {
            let Some(c) = self.cands.remove(&k) else {
                continue;
            };
            match c.changed {
                Some(media) => {
                    changed.insert(media);
                }
                None => burst.files.push(c.raw),
            }
            self.offered.insert(k, (c.size, c.mtime_ms));
        }
        burst.files.sort();
        burst.waiting = self
            .cands
            .values()
            .map(|c| c.raw.clone())
            .chain(
                self.retry
                    .values()
                    .filter(|r| r.at.is_some() && !r.held)
                    .map(|r| r.raw.clone()),
            )
            .collect();
        burst.changed = changed.into_iter().collect();
        for m in self.moves.values_mut().filter(|m| !m.taken) {
            m.taken = true;
            burst.moves.push(m.mv.clone());
        }
        let (held, released) = (self.held.is_some(), self.released.clone());
        for m in self.miss.values_mut() {
            if m.ripe && !m.offered && (!held || released.contains(&m.lf.media_id)) {
                m.offered = true;
                burst
                    .removals
                    .push((m.lf.file_id, m.lf.media_id, m.lf.rel.clone()));
            }
        }
        let more = !self.cands.is_empty() || self.moves.values().any(|m| !m.taken);
        self.first = more.then_some(now);
        Some(burst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::libraries::watch::snapshot::Stat;

    const S: u64 = 1_000;

    fn secs(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    fn st(size: u64, mtime_ms: i64, ino: u64) -> Stat {
        Stat {
            size,
            mtime_ms,
            dev: 1,
            ino,
        }
    }

    fn snap(files: &[(&str, Stat)]) -> Snapshot {
        Snapshot {
            files: files.iter().map(|(k, s)| (k.to_string(), *s)).collect(),
            raw: files
                .iter()
                .map(|(k, _)| (k.to_string(), k.to_string()))
                .collect(),
            complete: true,
            readable: true,
            ..Snapshot::default()
        }
    }

    fn row(rel: &str, file: i32, media: i32, size: i64, mtime: i64) -> (String, LinkedFile) {
        let lf = LinkedFile {
            file_id: file,
            media_id: media,
            rel: rel.to_owned(),
            size,
            mtime_ms: Some(mtime),
        };
        (rel.to_owned(), lf)
    }

    fn linked(rows: Vec<(String, LinkedFile)>) -> Linked {
        Linked {
            files: rows.into_iter().collect(),
        }
    }

    type World = (Vec<(String, LinkedFile)>, Vec<(String, Stat)>);

    /// `n` untouched linked titles (so a single removal stays under the guard) plus the given extras.
    fn world(n: i32) -> World {
        let rows = (0..n)
            .map(|i| row(&format!("fill{i}.mkv"), 100 + i, 100 + i, 500, 7))
            .collect();
        let files = (0..n)
            .map(|i| (format!("fill{i}.mkv"), st(500, 7, 1000 + i as u64)))
            .collect();
        (rows, files)
    }

    fn with(base: &[(String, Stat)], extra: &[(&str, Stat)]) -> Snapshot {
        let mut v: Vec<(&str, Stat)> = base.iter().map(|(k, s)| (k.as_str(), *s)).collect();
        v.extend_from_slice(extra);
        snap(&v)
    }

    fn tracker() -> Tracker {
        Tracker::new(Config::default())
    }

    #[test]
    fn a_new_file_is_offered_once_stable_for_the_settle_delay() {
        let mut t = tracker();
        let l = Linked::default();
        let s = snap(&[("a.mkv", st(10, S as i64, 1))]);
        assert_eq!(t.observe(secs(0), &s, &l, true), Verdict::Ok);
        assert_eq!(t.candidates(), 1);
        assert_eq!(t.pending(), 0);
        assert!(t.due(secs(90)).is_none());
        t.observe(secs(30), &s, &l, true);
        assert_eq!(t.pending(), 0);
        t.observe(secs(60), &s, &l, true);
        assert_eq!((t.candidates(), t.pending()), (0, 1));
        let b = t.due(secs(60)).unwrap();
        assert_eq!(b.files, ["a.mkv"]);
        assert!(t.due(secs(500)).is_none());
        t.observe(secs(120), &s, &l, true);
        assert!(t.due(secs(500)).is_none());
    }

    #[test]
    fn an_unchanged_linked_file_does_nothing() {
        let mut t = tracker();
        let l = linked(vec![row("a.mkv", 1, 1, 10, 5)]);
        let s = snap(&[("a.mkv", st(10, 5, 1))]);
        for n in 0..5 {
            assert_eq!(t.observe(secs(n * 100), &s, &l, true), Verdict::Ok);
            assert!(t.due(secs(n * 100)).is_none());
        }
        assert_eq!((t.candidates(), t.pending()), (0, 0));
    }

    #[test]
    fn a_growing_file_restarts_its_settle() {
        let mut t = tracker();
        let l = Linked::default();
        t.observe(secs(0), &snap(&[("a.mkv", st(10, 5, 1))]), &l, true);
        t.observe(secs(50), &snap(&[("a.mkv", st(20, 6, 1))]), &l, true);
        t.observe(secs(100), &snap(&[("a.mkv", st(20, 6, 1))]), &l, true);
        assert_eq!(t.pending(), 0);
        t.observe(secs(110), &snap(&[("a.mkv", st(20, 6, 1))]), &l, true);
        assert_eq!(t.pending(), 1);
        assert_eq!(t.due(secs(110)).unwrap().files, ["a.mkv"]);
    }

    #[test]
    fn a_temporary_renamed_to_its_final_name_is_a_new_path() {
        let mut t = tracker();
        let l = Linked::default();
        t.observe(secs(0), &snap(&[("dl/a.mkv.tmp", st(10, 5, 1))]), &l, true);
        t.observe(secs(70), &snap(&[("dl/a.mkv", st(10, 5, 1))]), &l, true);
        assert_eq!(t.pending(), 0);
        t.observe(secs(130), &snap(&[("dl/a.mkv", st(10, 5, 1))]), &l, true);
        assert_eq!(t.due(secs(130)).unwrap().files, ["dl/a.mkv"]);
    }

    #[test]
    fn a_move_keeps_the_row_when_the_inode_matches() {
        let mut t = tracker();
        let (mut rows, base) = world(30);
        rows.push(row("a/old.mkv", 1, 1, 10, 5));
        let l = linked(rows);
        t.observe(
            secs(0),
            &with(&base, &[("a/old.mkv", st(10, 5, 7))]),
            &l,
            true,
        );
        // A second same-stat file with another inode does not make the pairing ambiguous.
        let s = with(
            &base,
            &[("b/new.mkv", st(10, 5, 7)), ("b/other.mkv", st(10, 5, 9))],
        );
        t.observe(secs(10), &s, &l, true);
        let b = t.due(secs(70)).unwrap();
        let mv = Move {
            file_id: 1,
            media_id: 1,
            from: "a/old.mkv".into(),
            to: "b/new.mkv".into(),
        };
        assert_eq!(b.moves, [mv]);
        assert!(b.removals.is_empty() && b.files.is_empty());
        // Walks before the DB is updated neither repeat the move nor remove the row.
        t.observe(secs(400), &s, &l, true);
        t.observe(secs(500), &s, &l, true);
        let b = t.due(secs(700));
        assert!(b.is_none_or(|b| b.moves.is_empty() && b.removals.is_empty()));
    }

    #[test]
    fn a_move_without_ids_needs_the_unique_candidate() {
        let mut t = tracker();
        let (mut rows, base) = world(30);
        rows.push(row("a/old.mkv", 1, 1, 10, 5));
        let l = linked(rows);
        let s = with(&base, &[("b/new.mkv", st(10, 5, 0))]);
        t.observe(
            secs(0),
            &with(&base, &[("a/old.mkv", st(10, 5, 0))]),
            &l,
            false,
        );
        t.observe(secs(5), &s, &l, false);
        let b = t.due(secs(65)).unwrap();
        assert_eq!(b.moves.len(), 1);
        assert_eq!(b.moves[0].to, "b/new.mkv");
        assert!(b.files.is_empty());
    }

    #[test]
    fn ambiguous_candidates_are_a_removal_plus_imports() {
        let mut t = tracker();
        let (mut rows, base) = world(30);
        rows.push(row("a/old.mkv", 1, 1, 10, 5));
        let l = linked(rows);
        let s = with(
            &base,
            &[("b/x.mkv", st(10, 5, 0)), ("c/y.mkv", st(10, 5, 0))],
        );
        t.observe(secs(0), &s, &l, false);
        t.observe(secs(100), &s, &l, false);
        t.observe(secs(400), &s, &l, false);
        let b = t.due(secs(400)).unwrap();
        assert!(b.moves.is_empty());
        assert_eq!(b.files, ["b/x.mkv", "c/y.mkv"]);
        assert_eq!(b.removals, [(1, 1, "a/old.mkv".to_owned())]);
    }

    #[test]
    fn two_missing_and_two_new_files_of_one_size_and_mtime_are_not_a_move() {
        let mut t = tracker();
        let (mut rows, base) = world(30);
        rows.push(row("a/one.mkv", 1, 1, 10, 5));
        rows.push(row("a/two.mkv", 2, 2, 10, 5));
        let l = linked(rows);
        let s = with(
            &base,
            &[("b/x.mkv", st(10, 5, 0)), ("c/y.mkv", st(10, 5, 0))],
        );
        for at in [0, 100, 400] {
            t.observe(secs(at), &s, &l, false);
        }
        let b = t.due(secs(400)).unwrap();
        assert!(b.moves.is_empty());
        assert_eq!(b.files, ["b/x.mkv", "c/y.mkv"]);
        assert_eq!(b.removals.len(), 2);
    }

    #[test]
    fn an_inode_reused_by_a_different_file_is_not_a_move() {
        let mut t = tracker();
        let (mut rows, base) = world(30);
        rows.push(row("a/old.mkv", 1, 1, 10, 5));
        let l = linked(rows);
        t.observe(
            secs(0),
            &with(&base, &[("a/old.mkv", st(10, 5, 7))]),
            &l,
            true,
        );
        let s = with(&base, &[("b/copy.mkv", st(99, 8, 7))]);
        for at in [10, 100, 400] {
            t.observe(secs(at), &s, &l, true);
        }
        let b = t.due(secs(400)).unwrap();
        assert!(b.moves.is_empty());
        assert_eq!(b.files, ["b/copy.mkv"]);
        assert_eq!(b.removals.len(), 1);
    }

    #[test]
    fn a_case_only_rename_is_a_move() {
        let mut t = tracker();
        let (mut rows, base) = world(30);
        rows.push(row("Dir/Film.mkv", 1, 1, 10, 5));
        let l = linked(rows);
        let s = with(&base, &[("Dir/film.mkv", st(10, 5, 0))]);
        t.observe(secs(0), &s, &l, false);
        let b = t.due(secs(60)).unwrap();
        assert_eq!(b.moves[0].from, "Dir/Film.mkv");
        assert_eq!(b.moves[0].to, "Dir/film.mkv");
    }

    #[test]
    fn a_removal_needs_two_complete_walks_and_the_grace() {
        let mut t = tracker();
        let (mut rows, base) = world(30);
        rows.push(row("gone.mkv", 1, 1, 10, 5));
        let l = linked(rows);
        let s = with(&base, &[]);
        assert_eq!(t.observe(secs(0), &s, &l, true), Verdict::Ok);
        t.observe(secs(100), &s, &l, true);
        assert!(t.due(secs(200)).is_none());
        t.observe(secs(310), &s, &l, true);
        let b = t.due(secs(310)).unwrap();
        assert_eq!(b.removals, [(1, 1, "gone.mkv".to_owned())]);
        t.observe(secs(620), &s, &l, true);
        assert!(t.due(secs(700)).is_none());
    }

    #[test]
    fn a_file_back_inside_the_grace_cancels_its_removal() {
        let mut t = tracker();
        let (mut rows, base) = world(30);
        rows.push(row("a.mkv", 1, 1, 10, 5));
        let l = linked(rows);
        let gone = with(&base, &[]);
        let back = with(&base, &[("a.mkv", st(10, 5, 3))]);
        t.observe(secs(0), &gone, &l, true);
        t.observe(secs(100), &back, &l, true);
        t.observe(secs(200), &gone, &l, true);
        t.observe(secs(310), &gone, &l, true);
        assert!(t.due(secs(400)).is_none());
        t.observe(secs(400), &gone, &l, true);
        assert!(t.due(secs(450)).is_none());
        t.observe(secs(510), &gone, &l, true);
        assert_eq!(t.due(secs(510)).unwrap().removals.len(), 1);
    }

    #[test]
    fn an_unreadable_root_removes_nothing() {
        let mut t = tracker();
        let (rows, base) = world(30);
        let l = linked(rows);
        t.observe(secs(0), &with(&base, &[]), &l, true);
        let down = Snapshot::default();
        for at in [100, 500, 1000, 5000] {
            let v = t.observe(secs(at), &down, &l, true);
            assert_eq!(v, Verdict::Unavailable(Unavailable::Unreadable));
            assert!(t.due(secs(at)).is_none());
        }
    }

    #[test]
    fn an_empty_root_against_linked_files_is_unavailable() {
        let mut t = tracker();
        let (rows, _) = world(30);
        let l = linked(rows);
        let empty = snap(&[]);
        for at in [0, 400, 800] {
            let v = t.observe(secs(at), &empty, &l, true);
            assert_eq!(v, Verdict::Unavailable(Unavailable::EmptyAgainstDb));
            assert!(t.due(secs(at + 100)).is_none());
        }
        // A walk that still finds video files is a clean-up, whatever its size: it goes through the guard.
        let (rows, base) = world(30);
        let l = linked(rows);
        let most = snap(
            &base
                .iter()
                .take(15)
                .map(|(k, s)| (k.as_str(), *s))
                .collect::<Vec<_>>(),
        );
        assert_eq!(t.observe(secs(900), &most, &l, true), Verdict::Ok);
        t.observe(secs(1000), &most, &l, true);
        let v = t.observe(secs(1300), &most, &l, true);
        assert_eq!(v, Verdict::Attention { removals: 15 });
    }

    #[test]
    fn rows_below_an_empty_directory_or_a_lost_mount_are_kept_and_the_rest_goes_on() {
        let mut t = tracker();
        let (mut rows, base) = world(30);
        rows.push(row("disk2/A/a.mkv", 1, 1, 10, 5));
        rows.push(row("disk2/B/b.mkv", 2, 2, 10, 6));
        rows.push(row("Other/o.mkv", 3, 3, 10, 7));
        let l = linked(rows);
        // The share is unmounted: its mount point is an empty directory. The folder is not unavailable.
        let mut s = with(&base, &[("Other/o.mkv", st(10, 7, 0))]);
        s.empty_dirs.insert("disk2".into());
        for at in [0, 100, 400, 1000, 9000] {
            assert_eq!(t.observe(secs(at), &s, &l, true), Verdict::Ok);
            assert!(t.due(secs(at + 50)).is_none_or(|b| b.removals.is_empty()));
        }
        assert_eq!(
            t.shielded(),
            [("disk2".to_owned(), Unavailable::EmptyAgainstDb)]
        );
        // A title outside the shield that really went is still removed meanwhile.
        let gone = with(&base, &[]);
        let mut gone = gone;
        gone.empty_dirs.insert("disk2".into());
        for at in [10_000, 10_100, 10_400] {
            t.observe(secs(at), &gone, &l, true);
        }
        let b = t.due(secs(10_400)).unwrap();
        assert_eq!(b.removals, [(3, 3, "Other/o.mkv".to_owned())]);
        // A mount seen before that is none now, over a directory that still holds other things.
        let mut lost = with(&base, &[("Other/o.mkv", st(10, 7, 0))]);
        lost.frozen.insert("disk2".into());
        for at in [20_000, 20_100, 20_400, 30_000] {
            assert_eq!(t.observe(secs(at), &lost, &l, true), Verdict::Ok);
            assert!(t.due(secs(at + 50)).is_none_or(|b| b.removals.is_empty()));
        }
        assert_eq!(t.shielded(), [("disk2".to_owned(), Unavailable::MountLost)]);
        // The mount is back with only one title gone: a plain removal again.
        let back = with(
            &base,
            &[
                ("disk2/A/a.mkv", st(10, 5, 0)),
                ("Other/o.mkv", st(10, 7, 0)),
            ],
        );
        for at in [40_000, 40_100, 40_400] {
            t.observe(secs(at), &back, &l, true);
        }
        assert_eq!(t.due(secs(40_400)).unwrap().removals.len(), 1);
        assert!(t.shielded().is_empty());
    }

    #[test]
    fn a_deleted_title_folder_is_still_a_removal() {
        let mut t = tracker();
        let (mut rows, base) = world(30);
        rows.push(row("Gone/a.mkv", 1, 1, 10, 5));
        let l = linked(rows);
        let s = with(&base, &[]);
        for at in [0, 100, 400] {
            assert_eq!(t.observe(secs(at), &s, &l, true), Verdict::Ok);
        }
        assert_eq!(t.due(secs(400)).unwrap().removals.len(), 1);
    }

    #[test]
    fn a_dangling_link_is_never_removed() {
        let mut t = tracker();
        let (mut rows, base) = world(30);
        rows.push(row("link.mkv", 1, 1, 10, 5));
        let l = linked(rows);
        let mut s = with(&base, &[]);
        s.dangling.insert("link.mkv".into());
        for at in [0, 100, 400, 1000] {
            let v = t.observe(secs(at), &s, &l, true);
            assert_eq!(v, Verdict::Unavailable(Unavailable::DanglingLinks));
            assert!(t.due(secs(at + 100)).is_none());
        }
    }

    #[test]
    fn an_incomplete_walk_resets_the_miss_count() {
        let mut t = tracker();
        let (mut rows, base) = world(30);
        rows.push(row("a.mkv", 1, 1, 10, 5));
        let l = linked(rows);
        let ok = with(&base, &[]);
        let mut partial = with(&base, &[]);
        partial.complete = false;
        t.observe(secs(0), &ok, &l, true);
        t.observe(secs(200), &partial, &l, true);
        t.observe(secs(400), &ok, &l, true);
        assert!(t.due(secs(500)).is_none());
        t.observe(secs(500), &ok, &l, true);
        assert_eq!(t.due(secs(500)).unwrap().removals.len(), 1);
    }

    #[test]
    fn a_mass_removal_is_held_until_confirmed() {
        let mut t = tracker();
        let (rows, base) = world(60);
        let l = linked(rows);
        let s = snap(
            &base
                .iter()
                .skip(25)
                .map(|(k, s)| (k.as_str(), *s))
                .collect::<Vec<_>>(),
        );
        t.observe(secs(0), &s, &l, true);
        t.observe(secs(100), &s, &l, true);
        let v = t.observe(secs(400), &s, &l, true);
        assert_eq!(v, Verdict::Attention { removals: 25 });
        assert_eq!(t.attention(), Some(25));
        assert_eq!(t.pending(), 0);
        assert!(t.due(secs(5000)).is_none());
        t.confirm_removals();
        assert_eq!(t.attention(), None);
        let b = t.due(secs(5000)).unwrap();
        assert_eq!(b.removals.len(), 25);
        assert_eq!(t.observe(secs(5100), &s, &l, true), Verdict::Ok);
    }

    fn held_by(t: &mut Tracker, l: &Linked, s: &Snapshot, from: u64) {
        for at in [from, from + 100, from + 400] {
            t.observe(secs(at), s, l, true);
        }
    }

    #[test]
    fn a_confirmation_does_not_outlive_the_removals_the_admin_saw() {
        let mut t = tracker();
        let (rows, base) = world(60);
        let l = linked(rows);
        let keep = |skip: usize, take: usize| {
            snap(
                &base
                    .iter()
                    .skip(skip)
                    .take(take)
                    .map(|(k, s)| (k.as_str(), *s))
                    .collect::<Vec<_>>(),
            )
        };
        // 25 titles are held and confirmed, then the mount flaps and the walk reads nothing.
        held_by(&mut t, &l, &keep(25, 60), 0);
        assert_eq!(t.attention(), Some(25));
        t.confirm_removals();
        let down = Snapshot::default();
        t.observe(secs(1000), &down, &l, true);
        // Later a different mass loss must be held again, not flushed unguarded.
        held_by(&mut t, &l, &keep(0, 30), 2000);
        assert_eq!(t.attention(), Some(30));
        assert!(t.due(secs(9000)).is_none_or(|b| b.removals.is_empty()));
    }

    #[test]
    fn a_confirmation_releases_the_titles_it_listed_and_holds_the_titles_that_came_later() {
        let mut t = tracker();
        let (rows, base) = world(60);
        let l = linked(rows);
        let keep = |skip: usize| {
            snap(
                &base
                    .iter()
                    .skip(skip)
                    .map(|(k, s)| (k.as_str(), *s))
                    .collect::<Vec<_>>(),
            )
        };
        held_by(&mut t, &l, &keep(25), 0);
        t.confirm_removals();
        // Ten more titles ripen after the confirmation: the first 25 leave, the new ten stay held.
        held_by(&mut t, &l, &keep(35), 1000);
        let b = t.due(secs(9000)).unwrap();
        assert_eq!(b.removals.len(), 25);
        assert_eq!(t.attention(), Some(10));
    }

    #[test]
    fn a_burst_whose_root_failed_is_offered_again() {
        let mut t = tracker();
        let (mut rows, base) = world(30);
        rows.push(row("a/gone.mkv", 900, 900, 10, 5));
        rows.push(row("a/old.mkv", 901, 901, 20, 6));
        let l = linked(rows);
        let s = with(
            &base,
            &[("new.mkv", st(30, 7, 0)), ("b/moved.mkv", st(20, 6, 0))],
        );
        for at in [0, 100, 400] {
            t.observe(secs(at), &s, &l, false);
        }
        let b = t.due(secs(400)).unwrap();
        assert_eq!((b.files.len(), b.moves.len(), b.removals.len()), (1, 1, 1));
        t.forget(
            &b.files,
            &[b.moves[0].from.clone()],
            &[b.removals[0].2.clone()],
        );
        for at in [500, 600, 1000] {
            t.observe(secs(at), &s, &l, false);
        }
        let again = t.due(secs(1000)).unwrap();
        assert_eq!(
            (again.files.len(), again.moves.len(), again.removals.len()),
            (1, 1, 1)
        );
    }

    #[test]
    fn a_busy_folder_flushes_at_the_burst_cap() {
        let mut t = tracker();
        let l = Linked::default();
        let mut files: Vec<(String, Stat)> = vec![];
        let mut flushed = None;
        for step in 0..=24u64 {
            let at = secs(step * 30);
            files.push((format!("f{step}.mkv"), st(10, step as i64, step + 1)));
            let s = snap(
                &files
                    .iter()
                    .map(|(k, s)| (k.as_str(), *s))
                    .collect::<Vec<_>>(),
            );
            t.observe(at, &s, &l, true);
            if let Some(b) = t.due(at) {
                flushed = Some((at, b));
                break;
            }
        }
        let (at, b) = flushed.unwrap();
        assert_eq!(at, secs(600));
        assert!(!b.files.is_empty());
    }

    #[test]
    fn an_incomplete_file_comes_back_with_a_backoff() {
        let mut t = tracker();
        let l = Linked::default();
        let s = snap(&[("a.mkv", st(10, 5, 1))]);
        t.observe(secs(0), &s, &l, true);
        t.observe(secs(60), &s, &l, true);
        assert_eq!(t.due(secs(60)).unwrap().files, ["a.mkv"]);
        let mut at = 60;
        for wait in [60, 300, 900, 3600, 6 * 3600, 6 * 3600] {
            t.incomplete("a.mkv", 10, 5, secs(at));
            t.observe(secs(at + 10), &s, &l, true);
            assert!(t.due(secs(at + wait - 1)).is_none(), "{wait}");
            at += wait;
            assert_eq!(t.due(secs(at)).unwrap().files, ["a.mkv"], "{wait}");
        }
    }

    #[test]
    fn an_incomplete_file_gives_up_after_its_tries_until_it_changes() {
        let mut t = tracker();
        let l = Linked::default();
        let s = snap(&[("a.mkv", st(10, 5, 1))]);
        t.observe(secs(0), &s, &l, true);
        t.observe(secs(60), &s, &l, true);
        t.due(secs(60)).unwrap();
        let mut at = 60;
        for _ in 0..MAX_TRIES {
            t.incomplete("a.mkv", 10, 5, secs(at));
            at += 7 * 3600;
            assert!(t.due(secs(at)).is_some());
        }
        t.incomplete("a.mkv", 10, 5, secs(at));
        for _ in 0..3 {
            at += 7 * 3600;
            t.observe(secs(at), &s, &l, true);
            assert!(t.due(secs(at)).is_none());
        }
        let grown = snap(&[("a.mkv", st(11, 6, 1))]);
        t.observe(secs(at + 100), &grown, &l, true);
        t.observe(secs(at + 200), &grown, &l, true);
        assert_eq!(t.due(secs(at + 200)).unwrap().files, ["a.mkv"]);
    }

    #[test]
    fn a_settled_file_of_a_title_with_an_unfinished_one_waits_and_comes_back_with_it() {
        let mut t = tracker();
        let l = Linked::default();
        let s = snap(&[("a.mp3", st(10, 5, 1)), ("b.mp3", st(11, 5, 2))]);
        t.observe(secs(0), &s, &l, true);
        t.observe(secs(60), &s, &l, true);
        assert_eq!(t.due(secs(60)).unwrap().files, ["a.mp3", "b.mp3"]);
        t.incomplete("b.mp3", 11, 5, secs(60));
        t.held("a.mp3", 10, 5, secs(60), &["b.mp3".into()]);
        t.observe(secs(70), &s, &l, true);
        assert!(t.due(secs(119)).is_none());
        let burst = t.due(secs(120)).unwrap();
        assert_eq!(burst.files, ["a.mp3", "b.mp3"]);
        assert!(burst.waiting.is_empty());
    }

    #[test]
    fn a_held_file_flushes_with_the_next_burst_and_blocks_nothing() {
        let mut t = tracker();
        let l = Linked::default();
        let s = snap(&[("a.mp3", st(10, 5, 1)), ("b.mp3", st(11, 5, 2))]);
        t.observe(secs(0), &s, &l, true);
        t.observe(secs(60), &s, &l, true);
        t.due(secs(60)).unwrap();
        t.incomplete("b.mp3", 11, 5, secs(60));
        t.held("a.mp3", 10, 5, secs(60), &["b.mp3".into()]);
        let grown = snap(&[("a.mp3", st(10, 5, 1)), ("b.mp3", st(12, 6, 2))]);
        t.observe(secs(70), &grown, &l, true);
        t.observe(secs(130), &grown, &l, true);
        let burst = t.due(secs(130)).unwrap();
        assert_eq!(burst.files, ["a.mp3", "b.mp3"]);
        assert!(burst.waiting.is_empty());
    }

    #[test]
    fn a_file_held_for_a_title_whose_unfinished_file_gave_up_is_offered_again_at_once() {
        let mut t = tracker();
        let l = Linked::default();
        let s = snap(&[("a.mp3", st(10, 5, 1))]);
        t.observe(secs(0), &s, &l, true);
        t.observe(secs(60), &s, &l, true);
        t.due(secs(60)).unwrap();
        t.held("a.mp3", 10, 5, secs(60), &[]);
        t.observe(secs(70), &s, &l, true);
        t.observe(secs(140), &s, &l, true);
        assert_eq!(t.due(secs(140)).unwrap().files, ["a.mp3"]);
    }

    #[test]
    fn files_still_settling_are_waiting_in_the_burst() {
        let mut t = tracker();
        let l = Linked::default();
        let first = snap(&[("a.mp3", st(10, 5, 1))]);
        t.observe(secs(0), &first, &l, true);
        let both = snap(&[("a.mp3", st(10, 5, 1)), ("b.mp3", st(3, 9, 2))]);
        t.observe(secs(60), &both, &l, true);
        let burst = t.due(secs(600)).unwrap();
        assert_eq!(burst.files, ["a.mp3"]);
        assert_eq!(burst.waiting, ["b.mp3"]);
    }

    #[test]
    fn an_incomplete_file_that_changed_is_not_retried() {
        let mut t = tracker();
        let l = Linked::default();
        let s = snap(&[("a.mkv", st(10, 5, 1))]);
        t.observe(secs(0), &s, &l, true);
        t.observe(secs(60), &s, &l, true);
        t.due(secs(60)).unwrap();
        t.incomplete("a.mkv", 10, 5, secs(60));
        t.observe(secs(70), &snap(&[("a.mkv", st(30, 9, 1))]), &l, true);
        assert!(t.due(secs(130)).is_none());
        t.observe(secs(130), &snap(&[("a.mkv", st(30, 9, 1))]), &l, true);
        assert_eq!(t.due(secs(130)).unwrap().files, ["a.mkv"]);
    }

    #[test]
    fn an_offered_path_is_not_offered_again_until_it_changes_or_is_linked() {
        let mut t = tracker();
        let mut l = Linked::default();
        let s = snap(&[("a.mkv", st(10, 5, 1))]);
        t.observe(secs(0), &s, &l, true);
        t.observe(secs(60), &s, &l, true);
        assert_eq!(t.due(secs(60)).unwrap().files, ["a.mkv"]);
        for at in [120, 1000, 10_000, 100_000] {
            t.observe(secs(at), &s, &l, true);
            assert!(t.due(secs(at + 100)).is_none());
            assert_eq!((t.candidates(), t.pending()), (0, 0));
        }
        // Linked, then unlinked again at the same stat: a new life, offered afresh.
        l.files.extend([row("a.mkv", 1, 1, 10, 5)]);
        t.observe(secs(200_000), &s, &l, true);
        l.files.clear();
        t.observe(secs(200_100), &s, &l, true);
        t.observe(secs(200_200), &s, &l, true);
        assert_eq!(t.due(secs(200_200)).unwrap().files, ["a.mkv"]);
    }

    #[test]
    fn the_held_removals_are_listed_per_title() {
        let mut t = tracker();
        let (mut rows, base) = world(60);
        // Two files of the first title.
        rows.push(row("extra.mkv", 500, 100, 5, 5));
        let l = linked(rows);
        let s = snap(
            &base
                .iter()
                .skip(25)
                .map(|(k, s)| (k.as_str(), *s))
                .collect::<Vec<_>>(),
        );
        for at in [0, 100, 400] {
            t.observe(secs(at), &s, &l, true);
        }
        let held = t.attention_removals();
        assert_eq!(held.len(), 25);
        assert_eq!(held[0], (100, 2));
        assert_eq!(held[1], (101, 1));
        t.confirm_removals();
        assert!(t.attention_removals().is_empty());
    }

    #[test]
    fn a_held_file_stays_out_until_its_stat_changes() {
        let mut t = tracker();
        let l = Linked::default();
        let s = snap(&[("a.mkv", st(10, 5, 1))]);
        t.observe(secs(0), &s, &l, true);
        t.observe(secs(60), &s, &l, true);
        t.due(secs(60)).unwrap();
        t.hold("a.mkv", 10, 5);
        for at in [200, 1000, 5000] {
            t.observe(secs(at), &s, &l, true);
            assert!(t.due(secs(at + 100)).is_none());
        }
        let grown = snap(&[("a.mkv", st(11, 5, 1))]);
        t.observe(secs(6000), &grown, &l, true);
        t.observe(secs(6060), &grown, &l, true);
        assert_eq!(t.due(secs(6060)).unwrap().files, ["a.mkv"]);
        // A hold placed before the file was ever offered keeps it out as well.
        t.hold("b.mkv", 1, 1);
        let b = snap(&[("b.mkv", st(1, 1, 2))]);
        t.observe(secs(7000), &b, &l, true);
        t.observe(secs(7100), &b, &l, true);
        assert!(t.due(secs(7200)).is_none());
        // The file going away clears the hold.
        t.observe(secs(7300), &snap(&[]), &l, true);
        t.observe(secs(7400), &b, &l, true);
        t.observe(secs(7500), &b, &l, true);
        assert_eq!(t.due(secs(7500)).unwrap().files, ["b.mkv"]);
    }

    #[test]
    fn a_linked_file_that_changed_is_reported_once() {
        let mut t = tracker();
        let mut l = linked(vec![row("a.mkv", 1, 42, 10, 5)]);
        let s = snap(&[("a.mkv", st(20, 6, 1))]);
        t.observe(secs(0), &s, &l, true);
        t.observe(secs(60), &s, &l, true);
        let b = t.due(secs(60)).unwrap();
        assert_eq!(b.changed, [42]);
        assert!(b.files.is_empty());
        t.observe(secs(200), &s, &l, true);
        assert!(t.due(secs(400)).is_none());
        l.files.get_mut("a.mkv").unwrap().size = 20;
        l.files.get_mut("a.mkv").unwrap().mtime_ms = Some(6);
        t.observe(secs(500), &s, &l, true);
        let s2 = snap(&[("a.mkv", st(30, 7, 1))]);
        t.observe(secs(600), &s2, &l, true);
        t.observe(secs(660), &s2, &l, true);
        assert_eq!(t.due(secs(660)).unwrap().changed, [42]);
    }

    #[test]
    fn a_hold_matches_the_nfc_form_of_the_path() {
        let mut t = tracker();
        let l = Linked::default();
        let s = snap(&[("Caf\u{e9}.mkv", st(10, 5, 1))]);
        t.observe(secs(0), &s, &l, true);
        t.hold("Cafe\u{301}.mkv", 10, 5);
        t.observe(secs(100), &s, &l, true);
        assert_eq!((t.candidates(), t.pending()), (0, 0));
    }
}
