//! `/api/devices/*` (`docs/spec/boxes.md`): what a Fliks TV box says about itself, and the
//! administrators' page of boxes. A box is a session of the `fliks-tv` client.
mod db;
mod routes;

use crate::state::AppState;
use axum::{
    Router,
    routing::{get, post, put},
};

pub use routes::*;

/// The `X-Fliks-Client` platform of the box.
pub const BOX_CLIENT: &str = "fliks-tv/";

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/devices/boxes", get(routes::list))
        .route("/api/devices/boxes/health", put(routes::health))
        .route("/api/devices/reports", post(routes::report))
}
