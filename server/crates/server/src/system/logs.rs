//! The in-memory log ring behind `GET /api/system/logs` (`docs/spec/system.md` rules 26-30).
use crate::sync::MutexExt;
use chrono::Utc;
use serde::Serialize;
use std::{
    collections::VecDeque,
    fmt::Write as _,
    sync::{LazyLock, Mutex},
};
use tracing::{Event, Level, Subscriber, field::Visit};
use tracing_subscriber::{Layer, layer::Context};

/// Entries kept per level (`error`, `warn`, `log`, `debug`): a flood of one level evicts only its own.
const BUDGET: [usize; 4] = [500, 500, 750, 250];

#[derive(Debug, Clone, Serialize)]
pub struct Entry {
    pub timestamp: String,
    pub level: &'static str,
    pub context: String,
    pub message: String,
    #[serde(skip)]
    seq: u64,
}

#[derive(Default)]
struct Ring {
    seq: u64,
    levels: [VecDeque<Entry>; 4],
}

static RING: LazyLock<Mutex<Ring>> = LazyLock::new(Mutex::default);

fn ring() -> std::sync::MutexGuard<'static, Ring> {
    RING.lock_clean()
}

fn slot(level: &str) -> usize {
    match level {
        "error" => 0,
        "warn" => 1,
        "log" => 2,
        _ => 3,
    }
}

/// A line whose context is not a `tracing` target (`plugin:<id>`, `plugins.md` rule 45).
pub fn push(level: &'static str, context: &str, message: String) {
    ring().add(level, context, message);
}

impl Ring {
    fn add(&mut self, level: &'static str, context: &str, message: String) {
        self.seq += 1;
        let seq = self.seq;
        let i = slot(level);
        let q = &mut self.levels[i];
        if q.len() == BUDGET[i] {
            q.pop_front();
        }
        q.push_back(Entry {
            timestamp: fliks_domain::js::iso(Utc::now()),
            level,
            context: context.to_owned(),
            message,
            seq,
        });
    }
}

