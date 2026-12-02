//! The `/api/system/activity` projection (D15): the active tasks as legacy entries.
use super::{TaskRow, TaskState, kinds, progress::Counter};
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

/// The legacy `(type, id)` of a task's entry; a folder or file a bulk job walked is named after the job.
fn entry_ident(row: &TaskRow, parent: Option<&TaskRow>) -> Option<(String, String)> {
    let (kind, id) = crate::tasks::kinds::lookup(&row.kind)?.activity?(row)?;
    match parent {
        Some(p)
            if matches!(row.kind.as_str(), "Rescan" | "RefreshMediaMetadata")
                && kinds::BULK_ACTIVITY.contains(&p.kind.as_str()) =>
        {
            let media = row.media_id.unwrap_or_default();
            Some((p.kind.clone(), format!("{}:{media}", p.kind)))
        }
        _ => Some((kind, id)),
    }
}

/// The entries of the active tasks 7.4.0 listed, each with the number of its finished children (a root's progress).
pub fn task_entries(rows: &[(TaskRow, i64)], counters: &HashMap<i64, Counter>) -> Vec<TaskEntry> {
    let by_id: HashMap<i64, &TaskRow> = rows.iter().map(|(r, _)| (r.id, r)).collect();
    let idents: HashMap<i64, (String, String)> = rows
        .iter()
        .filter_map(|(r, _)| {
            let parent = r.parent_id.and_then(|p| by_id.get(&p).copied());
            Some((r.id, entry_ident(r, parent)?))
        })
        .collect();
    rows.iter()
        .filter(|(r, _)| idents.contains_key(&r.id))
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

/// The entries as rows: a child under its parent's row, running before pending at top level and inside
/// each parent, in id order. A child whose parent is not listed is a top-level row; a grandchild is dropped.
pub fn nest(entries: Vec<Entry>) -> Vec<Row> {
    let ids: std::collections::HashSet<String> = entries.iter().map(|e| e.id.clone()).collect();
    let (kids, roots): (Vec<_>, Vec<_>) = entries
        .into_iter()
        .partition(|e| e.parent_id.as_ref().is_some_and(|p| ids.contains(p)));
    let mut rows: Vec<Row> = roots
        .into_iter()
        .map(|entry| Row {
            entry,
            children: vec![],
        })
        .collect();
    for kid in kids {
        let parent = kid.parent_id.as_deref().unwrap_or_default();
        if let Some(row) = rows.iter_mut().find(|r| r.entry.id == parent) {
            row.children.push(kid);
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
    fn only_the_entries_of_7_4_0_are_listed_with_unique_ids() {
        let mut root = task(1, None, "RescanAll", TaskState::Running);
        root.result = Some(json!({"counts": {"total": 10, "done": 2}}));
        let mut child = task(2, Some(1), "Rescan", TaskState::Queued);
        child.media_id = Some(7);
        let mut grandchild = task(3, Some(2), "GenerateSprite", TaskState::Running);
        grandchild.payload = json!({"fileId": 9});
        let mut lone = task(4, None, "Identify", TaskState::Queued);
        lone.media_id = Some(3);
        let backup = task(5, None, "Backup", TaskState::Running);
        let (a, b) = (
            task(6, None, "optimize", TaskState::Queued),
            task(7, None, "optimize", TaskState::Queued),
        );
        let rows = [
            (lone, 0),
            (root, 3),
            (child, 0),
            (grandchild, 0),
            (backup, 0),
            (a, 0),
            (b, 0),
        ];
        let entries: Vec<Entry> = task_entries(&rows, &HashMap::new())
            .into_iter()
            .map(|t| t.entry)
            .collect();
        let l = serde_json::to_value(paged(nest(entries), 1, 25)).unwrap();
        assert_eq!(l["total"], 2, "no entry for a kind 7.4.0 never listed");
        assert_eq!(
            l["data"][0],
            json!({
                "id": "RescanAll", "type": "RescanAll", "status": "running", "current": 5, "total": 10,
                "children": [
                    {"id": "RescanAll:7", "type": "RescanAll", "status": "pending", "parentId": "RescanAll"}
                ]
            }),
            "a bulk child is named after its job, a grandchild is not listed"
        );
        assert_eq!(l["data"][1]["id"], "Identify:3");
        assert_eq!(
            serde_json::to_value(paged(vec![], 9, 2)).unwrap()["total"],
            0
        );
    }
}
