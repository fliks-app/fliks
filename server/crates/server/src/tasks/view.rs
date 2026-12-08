//! The wire `TaskRow` (`docs/spec/tasks.md`): built from rows and the facts that live outside them.
use super::{
    control::{self, Can},
    kinds::{self, Executor, Kind},
    model::{TaskRow, TaskState, band},
    pause::PauseStatus,
    progress::Counter,
    store::{self, ChildStats},
};
use crate::state::AppState;
use chrono::Utc;
use fliks_domain::js::iso;
use fliks_engine_core::api::{BgJobState, PauseReason};
use serde_json::{Map, Value, json};
use sqlx::{FromRow, Row};
use std::collections::{HashMap, HashSet};

/// Children nested in a live root and in a detail.
pub const NESTED: i64 = 5;

pub fn category(kind: &str) -> &'static str {
    kinds::lookup(kind).map_or("other", |k| k.category)
}

fn label(row: &TaskRow) -> Value {
    row.label
        .clone()
        .unwrap_or_else(|| json!({ "key": format!("tasks.kind.{}", row.kind) }))
}

/// What a batch of rows reads besides themselves.
struct Facts {
    wait: WaitFacts,
    names: HashMap<i32, String>,
    stats: HashMap<i64, ChildStats>,
    progress: HashMap<i64, Counter>,
    ahead: HashMap<i64, bool>,
    below: HashMap<i64, bool>,
    restoring: bool,
    engine_down: bool,
    /// Children past the kind's main phase and those only finalising, per root of such a kind.
    main: HashMap<i64, MainCounts>,
    /// Roots whose own work is over and whose remaining descendants all wait for a pause to end.
    finalising_held: HashSet<i64>,
}

/// What a queued task waits on besides its own row: the part of [`Facts`] `worker_wait` reads.
pub(crate) struct WaitFacts {
    pause: PauseStatus,
    roots: HashMap<i64, TaskState>,
    after: HashMap<i64, String>,
    lanes: HashMap<String, i64>,
    optimize: OptimizeGate,
    /// The pause reason of each running leased task that is paused.
    pauses: HashMap<i64, String>,
}

/// What holds a queued worker task back, read once per batch; the queue page's state reads it too.
#[derive(Default)]
pub(crate) struct OptimizeGate {
    /// The pause of every task, not the queue's own.
    pub global_pause: bool,
    pub paused: bool,
    /// Start of the window while it is closed, `HH:MM` in the server zone.
    pub closed_until: Option<String>,
    pub no_worker: bool,
}

#[derive(Clone, Copy, Default)]
struct MainCounts {
    past: i64,
    finalising: i64,
}

/// A child is past a main phase once its own body ended: done, or waiting for its follow-ups.
async fn main_counts(db: &sqlx::PgPool, ids: &[i64]) -> sqlx::Result<HashMap<i64, MainCounts>> {
    let rows: Vec<(i64, i64, i64)> = sqlx::query_as(
        r#"SELECT "parentId",
                  count(*) FILTER (WHERE state IN ('done', 'skipped') OR (state = 'running' AND phase = 'children')),
                  count(*) FILTER (WHERE state = 'running' AND phase = 'children')
           FROM tasks WHERE "parentId" = ANY($1) GROUP BY "parentId""#,
    )
    .bind(ids)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, past, finalising)| (id, MainCounts { past, finalising }))
        .collect())
}

/// Of the running roots whose body ended and whose main-phase children all ended, those whose active
/// descendants are all held (queued, not exempt, under the global pause) or paused.
async fn finalising_held(
    db: &sqlx::PgPool,
    ids: &[i64],
    global_pause: bool,
) -> sqlx::Result<HashSet<i64>> {
    let rows: Vec<i64> = sqlx::query_scalar(
        r#"SELECT r.id FROM tasks r
           WHERE r.id = ANY($1) AND r.state = 'running' AND r.phase = 'children'
             AND NOT EXISTS (SELECT 1 FROM tasks c WHERE c."parentId" = r.id AND (c.state IN ('queued', 'paused')
                               OR (c.state = 'running' AND c.phase IS DISTINCT FROM 'children')))
             AND EXISTS (SELECT 1 FROM tasks d WHERE d."rootId" = r.id AND d.id <> r.id
                         AND d.state IN ('queued', 'running', 'paused'))
             AND NOT EXISTS (SELECT 1 FROM tasks d WHERE d."rootId" = r.id AND d.id <> r.id
                             AND (d.state = 'running' OR (d.state = 'queued' AND (d.exempt OR NOT $2))))"#,
    )
    .bind(ids)
    .bind(global_pause)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().collect())
}

