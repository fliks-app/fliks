//! `info/*`, `:id/edl` and the session stop (spec rules 25-30).
use super::{
    db, edl, engine_err,
    file::{resolve_file, resolve_for},
};
use crate::{
    access::share::{ChecksFile, OrShare},
    http::{
        AppError,
        auth::{FileBoundAuthed, StreamAuthed},
        validate::PathParams,
    },
    presence::parse_source_fps,
    state::AppState,
};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use fliks_domain::{
    acl::{Action, Subject},
    edl::EdlRange,
};
use fliks_engine_core::{api::QualityEstimate, jsnum};
use serde_json::{Value, json};

#[utoipa::path(get, path = "/api/stream/info/qualities/{mediaFileId}", responses((status = 200)))]
pub async fn qualities(
    State(st): State<AppState>,
    a: FileBoundAuthed,
    PathParams(id): PathParams<i64>,
) -> Result<Json<Vec<QualityEstimate>>, AppError> {
    a.covers(id)?;
    let file = resolve_file(&st, Some(&a.auth), id).await?;
    let sizes = st
        .engine
        .estimate_sizes(file.info.as_ref(), file.size as f64)
        .await
        .map_err(engine_err)?;
    Ok(Json(sizes))
}

#[utoipa::path(get, path = "/api/stream/info/hw-accel", responses((status = 200)))]
pub async fn hw_accel(State(st): State<AppState>, _a: StreamAuthed) -> Json<Value> {
    Json(json!({"hwAccel": st.stream.hardware.hw_accel()}))
}

#[utoipa::path(get, path = "/api/stream/info/tonemap-algos", responses((status = 200)))]
pub async fn tonemap_algos(State(st): State<AppState>, _a: StreamAuthed) -> Json<Value> {
    Json(json!({"available": st.stream.hardware.tonemap_algos()}))
}

/// `+(x).toFixed(1)`.
fn one_decimal(x: f64) -> f64 {
    jsnum::to_fixed(x, 1).parse().unwrap_or(x)
}

#[utoipa::path(get, path = "/api/stream/info/effective-settings", responses((status = 200)))]
pub async fn effective_settings(
    State(st): State<AppState>,
    _a: StreamAuthed,
) -> Result<Json<Value>, AppError> {
    let ss = crate::engine::load_streaming(&st.db).await?;
    Ok(Json(json!({
        "tonemapAlgo": ss.tonemap_algo,
        "gpuRenderNode": ss.gpu_render_node,
        "tonemapCurve": ss.tonemap_curve,
        "cacheMaxGb": one_decimal(ss.cache_max_bytes.unwrap_or_default() / 1024f64.powi(3)),
        "cacheTtlHours": one_decimal(ss.cache_ttl_ms.unwrap_or_default() / 3_600_000.0),
        "ffmpegSlots": ss.ffmpeg_slots,
        "ffmpegSlotsAuto": st.stream.hardware.ffmpeg_slots_auto(),
        "pauseCapability": st.stream.hardware.pause_capability(),
    })))
}

#[utoipa::path(get, path = "/api/stream/info/gpus", responses((status = 200)))]
pub async fn gpus(State(st): State<AppState>, _a: StreamAuthed) -> Json<Value> {
    let (gpus, default_node) = st.stream.hardware.gpus();
    let gpus: Vec<Value> = gpus
        .into_iter()
        .map(|g| json!({"renderNode": g.render_node, "label": g.name, "kind": "unknown"}))
        .collect();
    Json(json!({"gpus": gpus, "defaultNode": default_node}))
}

/// Sidecar ranges on the container timeline (the direct-play clock), for original-file downloads.
#[utoipa::path(get, path = "/api/stream/{mediaFileId}/edl", responses((status = 200)))]
pub async fn edl(
    State(st): State<AppState>,
    a: FileBoundAuthed,
    PathParams(id): PathParams<i64>,
) -> Result<Json<Value>, AppError> {
    a.covers(id)?;
    let file = resolve_file(&st, Some(&a.auth), id).await?;
    let ranges: Vec<EdlRange> = if a.auth.user.edl_enabled {
        let fps = file
            .info
            .as_ref()
            .and_then(|i| i.video.first())
            .and_then(|v| v.frame_rate.as_deref())
            .and_then(parse_source_fps);
        edl::read(&st, &file.absolute, fps)
            .await
            .unwrap_or_default()
    } else {
        vec![]
    };
    Ok(Json(json!({"ranges": ranges})))
}

