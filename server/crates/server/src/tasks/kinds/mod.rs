//! The kinds registry (D5): one file per family lists its kinds; this file only joins the families.
use super::{
    TaskError,
    exec::TaskCtx,
    model::{TaskRow, band},
    store::Ended,
};
use crate::state::AppState;
use fliks_engine_core::api::{JobRequest, JobResult};
use futures_util::future::BoxFuture;
use serde_json::Value;
use std::{borrow::Cow, collections::HashMap, sync::OnceLock};

mod books;
mod comics;
mod email;
mod import;
mod importers;
mod karaoke;
mod livetv;
mod lyrics;
mod media;
mod person;
mod subtitles;
mod system;
mod worker;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Executor {
    Server,
    Engine,
    Worker,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limit {
    One,
    N(u32),
    Unlimited,
}

impl Limit {
    pub fn cap(self) -> u32 {
        match self {
            Self::One => 1,
            Self::N(n) => n,
            Self::Unlimited => u32::MAX,
        }
    }
}

/// What a task does under the global pause (D9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exemption {
    Never,
    WhenManual,
    /// The import root of a finished download.
    WhenDownload,
    Always,
}

/// What a second request for an active task does (D6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dup {
    Join,
    Rerun,
    Ignore,
    Refuse,
}

#[derive(Debug, Clone, Copy)]
pub struct Duplicates {
    pub tick: Dup,
    pub route: Dup,
    pub running: Dup,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Restart {
    Resume,
    Fail,
    Rollback,
}

pub type Body = fn(TaskCtx) -> BoxFuture<'static, Result<Option<Value>, TaskError>>;
/// The legacy activity `(type, id)` of a task; `None` when 7.4.0 showed no entry for it.
pub type ActivityIdent = fn(&TaskRow) -> Option<(String, String)>;
/// The one engine job of an `engine` task.
pub type EngineRequest = fn(&TaskRow) -> Result<JobRequest, String>;
/// What an `engine` task does with its job's result; the returned value becomes the task's `result`.
pub type EngineDone =
    fn(TaskCtx, JobResult) -> BoxFuture<'static, Result<Option<Value>, TaskError>>;

/// What a kind does once a row of it really ended (state final, children ended), before the end is announced.
pub type EndHook = fn(AppState, Ended) -> BoxFuture<'static, ()>;

/// A kind is declared once; every attribute is read, none duplicated at call sites.
#[derive(Clone)]
pub struct Kind {
    pub name: &'static str,
    pub executor: Executor,
    pub body: Option<Body>,
    /// `engine` kinds: the job to submit and what to do with its result.
    pub request: Option<EngineRequest>,
    pub done: Option<EngineDone>,
    /// The legacy `(type, id)` of the task's `/api/system/activity` entry; none without it.
    pub activity: Option<ActivityIdent>,
    /// The lane of a task from its kind name and payload.
    pub lane: fn(&str, &Value) -> String,
    pub limit: Limit,
    /// The lane's slots hold engine jobs the engine itself holds under a playback: only live tasks at least as
    /// urgent as a candidate count against it, as in the engine's own pump.
    pub urgency_slots: bool,
    pub dedupe: fn(&Value) -> Option<String>,
    pub priority: i32,
    pub pausable: bool,
    pub stoppable: bool,
    pub interruptible: bool,
    /// The body returns on `ctx.cancel` by itself: a stop never aborts it mid-await.
    pub cooperative: bool,
    pub exemption: Exemption,
    /// Children copy their parent's exemption.
    pub exempt_inherited: bool,
    pub dup: Duplicates,
    /// A joined task's `notBefore` moves to the later of the two.
    pub rearms: bool,
    pub merge: fn(&Value, &Value) -> Value,
    /// Whether a request joining a running task (old payload, new payload) needs the run done again.
    pub outdates: fn(&Value, &Value) -> bool,
    /// Waits before each automatic retry of a failed body; empty fails at once.
    pub retry_delays: &'static [u64],
    pub on_restart: Restart,
    /// With `Restart::Resume`: whether this row resumes; the others restart like `Restart::Fail` (a row whose
    /// body ended keeps waiting for its descendants).
    pub resumes: fn(&TaskRow) -> bool,
    /// The dedupe key is freed when the body ends, so the next request does not wait for the children.
    pub release_key_at_children: bool,
    /// Set: a root counts its children once their own body ended, the rest is finalising.
    pub main_phase: Option<&'static str>,
    /// What stopping a root of this kind keeps; bulk roots without one use the generic note.
    pub stop_note: Option<&'static str>,
    pub category: &'static str,
    pub unit: Option<&'static str>,
    /// Names `/api/commands` shows; empty is the kind's own name.
    pub legacy_names: &'static [&'static str],
    /// Its rows appear in `/api/commands` and fire `command.*` events.
    pub legacy_producer: bool,
    /// Deleted when it ends unless it failed.
    pub internal: bool,
    /// Runs when a row of the kind ends; the domain events of an import fire here.
    pub on_end: Option<EndHook>,
    /// Sums the results of the root's `done` children into `result.counts` before retention deletes them.
    pub rollup: Option<fn(&[Value]) -> Value>,
}

pub fn own_lane(kind: &str, _: &Value) -> String {
    kind.to_owned()
}

pub fn no_dedupe(_: &Value) -> Option<String> {
    None
}

pub fn replace(_old: &Value, new: &Value) -> Value {
    new.clone()
}

impl Kind {
    /// The wait before the automatic retry of `row` after `e`; `None` when it failed for good.
    pub fn next_attempt(&self, row: &TaskRow, e: &TaskError) -> Option<u64> {
        if !matches!(e, TaskError::Failed(_) | TaskError::Db(_)) {
            return None;
        }
        let n = usize::try_from(row.attempt).ok()?;
        self.retry_delays.get(n).copied()
    }

