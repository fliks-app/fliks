use super::{TaskRow, TaskState, kinds};
use chrono::{DateTime, Utc};
use sqlx::{FromRow, PgPool, Row};
use std::collections::HashMap;

/// Counts of a task's direct children, for the row's descendants fields.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ChildStats {
    pub total: i64,
    pub active: i64,
    pub failed: i64,
}

pub async fn child_stats(db: &PgPool, ids: &[i64]) -> sqlx::Result<HashMap<i64, ChildStats>> {
    let rows: Vec<(i64, i64, i64, i64)> = sqlx::query_as(
        r#"SELECT "parentId", count(*),
                  count(*) FILTER (WHERE state IN ('queued', 'running', 'paused')),
                  count(*) FILTER (WHERE state = 'failed')
           FROM tasks WHERE "parentId" = ANY($1) GROUP BY "parentId""#,
    )
    .bind(ids)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, total, active, failed)| {
            (
                id,
                ChildStats {
                    total,
                    active,
                    failed,
                },
            )
        })
        .collect())
}

const CHILD_SET: &str = r#"FROM tasks WHERE "parentId" = $1 AND state <> 'done'
    AND NOT (state = 'skipped' AND COALESCE(error ->> 'key', '') NOT LIKE 'tasks.skipped.%')"#;

