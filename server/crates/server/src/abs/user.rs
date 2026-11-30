//! Connection, login and the user of the app (`abs.md` rules 2-6).
use super::{Abs, THROTTLE_KEY, VERSION, json, progress};
use crate::{
    auth::verify_password,
    device_tokens::{self, Kind},
    http::{AppError, auth::Authed, client_ip, validate::ValidJson},
    libraries::{Visibility, visibility},
    state::AppState,
};
use axum::{
    extract::{ConnectInfo, Extension, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use fliks_domain::acl::{Action, Subject};
use serde::Deserialize;
use serde_json::{Value, json as j};
use std::net::SocketAddr;

pub async fn ping() -> Response {
    json(j!({"success": true}))
}

pub async fn status() -> Response {
    json(j!({
        "app": "audiobookshelf",
        "serverVersion": VERSION,
        "isInit": true,
        "language": "en-us",
        "authMethods": ["local"],
        "authFormData": {},
    }))
}

/// Tokens are not sessions: leaving the app revokes nothing, the row is revoked on the Devices page.
pub async fn logout() -> Response {
    json(j!({}))
}

#[derive(Deserialize)]
pub struct LoginDto {
    username: String,
    password: String,
}

/// The name of the row a login creates; the Devices page translates it.
const LOGIN_ROW_NAME: &str = "device_tokens.abs_default_name";

fn unauthorized() -> Response {
    (StatusCode::UNAUTHORIZED, "Invalid username or password").into_response()
}

pub async fn login(
    State(st): State<AppState>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    ValidJson(dto): ValidJson<LoginDto>,
) -> Result<Response, AppError> {
    let ip = client_ip(
        &st,
        &headers,
        peer.as_ref().map(|Extension(ConnectInfo(a))| a),
    )
    .await;
    let (owner, known) = if device_tokens::well_formed(&dto.password) {
        if !st.login_throttle.attempt(ip, THROTTLE_KEY) {
            return Ok((
                StatusCode::TOO_MANY_REQUESTS,
                "Too many failed attempts, try again later",
            )
                .into_response());
        }
        let found = device_tokens::owner_of(&st.db, Kind::Abs, &dto.password).await?;
        let Some((_, owner)) = found else {
            return Ok(unauthorized());
        };
        st.login_throttle.clear(ip, THROTTLE_KEY);
        (owner, Some(dto.password.clone()))
    } else {
        let row = match verify_password(&st, ip, &dto.username, &dto.password).await {
            Ok(r) => r,
            Err(e) if e.status() == StatusCode::UNAUTHORIZED => return Ok(unauthorized()),
            Err(e) => return Err(e),
        };
        (row.id, None)
    };
    let Some(a) = Authed::load(&st.db, owner).await? else {
        return Ok(unauthorized());
    };
    if !a.user.username.eq_ignore_ascii_case(&dto.username)
        || a.require(Action::Read, Subject::Media).is_err()
    {
        return Ok(unauthorized());
    }
    let token = match known {
        Some(t) => t,
        None => device_tokens::abs_login_token(&st, owner, LOGIN_ROW_NAME).await?,
    };
    let vis = visibility(&st.db, &a).await?;
    Ok(json(payload(&st, &a, &vis, &token).await?))
}

/// `Auth.getUserLoginResponsePayload`: what `/login` and `/api/authorize` answer.
async fn payload(
    st: &AppState,
    a: &Authed,
    vis: &Visibility,
    token: &str,
) -> Result<Value, AppError> {
    let libs = super::items::library_ids(&st.db, vis).await?;
    Ok(j!({
        "user": user_json(st, a, vis, token, &libs).await?,
        "userDefaultLibraryId": libs.first().map(|l| l.to_string()),
        "serverSettings": {
            "id": "server-settings", "version": VERSION, "language": "en-us", "coverAspectRatio": 1,
            "bookshelfView": 1, "homeBookshelfView": 1, "authActiveAuthMethods": ["local"],
        },
        "ereaderDevices": [],
        "Source": "docker",
    }))
}

async fn user_json(
    st: &AppState,
    a: &Authed,
    vis: &Visibility,
    token: &str,
    libs: &[i32],
) -> Result<Value, AppError> {
    let u = &a.user;
    Ok(j!({
        "id": u.id.to_string(),
        "username": u.username,
        "email": u.email,
        "type": "user",
        "token": token,
        "mediaProgress": progress::all(&st.db, &*st.image_keys.ring().await, u.id, vis).await?,
        "seriesHideFromContinueListening": [],
        "bookmarks": [],
        "isActive": true,
        "isLocked": false,
        "lastSeen": null,
        "createdAt": u.created_at.timestamp_millis(),
        "permissions": {
            "download": true, "update": false, "delete": false, "upload": false, "createEreader": false,
            "accessAllLibraries": false, "accessAllTags": true, "accessExplicitContent": true,
            "selectedTagsNotAccessible": false,
        },
        "librariesAccessible": libs.iter().map(i32::to_string).collect::<Vec<_>>(),
        "itemTagsSelected": [],
        "hasOpenIDLink": false,
    }))
}

pub async fn authorize(State(st): State<AppState>, c: Abs) -> Result<Response, AppError> {
    Ok(json(payload(&st, &c.a, &c.vis, &c.token).await?))
}

pub async fn me(State(st): State<AppState>, c: Abs) -> Result<Response, AppError> {
    let libs = super::items::library_ids(&st.db, &c.vis).await?;
    Ok(json(user_json(&st, &c.a, &c.vis, &c.token, &libs).await?))
}

/// The apps draw a chart from these: none is kept.
pub async fn listening_stats(_c: Abs) -> Response {
    json(
        j!({"totalTime": 0, "items": {}, "days": {}, "dayOfWeek": {}, "today": 0, "recentSessions": []}),
    )
}
