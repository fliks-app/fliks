use super::{
    config::{self, Failure, Sent, Smtp, enabled},
    devices::FORMATS,
    message,
};
use crate::{
    http::{
        AppError,
        auth::{Authed, SessionAuthed},
        json::iso_ms,
        validate::{PathParams, ValidJson},
    },
    state::AppState,
    stream::{book_format, resolve_file},
    tasks::{self, NewTask, Origin, TaskCtx, TaskError},
};
use axum::{Json, extract::State, http::StatusCode};
use chrono::{DateTime, Utc};
use fliks_domain::acl::{Action, Subject};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::AsyncReadExt;

const PER_HOUR: i64 = 20;
const IN_FLIGHT: i64 = 3;
const RECENT: i64 = 20;
const ERROR_MAX: usize = 300;

/// The `book_sends` row with the live status of its task: the stored one is only ever terminal.
const SELECT: &str = r#"SELECT b.id, b."deviceName" AS device_name, b."fileName" AS file_name, b.bytes,
       CASE WHEN b.status IN ('sent', 'failed') THEN b.status
            WHEN t.state = 'running' THEN 'sending'
            WHEN t.state IS NOT NULL THEN 'queued'
            ELSE 'failed' END AS status,
       CASE WHEN b.status IN ('sent', 'failed') THEN b.error
            WHEN t.state IS NULL THEN 'interrupted' END AS error,
       b."createdAt" AS created_at, b."updatedAt" AS updated_at