/// Children in the D18 order: failed, running, paused, queued, stable by creation; the done are counted, not listed.
pub async fn children(
    db: &PgPool,
    parent: i64,
    limit: i64,
    offset: i64,
) -> sqlx::Result<(Vec<TaskRow>, i64)> {
    let sql = format!(
        r#"SELECT *, count(*) OVER () AS total {CHILD_SET}
           ORDER BY CASE state WHEN 'failed' THEN 0 WHEN 'running' THEN 1 WHEN 'paused' THEN 2
                               WHEN 'queued' THEN 3 ELSE 4 END, "createdAt", id
           LIMIT $2 OFFSET $3"#,
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(parent)
        .bind(limit)
        .bind(offset)
        .fetch_all(db)
        .await?;
    if rows.is_empty() && (offset > 0 || limit == 0) {
        let sql = format!("SELECT count(*) {CHILD_SET}");
        let total = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .bind(parent)
            .fetch_one(db)
            .await?;
        return Ok((Vec::new(), total));
    }
    page(rows)
}

fn page(rows: Vec<sqlx::postgres::PgRow>) -> sqlx::Result<(Vec<TaskRow>, i64)> {
    let total = rows.first().map_or(Ok(0), |r| r.try_get("total"))?;
    let data = rows
        .iter()
        .map(TaskRow::from_row)
        .collect::<sqlx::Result<_>>()?;
    Ok((data, total))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Live,
    Flat,
    History,
}

/// The `GET /api/tasks` filters; `kinds` is the set of the requested category.
#[derive(Debug, Default, Clone)]
pub struct Filter {
    pub kinds: Option<Vec<String>>,
    /// The category is `other`: kinds the registry does not know belong to it.
    pub other: bool,
    /// Kinds left out of the view (`exclude`): a category with its own page.
    pub excluded: Option<Vec<String>>,
    pub state: Option<String>,
    pub origin: Option<String>,
    pub q: Option<String>,
    pub media_id: Option<i32>,
    /// Scheduled runs that succeeded are hidden from the history unless asked for.
    pub scheduled_successes: bool,
}

const ACTIVE: &str = "('queued', 'running', 'paused')";
const KIND_IN: &str = "(KIND = ANY($1) OR ($2::bool AND KIND <> ALL($7)))";

/// The rows a view lists before the filters; `shown` is the placeholder of the scheduled-successes flag.
fn view_set(view: View, shown: &str) -> String {
    match view {
        View::Live => format!(r#"t."parentId" IS NULL AND t.state IN {ACTIVE}"#),
        View::Flat => format!(
            r#"(t.state IN {ACTIVE} OR (t.state = 'failed' AND EXISTS
                 (SELECT 1 FROM tasks r WHERE r.id = t."rootId" AND r.state IN {ACTIVE})))"#
        ),
        View::History => format!(
            r#"t."parentId" IS NULL AND t.state IN ('done', 'failed', 'cancelled', 'skipped')
             AND ({shown}::bool OR NOT (t."originKind" = 'scheduled' AND t.state = 'done'
                                        AND COALESCE((t.result #>> '{{counts,failed}}')::int, 0) = 0))"#
        ),
    }
}

fn filters(view: View) -> String {
    let own = KIND_IN.replace("KIND", "t.kind");
    let descendant = KIND_IN.replace("KIND", "d.kind");
    let (category, media) = if view == View::Flat {
        (own, r#"t."mediaId" = $6"#.to_owned())
    } else {
        (
            format!(
                r#"({own} OR EXISTS (SELECT 1 FROM tasks d WHERE d."rootId" = t.id
                     AND d.state IN {ACTIVE} AND {descendant}))"#
            ),
            r#"(t."mediaId" = $6 OR EXISTS (SELECT 1 FROM tasks d WHERE d."rootId" = t.id AND d."mediaId" = $6))"#
                .to_owned(),
        )
    };
    format!(
        r#"($1::text[] IS NULL OR {category}) AND ($6::int IS NULL OR {media})
           AND ($3::text IS NULL OR t.state = $3 OR ($3 = 'failed' AND t.state = 'done'
                AND COALESCE((t.result #>> '{{counts,failed}}')::int, 0) > 0)) AND ($4::text IS NULL OR t."originKind" = $4)
           AND ($5::text IS NULL OR t.subject ->> 'title' ILIKE $5)
           AND ($9::text[] IS NULL OR t.kind <> ALL($9))"#
    )
}

const ROOT_ORDER: &str = r#"CASE t.state WHEN 'running' THEN 0 WHEN 'paused' THEN 1 ELSE 2 END,
    (t."originKind" = 'playback') DESC, COALESCE(t."startedAt", t."createdAt") DESC, t.id DESC"#;

fn order(view: View) -> String {
    match view {
        View::Live => ROOT_ORDER.to_owned(),
        View::Flat => format!("(t.state <> 'failed'), {ROOT_ORDER}"),
        View::History => r#"t."endedAt" DESC NULLS LAST, t.id DESC"#.to_owned(),
    }
}

/// A page of the view in the order of D18, and the number of matching rows before the page.
pub async fn list(
    db: &PgPool,
    view: View,
    f: &Filter,
    limit: i64,
    offset: i64,
) -> sqlx::Result<(Vec<TaskRow>, i64)> {
    let like = f.q.as_ref().map(|q| {
        let escaped = q
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        format!("%{escaped}%")
    });
    let predicate = format!("{} AND {}", view_set(view, "$8"), filters(view));
    let sql = format!(
        "SELECT t.*, count(*) OVER () AS total FROM tasks t WHERE {predicate} ORDER BY {} LIMIT $10 OFFSET $11",
        order(view)
    );
    let known: Vec<String> = kinds::all().iter().map(|k| k.name.to_owned()).collect();
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(&f.kinds)
        .bind(f.other)
        .bind(&f.state)
        .bind(&f.origin)
        .bind(&like)
        .bind(f.media_id)
        .bind(&known)
        .bind(f.scheduled_successes)
        .bind(&f.excluded)
        .bind(limit)
        .bind(offset)
        .fetch_all(db)
        .await?;
    if rows.is_empty() && (offset > 0 || limit == 0) {
        let sql = format!("SELECT count(*) FROM tasks t WHERE {predicate}");
        let total = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .bind(&f.kinds)
            .bind(f.other)
            .bind(&f.state)
            .bind(&f.origin)
            .bind(&like)
            .bind(f.media_id)
            .bind(&known)
            .bind(f.scheduled_successes)
            .bind(&f.excluded)
            .fetch_one(db)
            .await?;
        return Ok((Vec::new(), total));
    }
    page(rows)
}

/// Roots of the view per kind, before the filters (the `counts` of the envelope).
pub async fn kind_counts(
    db: &PgPool,
    view: View,
    scheduled_successes: bool,
) -> sqlx::Result<HashMap<String, i64>> {
    let history = view == View::History;
    let set = view_set(if history { View::History } else { View::Live }, "$1");
    let sql = format!("SELECT t.kind, count(*) FROM tasks t WHERE {set} GROUP BY t.kind");
    let mut q = sqlx::query_as::<_, (String, i64)>(sqlx::AssertSqlSafe(sql));
    if history {
        q = q.bind(scheduled_successes);
    }
    Ok(q.fetch_all(db).await?.into_iter().collect())
}

/// Failures of ended roots since `since`, partial ones included (the history badge).
pub async fn failures_since(db: &PgPool, since: DateTime<Utc>) -> sqlx::Result<i64> {
    sqlx::query_scalar(
        r#"SELECT count(*) FROM tasks WHERE "parentId" IS NULL AND "endedAt" > $1 AND "retriedBy" IS NULL
             AND (state = 'failed' OR COALESCE((result #>> '{counts,failed}')::int, 0) > 0)"#,
    )
    .bind(since)
    .fetch_one(db)
    .await
}

/// The newest ended root of each kind (last run, health check).
pub async fn last_roots(db: &PgPool, kinds: &[String]) -> sqlx::Result<HashMap<String, TaskRow>> {
    let rows: Vec<TaskRow> = sqlx::query_as(
        r#"SELECT DISTINCT ON (kind) * FROM tasks
           WHERE "parentId" IS NULL AND kind = ANY($1) AND state IN ('done', 'failed', 'cancelled', 'skipped')
           ORDER BY kind, "endedAt" DESC NULLS LAST, id DESC"#,
    )
    .bind(kinds)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(|r| (r.kind.clone(), r)).collect())
}

pub async fn any_active_of(db: &PgPool, kinds: &[String]) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM tasks WHERE kind = ANY($1) AND state IN ('queued', 'running', 'paused'))",
    )
    .bind(kinds)
    .fetch_one(db)
    .await
}

/// The rows running now, or only those of `kinds`.
pub async fn running_of(db: &PgPool, kinds: Option<&[String]>) -> sqlx::Result<Vec<TaskRow>> {
    sqlx::query_as(
        "SELECT * FROM tasks WHERE state = 'running' AND ($1::text[] IS NULL OR kind = ANY($1)) ORDER BY id",
    )
        .bind(kinds)
        .fetch_all(db)
        .await
}

pub async fn user_names(db: &PgPool, ids: &[i32]) -> sqlx::Result<HashMap<i32, String>> {
    let rows: Vec<(i32, String)> =
        sqlx::query_as("SELECT id, username FROM users WHERE id = ANY($1)")
            .bind(ids)
            .fetch_all(db)
            .await?;
    Ok(rows.into_iter().collect())
}

pub async fn states_of(db: &PgPool, ids: &[i64]) -> sqlx::Result<HashMap<i64, TaskState>> {
    let rows: Vec<(i64, String)> = sqlx::query_as("SELECT id, state FROM tasks WHERE id = ANY($1)")
        .bind(ids)
        .fetch_all(db)
        .await?;
    Ok(rows
        .into_iter()
        .filter_map(|(id, s)| TaskState::try_from(s).ok().map(|s| (id, s)))
        .collect())
}

/// The kind of the first unended predecessor of each task.
pub async fn pending_deps(db: &PgPool, ids: &[i64]) -> sqlx::Result<HashMap<i64, String>> {
    let rows: Vec<(i64, String)> = sqlx::query_as(
        r#"SELECT DISTINCT ON (d."taskId") d."taskId", t.kind FROM task_deps d
           JOIN tasks t ON t.id = d."dependsOn"
           WHERE d."taskId" = ANY($1) AND t.state IN ('queued', 'running', 'paused')
           ORDER BY d."taskId", d."dependsOn""#,
    )
    .bind(ids)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().collect())
}

/// Running tasks per lane.
pub async fn lane_running(db: &PgPool, lanes: &[String]) -> sqlx::Result<HashMap<String, i64>> {
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "SELECT lane, count(*) FROM tasks WHERE state = 'running' AND lane = ANY($1) GROUP BY lane",
    )
    .bind(lanes)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().collect())
}
