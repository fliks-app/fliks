//! The `/api/system/activity` projection (D15): the active tasks as legacy entries.
use super::{TaskRow, TaskState, progress::Counter};
use crate::{
    events::event::{Num, Subject},
    state::AppState,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{FromRow, Row as _};
use std::collections::HashMap;

const MAX_ENTRIES: usize = 20_000;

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

pub fn paged(rows: Vec<Row>, page: usize, limit: usize) -> List {
    let total = rows.len();
    let start = page.saturating_sub(1).saturating_mul(limit);
    List {
        data: rows.into_iter().skip(start).take(limit).collect(),
        total,
        dropped: 0,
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

/// The entries as rows: a child under its parent's row (a child whose parent is not listed is a
/// top-level row), running before pending at top level and inside each parent, in id order.
pub fn nest(entries: Vec<Entry>) -> Vec<Row> {
    let (kids, roots): (Vec<_>, Vec<_>) = entries.into_iter().partition(|e| e.parent_id.is_some());
    let mut rows: Vec<Row> = roots
        .into_iter()
        .map(|entry| Row {
            entry,
            children: vec![],
        })
        .collect();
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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

    #[test]
    fn tasks_project_as_nested_entries_and_pages() {
        let mut root = task(1, None, "Backup", TaskState::Running);
        root.result = Some(json!({"counts": {"total": 10, "done": 2}}));
        let mut marker = task(2, Some(1), "IntroDetection", TaskState::Queued);
        marker.payload = json!({"seasonId": 5});
        let other = task(3, Some(1), "Other", TaskState::Running);
        let lone = task(4, None, "Identify", TaskState::Queued);
        let counters = HashMap::from([(
            3,
            Counter {
                current: 4,
                total: Some(8),
                ..Default::default()
            },
        )]);
        let rows = [(lone, 0), (root, 3), (marker, 0), (other, 0)];
        let entries: Vec<Entry> = task_entries(&rows, &counters)
            .into_iter()
            .map(|t| t.entry)
            .collect();
        let l = serde_json::to_value(paged(nest(entries), 1, 25)).unwrap();
        assert_eq!(
            (l["total"].clone(), l["dropped"].clone()),
            (json!(2), json!(0))
        );
        assert_eq!(
            l["data"][0],
            json!({
                "id": "Backup", "type": "Backup", "status": "running", "current": 5, "total": 10,
                "children": [
                    {"id": "Other:3", "type": "Other", "status": "running", "current": 4, "total": 8, "parentId": "Backup"},
                    {"id": "IntroDetection:5", "type": "IntroDetection", "status": "pending", "parentId": "Backup"}
                ]
            })
        );
        assert_eq!(l["data"][1]["id"], "Identify:0");
        assert_eq!(
            serde_json::to_value(paged(vec![], 9, 2)).unwrap()["total"],
            0
        );
    }
}
