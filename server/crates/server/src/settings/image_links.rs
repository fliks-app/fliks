//! `/api/settings/image-links` (`docs/spec/settings.md`): keyless-URL grace, image key rotation and the audiobook id reset.
use crate::{
    http::{AppError, auth::Authed},
    images::keys::Status,
    state::AppState,
};
use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    routing::{get, post},
};
use fliks_domain::acl::{Action, Subject};
use serde::Deserialize;

const KEYLESS_UNTIL: &str = "images.keyless_until";

fn fault(e: sqlx::Error) -> AppError {
    tracing::error!(error = %e, "image links");
    AppError::plain(StatusCode::INTERNAL_SERVER_ERROR, "Internal server error")
}

#[utoipa::path(get, path = "/api/settings/image-links", responses((status = 200)))]
pub async fn read(State(st): State<AppState>, a: Authed) -> Result<Json<Status>, AppError> {
    a.require(Action::Manage, Subject::Settings)?;
    st.image_keys.status().await.map(Json).map_err(fault)
}

#[utoipa::path(post, path = "/api/settings/image-links/end-keyless", responses((status = 200)))]
pub async fn end_keyless(State(st): State<AppState>, a: Authed) -> Result<Json<Status>, AppError> {
    a.require(Action::Manage, Subject::All)?;
    let s = st.image_keys.end_keyless().await.map_err(fault)?;
    super::notify_changed(&st, &[KEYLESS_UNTIL.to_owned()], None).await;
    Ok(Json(s))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Rotate {
    #[serde(default)]
    revoke_previous: bool,
}

#[utoipa::path(post, path = "/api/settings/image-links/rotate", responses((status = 200)))]
pub async fn rotate(
    State(st): State<AppState>,
    a: Authed,
    body: Option<Json<Rotate>>,
) -> Result<Json<Status>, AppError> {
    a.require(Action::Manage, Subject::All)?;
    let revoke = body.is_some_and(|Json(b)| b.revoke_previous);
    st.image_keys.rotate(revoke).await.map(Json).map_err(fault)
}

#[utoipa::path(post, path = "/api/settings/image-links/reset-abs-ids", responses((status = 200)))]
pub async fn reset_abs_ids(
    State(st): State<AppState>,
    a: Authed,
) -> Result<Json<Status>, AppError> {
    a.require(Action::Manage, Subject::All)?;
    st.image_keys.reset_abs_ids().await.map(Json).map_err(fault)
}

/// Parity seam: the runner recreates the database under a running target.
#[cfg(feature = "parity")]
async fn parity_reload(State(st): State<AppState>) -> Result<StatusCode, AppError> {
    st.image_keys.reload().await.map_err(fault)?;
    Ok(StatusCode::NO_CONTENT)
}

pub fn router() -> Router<AppState> {
    let r = Router::new();
    #[cfg(feature = "parity")]
    let r = r.route("/api/parity/image-keys/reload", post(parity_reload));
    r.route("/api/settings/image-links", get(read))
        .route("/api/settings/image-links/end-keyless", post(end_keyless))
        .route("/api/settings/image-links/rotate", post(rotate))
        .route(
            "/api/settings/image-links/reset-abs-ids",
            post(reset_abs_ids),
        )
}