    /// A server kind with today's scheduled-job defaults; families override with struct update.
    pub fn server(name: &'static str, category: &'static str) -> Self {
        Self {
            name,
            executor: Executor::Server,
            body: None,
            request: None,
            done: None,
            activity: None,
            lane: own_lane,
            limit: Limit::One,
            urgency_slots: false,
            dedupe: no_dedupe,
            priority: band::NORMAL,
            pausable: false,
            stoppable: true,
            interruptible: false,
            cooperative: false,
            exemption: Exemption::Never,
            exempt_inherited: true,
            dup: Duplicates {
                tick: Dup::Ignore,
                route: Dup::Refuse,
                running: Dup::Ignore,
            },
            rearms: false,
            merge: replace,
            outdates: |_, _| false,
            retry_delays: &[],
            on_restart: Restart::Resume,
            resumes: |_| true,
            release_key_at_children: false,
            main_phase: None,
            stop_note: None,
            category,
            unit: None,
            legacy_names: &[],
            legacy_producer: false,
            internal: false,
            on_end: None,
            rollup: None,
        }
    }

    /// A kind that is exactly one engine job; the `engine` lane holds two, as the engine does.
    pub fn engine(name: &'static str, category: &'static str) -> Self {
        Self {
            executor: Executor::Engine,
            lane: |_, _| "engine".to_owned(),
            limit: Limit::N(2),
            urgency_slots: true,
            dup: Duplicates {
                tick: Dup::Join,
                route: Dup::Join,
                running: Dup::Join,
            },
            ..Self::server(name, category)
        }
    }
}

/// The bulk jobs whose root 7.4.0 listed as an activity entry named after the job.
pub const BULK_ACTIVITY: [&str; 9] = [
    "RefreshMetadata",
    "RefreshMissingMetadata",
    "RescanAll",
    "RescanMissingFiles",
    "RescanStaleProbes",
    "GenerateSprites",
    "GenerateMissingSprites",
    "DetectMarkers",
    "DetectMissingMarkers",
];

struct Registry {
    kinds: Vec<Kind>,
    by_name: HashMap<&'static str, usize>,
}

fn registry() -> &'static Registry {
    static REGISTRY: OnceLock<Registry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let mut kinds: Vec<Kind> = [
            system::kinds(),
            media::kinds(),
            import::kinds(),
            livetv::kinds(),
            importers::kinds(),
            worker::kinds(),
            books::kinds(),
            comics::kinds(),
            email::kinds(),
            person::kinds(),
            lyrics::kinds(),
            subtitles::kinds(),
            karaoke::kinds(),
        ]
        .concat();
        for k in kinds.iter_mut().filter(|k| BULK_ACTIVITY.contains(&k.name)) {
            k.activity = Some(|r| Some((r.kind.clone(), r.kind.clone())));
        }
        let by_name = kinds.iter().enumerate().map(|(i, k)| (k.name, i)).collect();
        Registry { kinds, by_name }
    })
}

pub fn lookup(name: &str) -> Option<&'static Kind> {
    let r = registry();
    r.by_name.get(name).map(|&i| &r.kinds[i])
}

pub fn all() -> &'static [Kind] {
    &registry().kinds
}

/// Names whose queued rows the dispatcher starts.
pub fn dispatched() -> &'static [String] {
    static NAMES: OnceLock<Vec<String>> = OnceLock::new();
    NAMES.get_or_init(|| {
        all()
            .iter()
            .filter(|k| matches!(k.executor, Executor::Server | Executor::Engine))
            .map(|k| k.name.to_owned())
            .collect()
    })
}

/// Names of every kind of the registry; a row of another name is of a kind this build does not know.
pub fn names() -> Vec<String> {
    all().iter().map(|k| k.name.to_owned()).collect()
}

/// Every name `/api/commands` projects.
pub fn legacy_names() -> Vec<String> {
    all()
        .iter()
        .filter(|k| k.legacy_producer)
        .flat_map(|k| {
            let own: Cow<[&str]> = if k.legacy_names.is_empty() {
                Cow::Owned(vec![k.name])
            } else {
                Cow::Borrowed(k.legacy_names)
            };
            own.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique_and_found() {
        let names: std::collections::HashSet<_> = all().iter().map(|k| k.name).collect();
        assert_eq!(names.len(), all().len());
        assert!(lookup("Backup").is_some_and(|k| k.executor == Executor::Server));
        assert!(lookup("OrphanImport").is_none());
        assert!(lookup("RescanAll").is_some_and(|k| k.pausable));
        assert!(lookup("Nope").is_none());
    }

    #[test]
    fn only_the_producers_of_7_4_0_are_legacy() {
        let names = legacy_names();
        for n in [
            "Backup",
            "UpdatePlugins",
            "RescanAll",
            "RescanStaleProbes",
            "IntroDetection",
            "ImportWatchHistory",
            "ImportSeerrRequests",
            "LiveTvSourceSync",
        ] {
            assert!(names.iter().any(|x| x == n), "{n} is a legacy producer");
        }
        for n in [
            "Reprobe",
            "ImportSonarrFollowUp",
            "ImportLidarrFollowUp",
            "Rescan",
            "Identify",
            "SourceScan",
            "optimize",
        ] {
            assert!(!names.iter().any(|x| x == n), "{n} is not");
        }
    }

    #[test]
    fn only_server_kinds_are_dispatched() {
        assert!(dispatched().contains(&"Backup".to_owned()));
        assert!(!dispatched().contains(&"optimize".to_owned()));
    }
}
