//! The Audiobookshelf API (`docs/spec/abs.md`) for the official mobile apps, over audio editions of books.
mod items;
mod play;
mod progress;
mod user;

use crate::{
    device_tokens::{self, Kind, Reject},
    http::{auth::Authed, client_ip},
    libraries::{Visibility, visibility},
    state::AppState,
};
use axum::{
    Json, Router,
    extract::{ConnectInfo, FromRequestParts},
    http::{HeaderValue, StatusCode, header::CACHE_CONTROL, request::Parts},
    response::{IntoResponse, Response},
    routing::{MethodRouter, get, post},
};
use fliks_domain::acl::{Action, Subject};
use serde_json::Value;
use std::net::SocketAddr;

/// The version the API reports: the newest one before the refresh-token login, whose apps read the plain token
/// and take tracks from the session route (`abs.md` rule 1).
pub const VERSION: &str = "2.25.1";
/// No username can hold a NUL, so this bucket of the login limiter is never a user's.
const THROTTLE_KEY: &str = "\0abs";

pub fn router() -> Router<AppState> {
    let only = |m: MethodRouter<AppState>| m.fallback(unknown);
    let inner = Router::new()
        .route("/ping", only(get(user::ping)))
        .route("/status", only(get(user::status)))
        .route("/login", only(post(user::login)))
        .route("/logout", only(post(user::logout)))
        .route("/api/authorize", only(post(user::authorize)))
        .route("/api/me", only(get(user::me)))
        .route("/api/me/listening-stats", only(get(user::listening_stats)))
        .route(
            "/api/me/items-in-progress",
            only(get(progress::in_progress)),
        )
        .route(
            "/api/me/progress/{id}",
            only(
                get(progress::get_one)
                    .patch(progress::patch_one)
                    .delete(progress::reset),
            ),
        )
        .route("/api/libraries", only(get(items::libraries)))
        .route("/api/libraries/{id}", only(get(items::library)))
        .route("/api/libraries/{id}/items", only(get(items::library_items)))
        .route(
            "/api/libraries/{id}/series",
            only(get(items::library_series)),
        )
        .route(
            "/api/libraries/{id}/authors",
            only(get(items::library_authors)),
        )
        .route(
            "/api/libraries/{id}/collections",
            only(get(items::empty_page)),
        )
        .route(
            "/api/libraries/{id}/playlists",
            only(get(items::empty_page)),
        )
        .route("/api/libraries/{id}/search", only(get(items::search)))
        .route(
            "/api/libraries/{id}/personalized",
            only(get(items::personalized)),
        )
        .route("/api/items/{id}", only(get(items::item)))
        .route("/api/items/{id}/cover", only(get(play::cover)))
        .route("/api/items/{id}/play", only(post(play::start)))
        .route(
            "/api/items/{id}/file/{ino}/download",
            only(get(play::download)),
        )
        .route("/api/series/{id}", only(get(items::series)))
        .route("/api/authors/{id}", only(get(items::author)))
        .route("/api/session/{sid}/sync", only(post(play::sync)))
        .route("/api/session/{sid}/close", only(post(play::close)))
        .route("/api/session/local", only(post(play::local)))
        .route("/api/session/local-all", only(post(play::local_all)))
        .route("/public/session/{sid}/track/{n}", only(get(play::track)))
        .fallback(unknown);
    Router::new().nest("/abs", inner)
}

/// The answer of every unknown path, method or item: a text body, never the app's index page.
pub fn not_found() -> Response {
    (StatusCode::NOT_FOUND, "Not found").into_response()
}

async fn unknown() -> Response {
    not_found()
}

/// A JSON answer that no cache keeps.
pub fn json(v: Value) -> Response {
    (
        [(CACHE_CONTROL, HeaderValue::from_static("no-store"))],
        Json(v),
    )
        .into_response()
}

/// The authenticated caller: the enabled owner of an `abs` token sent as `Authorization: Bearer` or `?token=`.
pub struct Abs {
    pub a: Authed,
    pub token_id: i32,
    /// The secret as the app sent it: it is the `token` of the user the app shows.
    pub token: String,
    pub vis: Visibility,
}

impl Abs {
    pub fn user(&self) -> i32 {
        self.a.user.id
    }
}

fn bearer(parts: &Parts) -> Option<String> {
    let h = parts.headers.get("authorization")?.to_str().ok()?;
    let (scheme, v) = h.split_once(' ')?;
    scheme
        .eq_ignore_ascii_case("bearer")
        .then(|| v.trim().to_owned())
}

fn query_token(parts: &Parts) -> Option<String> {
    url::form_urlencoded::parse(parts.uri.query()?.as_bytes())
        .find(|(k, _)| k == "token")
        .map(|(_, v)| v.into_owned())
}

impl FromRequestParts<AppState> for Abs {
    type Rejection = Reject;

    async fn from_request_parts(parts: &mut Parts, st: &AppState) -> Result<Self, Reject> {
        let peer = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|c| &c.0);
        let ip = client_ip(st, &parts.headers, peer).await;
        let fail = || Reject::failed(&st.login_throttle, ip, THROTTLE_KEY, false);
        let token = bearer(parts)
            .or_else(|| query_token(parts))
            .unwrap_or_default();
        if !device_tokens::well_formed(&token) {
            return Err(fail());
        }
        let (token_id, owner) = device_tokens::owner_of(&st.db, Kind::Abs, &token)
            .await?
            .ok_or_else(fail)?;
        let a = Authed::load(&st.db, owner)
            .await?
            .ok_or(Reject::Unauthorized { challenge: false })?;
        a.require(Action::Read, Subject::Media)
            .map_err(|_| Reject::Forbidden)?;
        let vis = visibility(&st.db, &a).await?;
        Ok(Self {
            a,
            token_id,
            token,
            vis,
        })
    }
}
