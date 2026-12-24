//! Playback control plane (`docs/spec/playback-info.md`): playback-info, `info/*`, EDL, session stop,
//! source scans, host hardware and the admin streams and cache routes.
mod burn_in;
pub(crate) use burn_in::styled_enabled;
mod db;
mod edl;
mod file;
mod hardware;
mod info;
mod item;
mod limits;
mod media_jobs;
mod preroll;
mod qoe;
mod routes;
mod scan;
pub mod sprite;
mod system;
pub(crate) use system::emit_to_player;

pub(crate) use edl::find as edl_sidecar;
pub use file::{ResolvedFile, book_format, extname, resolve_file};
pub(crate) use hardware::settings_changed;
pub use info::{__path_item_playback_info, __path_playback_info};
pub(crate) use item::audio_parts_of_file;
pub(crate) use media_jobs::{enqueue_sprite, scan_file, sprite_file};
pub use routes::{
    __path_delete_session, __path_edl, __path_effective_settings, __path_gpus, __path_hw_accel,
    __path_keyframes, __path_qualities, __path_timeline, __path_tonemap_algos,
};
#[cfg(test)]
pub(crate) use scan::reprobe;
pub(crate) use scan::{
    keep_now as keep_scan, reprobe_task, scan_done, scan_now, schedule_under, spawn_scan,
    version_of,
};
pub(crate) use system::served_rung;
pub use system::{
    __path_command, __path_purge_all, __path_purge_file, __path_stats, __path_streams,
};

use crate::{engine::EngineError, http::AppError, state::AppState};
use axum::{
    Router,
    http::StatusCode,
    routing::{delete, get, post},
};
use fliks_domain::edl::EdlCache;
use std::{
    collections::HashSet,
    sync::Mutex,
    time::{Duration, Instant},
};

/// In-process state of the playback plane: nothing here outlives the process.
pub struct Shared {
    hardware: hardware::Hardware,
    edl: Mutex<EdlCache>,
    edl_warned: Mutex<HashSet<String>>,
    scans: scan::Scans,
    codecs: db::CodecWrites,
    booted: Instant,
}

impl Default for Shared {
    fn default() -> Self {
        Self {
            hardware: hardware::Hardware::default(),
            edl: Mutex::default(),
            edl_warned: Mutex::default(),
            scans: scan::Scans::default(),
            codecs: db::CodecWrites::default(),
            booted: Instant::now(),
        }
    }
}

/// The control-plane routes; the engine serves every byte route under `/api/stream/:id`.
pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/stream/{mediaFileId}/playback-info",
            post(info::playback_info),
        )
        .route(
            "/api/items/{itemId}/playback-info",
            post(info::item_playback_info),
        )
        .route(
            "/api/stream/info/qualities/{mediaFileId}",
            get(routes::qualities),
        )
        .route("/api/stream/info/hw-accel", get(routes::hw_accel))
        .route("/api/stream/info/tonemap-algos", get(routes::tonemap_algos))
        .route(
            "/api/stream/info/effective-settings",
            get(routes::effective_settings),
        )
        .route("/api/stream/info/gpus", get(routes::gpus))
        .route("/api/stream/{mediaFileId}/edl", get(routes::edl))
        .route("/api/stream/{mediaFileId}/timeline", get(routes::timeline))
        .route(
            "/api/stream/{mediaFileId}/keyframes",
            get(routes::keyframes),
        )
        .route(
            "/api/stream/sessions/{sessionId}",
            delete(routes::delete_session),
        )
        .route("/api/system/streams", get(system::streams))
        .route(
            "/api/system/streams/{sessionId}/command",
            post(system::command),
        )
        .route(
            "/api/system/transcode-cache",
            get(system::stats).delete(system::purge_all),
        )
        .route(
            "/api/system/transcode-cache/{mediaFileId}",
            delete(system::purge_file),
        )
}

/// Background work of the plane: hardware (re)detection on each engine adoption, the scan and sprite backfills.
pub fn spawn(st: &AppState) {
    hardware::spawn(st.clone());
    qoe::spawn(st);
    scan::spawn_backfill(st.clone());
    sprite::spawn_backfill(st.clone());
    sprite::spawn_legacy_cleanup();
}

/// An engine failure on a route that does not map it: 503 for the engine states that mean unavailable, else a 500.
fn engine_err(e: EngineError) -> AppError {
    match e {
        EngineError::NotRunning => {
            AppError::with_message(StatusCode::SERVICE_UNAVAILABLE, e.to_string())
        }
        e => {
            tracing::error!("engine call failed: {e}");
            AppError::plain(StatusCode::INTERNAL_SERVER_ERROR, "Internal server error")
        }
    }
}

const BACKFILL_EVERY: Duration = Duration::from_secs(60);

#[cfg(test)]
mod tests;
