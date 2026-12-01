//! Activity registry (rules 40-48): what the server is doing now, plus what is queued behind it.
use super::{
    event::{Num, Subject},
    hub::Shared,
};
use crate::{
    state::AppState,
    sync::MutexExt,
    tasks::{TaskRow, TaskState, progress::Counter},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{FromRow, Row as _};
use std::{
    collections::{HashMap, HashSet},
    sync::{Mutex, Weak},
    time::Duration,
};

const MAX_ENTRIES: usize = 20_000;
const DEBOUNCE: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Running,
    Pending,
}

/// `ActivityEntry`; children never nest further.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub r#type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject: Option<Subject>,
    pub status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current: Option<Num>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<Num>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Row {
    #[serde(flatten)]
    pub entry: Entry,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<Entry>,
}

#[derive(Debug, Serialize)]
pub struct List {
    pub data: Vec<Row>,
    pub total: usize,
    pub dropped: u64,
}

pub fn paged(rows: Vec<Row>, dropped: u64, page: usize, limit: usize) -> List {
    let total = rows.len();
    let start = page.saturating_sub(1).saturating_mul(limit);
    List {
        data: rows.into_iter().skip(start).take(limit).collect(),
        total,
        dropped,
    }
}

/// A task shown as an activity entry; `media` is what a scoped key is checked against.
pub struct TaskEntry {
    pub entry: Entry,
    pub media: Option<i64>,
}

/// The legacy `(type, id)` of a task's entry: its kind's pattern, else `kind` for a root and `<kind>:<id>` for a child.
fn entry_ident(row: &TaskRow) -> (String, String) {
    if let Some(f) = crate::tasks::kinds::lookup(&row.kind).and_then(|k| k.activity) {
        return f(row);
    }
    let id = if row.is_root() {
        row.kind.clone()
    } else {
        format!("{}:{}", row.kind, row.id)
    };
    (row.kind.clone(), id)
}

/// The entries of the active tasks, each with the number of its finished children (a root's progress).
pub fn task_entries(rows: &[(TaskRow, i64)], counters: &HashMap<i64, Counter>) -> Vec<TaskEntry> {
    let idents: HashMap<i64, (String, String)> =
        rows.iter().map(|(r, _)| (r.id, entry_ident(r))).collect();
    rows.iter()
        .map(|(r, finished)| {
            let (current, total) = match (r.is_root(), counters.get(&r.id)) {
                (false, Some(c)) => (Some(c.current as f64), c.total.map(|t| t as f64)),
                (true, own) => {
                    let counts = r.result.as_ref().and_then(|v| v.get("counts"));
                    let n = |k: &str| counts.and_then(|c| c.get(k)).and_then(Value::as_i64);
                    // A root without children (a season's detection) reports its own counter.
                    n("total").map_or(
                        own.map_or((None, None), |c| {
                            (Some(c.current as f64), c.total.map(|t| t as f64))
                        }),
                        |t| {
                            (
                                Some((n("done").unwrap_or(0) + finished) as f64),
                                Some(t as f64),
                            )
                        },
                    )
                }
                (false, None) => (None, None),
            };
            let subject: Option<Subject> = r
                .subject
                .clone()
                .and_then(|s| serde_json::from_value(s).ok());
            let media = r
                .media_id
                .map(i64::from)
                .or_else(|| subject.as_ref().and_then(|s| s.media_id));
            let status = if r.state == TaskState::Queued {
                Status::Pending
            } else {
                Status::Running
            };
            TaskEntry {
                entry: Entry {
                    id: idents[&r.id].1.clone(),
                    r#type: idents[&r.id].0.clone(),
                    subject,
                    status,
                    current: current.map(Num),
                    total: total.map(Num),
                    parent_id: r
                        .parent_id
                        .and_then(|p| idents.get(&p).map(|i| i.1.clone())),
                },
                media,
            }
        })
        .collect()
}

/// The registry rows with the task entries (in id order) after them inside each status group;
/// an id the registry already holds is not shown twice.
pub fn merge(registry: Vec<Row>, tasks: Vec<Entry>) -> Vec<Row> {
    let known: HashSet<String> = registry
        .iter()
        .flat_map(|r| std::iter::once(&r.entry.id).chain(r.children.iter().map(|c| &c.id)))
        .cloned()
        .collect();
    let mut rows = registry;
    let (kids, roots): (Vec<_>, Vec<_>) = tasks
        .into_iter()
        .filter(|e| !known.contains(&e.id))
        .partition(|e| e.parent_id.is_some());
    rows.extend(roots.into_iter().map(|entry| Row {
        entry,
        children: vec![],
    }));
    for kid in kids {
        let parent = kid.parent_id.as_deref().unwrap_or_default();
        match rows.iter_mut().find(|r| r.entry.id == parent) {
            Some(row) => row.children.push(kid),
            None => rows.push(Row {
                entry: kid,
                children: vec![],
            }),
        }
    }
    rows.sort_by_key(|r| r.entry.status == Status::Pending);
    for r in &mut rows {
        r.children.sort_by_key(|c| c.status == Status::Pending);
    }
    rows
}