/// The gate as it stands now.
pub(crate) async fn current_gate(st: &AppState) -> sqlx::Result<OptimizeGate> {
    optimize_gate(st, super::pause::status(&st.db).await?.active).await
}

async fn optimize_gate(st: &AppState, global_pause: bool) -> sqlx::Result<OptimizeGate> {
    let conf = crate::queue::settings::load(&st.db).await?;
    let closed_until = (!conf.open_now())
        .then_some(conf.window)
        .flatten()
        .map(|w| format!("{:02}:{:02}", w.start_min / 60, w.start_min % 60));
    Ok(OptimizeGate {
        global_pause,
        paused: conf.paused,
        closed_until,
        no_worker: st.queue.workers().is_empty(),
    })
}

async fn wait_facts(st: &AppState, rows: &[&TaskRow]) -> sqlx::Result<WaitFacts> {
    let roots: Vec<i64> = rows.iter().map(|r| r.root_id).collect();
    let queued: Vec<&&TaskRow> = rows
        .iter()
        .filter(|r| r.state == TaskState::Queued)
        .collect();
    let queued_ids: Vec<i64> = queued.iter().map(|r| r.id).collect();
    let running_ids: Vec<i64> = rows
        .iter()
        .filter(|r| r.state == TaskState::Running)
        .map(|r| r.id)
        .collect();
    let lanes: Vec<String> = queued.iter().map(|r| r.lane.clone()).collect();
    let pause = super::pause::status(&st.db).await?;
    let optimize = if queued
        .iter()
        .any(|r| kinds::lookup(&r.kind).is_some_and(|k| k.executor == Executor::Worker))
    {
        optimize_gate(st, pause.active).await?
    } else {
        OptimizeGate::default()
    };
    Ok(WaitFacts {
        pause,
        roots: store::states_of(&st.db, &roots).await?,
        after: store::pending_deps(&st.db, &queued_ids).await?,
        lanes: store::lane_running(&st.db, &lanes).await?,
        optimize,
        pauses: if running_ids.is_empty() {
            HashMap::new()
        } else {
            crate::queue::store::pause_reasons(&st.db, &running_ids).await?
        },
    })
}

async fn facts(st: &AppState, rows: &[&TaskRow]) -> sqlx::Result<Facts> {
    let ids: Vec<i64> = rows.iter().map(|r| r.id).collect();
    let users: Vec<i32> = rows
        .iter()
        .flat_map(|r| [r.origin_user_id, r.stopped_by])
        .flatten()
        .collect();
    let mut ahead = HashMap::new();
    for r in rows.iter().filter(|r| r.state == TaskState::Queued) {
        ahead.insert(r.id, store::queued_ahead(&st.db, r).await?);
    }
    let mains: Vec<i64> = rows
        .iter()
        .filter(|r| r.is_root() && kinds::lookup(&r.kind).is_some_and(|k| k.main_phase.is_some()))
        .map(|r| r.id)
        .collect();
    let mut below = HashMap::new();
    for r in rows {
        let pausable = kinds::lookup(&r.kind).is_some_and(|k| k.pausable);
        if r.is_root() && pausable && matches!(r.state, TaskState::Queued | TaskState::Running) {
            below.insert(r.id, store::has_queued_descendants(&st.db, r.id).await?);
        }
    }
    let wait = wait_facts(st, rows).await?;
    Ok(Facts {
        finalising_held: finalising_held(&st.db, &mains, wait.pause.active).await?,
        wait,
        names: store::user_names(&st.db, &users).await?,
        stats: store::child_stats(&st.db, &ids).await?,
        progress: st.tasks.progress().get_many(&ids),
        ahead,
        below,
        restoring: st.tasks.gate().is_closed(),
        engine_down: st.engine.status() != crate::engine::Status::Up,
        main: main_counts(&st.db, &mains).await?,
    })
}

/// The snake_case name of an engine pause reason, as the `tasks.pause_reason.*` keys spell it.
fn reason_name(r: PauseReason) -> Option<String> {
    serde_json::to_value(r)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
}

fn key_of(key: &str) -> Value {
    json!({ "key": key })
}