/// Rule 27: filters, then newest first, then the cut (`limit <= 0` means no cut).
pub fn query(level: &str, q: &str, limit: Option<i64>) -> Vec<Entry> {
    let q = q.to_lowercase();
    let mut out: Vec<Entry> = ring()
        .levels
        .iter()
        .flatten()
        .filter(|e| level.is_empty() || e.level == level)
        .filter(|e| {
            q.is_empty()
                || e.message.to_lowercase().contains(&q)
                || e.context.to_lowercase().contains(&q)
        })
        .cloned()
        .collect();
    out.sort_unstable_by_key(|e| std::cmp::Reverse(e.seq));
    if let Some(n) = limit.filter(|n| *n > 0) {
        out.truncate(usize::try_from(n).unwrap_or(usize::MAX));
    }
    out
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LastDay {
    pub errors24h: usize,
    pub warnings24h: usize,
    /// The ring is full and its oldest entry is within 24 hours: the count is a lower bound.
    pub errors_capped: bool,
    pub warnings_capped: bool,
    /// Where the counts start: the oldest kept entry once a full ring drops older ones, else the
    /// server start; absent when neither bounds the day.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
}

/// Errors and warnings of the last 24 hours in the ring.
pub fn last_day(now: chrono::DateTime<Utc>, uptime: std::time::Duration) -> LastDay {
    last_day_of(&ring(), now, uptime)
}

fn last_day_of(r: &Ring, now: chrono::DateTime<Utc>, uptime: std::time::Duration) -> LastDay {
    let day = chrono::Duration::hours(24);
    let cutoff = fliks_domain::js::iso(now - day);
    let recent = |i: usize| r.levels[i].iter().filter(|e| e.timestamp >= cutoff).count();
    // A full ring has dropped older entries: its oldest one bounds what the count covers.
    let capped = |i: usize| {
        r.levels[i].len() == BUDGET[i] && r.levels[i].front().is_some_and(|e| e.timestamp >= cutoff)
    };
    let dropped_since = (0..2)
        .filter(|i| r.levels[*i].len() == BUDGET[*i])
        .filter_map(|i| r.levels[i].front())
        .map(|e| e.timestamp.clone())
        .filter(|t| *t >= cutoff)
        .max();
    let since = dropped_since.or_else(|| {
        chrono::Duration::from_std(uptime)
            .ok()
            .filter(|u| *u < day)
            .map(|u| fliks_domain::js::iso(now - u))
    });
    LastDay {
        errors24h: recent(0),
        warnings24h: recent(1),
        errors_capped: capped(0),
        warnings_capped: capped(1),
        since,
    }
}

/// Routes every panic, in a handler or a spawned task, through `tracing` so the ring and stderr hold it.
pub fn log_panics() {
    std::panic::set_hook(Box::new(|info| {
        let payload = info.payload();
        let text = payload
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
            .unwrap_or("non-string payload");
        let at = info.location().map(ToString::to_string).unwrap_or_default();
        let thread = std::thread::current();
        let backtrace = std::backtrace::Backtrace::capture().to_string();
        tracing::error!(
            thread = thread.name().unwrap_or("?"),
            at,
            backtrace,
            "panic: {text}"
        );
    }));
}

/// Feeds the ring from `tracing` (rule 28); install it beside the stderr writer.
pub struct RingLayer;

#[derive(Default)]
struct Fields {
    message: String,
    rest: String,
}

impl Visit for Fields {
    fn record_debug(&mut self, f: &tracing::field::Field, v: &dyn std::fmt::Debug) {
        if f.name() == "message" {
            let _ = write!(self.message, "{v:?}");
        } else {
            let _ = write!(self.rest, " {}={v:?}", f.name());
        }
    }

    fn record_str(&mut self, f: &tracing::field::Field, v: &str) {
        if f.name() == "message" {
            self.message.push_str(v);
        } else {
            let _ = write!(self.rest, " {}={v}", f.name());
        }
    }
}

impl<S: Subscriber> Layer<S> for RingLayer {
    fn on_event(&self, ev: &Event<'_>, _: Context<'_, S>) {
        let level = match *ev.metadata().level() {
            Level::ERROR => "error",
            Level::WARN => "warn",
            Level::INFO => "log",
            Level::DEBUG => "debug",
            Level::TRACE => return,
        };
        let mut f = Fields::default();
        ev.record(&mut f);
        let target = ev.metadata().target();
        let context = target.strip_prefix("fliks_server::").unwrap_or(target);
        push(level, context, f.message + &f.rest);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tracing_subscriber::prelude::*;

    #[test]
    fn layer_fills_the_ring_and_query_filters_newest_first() {
        let sub = tracing_subscriber::registry().with(RingLayer);
        tracing::subscriber::with_default(sub, || {
            tracing::info!(target: "fliks_server::jobs::x", "first");
            tracing::warn!("second {}", 2);
            tracing::debug!(user = 7, "third");
            tracing::trace!("dropped");
        });
        let all = query("", "", None);
        let mine: Vec<_> = all
            .iter()
            .filter(|e| {
                e.context.starts_with("jobs::x")
                    || e.message.contains("third")
                    || e.message.starts_with("second")
            })
            .collect();
        assert_eq!(mine.len(), 3);
        assert_eq!(
            (mine[0].level, mine[0].message.as_str()),
            ("debug", "third user=7")
        );
        assert_eq!(
            (mine[1].level, mine[1].message.as_str()),
            ("warn", "second 2")
        );
        assert_eq!(
            (mine[2].level, mine[2].context.as_str()),
            ("log", "jobs::x")
        );
        assert!(query("nope", "", None).is_empty());
        assert_eq!(query("warn", "SECOND", Some(1)).len(), 1);
        assert!(query("", "", Some(0)).len() >= 3);
    }

    #[test]
    fn a_panic_reaches_the_ring() {
        log_panics();
        let sub = tracing_subscriber::registry().with(RingLayer);
        tracing::subscriber::with_default(sub, || {
            let _ = std::panic::catch_unwind(|| panic!("boom-ring-test"));
        });
        let hit = query("error", "boom-ring-test", None);
        assert_eq!(hit.len(), 1);
        assert!(hit[0].message.starts_with("panic: boom-ring-test"));
    }

    #[test]
    fn a_flood_of_one_level_keeps_the_others() {
        let mut r = Ring::default();
        r.add("error", "flood", "kept-error".into());
        r.add("warn", "flood", "kept-warn".into());
        for i in 0..BUDGET[2] + 5 {
            r.add("log", "flood", format!("cap-{i}"));
        }
        let [error, warn, log, _] = &r.levels;
        assert_eq!((error.len(), warn.len(), log.len()), (1, 1, BUDGET[2]));
        assert_eq!(log.front().unwrap().message, "cap-5");
    }

    fn entry(at: chrono::DateTime<Utc>) -> Entry {
        Entry {
            timestamp: fliks_domain::js::iso(at),
            level: "error",
            context: String::new(),
            message: String::new(),
            seq: 0,
        }
    }

    #[test]
    fn the_day_window_is_bounded_by_a_full_ring_or_the_start() {
        use std::time::Duration;
        let now = Utc::now();
        let hour = chrono::Duration::hours(1);
        let mut r = Ring::default();
        r.levels[0].extend([
            entry(now - hour * 30),
            entry(now - hour * 2),
            entry(now - hour),
        ]);
        r.levels[1].push_back(entry(now - hour));
        let old = Duration::from_secs(3 * 86_400);
        let day = last_day_of(&r, now, old);
        assert_eq!((day.errors24h, day.warnings24h, day.since), (2, 1, None));
        assert!(!day.errors_capped && !day.warnings_capped);

        let young = last_day_of(&r, now, Duration::from_secs(7200));
        assert_eq!(young.since, Some(fliks_domain::js::iso(now - hour * 2)));

        r.levels[1] = (0..BUDGET[1])
            .map(|i| entry(now - hour * 5 + chrono::Duration::seconds(i as i64)))
            .collect();
        let full = last_day_of(&r, now, old);
        assert_eq!(full.since, Some(r.levels[1][0].timestamp.clone()));
        assert_eq!(full.warnings24h, BUDGET[1]);
        assert!(full.warnings_capped && !full.errors_capped);
    }
}
