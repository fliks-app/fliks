//! `POST /api/share/open` and the answer every way of opening a share gives (`shares.md` rules 24-26).
use crate::{
    access::share::{self, Share, new_guest},
    auth::password_matches,
    http::{AppError, client_ip, validate::ValidJson},
    state::AppState,
};
use axum::{
    Json,
    extract::{ConnectInfo, Extension, State},
    http::{HeaderMap, StatusCode},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::net::{IpAddr, SocketAddr};

/// No share id is spelled so: the bucket of links that open nothing, per client network.
const UNKNOWN: &str = "\0unknown";
const UNKNOWN_MAX: u32 = 60;
const TRIES: u32 = 5;
const TRIES_EVERY_NETWORK: u32 = 50;
/// The window of `LoginThrottle`.
const RETRY_SECS: u32 = 900;
/// bcrypt reads no further.
const PASSWORD_MAX_BYTES: usize = 72;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Open {
    token: String,
    password: Option<String>,
}

fn gone() -> AppError {
    AppError::not_found("Share not found")
}

fn too_many() -> AppError {
    AppError::plain(
        StatusCode::TOO_MANY_REQUESTS,
        "Too many attempts, try again later",
    )
    .retry_after(RETRY_SECS)
}

#[utoipa::path(post, path = "/api/share/open", responses((status = 200)))]
pub(super) async fn open(
    State(st): State<AppState>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    ValidJson(dto): ValidJson<Open>,
) -> Result<Json<Value>, AppError> {
    let ip = client_ip(
        &st,
        &headers,
        peer.as_ref().map(|Extension(ConnectInfo(a))| a),
    )
    .await;
    // Counted before the lookup, given back on a hit: a blocked network learns nothing about a link.
    if !st.share_throttle.attempt_with(ip, UNKNOWN, UNKNOWN_MAX) {
        return Err(too_many());
    }
    // Postgres refuses a NUL with an error, which would be a 500 here.
    if dto.token.contains('\0') {
        return Err(gone());
    }
    let row: Option<(i32, String, Option<String>)> =
        sqlx::query_as(r#"SELECT id, stamp, "passwordHash" FROM shares WHERE token = $1"#)
            .bind(&dto.token)
            .fetch_optional(&st.db)
            .await?;
    let Some((id, stamp, hash)) = row else {
        return Err(gone());
    };
    let share = share::load(&st.db, id, &stamp, None)
        .await?
        .ok_or_else(gone)?;
    st.share_throttle.refund(ip, UNKNOWN);
    if let Some(hash) = hash {
        check_password(&st, ip, id, dto.password, hash).await?;
    }
    opened(&st, &share).await
}

/// Counted before bcrypt runs, per network and across networks; a success gives both back.
async fn check_password(
    st: &AppState,
    ip: Option<IpAddr>,
    share: i32,
    given: Option<String>,
    hash: String,
) -> Result<(), AppError> {
    let Some(given) = given.filter(|p| !p.is_empty()) else {
        return Err(AppError::unauthorized("share_password_required"));
    };
    let (one, all) = (share.to_string(), format!("all:{share}"));
    if !st.share_throttle.attempt_with(ip, &one, TRIES)
        || !st.share_throttle.attempt_key(&all, TRIES_EVERY_NETWORK)
    {
        return Err(too_many());
    }
    if given.len() > PASSWORD_MAX_BYTES || !password_matches(given, hash).await? {
        return Err(AppError::unauthorized("share_password_wrong"));
    }
    st.share_throttle.forget(ip, &one);
    st.share_throttle.refund_key(&all);
    Ok(())
}

/// The `share` object of `open` and `content`; `from` is for a member only.
pub async fn summary(st: &AppState, share: &Share) -> Value {
    let mut v = json!({
        "name": share.name,
        "message": share.message,
        "expiresAt": share.expires_at.map(fliks_domain::js::iso),
    });
    if share.member.is_some() {
        let ring = st.image_keys.ring().await;
        v["from"] = json!({
            "id": share.owner.id,
            "username": share.owner.username,
            "avatar": ring.wrap_opt(share.owner.avatar.as_deref()),
        });
    }
    v
}

/// Counts the open and answers a token for a new visitor.
pub async fn opened(st: &AppState, share: &Share) -> Result<Json<Value>, AppError> {
    sqlx::query(r#"UPDATE shares SET opens = opens + 1, "lastOpenedAt" = now() WHERE id = $1"#)
        .bind(share.id)
        .execute(&st.db)
        .await?;
    let signed = share.token(st, &new_guest(), None)?;
    Ok(Json(json!({
        "token": signed.token,
        "expiresAt": signed.exp * 1000,
        "share": summary(st, share).await,
        "features": st.engine.features().await,
    })))
}