/// The active tasks, each with the count of its finished children when it is a root.
pub async fn load_tasks(st: &AppState) -> sqlx::Result<Vec<(TaskRow, i64)>> {
    let rows = sqlx::query(
        r#"SELECT t.*, CASE WHEN t."parentId" IS NULL THEN
             (SELECT count(*) FROM tasks c WHERE c."parentId" = t.id AND c.state IN ('done', 'skipped'))
             ELSE 0 END AS finished
           FROM tasks t WHERE t.state IN ('queued', 'running', 'paused') ORDER BY t.id LIMIT $1"#,
    )
    .bind(MAX_ENTRIES as i64)
    .fetch_all(&st.db)
    .await?;
    rows.iter()
        .map(|r| Ok((TaskRow::from_row(r)?, r.try_get("finished")?)))
        .collect()
}

#[derive(Default)]
struct State {
    entries: HashMap<String, (u64, Entry)>,
    next_seq: u64,
    dropped: u64,
    cap_warned: bool,
    timer_armed: bool,
    holds: HashMap<String, usize>,
}

pub struct Activity {
    hub: Weak<Shared>,
    state: Mutex<State>,
}

impl Activity {
    pub(super) fn new(hub: Weak<Shared>) -> Self {
        Self {
            hub,
            state: Mutex::default(),
        }
    }

