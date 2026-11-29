//! Server branding (`docs/spec/settings.md` rules 30-34): name, logo and accent, public at `GET /api/auth/branding`.
use crate::{
    http::{AppError, auth::Authed},
    images::upload,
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
    let mut take = |k: &str| v.remove(k).filter(|s| !s.trim().is_empty());
    Ok(Json(Branding {
        name: take(NAME_KEY),
        logo_url: take(LOGO_KEY).map(|t| format!("/api/images/branding/{t}?v=1")),
        accent: take(ACCENT_KEY),
    }))
}

async fn set_logo(st: &AppState, token: Option<String>) -> Result<(), AppError> {
    let old = super::text(&st.db, LOGO_KEY).await.map_err(db)?;
    super::write(st, &[(LOGO_KEY.to_owned(), token)], None)
        .await
        .map_err(db)?;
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
    let png = upload::read_logo(multipart, "Logo").await?;
    let token = crate::party::new_token();
    upload::write_png(DIR, &token, &png).await?;
    set_logo(&st, Some(token)).await?;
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
