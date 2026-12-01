//! The `/api/commands` projection of `tasks` and the audit wrapper (`scheduler.md` rules 1-7, 20, 21;
//! `tasks.md` rule 41).
use crate::{events::SseEvent, http::json::iso_ms, state::AppState};
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::{FromRow, PgPool};
use std::{collections::HashMap, fmt::Display, future::Future};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Trigger {
    Manual,
    Scheduled,
    /// Marker detection after an import, and the boot `RescanStaleProbes`.
    Auto,
}

impl Trigger {
    /// The `originKind` a legacy trigger is stored as.
    fn origin(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Scheduled => "scheduled",
            Self::Auto => "system",
        }
    }
}

/// A row as `GET /commands` lists it: every key present.
#[derive(Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Command {
    pub id: i32,
    #[serde(with = "iso_ms")]
    #[sqlx(rename = "createdAt")]
    pub created_at: DateTime<Utc>,
    #[serde(with = "iso_ms")]
    #[sqlx(rename = "updatedAt")]
    pub updated_at: DateTime<Utc>,
    pub name: String,
    pub status: String,
    #[serde(with = "iso_ms::opt")]
    #[sqlx(rename = "startedOn")]
    pub started_on: Option<DateTime<Utc>>,
    #[serde(with = "iso_ms::opt")]
    #[sqlx(rename = "endedOn")]
    pub ended_on: Option<DateTime<Utc>>,
    pub trigger: String,
    pub body: Option<Value>,
}

/// The legacy status of a task state (`tasks.md` rule 41).
const STATUS: &str = "CASE state WHEN 'queued' THEN 'queued' WHEN 'running' THEN 'running' \
    WHEN 'paused' THEN 'running' WHEN 'done' THEN 'completed' WHEN 'skipped' THEN 'completed' ELSE 'failed' END";

/// Rows a bulk job's items are not listed (`TaskRow::in_bulk`).
const LISTED: &str = r#"NOT COALESCE("originRef" ? 'bulk', false)"#;

/// The `Command` columns of a `tasks` row; a cancelled row reads as interrupted.
fn projection(from: &str) -> String {
    format!(
        r#"SELECT id::int4 AS id, "createdAt", "updatedAt", kind AS name, {STATUS} AS status,
             "startedAt" AS "startedOn", "endedAt" AS "endedOn",
             CASE "originKind" WHEN 'manual' THEN 'manual' WHEN 'scheduled' THEN 'scheduled' ELSE 'auto' END AS trigger,
             NULLIF(payload || CASE WHEN state = 'cancelled' THEN '{{"error": "system.command_interrupted"}}'::jsonb
               WHEN error IS NOT NULL THEN jsonb_build_object('error', error->>'key') ELSE '{{}}'::jsonb END,
               '{{}}'::jsonb) AS body
           FROM {from}"#
    )
}

/// An external-kind root: `lane` is the name, `rootId` and `position` its own id (`tasks.md` rule 10).
async fn insert(
    db: &PgPool,
    name: &str,
    state: &str,
    trigger: Trigger,
    body: Option<Value>,
) -> sqlx::Result<Command> {
    let sql = format!(
        r#"WITH n AS (SELECT nextval(pg_get_serial_sequence('tasks', 'id')) AS id),
             ins AS (
               INSERT INTO tasks (id, "rootId", position, kind, lane, state, "originKind", payload, "startedAt")
               SELECT id, id, id, $1::text, $1::text, $2::text, $3::text, COALESCE($4::jsonb, '{{}}'::jsonb),
                      CASE WHEN $2::text = 'running' THEN now() END
               FROM n RETURNING *)
           {}"#,
        projection("ins")
    );
    sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(name)
        .bind(state)
        .bind(trigger.origin())
        .bind(body)
        .fetch_one(db)
        .await
}

pub async fn insert_running(db: &PgPool, name: &str, trigger: Trigger) -> sqlx::Result<i32> {
    Ok(insert(db, name, "running", trigger, None).await?.id)
}

pub async fn insert_queued(db: &PgPool, name: &str) -> sqlx::Result<Command> {
    insert_queued_with_body(db, name, Trigger::Manual, None).await
}

/// A queued row of a job that runs detached (`detectSeason`), with its `body` as the caller reads it back.
pub async fn insert_queued_with_body(
    db: &PgPool,
    name: &str,
    trigger: Trigger,
    body: Option<Value>,
) -> sqlx::Result<Command> {
    insert(db, name, "queued", trigger, body).await
}

/// The projected row of a task (a server kind enqueued by `POST /api/commands`).
pub async fn command_of(db: &PgPool, id: i64) -> sqlx::Result<Command> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{} WHERE id = $1",
        projection("tasks")
    )))
    .bind(id)
    .fetch_one(db)
    .await
}