/// The error classes of a worker job (`JobErrorClass` and the queue's own) that have a text.
const WORKER_ERRORS: [&str; 18] = [
    "access",
    "io",
    "corrupt",
    "damaged",
    "nospace",
    "engine",
    "network",
    "verify",
    "busy",
    "stale",
    "model",
    "unsupported",
    "cancelled",
    "nothing_to_do",
    "ocr_pending",
    "shared",
    "lease_lost",
    "hardware",
];
const REASON_MAX: usize = 300;

/// A worker's `{class, message, stderr}` as the `{key, params}` contract, the reason being the last stderr
/// line, else the message; an error that already has a `key` is served as it is.
fn error_text(e: &Value) -> Value {
    let Some(class) = e["class"].as_str().filter(|_| e.get("key").is_none()) else {
        return e.clone();
    };
    let class = WORKER_ERRORS
        .iter()
        .find(|c| **c == class)
        .unwrap_or(&"unknown");
    let tail = e["stderr"]
        .as_str()
        .and_then(|s| s.lines().rev().map(str::trim).find(|l| !l.is_empty()));
    let reason = tail.or_else(|| e["message"].as_str()).unwrap_or_default();
    let reason: String = reason.chars().take(REASON_MAX).collect();
    json!({ "key": format!("tasks.error.worker.{class}"), "params": { "reason": reason } })
}

/// The first wait reason that applies, in the closed order of the spec.
fn wait_reason(row: &TaskRow, kind: &Kind, f: &Facts) -> Option<(Value, Option<String>)> {
    if row.state == TaskState::Running {
        if kind.executor == Executor::Worker {
            let reason = f.wait.pauses.get(&row.id)?;
            return Some((key_of(&format!("tasks.pause_reason.{reason}")), None));
        }
        let c = f.progress.get(&row.id)?;
        return match c.engine_state? {
            BgJobState::Queued => Some((key_of("tasks.wait.engine_queue"), None)),
            BgJobState::Paused => Some(match c.pause_reason.and_then(reason_name) {
                Some(r) => (key_of(&format!("tasks.pause_reason.{r}")), None),
                None => (key_of("tasks.wait.engine_busy"), None),
            }),
            _ => None,
        };
    }
    if row.state != TaskState::Queued {
        return None;
    }
    if kind.executor == Executor::Worker {
        return worker_wait(row, kind, &f.wait);
    }
    if let Some(r) = held_reason(row, &f.wait) {
        return Some(r);
    }
    if f.restoring {
        return Some((key_of("tasks.wait.restore"), None));
    }
    if kind.executor == Executor::Engine && f.engine_down {
        return Some((key_of("tasks.wait.engine_unavailable"), None));
    }
    if row.attempt > 0 && row.not_before > Utc::now() {
        let at = iso(row.not_before);
        return Some((
            json!({ "key": "tasks.wait.retry_at", "params": { "at": at } }),
            Some(at),
        ));
    }
    if let Some(task) = f.wait.after.get(&row.id) {
        return Some((
            json!({ "key": "tasks.wait.after", "params": { "task": task } }),
            None,
        ));
    }
    let used = f.wait.lanes.get(&row.lane).copied().unwrap_or(0);
    (used >= i64::from(kind.limit.cap())).then(|| (key_of("tasks.wait.lane_full"), None))
}

/// The paused root or the global pause holding a queued task that is not exempt from them.
fn held_reason(row: &TaskRow, w: &WaitFacts) -> Option<(Value, Option<String>)> {
    let root_paused =
        row.root_id != row.id && w.roots.get(&row.root_id) == Some(&TaskState::Paused);
    if root_paused && !row.exempt {
        return Some((key_of("tasks.wait.parent_paused"), None));
    }
    (w.pause.active && !row.exempt).then(|| (key_of("tasks.wait.paused"), None))
}

