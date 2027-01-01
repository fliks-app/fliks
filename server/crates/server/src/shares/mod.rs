//! `/api/share/*` (a visitor of a share) and `/api/shares/*` (accounts), `docs/spec/shares.md`.
mod content;
pub mod manage;
pub mod members;
mod open;
pub mod play;

use crate::state::AppState;
use axum::{
    Router,
    routing::{get, post},
};
pub use open::{opened, summary};
use utoipa::OpenApi;

#[derive(OpenApi)]
#[openapi(paths(open::open, content::content))]
struct Doc;

/// Each module lists its own routes, so adding one touches no shared file.
pub fn openapi() -> utoipa::openapi::OpenApi {
    let mut doc = Doc::openapi();
    doc.merge(play::Doc::openapi());
    doc.merge(manage::Doc::openapi());
    doc.merge(members::Doc::openapi());
    doc
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/share/open", post(open::open))
        .route("/api/share/content", get(content::content))
        .merge(play::router())
        .merge(manage::router())
        .merge(members::router())
}
