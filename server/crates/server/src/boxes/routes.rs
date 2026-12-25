use super::{BOX_CLIENT, db};
use crate::{
    http::{
        AppError,
        auth::{Authed, SessionAuthed},
        json::iso_ms,
        validate::ValidJson,
    },
    state::AppState,
};
use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode},
};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const REPORT_MAX_BYTES: usize = 64 * 1024;
const REASON_MAX: usize = 200;
const REPORT_GAP_SECS: i64 = 60;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Update {
    Ok,
    Available,
    Returned,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Card {
    Ok,
    Worn,
    Readonly,
}

/// What a box says about itself, `true` meaning a problem; a newer box's unknown fields are dropped.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Health {
    #[serde(skip_serializing_if = "Option::is_none")]
    update: Option<Update>,
    #[serde(skip_serializing_if = "Option::is_none")]
    update_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    power: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    card: Option<Card>,
    #[serde(skip_serializing_if = "Option::is_none")]
    disk_full: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    remote_battery: Option<u8>,
}

/// The session of a box asking about itself.
fn box_session(a: &Authed, headers: &HeaderMap) -> Result<(i32, String), AppError> {
    let client = crate::http::client::from_headers(headers).filter(|c| c.starts_with(BOX_CLIENT));
    match (a.session, client) {
        (Some(session), Some(client)) => Ok((session, client)),
        _ => Err(AppError::bare(StatusCode::FORBIDDEN)),
    }
}

#[utoipa::path(put, path = "/api/devices/boxes/health", responses((status = 204)))]
pub async fn health(
    State(st): State<AppState>,
    headers: HeaderMap,
    SessionAuthed(a): SessionAuthed,
    ValidJson(dto): ValidJson<Health>,
) -> Result<StatusCode, AppError> {
    let (session, client) = box_session(&a, &headers)?;
    let mut errs = vec![];
    if dto.remote_battery.is_some_and(|b| b > 100) {
        errs.push("remoteBattery must not be greater than 100".to_owned());
    }
    if dto
        .update_reason
        .as_deref()
        .is_some_and(|r| r.chars().count() > REASON_MAX || r.contains('\0'))
    {
        errs.push(format!(
            "updateReason must be shorter than or equal to {REASON_MAX} characters"
        ));
    }
    if !errs.is_empty() {
        return Err(AppError::bad_request(errs));
    }
    let health = serde_json::to_value(&dto).map_err(|e| AppError::internal(e.to_string()))?;
    db::set_health(&st.db, session, &client, &health, Utc::now()).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportDto {
    text: String,
}

#[utoipa::path(post, path = "/api/devices/reports", responses((status = 201)))]
pub async fn report(
    State(st): State<AppState>,
    headers: HeaderMap,
    SessionAuthed(a): SessionAuthed,
    ValidJson(dto): ValidJson<ReportDto>,
) -> Result<StatusCode, AppError> {
    let (session, _) = box_session(&a, &headers)?;
    if dto.text.is_empty() || dto.text.len() > REPORT_MAX_BYTES || dto.text.contains('\0') {
        return Err(AppError::bad_request(vec![format!(
            "text must be 1 to {REPORT_MAX_BYTES} bytes"
        )]));
    }
    let gap = Duration::seconds(REPORT_GAP_SECS);
    if !db::add_report(&st.db, session, &dto.text, Utc::now(), gap).await? {
        return Err(AppError::with_message(
            StatusCode::TOO_MANY_REQUESTS,
            "Too many reports, try again later",
        ));
    }
    Ok(StatusCode::CREATED)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportItem {
    #[serde(with = "iso_ms")]
    created_at: DateTime<Utc>,
    account: String,
    text: String,
}

/// One line per box; nothing about what it plays.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoxItem {
    id: String,
    name: Option<String>,
    account: String,
    client_version: String,
    #[serde(with = "iso_ms")]
    last_seen_at: DateTime<Utc>,
    health: Option<Value>,
    reports: Vec<ReportItem>,
}

#[utoipa::path(get, path = "/api/devices/boxes", responses((status = 200)))]
pub async fn list(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
) -> Result<Json<Vec<BoxItem>>, AppError> {
    if !a.unlimited() {
        return Err(AppError::bare(StatusCode::FORBIDDEN));
    }
    let now = Utc::now();
    let mut boxes: Vec<BoxItem> = vec![];
    for s in db::box_sessions(&st.db, now).await? {
        match boxes.iter_mut().find(|b| b.id == s.device) {
            Some(b) => {
                // The account shown is the one whose state is shown.
                if b.health.is_none() && s.health.is_some() {
                    (b.health, b.account) = (s.health, s.username);
                }
                b.name = b.name.take().or(s.name);
            }
            None => boxes.push(BoxItem {
                id: s.device,
                name: s.name,
                account: s.username,
                client_version: s.client[BOX_CLIENT.len()..].to_owned(),
                last_seen_at: s.last_seen_at,
                health: s.health,
                reports: vec![],
            }),
        }
    }
    for r in db::reports(&st.db, now).await? {
        if let Some(b) = boxes.iter_mut().find(|b| b.id == r.device) {
            b.reports.push(ReportItem {
                created_at: r.created_at,
                account: r.account,
                text: r.text,
            });
        }
    }
    Ok(Json(boxes))
}
