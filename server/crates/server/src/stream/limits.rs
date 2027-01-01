//! The account's playback limits on a session open (`playback-info.md` rules 25-27): what the open request
//! carries, and the engine's refusals as the client reads them.
use crate::{
    access::{Policy, downloads},
    engine::EngineError,
    events::Identity,
    http::AppError,
    state::AppState,
};
use axum::http::StatusCode;
use fliks_engine_core::api::{OpenSessionRequest, SessionKind};
use serde_json::{Value, json};

/// Sets the account's caps and download limits on `request`; `identity` is the SSE connection's, which names
/// the device.
pub fn apply(
    request: &mut OpenSessionRequest,
    policy: &Policy,
    identity: Option<&Identity>,
    download: bool,
) {
    let l = &policy.limits;
    request.owner_limit = l.max_streams.and_then(|n| u32::try_from(n).ok());
    request.device_key = identity.and_then(|i| i.device_key()).map(str::to_owned);
    request.transcode_limit = l.max_transcodes.and_then(|n| u32::try_from(n).ok());
    request.max_height = l.max_height.and_then(|n| u32::try_from(n).ok());
    request.max_bitrate_bps = l
        .max_bitrate_kbps
        .and_then(|n| u64::try_from(n).ok())
        .map(|k| k * 1000);
    if download {
        let (rate, concurrent) = downloads::engine_limits(policy);
        request.rate_bps = Some(rate);
        request.max_concurrent = Some(concurrent);
    }
}

/// One device in a capacity refusal: its newest session, and every session of the device (`sids`).
fn device_entry(st: &AppState, sids: &[&str]) -> Value {
    let newest = sids.last().copied().unwrap_or_default();
    let live = st.presence.peek(newest);
    let device = live
        .as_ref()
        .and_then(|l| l.device_label.clone().or_else(|| l.system_name.clone()));
    json!({
        "sid": newest,
        "sids": sids,
        "device": device.unwrap_or_default(),
        "title": live.as_ref().and_then(|l| l.media_title.clone()),
        "startedAt": live.as_ref().map(|l| l.started_at),
    })
}

/// `owner_at_capacity`'s sessions grouped by device, oldest device first.
fn devices(st: &AppState, body: &Value) -> Vec<Value> {
    let mut groups: Vec<(Option<&str>, Vec<&str>)> = Vec::new();
    for s in body["sessions"].as_array().into_iter().flatten() {
        let (Some(sid), key) = (s["sid"].as_str(), s["deviceKey"].as_str()) else {
            continue;
        };
        match groups.iter_mut().find(|(k, _)| key.is_some() && *k == key) {
            Some((_, sids)) => sids.push(sid),
            None => groups.push((key, vec![sid])),
        }
    }
    groups
        .iter()
        .map(|(_, sids)| device_entry(st, sids))
        .collect()
}

/// The user's own transcoding sessions, for the transcode refusal.
fn transcodes(st: &AppState, user: i32) -> Vec<Value> {
    st.presence
        .list()
        .iter()
        .filter(|l| l.user_id == Some(user) && l.kind == SessionKind::Transcode)
        .map(|l| device_entry(st, &[l.session_id.as_str()]))
        .collect()
}

/// A 409 of the open as the client's capacity or conversion code; `None` for any other error.
/// Without a `user` (a share guest) no session is described.
pub fn refusal(st: &AppState, user: Option<i32>, e: &EngineError) -> Option<AppError> {
    let EngineError::Http {
        status: 409,
        code: Some(code),
        body: Some(body),
        ..
    } = e
    else {
        return None;
    };
    let limit = body["limit"].clone();
    match code.as_str() {
        "owner_at_capacity" => Some(AppError::coded(
            StatusCode::CONFLICT,
            "stream_user_at_capacity",
            json!({"limit": limit, "sessions": user.map_or_else(Vec::new, |_| devices(st, body))}),
        )),
        "transcode_at_capacity" => Some(AppError::coded(
            StatusCode::CONFLICT,
            "transcode_user_at_capacity",
            json!({"limit": limit, "sessions": user.map_or_else(Vec::new, |u| transcodes(st, u))}),
        )),
        "video_conversion_off" => Some(AppError::coded(
            StatusCode::CONFLICT,
            "video_conversion_off",
            json!({"key": "player.error_unsupported"}),
        )),
        _ => None,
    }
}

pub fn conversion_off(e: &EngineError) -> bool {
    matches!(e, EngineError::Http { status: 409, code: Some(c), .. } if c == "video_conversion_off")
}