FROM book_sends b
LEFT JOIN LATERAL (SELECT state FROM tasks
                   WHERE "dedupeKey" = 'send:' || b.id AND state IN ('queued', 'running', 'paused')
                   LIMIT 1) t ON true"#;

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct BookSend {
    id: i32,
    device_name: String,
    file_name: String,
    bytes: i64,
    status: String,
    error: Option<String>,
    #[serde(with = "iso_ms")]
    created_at: DateTime<Utc>,
    #[serde(with = "iso_ms")]
    updated_at: DateTime<Utc>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[serde(rename_all = "camelCase")]
pub struct SendDto {
    file_id: i32,
}

fn too_many() -> AppError {
    AppError::with_message(
        StatusCode::TOO_MANY_REQUESTS,
        "send_to_device.error_rate_limited",
    )
}

#[utoipa::path(post, path = "/api/email-devices/{id}/send", responses((status = 202)))]
pub async fn send(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    PathParams(id): PathParams<i32>,
    ValidJson(dto): ValidJson<SendDto>,
) -> Result<(StatusCode, Json<BookSend>), AppError> {
    a.require(Action::Create, Subject::EmailDevice)?;
    a.require(Action::Read, Subject::Media)?;
    let smtp = config::load(&st.db)
        .await?
        .ok_or_else(|| AppError::bad_request("send_to_device.error_not_configured"))?;
    // The same file ACL as a download: a hidden file answers like a missing one.
    let file = resolve_file(&st, Some(&a), i64::from(dto.file_id)).await?;
    let ext = file.ext.trim_start_matches('.');
    if !FORMATS.contains(&ext) {
        return Err(AppError::bad_request("send_to_device.error_format"));
    }
    if file.size > smtp.max_bytes {
        return Err(AppError::payload_too_large("send_to_device.error_too_big"));
    }
    let name = message::attachment_name(&file.relative_path);
    let mut tx = st.db.begin().await?;
    // The user row serialises two requests, so the limits hold.
    sqlx::query_scalar!(
        r#"SELECT id FROM users WHERE id = $1 FOR NO KEY UPDATE"#,
        a.user.id
    )
    .fetch_one(&mut *tx)
    .await?;
    let device = sqlx::query!(
        r#"SELECT name, kind, address, formats FROM email_devices WHERE id = $1 AND "userId" = $2"#,
        id,
        a.user.id
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::not_found("email_devices.error_unknown"))?;
    if device.kind == "other" && !a.perms.can(Action::Manage, &Subject::Settings) {
        return Err(AppError::forbidden("email_devices.error_kind_forbidden"));
    }
    if !device.formats.iter().any(|f| f == ext) {
        return Err(AppError::bad_request("send_to_device.error_format"));
    }
    let (hour, flying): (i64, i64) = sqlx::query_as(
        r#"SELECT count(*) FILTER (WHERE b."createdAt" > now() - interval '1 hour'),
                  count(*) FILTER (WHERE b.status NOT IN ('sent', 'failed') AND EXISTS (
                    SELECT 1 FROM tasks t WHERE t."dedupeKey" = 'send:' || b.id
                      AND t.state IN ('queued', 'running', 'paused')))
           FROM book_sends b WHERE b."userId" = $1"#,
    )
    .bind(a.user.id)
    .fetch_one(&mut *tx)
    .await?;
    if hour >= PER_HOUR || flying >= IN_FLIGHT {
        return Err(too_many());
    }
    let row: BookSend = sqlx::query_as(
        r#"INSERT INTO book_sends ("userId", "deviceId", "deviceName", "fileId", "fileName", bytes)
           VALUES ($1, $2, $3, $4, $5, $6)
           RETURNING id, "deviceName" AS device_name, "fileName" AS file_name, bytes, status, error,
                     "createdAt" AS created_at, "updatedAt" AS updated_at"#,
    )
    .bind(a.user.id)
    .bind(id)
    .bind(&device.name)
    .bind(file.id)
    .bind(&name)
    .bind(i64::try_from(file.size).unwrap_or(i64::MAX))
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    tracing::info!(
        user = a.user.id,
        device = id,
        file = file.id,
        send = row.id,
        "book send queued"
    );
    let new = NewTask::new("BookSend")
        .payload(json!({ "sendId": row.id }))
        .origin(Origin::manual(Some(a.user.id)));
    tasks::enqueue(&st, new)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;
    Ok((StatusCode::ACCEPTED, Json(row)))
}

/// The task body: delivers one send and records its terminal status on the `book_sends` row.
pub async fn send_body(ctx: TaskCtx) -> Result<Option<Value>, TaskError> {
    let id = ctx.row.payload["sendId"]
        .as_i64()
        .and_then(|i| i32::try_from(i).ok())
        .ok_or_else(|| TaskError::Failed("email.send.internal".into()))?;
    let (status, error, sent) = match deliver(&ctx.st, id).await {
        Ok(sent) => ("sent", None, Some(sent)),
        Err(e) => {
            tracing::warn!(send = id, "book send failed: {}", e.detail);
            ("failed", Some(e.code), None)
        }
    };
    sqlx::query(r#"UPDATE book_sends SET status = $2, error = $3 WHERE id = $1"#)
        .bind(id)
        .bind(status)
        .bind(error)
        .execute(&ctx.st.db)
        .await?;
    if let Some(sent) = sent {
        sent.close().await;
    }
    match error {
        None => Ok(None),
        Some(code) => Err(TaskError::Failed(format!("email.send.{code}"))),
    }
}

async fn deliver(st: &AppState, send: i32) -> Result<Sent, Failure> {
    let (device, file, name): (Option<i32>, Option<i32>, String) =
        sqlx::query_as(r#"SELECT "deviceId", "fileId", "fileName" FROM book_sends WHERE id = $1"#)
            .bind(send)
            .fetch_one(&st.db)
            .await
            .map_err(|e| Failure::new("internal", e))?;
    let to: String = match device {
        Some(d) => sqlx::query_scalar("SELECT address FROM email_devices WHERE id = $1")
            .bind(d)
            .fetch_optional(&st.db)
            .await
            .map_err(|e| Failure::new("internal", e))?,
        None => None,
    }
    .ok_or_else(|| Failure::new("internal", "device deleted"))?;
    let file = resolve_file(
        st,
        None,
        i64::from(file.ok_or_else(|| Failure::new("file_unreadable", "file deleted"))?),
    )
    .await
    .map_err(|e| Failure::new("file_unreadable", e))?;
    let (path, size) = (file.absolute, file.size);
    let mime = book_format(&file.ext).unwrap_or("application/octet-stream");
    let smtp = config::load(&st.db)
        .await
        .map_err(|e| Failure::new("internal", e))?
        .ok_or_else(|| Failure::new("not_configured", "smtp no longer configured"))?;
    let mut data = Vec::new();
    let read = async {
        tokio::fs::File::open(&path)
            .await?
            .take(smtp.max_bytes + 1)
            .read_to_end(&mut data)
            .await
    };
    tokio::time::timeout(Smtp::budget(size as usize), read)
        .await
        .map_err(|_| Failure::new("file_unreadable", "file read timed out"))?
        .map_err(|e| Failure::new("file_unreadable", e))?;
    if data.len() as u64 > smtp.max_bytes {
        return Err(Failure::new("too_big", "file grew past the limit"));
    }
    let to =
        message::parse_address(&to).ok_or_else(|| Failure::new("internal", "stored address"))?;
    let from = smtp.from.clone();
    // Encoding the attachment is CPU work, so it stays off the async workers.
    let (envelope, raw) =
        tokio::task::spawn_blocking(move || message::book_raw(&from, to, &name, mime, data))
            .await
            .map_err(|e| Failure::new("internal", e))?
            .map_err(|e| Failure::new("internal", e))?;
    smtp.send(&envelope, &raw).await
}

/// Mails a plain text from the server to one address.
pub async fn send_text(
    db: &sqlx::PgPool,
    to: &str,
    subject: &str,
    body: String,
) -> Result<(), Failure> {
    let smtp = config::load(db)
        .await
        .map_err(|e| Failure::new("internal", e))?
        .ok_or_else(|| Failure::new("not_configured", "mail is not configured"))?;
    let to = message::parse_address(to)
        .ok_or_else(|| Failure::new("internal", "not an e-mail address"))?;
    let (envelope, raw) = message::text_raw(&smtp.from, to, subject, body)
        .map_err(|e| Failure::new("internal", e))?;
    smtp.send(&envelope, &raw).await?.close().await;
    Ok(())
}

/// The daily prune: a send log older than 30 days is of no use, and `book_sends` grows by up to 20
/// rows per user per hour.
pub async fn prune(db: &sqlx::PgPool) -> sqlx::Result<u64> {
    sqlx::query(r#"DELETE FROM book_sends WHERE "createdAt" < now() - interval '30 days'"#)
        .execute(db)
        .await
        .map(|r| r.rows_affected())
}

#[utoipa::path(get, path = "/api/book-sends", responses((status = 200)))]
pub async fn recent(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
) -> Result<Json<Vec<BookSend>>, AppError> {
    let rows: Vec<BookSend> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        r#"{SELECT} WHERE b."userId" = $1 ORDER BY b.id DESC LIMIT $2"#
    )))
    .bind(a.user.id)
    .bind(RECENT)
    .fetch_all(&st.db)
    .await?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestDto {
    to: String,
}

/// The admin's test: unlike a user's send, the answer carries the server's own error text.
#[utoipa::path(post, path = "/api/email/test", responses((status = 200)))]
pub async fn test_send(
    State(st): State<AppState>,
    authed: Authed,
    ValidJson(dto): ValidJson<TestDto>,
) -> Result<Json<Value>, AppError> {
    authed.require(Action::Manage, Subject::All)?;
    let to = message::parse_address(&dto.to)
        .ok_or_else(|| AppError::bad_request(vec!["to must be an e-mail address"]))?;
    if !enabled(&st.db).await? {
        return Err(AppError::bad_request("send_to_device.error_not_configured"));
    }
    let body = "The mail settings of your Fliks server work.".to_owned();
    let outcome = send_text(&st.db, to.as_ref(), "Fliks test message", body).await;
    Ok(Json(match outcome {
        Ok(()) => json!({"ok": true, "message": "Test message sent"}),
        Err(e) => json!({"ok": false, "message": message::clean(&e.detail, ERROR_MAX)}),
    }))
}