/// A queued worker task waits on the optimize queue's pause and window, a worker, a retry or its predecessor.
/// A followed karaoke step (user band) skips the queue's pause and window.
fn worker_wait(row: &TaskRow, kind: &Kind, w: &WaitFacts) -> Option<(Value, Option<String>)> {
    if let Some(r) = held_reason(row, w) {
        return Some(r);
    }
    let gated = row.lane == "optimize" || row.priority < band::USER;
    if gated && w.optimize.paused {
        return Some((key_of("tasks.wait.optimize_paused"), None));
    }
    if gated && let Some(until) = &w.optimize.closed_until {
        let params = json!({ "until": until });
        return Some((
            json!({ "key": "tasks.wait.outside_window", "params": params }),
            None,
        ));
    }
    if row.lane == "optimize" && w.optimize.no_worker {
        return Some((key_of("tasks.wait.no_worker"), None));
    }
    if row.error.is_some() && row.not_before > Utc::now() {
        let at = iso(row.not_before);
        let no_space = row.error.as_ref().is_some_and(|e| e["class"] == "nospace");
        let key = if no_space {
            "tasks.wait.no_space"
        } else {
            "tasks.wait.retry_at"
        };
        return Some((json!({ "key": key, "params": { "at": at } }), Some(at)));
    }
    if let Some(task) = w.after.get(&row.id) {
        return Some((
            json!({ "key": "tasks.wait.after", "params": { "task": task } }),
            None,
        ));
    }
    let used = w.lanes.get(&row.lane).copied().unwrap_or(0);
    (used >= i64::from(kind.limit.cap())).then(|| (key_of("tasks.wait.lane_full"), None))
}

/// The wait of each queued job of an optimize page, by wire job id; only the facts `worker_wait` reads.
pub(crate) async fn worker_waits(
    st: &AppState,
    job_ids: &[i64],
) -> sqlx::Result<HashMap<i64, (Value, Option<String>)>> {
    let pg = sqlx::query(
        r#"SELECT t.*, w."jobId" AS "wireId" FROM tasks t JOIN worker_jobs w ON w."taskId" = t.id
           WHERE w."jobId" = ANY($1) AND t.state = 'queued'"#,
    )
    .bind(job_ids)
    .fetch_all(&st.db)
    .await?;
    let mut tasks = Vec::new();
    for r in &pg {
        tasks.push((r.try_get::<i64, _>("wireId")?, TaskRow::from_row(r)?));
    }
    let refs: Vec<&TaskRow> = tasks.iter().map(|(_, t)| t).collect();
    let w = wait_facts(st, &refs).await?;
    Ok(tasks
        .iter()
        .filter_map(|(id, t)| {
            let kind = kinds::lookup(&t.kind)?;
            worker_wait(t, kind, &w).map(|x| (*id, x))
        })
        .collect())
}

/// The engine run of a task, with its device once the engine reports one.
fn executor(row: &TaskRow, kind: Option<&Kind>, f: &Facts) -> Option<Value> {
    let c = f.progress.get(&row.id);
    let engine = c.is_some_and(|c| c.engine_state.is_some())
        || kind.is_some_and(|k| k.executor == Executor::Engine && row.state == TaskState::Running);
    if !engine {
        return None;
    }
    let mut e = Map::from_iter([
        ("kind".to_owned(), json!("engine")),
        ("name".to_owned(), json!("engine")),
    ]);
    if let Some(d) = c.and_then(|c| c.device) {
        e.insert("device".into(), json!(d));
    }
    Some(Value::Object(e))
}

fn held(row: &TaskRow, f: &Facts) -> bool {
    if row.state != TaskState::Queued {
        return false;
    }
    let root_paused =
        row.root_id != row.id && f.wait.roots.get(&row.root_id) == Some(&TaskState::Paused);
    (root_paused || f.wait.pause.active) && !row.exempt
}

fn progress(row: &TaskRow, kind: Option<&Kind>, f: &Facts) -> Option<Value> {
    let unit = kind.and_then(|k| k.unit);
    let counts = row.result.as_ref().and_then(|r| r.pointer("/counts"));
    let bulk_total = counts.and_then(|c| c["total"].as_i64());
    let (current, total) = match (row.is_root(), bulk_total) {
        (true, Some(total)) => {
            let stats = f.stats.get(&row.id).copied().unwrap_or_default();
            let done = counts.and_then(|c| c["done"].as_i64()).unwrap_or(0);
            let ended = f
                .main
                .get(&row.id)
                .map_or(stats.total - stats.active, |m| m.past);
            (done + ended, Some(total))
        }
        _ => {
            let c = f.progress.get(&row.id)?;
            (
                i64::try_from(c.current).ok()?,
                c.total.and_then(|t| i64::try_from(t).ok()),
            )
        }
    };
    let mut p = Map::from_iter([("current".to_owned(), json!(current))]);
    if let Some(t) = total {
        p.insert("total".into(), json!(t));
    }
    if let Some(u) = unit {
        p.insert("unit".into(), json!(u));
    }
    Some(Value::Object(p))
}

