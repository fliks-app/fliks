//! The `/api/commands` projection of `tasks` (`scheduler.md` rules 1-7, 20, 21;
//! `tasks.md` rule 41).
use crate::http::json::iso_ms;
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::{FromRow, PgPool};
use std::collections::HashMap;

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

/// Rows a bulk job's items are not listed (`TaskRow::unlisted`).
const LISTED: &str = r#""parentId" IS NULL AND NOT COALESCE("originRef" ? 'unlisted', false)"#;

/// The `Command` columns of a `tasks` row; a cancelled row reads as interrupted, or as stopped by a user.
/// `UpdatePlugins` alone had a body of its own, its updated/skipped summary.
fn projection(from: &str) -> String {
    format!(
        r#"SELECT id::int4 AS id, "createdAt", "updatedAt", kind AS name, {STATUS} AS status,
             "startedAt" AS "startedOn", "endedAt" AS "endedOn",
             CASE "originKind" WHEN 'manual' THEN 'manual' WHEN 'scheduled' THEN 'scheduled' ELSE 'auto' END AS trigger,
             NULLIF(payload || CASE WHEN kind = 'UpdatePlugins' THEN COALESCE(result, '{{}}'::jsonb) ELSE '{{}}'::jsonb END || CASE WHEN state = 'cancelled' AND "stoppedBy" IS NOT NULL THEN '{{"error": "system.command_stopped"}}'::jsonb
               WHEN state = 'cancelled' THEN '{{"error": "system.command_interrupted"}}'::jsonb
               WHEN error IS NOT NULL THEN jsonb_build_object('error', error->>'key') ELSE '{{}}'::jsonb END,
               '{{}}'::jsonb) AS body
           FROM {from}"#
    )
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[sqlx::test(migrations = false)]
    async fn the_commands_list_keeps_the_update_summary_and_no_row_of_a_new_kind(db: PgPool) {
        crate::db::migrate(&db).await.unwrap();
        sqlx::query(
            r#"INSERT INTO tasks (id, "rootId", kind, lane, state, payload, "originKind", result, "endedAt", position)
               VALUES (1, 1, 'UpdatePlugins', 'UpdatePlugins', 'done', '{}', 'manual',
                         '{"updated": ["a"], "skipped": []}', now(), 1),
                      (2, 2, 'Backup', 'backup', 'done', '{}', 'scheduled', '{"backup": {"filename": "x"}}', now(), 2),
                      (3, 3, 'Reprobe', 'Reprobe', 'done', '{}', 'system', NULL, now(), 3),
                      (4, 4, 'ImportSonarrFollowUp', 'x', 'done', '{}', 'system', NULL, now(), 4)"#,
        )
        .execute(&db)
        .await
        .unwrap();
        let (rows, total) = page(&db, 0, 25).await.unwrap();
        let by_name: HashMap<_, _> = rows.iter().map(|r| (r.name.as_str(), &r.body)).collect();
        assert_eq!(total, 2, "Reprobe and the follow-ups have no command row");
        assert_eq!(
            by_name["UpdatePlugins"],
            &Some(json!({"updated": ["a"], "skipped": []}))
        );
        assert_eq!(by_name["Backup"], &None);
    }
}
