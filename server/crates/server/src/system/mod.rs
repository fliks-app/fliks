//! `/api/system/*` rest (`docs/spec/system.md`): health, restart, version, update, stats, backups, logs.
pub mod backup;
mod box_update;
pub mod egress;
pub mod instance;
pub mod logs;
pub mod metrics;
pub mod restore;
mod routes;
mod supervisor;
mod update;
pub use box_update::*;
pub use update::UpdateStatus;

/// The product version: `FLIKS_VERSION` at build time (dev images), else the workspace version.
pub const VERSION: &str = match option_env!("FLIKS_VERSION") {
    Some(v) if !v.is_empty() => v,
    _ => env!("CARGO_PKG_VERSION"),
};

use crate::state::AppState;
use axum::{
    Json, Router,
    routing::{get, post},
};
use serde::Serialize;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};
use utoipa::ToSchema;

pub use routes::*;

/// Process-wide state of these routes.
pub struct Shared {
    pub(crate) update: update::Cache,
    boxes: std::sync::Arc<box_update::Relay>,
    started: Instant,
    restarting: AtomicBool,
    supervisor: Option<&'static str>,
    pub(crate) egress: std::sync::Mutex<egress::Sampler>,
}

impl Default for Shared {
    fn default() -> Self {
        Self::supervised_by(supervisor::current())
    }
}

impl Shared {
    /// For a host (or a test) that knows its supervisor instead of reading the environment.
    pub fn supervised_by(supervisor: Option<&'static str>) -> Self {
        Self {
            update: update::Cache::default(),
            boxes: Default::default(),
            started: Instant::now(),
            restarting: AtomicBool::new(false),
            supervisor,
            egress: std::sync::Mutex::default(),
        }
    }

    /// The process supervisor that restarts us after an exit (rule 6), if any.
    pub fn supervisor(&self) -> Option<&'static str> {
        self.supervisor
    }

    /// True once `POST /restart` has begun the shutdown: the process must then exit non-zero.
    pub fn restarting(&self) -> bool {
        self.restarting.load(Ordering::SeqCst)
    }
}

#[derive(Serialize, ToSchema)]
pub struct Liveness {
    ok: bool,
}

/// Unauthenticated; the only route a container healthcheck can call before credentials exist.
#[utoipa::path(get, path = "/api/system/liveness", responses((status = 200, body = Liveness)))]
pub async fn liveness() -> Json<Liveness> {
    Json(Liveness { ok: true })
}

pub fn router() -> Router {
    Router::new().route("/api/system/liveness", get(liveness))
}

pub fn api() -> Router<AppState> {
    Router::new()
        .route("/api/system/health", get(health))
        .route("/api/system/restart", post(restart))
        .route("/api/system/version", get(version))
        .route("/api/system/update", get(update))
        .route("/api/system/stats", get(stats))
        .route("/api/system/engine", get(engine))
        .route("/api/system/egress", get(egress::egress))
        .route("/api/system/metrics", get(metrics::metrics))
        .route("/api/system/backup", post(backup_create))
        .route("/api/system/backups", get(backup_list))
        .route("/api/system/restore", post(backup_restore))
        .route("/api/system/restore/preflight", get(restore_preflight))
        .route(
            "/api/system/backups/{name}",
            get(backup_download).delete(backup_delete),
        )
        .route("/api/system/logs", get(log_list))
        .route(
            "/api/box/update/{model}/{channel}/manifest",
            get(box_manifest),
        )
        .route(
            "/api/box/update/{model}/{channel}/manifest.sig",
            get(box_signature),
        )
        .route("/api/box/update/{model}/{channel}/bundle", get(box_bundle))
}
