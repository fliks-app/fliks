//! Box state and reports, kept on the box's sessions.
use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::PgPool;

/// Sessions of one box (several accounts) share this key.
const DEVICE: &str = r#"COALESCE(s."deviceId", s.id::text)"#;
pub const REPORTS_KEPT: i64 = 5;

#[derive(sqlx::FromRow)]
pub struct BoxSession {
    pub device: String,
    pub name: Option<String>,
    pub username: String,
    pub client: String,
    pub last_seen_at: DateTime<Utc>,
    pub health: Option<Value>,
}

#[derive(sqlx::FromRow)]
pub struct Report {
    pub device: String,
    pub text: String,
    pub created_at: DateTime<Utc>,
}

/// The live box sessions of enabled accounts, most recently seen first.
pub async fn box_sessions(db: &PgPool, now: DateTime<Utc>) -> sqlx::Result<Vec<BoxSession>> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        r#"SELECT {DEVICE} AS device, s."deviceName" AS name, u.username, s.client,
                  s."lastSeenAt" AS last_seen_at, s."boxHealth" AS health
           FROM sessions s JOIN users u ON u.id = s."userId" AND u.enabled
           WHERE starts_with(s.client, $1) AND session_is_live(s.id, $2)
           ORDER BY s."lastSeenAt" DESC, s.id DESC"#
    )))
    .bind(super::BOX_CLIENT)
    .bind(now)
    .fetch_all(db)
    .await
}

/// Newest first, only from live sessions.
pub async fn reports(db: &PgPool, now: DateTime<Utc>) -> sqlx::Result<Vec<Report>> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        r#"SELECT {DEVICE} AS device, r.text, r."createdAt" AS created_at
           FROM box_reports r JOIN sessions s ON s.id = r."sessionId"
           WHERE session_is_live(s.id, $1)
           ORDER BY r."createdAt" DESC, r.id DESC"#
    )))
    .bind(now)
    .fetch_all(db)
    .await
}

pub async fn set_health(
    db: &PgPool,
    session: i32,
    client: &str,
    health: &Value,
    now: DateTime<Utc>,
) -> sqlx::Result<()> {
    sqlx::query!(
        r#"UPDATE sessions SET "boxHealth" = $2, client = $3, "lastSeenAt" = $4 WHERE id = $1"#,
        session,
        health,
        client,
        now
    )
    .execute(db)
    .await?;
    Ok(())
}

/// Stores a report and keeps the last `REPORTS_KEPT` of the box; `false` when its last one is
/// younger than `min_gap`.
pub async fn add_report(
    db: &PgPool,
    session: i32,
    text: &str,
    now: DateTime<Utc>,
    min_gap: chrono::Duration,
) -> sqlx::Result<bool> {
    let mut tx = db.begin().await?;
    let device: String = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT {DEVICE} FROM sessions s WHERE s.id = $1"
    )))
    .bind(session)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('box-report'), hashtext($1))")
        .bind(&device)
        .execute(&mut *tx)
        .await?;
    let same_box = format!(
        r#"FROM box_reports r JOIN sessions s ON s.id = r."sessionId" WHERE {DEVICE} = $1"#
    );
    let recent: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT EXISTS (SELECT 1 {same_box} AND r."createdAt" > $2)"#
    )))
    .bind(&device)
    .bind(now - min_gap)
    .fetch_one(&mut *tx)
    .await?;
    if recent {
        return Ok(false);
    }
    sqlx::query!(
        r#"INSERT INTO box_reports ("sessionId", text, "createdAt") VALUES ($1, $2, $3)"#,
        session,
        text,
        now
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"DELETE FROM box_reports WHERE id IN
             (SELECT r.id {same_box} ORDER BY r."createdAt" DESC, r.id DESC OFFSET $2)"#
    )))
    .bind(&device)
    .bind(REPORTS_KEPT)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(true)
}