    /// A re-upsert of a running id returns it to pending and drops `current`/`total`.
    pub fn upsert_pending(
        &self,
        id: &str,
        r#type: &str,
        subject: Option<Subject>,
        parent_id: Option<String>,
    ) {
        self.upsert(id, r#type, subject, Status::Pending, None, None, parent_id);
    }

    pub fn upsert_running(
        &self,
        id: &str,
        r#type: &str,
        subject: Option<Subject>,
        current: Option<Num>,
        total: Option<Num>,
        parent_id: Option<String>,
    ) {
        self.upsert(
            id,
            r#type,
            subject,
            Status::Running,
            current,
            total,
            parent_id,
        );
    }

    /// Registers the work as running unless it already is, in one lock: the 409 gate of a duplicate.
    pub fn claim(
        &self,
        id: &str,
        r#type: &str,
        subject: Option<Subject>,
        current: Option<Num>,
        total: Option<Num>,
        parent_id: Option<String>,
    ) -> bool {
        let mut st = self.state();
        if st.entries.contains_key(id) {
            return false;
        }
        let running = Status::Running;
        self.put(
            &mut st, id, r#type, subject, running, current, total, parent_id,
        );
        true
    }

    /// Registers a running row shared by several runs of the same work: each `hold` is paired with
    /// a `release`, and only the last release removes it.
    pub fn hold(&self, id: &str, r#type: &str, subject: Option<Subject>) {
        let mut st = self.state();
        *st.holds.entry(id.to_owned()).or_default() += 1;
        let running = Status::Running;
        self.put(&mut st, id, r#type, subject, running, None, None, None);
    }

    pub fn release(&self, id: &str) {
        let mut st = self.state();
        let Some(n) = st.holds.get_mut(id) else {
            return;
        };
        *n -= 1;
        if *n == 0 {
            st.holds.remove(id);
            if st.entries.remove(id).is_some() {
                self.arm(&mut st);
            }
        }
    }

    pub fn remove(&self, id: &str) {
        let mut st = self.state();
        if st.entries.remove(id).is_some() {
            self.arm(&mut st);
        }
    }

    /// Running before pending, then insertion order, at top level and inside each parent; pages
    /// count top-level rows. A child whose parent is gone is a top-level row.
    pub fn list(&self, page: usize, limit: usize) -> List {
        self.list_where(page, limit, |_| true)
    }

    /// `list` of the entries `keep` admits; a dropped parent takes its children along.
    pub fn list_where(&self, page: usize, limit: usize, keep: impl Fn(&Entry) -> bool) -> List {
        let (rows, dropped) = self.rows_where(keep);
        paged(rows, dropped, page, limit)
    }

    /// Every top-level row of the entries `keep` admits, in list order, and the capacity drops.
    pub fn rows_where(&self, keep: impl Fn(&Entry) -> bool) -> (Vec<Row>, u64) {
        let st = self.state();
        let mut children: HashMap<&str, Vec<&(u64, Entry)>> = HashMap::new();
        let mut top = Vec::new();
        for e in st.entries.values().filter(|e| keep(&e.1)) {
            match e.1.parent_id.as_deref() {
                Some(p) if st.entries.contains_key(p) => children.entry(p).or_default().push(e),
                _ => top.push(e),
            }
        }
        let order = |v: &mut Vec<&(u64, Entry)>| {
            v.sort_by_key(|(seq, e)| (e.status == Status::Pending, *seq));
        };
        order(&mut top);
        let rows = top
            .iter()
            .map(|(_, e)| {
                let mut kids = children.remove(e.id.as_str()).unwrap_or_default();
                order(&mut kids);
                Row {
                    entry: e.clone(),
                    children: kids.into_iter().map(|(_, c)| c.clone()).collect(),
                }
            })
            .collect();
        (rows, st.dropped)
    }

    /// Asks for an `activity.changed` ping, coalesced with the registry's own.
    pub fn touch(&self) {
        self.arm(&mut self.state());
    }

    /// The media ids the entries' subjects name.
    pub fn media_ids(&self) -> Vec<i64> {
        let st = self.state();
        let ids = st
            .entries
            .values()
            .filter_map(|(_, e)| e.subject.as_ref()?.media_id);
        ids.collect()
    }

    #[allow(clippy::too_many_arguments)]
    fn upsert(
        &self,
        id: &str,
        r#type: &str,
        subject: Option<Subject>,
        status: Status,
        current: Option<Num>,
        total: Option<Num>,
        parent_id: Option<String>,
    ) {
        let mut st = self.state();
        self.put(
            &mut st, id, r#type, subject, status, current, total, parent_id,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn put(
        &self,
        st: &mut State,
        id: &str,
        r#type: &str,
        subject: Option<Subject>,
        status: Status,
        current: Option<Num>,
        total: Option<Num>,
        parent_id: Option<String>,
    ) {
        let existing = st.entries.get(id).map(|(s, e)| (*s, e.parent_id.clone()));
        if existing.is_none() && st.entries.len() >= MAX_ENTRIES {
            st.dropped += 1;
            if !st.cap_warned {
                st.cap_warned = true;
                tracing::warn!(
                    "Activity registry at capacity ({MAX_ENTRIES}): \"{id}\" (and further registrations) will not appear until the registry drains"
                );
            }
            return;
        }
        let (seq, kept_parent) = match existing {
            Some((seq, parent)) => (seq, parent),
            None => {
                st.next_seq += 1;
                (st.next_seq - 1, None)
            }
        };
        let parent_id = parent_id.or(kept_parent);
        let entry = Entry {
            id: id.to_owned(),
            r#type: r#type.to_owned(),
            subject,
            status,
            current,
            total,
            parent_id,
        };
        st.entries.insert(id.to_owned(), (seq, entry));
        self.arm(st);
    }

    /// One `activity.changed` per 250 ms window; the next mutation after it fires arms a new timer.
    fn arm(&self, st: &mut State) {
        if st.timer_armed {
            return;
        }
        st.timer_armed = true;
        let hub = self.hub.clone();
        tokio::spawn(async move {
            tokio::time::sleep(DEBOUNCE).await;
            if let Some(shared) = hub.upgrade() {
                shared.activity.state().timer_armed = false;
                super::Hub(shared).emit_admin(super::SseEvent::ActivityChanged {});
            }
        });
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock_clean()
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Hub, event::SseEvent};
    use super::*;
    use serde_json::{Value, json};

    fn titled(t: &str) -> Option<Subject> {
        Some(Subject::titled(t))
    }

    fn json_of(l: &List) -> Value {
        serde_json::to_value(l).unwrap()
    }

    #[tokio::test]
    async fn running_first_then_insertion_order_kept_across_upserts() {
        let hub = Hub::new();
        let a = hub.activity();
        a.upsert_pending("a", "T", None, None);
        a.upsert_pending("b", "T", None, None);
        a.upsert_running("c", "T", titled("c"), Some(1.into()), Some(2.into()), None);
        a.upsert_running("a", "T", None, None, None, None);
        let l = json_of(&a.list(1, 25));
        let ids: Vec<_> = l["data"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["a", "c", "b"]);
        assert_eq!(l["total"], 3);
        assert_eq!(l["data"][1]["subject"], json!({"title": "c"}));
        assert_eq!(l["data"][1]["current"], 1);
        assert!(l["data"][0].get("current").is_none() && l["data"][0].get("children").is_none());
    }

    #[tokio::test]
    async fn children_group_under_their_parent_and_orphans_surface() {
        let hub = Hub::new();
        let a = hub.activity();
        a.upsert_running("p", "T", None, None, None, None);
        a.upsert_pending("k2", "T", None, Some("p".into()));
        a.upsert_running("k1", "T", None, None, None, Some("p".into()));
        a.upsert_pending("o", "T", None, Some("gone".into()));
        a.upsert_pending("k2", "T", None, None);
        let l = json_of(&a.list(1, 25));
        assert_eq!(l["total"], 2);
        assert_eq!(l["data"][0]["children"][0]["id"], "k1");
        assert_eq!(l["data"][0]["children"][1]["id"], "k2");
        assert_eq!(l["data"][0]["children"][1]["parentId"], "p");
        assert_eq!(l["data"][1]["id"], "o");
    }

    #[tokio::test]
    async fn a_held_row_goes_with_its_last_release() {
        let hub = Hub::new();
        let a = hub.activity();
        a.hold("p", "T", None);
        a.hold("p", "T", None);
        a.release("p");
        assert_eq!(a.list(1, 25).total, 1);
        a.release("p");
        assert_eq!(a.list(1, 25).total, 0);
    }

    #[tokio::test]
    async fn pagination_slices_top_level_rows_and_a_late_page_is_empty() {
        let hub = Hub::new();
        let a = hub.activity();
        for i in 0..5 {
            a.upsert_pending(&format!("i{i}"), "T", None, None);
        }
        let l = json_of(&a.list(2, 2));
        assert_eq!(l["data"].as_array().unwrap().len(), 2);
        assert_eq!(l["data"][0]["id"], "i2");
        let l = json_of(&a.list(9, 2));
        assert_eq!(
            (l["data"].as_array().unwrap().len(), l["total"].as_u64()),
            (0, Some(5))
        );
    }

    /// Wire vector of `GET /api/system/activity`: every key an entry can carry, a nested child.
    #[tokio::test]
    async fn the_list_wire_shape_is_pinned() {
        use fliks_domain::media::kind::MediaKind;
        let hub = Hub::new();
        let a = hub.activity();
        let subject = Subject {
            title: "Parity Series A".into(),
            media_id: Some(18),
            media_type: Some(MediaKind::Series),
            season_number: Some(1),
            episode_number: Some(2),
            episode_title: Some("Episode 2".into()),
            episode_id: Some(4),
            quality: Some("WEBDL-1080p".into()),
        };
        a.upsert_running(
            "Analyze:7",
            "Analyze",
            Some(subject),
            Some(1.into()),
            Some(3.into()),
            None,
        );
        a.upsert_pending("Analyze:8", "Analyze", None, Some("Analyze:7".into()));
        a.upsert_running("Rescan:1", "Rescan", None, Some(0.5.into()), None, None);
        a.upsert_pending("Identify:2", "Identify", titled("Parity Movie 01"), None);
        assert_eq!(
            json_of(&a.list(1, 25)),
            json!({
                "data": [
                    {
                        "id": "Analyze:7", "type": "Analyze", "status": "running",
                        "subject": {
                            "title": "Parity Series A", "mediaId": 18, "mediaType": "series",
                            "seasonNumber": 1, "episodeNumber": 2, "episodeTitle": "Episode 2",
                            "episodeId": 4, "quality": "WEBDL-1080p"
                        },
                        "current": 1, "total": 3,
                        "children": [
                            {"id": "Analyze:8", "type": "Analyze", "status": "pending", "parentId": "Analyze:7"}
                        ]
                    },
                    {"id": "Rescan:1", "type": "Rescan", "status": "running", "current": 0.5},
                    {
                        "id": "Identify:2", "type": "Identify", "status": "pending",
                        "subject": {"title": "Parity Movie 01"}
                    }
                ],
                "total": 3,
                "dropped": 0
            })
        );
    }

    fn task(id: i64, parent: Option<i64>, kind: &str, state: TaskState) -> TaskRow {
        let at = chrono::Utc::now();
        TaskRow {
            id,
            parent_id: parent,
            root_id: parent.unwrap_or(id),
            kind: kind.into(),
            lane: kind.into(),
            dedupe_key: None,
            payload: json!({}),
            media_id: None,
            media_file_id: None,
            subject: None,
            label: None,
            state,
            phase: None,
            priority: 0,
            position: id,
            not_before: at,
            attempt: 0,
            rerun_requested: false,
            exempt: false,
            recoveries: 0,
            retried_by: None,
            engine_job_id: None,
            origin_kind: crate::tasks::OriginKind::System,
            origin_user_id: None,
            origin_ref: None,
            stopped_by: None,
            error: None,
            result: None,
            created_at: at,
            started_at: None,
            ended_at: None,
            updated_at: at,
        }
    }

    #[tokio::test]
    async fn tasks_project_as_entries_and_the_registry_wins_a_shared_id() {
        let mut root = task(1, None, "Backup", TaskState::Running);
        root.result = Some(json!({"counts": {"total": 10, "done": 2}}));
        let mut marker = task(2, Some(1), "IntroDetection", TaskState::Queued);
        marker.payload = json!({"seasonId": 5});
        let other = task(3, Some(1), "Other", TaskState::Running);
        let counters = HashMap::from([(
            3,
            Counter {
                current: 4,
                total: Some(8),
                step: None,
            },
        )]);
        let entries: Vec<Entry> = task_entries(&[(root, 3), (marker, 0), (other, 0)], &counters)
            .into_iter()
            .map(|t| t.entry)
            .collect();
        let hub = Hub::new();
        let a = hub.activity();
        a.upsert_pending("Other:3", "Other", None, None);
        let (rows, _) = a.rows_where(|_| true);
        let l = json_of(&paged(merge(rows, entries), 0, 1, 25));
        assert_eq!(l["total"], 2);
        assert_eq!(
            l["data"][0],
            json!({
                "id": "Backup", "type": "Backup", "status": "running", "current": 5, "total": 10,
                "children": [{"id": "IntroDetection:5", "type": "IntroDetection", "status": "pending", "parentId": "Backup"}]
            })
        );
        assert_eq!(l["data"][1]["id"], "Other:3");
    }

    #[tokio::test]
    async fn capacity_drops_new_ids_but_updates_existing_ones() {
        let hub = Hub::new();
        let a = hub.activity();
        for i in 0..MAX_ENTRIES {
            a.upsert_pending(&i.to_string(), "T", None, None);
        }
        a.upsert_pending("extra", "T", None, None);
        a.upsert_pending("extra2", "T", None, None);
        a.upsert_running("0", "T", None, None, None, None);
        let l = a.list(1, 1);
        assert_eq!((l.dropped, l.total), (2, MAX_ENTRIES));
        assert_eq!(l.data[0].entry.id, "0");
        a.remove("0");
        assert!(a.claim("0", "T", None, None, None, None));
    }

    #[tokio::test]
    async fn a_claim_refuses_work_already_registered() {
        let hub = Hub::new();
        let a = hub.activity();
        a.upsert_pending("p", "T", None, None);
        assert!(!a.claim("p", "T", None, None, None, None));
        assert!(a.claim("r", "T", titled("r"), None, None, None));
        assert!(!a.claim("r", "T", None, None, None, None));
        let l = json_of(&a.list(1, 25));
        assert_eq!(
            l["data"][0],
            json!({"id": "r", "type": "T", "subject": {"title": "r"}, "status": "running"})
        );
        assert_eq!(l["data"][1]["status"], "pending");
    }

    #[tokio::test(start_paused = true)]
    async fn mutations_coalesce_into_one_ping_per_window() {
        let hub = Hub::new();
        hub.register_scope_resolver(
            std::sync::Arc::new(|_, users| Box::pin(async move { users })),
            std::sync::Arc::new(|| {}),
        );
        let mut rx = hub.subscribe();
        let a = hub.activity();
        a.upsert_pending("a", "T", None, None);
        a.upsert_pending("b", "T", None, None);
        a.remove("nope");
        tokio::time::sleep(Duration::from_millis(249)).await;
        assert!(rx.try_recv().is_err());
        tokio::time::sleep(Duration::from_millis(2)).await;
        assert!(matches!(
            &*rx.recv().await.unwrap(),
            super::super::Bus::Sse(SseEvent::ActivityChanged {})
        ));
        assert!(rx.try_recv().is_err());
        a.remove("a");
        tokio::time::sleep(Duration::from_millis(251)).await;
        assert!(rx.recv().await.is_ok());
    }
}
