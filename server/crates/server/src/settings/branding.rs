//! Server branding (`docs/spec/settings.md` rules 26-30): name, logo and accent, public at `GET /api/auth/branding`.
use crate::{
    http::{AppError, auth::Authed},
    images::{paths::Target, upload},
    state::AppState,
};
use axum::{
    Json,
    extract::{Multipart, State, multipart::MultipartRejection},
    http::StatusCode,
};
use fliks_domain::acl::{Action, Subject};
use serde::Serialize;
use utoipa::ToSchema;

pub const NAME_KEY: &str = "branding.server_name";
pub const LOGO_KEY: &str = "branding.logo";
pub const ACCENT_KEY: &str = "branding.accent";
const DIR: &str = "branding";
const MAX_NAME: usize = 60;
/// Longest side of a stored logo, in pixels.
const LOGO_LONG_SIDE: u32 = 512;
/// The preset ids; the client holds their colours and the matching content colours.
const ACCENTS: [&str; 8] = [
    "violet", "blue", "teal", "green", "yellow", "orange", "red", "pink",
];

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Branding {
    name: Option<String>,
    logo_url: Option<String>,
    accent: Option<String>,
}

/// `Err` carries the message of a rejected write of `key`.
pub fn validate(key: &str, value: &str) -> Result<(), String> {
    match key {
        NAME_KEY if value.chars().count() > MAX_NAME => Err(format!(
            "{NAME_KEY} must be shorter than or equal to {MAX_NAME} characters"
        )),
        ACCENT_KEY if !value.is_empty() && !ACCENTS.contains(&value) => Err(format!(
            "{ACCENT_KEY} must be one of the following values: {}",
            ACCENTS.join(", ")
        )),
        _ => Ok(()),
    }
}

fn db(e: sqlx::Error) -> AppError {
    AppError::from(e)
}

#[utoipa::path(get, path = "/api/auth/branding", responses((status = 200, body = Branding)))]
pub async fn public(State(st): State<AppState>) -> Result<Json<Branding>, AppError> {
    let mut v = super::texts(&st.db, &[NAME_KEY, LOGO_KEY, ACCENT_KEY])
        .await
        .map_err(db)?;
    let ring = st.image_keys.ring().await;
    let mut take = |k: &str| v.remove(k).filter(|s| !s.trim().is_empty());
    Ok(Json(Branding {
        name: take(NAME_KEY),
        logo_url: take(LOGO_KEY)
            .map(|t| ring.wrap(&format!("{}?v=1", Target::branding(&t).api_path()))),
        accent: take(ACCENT_KEY),
    }))
}

async fn set_logo(st: &AppState, token: Option<String>) -> Result<(), AppError> {
    let old = super::replace(&st.db, LOGO_KEY, token.as_deref())
        .await
        .map_err(db)?;
    super::notify_changed(st, &[LOGO_KEY.to_owned()], None).await;
    if let Some(old) = old {
        upload::remove(DIR, old).await;
    }
    Ok(())
}

#[utoipa::path(post, path = "/api/settings/branding/logo", responses((status = 201, body = Branding)))]
pub async fn upload_logo(
    State(st): State<AppState>,
    authed: Authed,
    multipart: Result<Multipart, MultipartRejection>,
) -> Result<(StatusCode, Json<Branding>), AppError> {
    authed.require(Action::Manage, Subject::Settings)?;
    let png = upload::read_logo(multipart, "Logo", Some(LOGO_LONG_SIDE)).await?;
    let token = crate::images::paths::new_token();
    upload::write_png(DIR, &token, &png).await?;
    if let Err(e) = set_logo(&st, Some(token.clone())).await {
        upload::remove(DIR, token).await;
        return Err(e);
    }
    Ok((StatusCode::CREATED, public(State(st)).await?))
}

#[utoipa::path(delete, path = "/api/settings/branding/logo", responses((status = 200, body = Branding)))]
pub async fn clear_logo(
    State(st): State<AppState>,
    authed: Authed,
) -> Result<Json<Branding>, AppError> {
    authed.require(Action::Manage, Subject::Settings)?;
    set_logo(&st, None).await?;
    public(State(st)).await
}
