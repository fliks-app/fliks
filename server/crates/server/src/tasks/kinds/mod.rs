//! The kinds registry (D5): one file per family lists its kinds; this file only joins the families.
use super::{TaskError, exec::TaskCtx, model::band};
use futures_util::future::BoxFuture;
use serde_json::Value;
use std::{borrow::Cow, collections::HashMap, sync::OnceLock};

mod system;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Executor {
    Server,
    Engine,
    Worker,
    /// Rows written by code that has not moved yet: never dispatched, failed at boot.
    External,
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

/// A kind is declared once; every attribute is read, none duplicated at call sites.
#[derive(Clone)]
pub struct Kind {
    pub name: &'static str,
    pub executor: Executor,
    pub body: Option<Body>,
    /// The lane of a task from its kind name and payload.
    pub lane: fn(&str, &Value) -> String,
    pub limit: Limit,
    pub dedupe: fn(&Value) -> Option<String>,
    pub priority: i32,
    pub pausable: bool,
    pub stoppable: bool,
    pub interruptible: bool,
    pub exemption: Exemption,
    /// Children copy their parent's exemption.
    pub exempt_inherited: bool,
    pub dup: Duplicates,
    /// A joined task's `notBefore` moves to the later of the two.
    pub rearms: bool,
    pub merge: fn(&Value, &Value) -> Value,
    /// Waits before each automatic retry of a failed body; empty fails at once.
    pub retry_delays: &'static [u64],
    pub on_restart: Restart,
    pub main_phase: Option<&'static str>,
    pub category: &'static str,
    pub label_key: &'static str,
    pub unit: Option<&'static str>,
    /// Names `/api/commands` shows; empty is the kind's own name.
    pub legacy_names: &'static [&'static str],
    /// Its rows appear in `/api/commands` and fire `command.*` events.
    pub legacy_producer: bool,
    /// Deleted when it ends unless it failed.
    pub internal: bool,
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
    /// A server kind with today's scheduled-job defaults; families override with struct update.
    pub fn server(name: &'static str, category: &'static str, label_key: &'static str) -> Self {
        Self {
            name,
            executor: Executor::Server,
            body: None,
            lane: own_lane,
            limit: Limit::One,
            dedupe: no_dedupe,
            priority: band::NORMAL,
            pausable: false,
            stoppable: true,
            interruptible: false,
            exemption: Exemption::Never,
            exempt_inherited: true,
            dup: Duplicates {
                tick: Dup::Ignore,
                route: Dup::Refuse,
                running: Dup::Ignore,
            },
            rearms: false,
            merge: replace,
            retry_delays: &[],
            on_restart: Restart::Resume,
            main_phase: None,
            category,
            label_key,
            unit: None,
            legacy_names: &[],
            legacy_producer: true,
            internal: false,
        }
    }

    /// A kind whose writers have not moved: `can.*` all false, failed at boot.
    pub fn external(name: &'static str, category: &'static str, label_key: &'static str) -> Self {
        Self {
            executor: Executor::External,
            stoppable: false,
            on_restart: Restart::Fail,
            ..Self::server(name, category, label_key)
        }
    }

    pub fn is_external(&self) -> bool {
        self.executor == Executor::External
    }
}

struct Registry {
    kinds: Vec<Kind>,
    by_name: HashMap<&'static str, usize>,
}

fn registry() -> &'static Registry {
    static REGISTRY: OnceLock<Registry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let kinds: Vec<Kind> = system::kinds();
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
            .filter(|k| k.executor == Executor::Server)
            .map(|k| k.name.to_owned())
            .collect()
    })
}

pub fn external_names() -> Vec<String> {
    all()
        .iter()
        .filter(|k| k.is_external())
        .map(|k| k.name.to_owned())
        .collect()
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
        assert!(lookup("RescanAll").is_some_and(|k| k.is_external() && !k.stoppable));
        assert!(lookup("Nope").is_none());
    }

    #[test]
    fn only_server_kinds_are_dispatched() {
        assert!(dispatched().contains(&"Backup".to_owned()));
        assert!(!dispatched().contains(&"RescanAll".to_owned()));
    }
}