pub async fn mark_running(db: &PgPool, id: i32) -> sqlx::Result<()> {
    sqlx::query(r#"UPDATE tasks SET state = 'running', "startedAt" = now() WHERE id = $1"#)
        .bind(i64::from(id))
        .execute(db)
        .await
        .map(drop)
}

/// A completed row; a `body` replaces the row's payload.
pub async fn finish(db: &PgPool, id: i32, body: Option<Value>) -> sqlx::Result<()> {
    sqlx::query(
        r#"UPDATE tasks SET state = 'done', "endedAt" = now(), payload = COALESCE($2::jsonb - 'error', payload)
           WHERE id = $1"#,
    )
    .bind(i64::from(id))
    .bind(body)
    .execute(db)
    .await
    .map(drop)
}

/// A failed row keeps its payload (the subject) and gains the reason in `error.key`.
pub async fn fail(db: &PgPool, id: i32, error: &str) -> sqlx::Result<()> {
    sqlx::query(
        r#"UPDATE tasks SET state = 'failed', "endedAt" = now(), error = jsonb_build_object('key', $2::text)
           WHERE id = $1"#,
    )
    .bind(i64::from(id))
    .bind(error)
    .execute(db)
    .await
    .map(drop)
}

pub async fn clear_history(db: &PgPool) -> sqlx::Result<u64> {
    let names = crate::tasks::kinds::legacy_names();
    let n = crate::tasks::store::clear_history(db, Some(&names)).await?;
    tracing::info!("Command history cleared: {n} row(s) deleted");
    Ok(n)
}

pub async fn page(db: &PgPool, offset: i64, limit: i64) -> sqlx::Result<(Vec<Command>, i64)> {
    let names = crate::tasks::kinds::legacy_names();
    let sql = format!(
        r#"{} WHERE kind = ANY($1) AND {LISTED} ORDER BY "createdAt" DESC, id DESC OFFSET $2 LIMIT $3"#,
        projection("tasks")
    );
    let rows = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(&names)
        .bind(offset)
        .bind(limit)
        .fetch_all(db)
        .await?;
    let total = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT count(*) FROM tasks WHERE kind = ANY($1) AND {LISTED}"
    )))
    .bind(&names)
    .fetch_one(db)
    .await?;
    Ok((rows, total))
}

/// `startedOn` and `status` of the newest row per name (rule 12).
pub async fn last_runs(
    db: &PgPool,
    names: &[String],
) -> sqlx::Result<HashMap<String, (Option<DateTime<Utc>>, String)>> {
    let rows: Vec<(String, Option<DateTime<Utc>>, String)> =
        sqlx::query_as(sqlx::AssertSqlSafe(format!(
            r#"SELECT DISTINCT ON (kind) kind, "startedAt", {STATUS} FROM tasks
           WHERE kind = ANY($1) ORDER BY kind, "createdAt" DESC, id DESC"#
        )))
        .bind(names)
        .fetch_all(db)
        .await?;
    Ok(rows.into_iter().map(|(n, s, st)| (n, (s, st))).collect())
}

/// What a job hands back for its row's `body`.
pub trait JobBody {
    fn into_body(self) -> Option<Value>;
}

impl JobBody for () {
    fn into_body(self) -> Option<Value> {
        None
    }
}

impl JobBody for Option<Value> {
    fn into_body(self) -> Option<Value> {
        self
    }
}

/// Runs an already inserted row from `running` to its end (rules 4, 6); the error is logged, never returned.
pub async fn execute<T: JobBody, E: Display>(
    st: &AppState,
    id: i32,
    name: &str,
    failed: &str,
    work: impl Future<Output = Result<T, E>>,
) {
    st.hub
        .emit_admin(SseEvent::CommandStarted { name: name.into() });
    st.tasks.changed(&st.hub);
    let (status, recorded) = match work.await {
        Ok(out) => ("completed", finish(&st.db, id, out.into_body()).await),
        Err(e) => {
            tracing::error!("Command {name} {failed}: {e}");
            ("failed", fail(&st.db, id, &e.to_string()).await)
        }
    };
    if let Err(e) = recorded {
        tracing::error!("Command {name}: cannot record {status}: {e}");
    }
    st.tasks.changed(&st.hub);
    st.hub.emit_admin(SseEvent::CommandCompleted {
        name: name.into(),
        status: status.into(),
    });
}

/// Every in-process audited job runs here, so its task row and events follow one lifecycle.
/// Without a row the work does not run and the answer is `false`.
pub async fn run_audited<T: JobBody, E: Display>(
    st: &AppState,
    name: &str,
    trigger: Trigger,
    work: impl Future<Output = Result<T, E>>,
) -> bool {
    match insert_running(&st.db, name, trigger).await {
        Ok(id) => {
            execute(st, id, name, "error", work).await;
            true
        }
        Err(e) => {
            tracing::error!("Command {name}: cannot insert its row: {e}");
            false
        }
    }
}