fn origin(row: &TaskRow, f: &Facts) -> Value {
    let mut o = Map::from_iter([("kind".to_owned(), json!(row.origin_kind.as_str()))]);
    if let Some(u) = row.origin_user_id {
        o.insert("userId".into(), json!(u));
        if let Some(n) = f.names.get(&u) {
            o.insert("userName".into(), json!(n));
        }
    }
    if let Some(Value::Object(r)) = &row.origin_ref {
        let mut rest = r.clone();
        if let Some(d) = rest.remove("device") {
            o.insert("device".into(), d);
        }
        rest.remove("retryOf");
        if !rest.is_empty() {
            o.insert("ref".into(), Value::Object(rest));
        }
    }
    Value::Object(o)
}

fn can_json(c: &Can) -> Value {
    let mut m = Map::from_iter([
        ("stop".to_owned(), json!(c.stop)),
        ("pause".to_owned(), json!(c.pause)),
        ("resume".to_owned(), json!(c.resume)),
        ("prioritize".to_owned(), json!(c.prioritize)),
        ("retry".to_owned(), json!(c.retry)),
        ("interrupt".to_owned(), json!(c.interrupt)),
    ]);
    if let Some(r) = c.stop_reason {
        m.insert("stopReason".into(), key_of(r));
    }
    Value::Object(m)
}

/// What a stop keeps and what is dropped, for a root that counts its children.
fn stop_note(row: &TaskRow, kind: Option<&Kind>, f: &Facts) -> Option<Value> {
    let kind = kind.filter(|_| row.is_root() && row.state.is_active())?;
    let key = kind
        .stop_note
        .or_else(|| kind.pausable.then_some("tasks.stop_note.bulk"))?;
    let total = row.result.as_ref()?.pointer("/counts/total")?.as_i64()?;
    let stats = f.stats.get(&row.id).copied().unwrap_or_default();
    let ended = f
        .main
        .get(&row.id)
        .map_or(stats.total - stats.active, |m| m.past);
    let done = row
        .result
        .as_ref()
        .and_then(|r| r.pointer("/counts/done"))
        .and_then(Value::as_i64)
        .unwrap_or(0)
        + ended;
    Some(json!({ "key": key, "params": { "done": done, "remaining": (total - done).max(0) } }))
}

fn render(row: &TaskRow, f: &Facts) -> Map<String, Value> {
    let kind = kinds::lookup(&row.kind);
    let stats = f.stats.get(&row.id).copied().unwrap_or_default();
    let active = row.state.is_active();
    let mut m = Map::new();
    m.insert("id".into(), json!(row.id));
    m.insert("kind".into(), json!(row.kind));
    m.insert("category".into(), json!(category(&row.kind)));
    m.insert("label".into(), label(row));
    if let Some(s) = &row.subject {
        m.insert("subject".into(), s.clone());
    }
    m.insert("state".into(), json!(row.state.as_str()));
    m.insert("held".into(), json!(held(row, f)));
    if f.finalising_held.contains(&row.id) {
        m.insert("finalisingHeld".into(), json!(true));
    }
    if let Some(p) = &row.phase {
        m.insert("phase".into(), json!(p));
    }
    if active && let Some(p) = progress(row, kind, f) {
        m.insert("progress".into(), p);
    }
    if active && let Some(step) = f.progress.get(&row.id).and_then(|c| c.step.as_deref()) {
        m.insert("step".into(), key_of(step));
    } else if active && let Some(n) = f.main.get(&row.id).map(|m| m.finalising).filter(|n| *n > 0) {
        m.insert(
            "step".into(),
            json!({ "key": "tasks.step.finalising", "params": { "count": n } }),
        );
    }
    if let Some(k) = kind
        && let Some((reason, at)) = wait_reason(row, k, f)
    {
        m.insert("waitReason".into(), reason);
        if let Some(at) = at {
            m.insert("retryAt".into(), json!(at));
        }
    }
    if active && let Some(e) = executor(row, kind, f) {
        m.insert("executor".into(), e);
    }
    match (&row.error, active) {
        (Some(e), true) if row.attempt > 0 => {
            m.insert("lastError".into(), error_text(e));
        }
        (Some(e), false) => {
            m.insert("error".into(), error_text(e));
        }
        _ => {}
    }
    if row.is_root() {
        m.insert("origin".into(), origin(row, f));
    }
    if let Some(p) = row.parent_id {
        m.insert("parentId".into(), json!(p));
    }
    if let Some(at) = row.started_at {
        m.insert("startedAt".into(), json!(iso(at)));
    }
    if let Some(at) = row.ended_at {
        m.insert("endedAt".into(), json!(iso(at)));
    }
    if !active && let Some(s) = row.result.as_ref().and_then(|r| r.get("summary")) {
        m.insert("summary".into(), s.clone());
    }
    if let Some(u) = row.stopped_by {
        let mut s = Map::from_iter([("userId".to_owned(), json!(u))]);
        if let Some(n) = f.names.get(&u) {
            s.insert("userName".into(), json!(n));
        }
        m.insert("stoppedBy".into(), Value::Object(s));
    }
    if let Some(r) = row.retried_by {
        m.insert("retriedBy".into(), json!(r));
    }
    if let Some(r) = row.origin_ref.as_ref().and_then(|r| r.get("retryOf")) {
        m.insert("retryOf".into(), r.clone());
    }
    if let Some(note) = stop_note(row, kind, f) {
        m.insert("stopNote".into(), note);
    }
    m.insert("priority".into(), json!(row.priority));
    m.insert("rootId".into(), json!(row.root_id));
    m.insert("exempt".into(), json!(row.exempt));
    m.insert("attempt".into(), json!(row.attempt));
    m.insert("failedDescendants".into(), json!(stats.failed));
    m.insert("activeDescendants".into(), json!(stats.active));
    m.insert("childCount".into(), json!(stats.total));
    m.insert("createdAt".into(), json!(iso(row.created_at)));
    let ahead = f.ahead.get(&row.id).copied().unwrap_or(false);
    let below = f.below.get(&row.id).copied().unwrap_or(false);
    let can = control::can(row, kind, &f.wait.pause, ahead, below);
    m.insert("can".into(), can_json(&can));
    m
}