/// Markers and chapters of one file, for a stored copy that does not have them.
#[utoipa::path(get, path = "/api/stream/{mediaFileId}/timeline", responses((status = 200)))]
pub async fn timeline(
    State(st): State<AppState>,
    a: OrShare<FileBoundAuthed>,
    PathParams(id): PathParams<i64>,
) -> Result<Json<Value>, AppError> {
    a.covers(id)?;
    let file = resolve_for(&st, &a.viewer, id).await?;
    // A failed read is an error here: the client keeps the answer for good.
    let (markers, chapters) = match file.item_id {
        Some(item) => (
            db::markers(&st.db, item).await?,
            db::chapters(&st.db, item, file.id).await?,
        ),
        None => (None, vec![]),
    };
    Ok(Json(json!({"markers": markers, "chapters": chapters})))
}

/// Keyframe times of the stored scan on the container timeline, for engines whose seeks land on one.
#[utoipa::path(get, path = "/api/stream/{mediaFileId}/keyframes", responses((status = 200)))]
pub async fn keyframes(
    State(st): State<AppState>,
    a: OrShare<FileBoundAuthed>,
    PathParams(id): PathParams<i64>,
) -> Result<Json<Value>, AppError> {
    a.covers(id)?;
    let file = resolve_for(&st, &a.viewer, id).await?;
    let held = super::scan::lookup(&st, file.id, &file.absolute, None).await;
    let mut times: Vec<f64> = held
        .scan
        .map(|s| {
            s.keyframes
                .iter()
                .map(|k| (k.pts * 1000.0).round() / 1000.0)
                .collect()
        })
        .unwrap_or_default();
    times.sort_by(f64::total_cmp);
    Ok(Json(json!({"keyframes": times})))
}

/// Explicit stop from the client: ends the presence and the engine session; 204 for an unknown sid.
#[utoipa::path(delete, path = "/api/stream/sessions/{sessionId}", responses((status = 204)))]
pub async fn delete_session(
    State(st): State<AppState>,
    a: OrShare<ChecksFile<StreamAuthed>>,
    Path(sid): Path<String>,
) -> Result<StatusCode, AppError> {
    let live = st.presence.peek(&sid);
    let session = match &live {
        Some(l) => Some((l.owner_key.clone(), Some(l.media_file_id))),
        None => engine_session(&st, &sid).await?,
    };
    let admin = a
        .viewer
        .user()
        .is_some_and(|u| u.perms.can(Action::Manage, &Subject::Settings));
    // Sids travel in HLS URLs: a stop must not be ownership-blind, and an unknown owner is refused.
    if let Some((owner, file)) = session {
        let caller = a.viewer.owner_key();
        if owner != caller && !admin {
            tracing::warn!("Refused: {caller} tried to stop session {sid} owned by '{owner}'");
            return Err(AppError::forbidden("Not your session"));
        }
        if let Some(file) = file {
            a.covers(file.into())?;
        }
    }
    if let Some(live) = &live {
        crate::presence::announce_stopped(&st, live);
    }
    if let Some(stopped) = st.presence.stop(&sid) {
        crate::karaoke::session_stopped(&st, &stopped);
        st.qoe.end_session(&stopped.session_id).await;
    }
    st.account_sessions.ended(&st, &sid).await;
    if st.engine.runtime()
        && let Err(e) = st.engine.delete_session(&sid, None).await
    {
        tracing::warn!("engine session {sid} not deleted: {e}");
    }
    Ok(StatusCode::NO_CONTENT)
}

/// The owner key and file of a session the host has no presence for; `None` when the engine has none.
async fn engine_session(
    st: &AppState,
    sid: &str,
) -> Result<Option<(String, Option<u32>)>, AppError> {
    if !st.engine.runtime() {
        return Ok(None);
    }
    match st.engine.get_session(sid).await {
        Ok(s) => Ok(s.map(|s| (s.owner_id.unwrap_or_default(), Some(s.media_file_id)))),
        // The owner is unknown, not someone else: the caller may try again.
        Err(e) => {
            tracing::warn!("engine session {sid} not read: {e}");
            Err(AppError::with_message(
                StatusCode::SERVICE_UNAVAILABLE,
                "Engine unavailable".to_owned(),
            ))
        }
    }
}