/// The rows as wire objects; `nest` adds each row's first children (never deeper).
pub async fn rows(st: &AppState, rows: &[TaskRow], nest: bool) -> sqlx::Result<Vec<Value>> {
    let mut nested: HashMap<i64, Vec<TaskRow>> = HashMap::new();
    if nest {
        for r in rows {
            let (children, _) = store::children(&st.db, r.id, NESTED, 0).await?;
            if !children.is_empty() {
                nested.insert(r.id, children);
            }
        }
    }
    let all: Vec<&TaskRow> = rows.iter().chain(nested.values().flatten()).collect();
    let f = facts(st, &all).await?;
    Ok(rows
        .iter()
        .map(|r| {
            let mut m = render(r, &f);
            if let Some(children) = nested.get(&r.id) {
                let list = children.iter().map(|c| Value::Object(render(c, &f)));
                m.insert("children".into(), Value::Array(list.collect()));
            }
            Value::Object(m)
        })
        .collect())
}

/// The envelope's `paused`: the banner reads what still starts and what is finishing.
pub async fn paused(st: &AppState) -> sqlx::Result<Value> {
    let status = super::pause::status(&st.db).await?;
    let (exempt, finishing) = if status.active {
        let running = store::running_of(&st.db, None).await?;
        (
            super::pause::exempt_label_keys(),
            rows(st, &running, false).await?,
        )
    } else {
        (vec![], vec![])
    };
    Ok(json!({
        "active": status.active,
        "since": status.since.map(iso),
        "until": status.until.map(iso),
        "exempt": exempt,
        "finishing": finishing,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_worker_error_is_served_as_a_key_with_its_last_stderr_line() {
        let e =
            json!({"class": "engine", "message": "failed", "stderr": "a\nencoder exited 1\n\n"});
        assert_eq!(
            error_text(&e),
            json!({"key": "tasks.error.worker.engine", "params": {"reason": "encoder exited 1"}})
        );
    }

    #[test]
    fn the_message_is_the_reason_without_stderr_and_an_unknown_class_has_a_generic_key() {
        let e = json!({"class": "align", "message": "no lyrics", "stderr": ""});
        assert_eq!(
            error_text(&e),
            json!({"key": "tasks.error.worker.unknown", "params": {"reason": "no lyrics"}})
        );
    }

    #[test]
    fn an_error_that_has_a_key_is_served_as_it_is() {
        let e = json!({"class": "cancelled", "key": "tasks.error.root_stopped", "message": "m"});
        assert_eq!(error_text(&e), e);
        let plain = json!({"key": "system.command_interrupted"});
        assert_eq!(error_text(&plain), plain);
    }
}
