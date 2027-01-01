use super::{
    db::{self, Approval, Opened, PairingStatus, Refreshed},
    net, oidc,
};
use crate::{
    access::Policy,
    auth_token::Signed,
    events::SseEvent,
    http::{
        AppError,
        auth::{Authed, SessionAuthed, UserRow, load_enabled, logout_token},
        client_ip,
        cookies::{access_cookie, clear_cookie},
        json::iso_ms,
        validate::{PathParams, ValidJson, from_value},
    },
    state::AppState,
};
use axum::{
    Json, Router,
    extract::{ConnectInfo, Extension, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use chrono::{DateTime, Utc};
use fliks_domain::acl::{Action, Subject};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::net::{IpAddr, SocketAddr};
use subtle::ConstantTimeEq;

const MAX_USERNAME: usize = 255;
const SERVER_TYPES: [&str; 4] = ["local", "jellyfin", "emby", "plex"];

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/auth/login", post(login))
        .route("/api/auth/refresh", post(refresh))
        .route("/api/auth/logout", post(logout))
        .route("/api/auth/sessions", get(sessions))
        .route("/api/auth/sessions/{id}", delete(revoke_session))
        .route("/api/auth/register", post(register))
        .merge(oidc::router())
        .merge(super::passkeys::router())
        .merge(super::reset::router())
        .route("/api/auth/branding", get(crate::settings::branding::public))
        .route("/api/auth/setup", get(setup_status).post(setup))
        .route("/api/auth/me", get(me))
        .route("/api/auth/users-public", get(users_public))
        .route("/api/auth/cast-info", post(cast_info))
        .route("/api/auth/stream-token", post(stream_token))
        .route("/api/auth/download-token", post(download_token))
        .route("/api/auth/pairing/request", post(pairing_request))
        .route("/api/auth/pairing/status", get(pairing_status))
        .route("/api/auth/pairing/pending", get(pairing_pending))
        .route("/api/auth/pairing/lookup", post(pairing_lookup))
        .route("/api/auth/pairing/approve", post(pairing_approve))
        .route("/api/auth/pairing/{id}/deny", post(pairing_deny))
        .route("/api/auth/pairing/{id}/cancel", post(pairing_cancel))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TokenPair {
    access_token: String,
    refresh_token: String,
    access_token_expires_at: i64,
    refresh_token_expires_at: i64,
}

fn pair(access: Signed, refresh: db::Issued) -> TokenPair {
    TokenPair {
        access_token: access.token,
        refresh_token: refresh.raw,
        access_token_expires_at: access.exp,
        refresh_token_expires_at: refresh.expires_at.timestamp(),
    }
}

#[derive(Serialize)]
struct LoginBody {
    #[serde(flatten)]
    pair: TokenPair,
    user: SafeUser,
}

/// `SafeUser` (auth.md rule 40).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SafeUser {
    #[serde(flatten)]
    user: UserRow,
    role: Option<String>,
    permissions: Vec<String>,
    library_ids: Vec<i32>,
    features: Vec<&'static str>,
    can_share_members: bool,
    can_share_public: bool,
}

async fn safe_user(
    st: &AppState,
    mut user: UserRow,
    role: Option<crate::http::auth::RoleRow>,
) -> SafeUser {
    let permissions = if user.is_admin {
        vec!["manage:all".to_owned()]
    } else {
        role.as_ref()
            .map(|r| r.permissions.clone())
            .unwrap_or_default()
    };
    user.avatar = st.image_keys.ring().await.wrap_opt(user.avatar.as_deref());
    let unlimited = user.unlimited(role.as_ref());
    let policy = Policy::resolve(&user.limits, role.as_ref().map(|r| &r.limits), unlimited);
    SafeUser {
        can_share_members: policy.share_members(),
        can_share_public: policy.share_public(),
        role: role
            .map(|r| r.name)
            .or_else(|| user.is_admin.then(|| "Admin".to_owned())),
        permissions,
        library_ids: vec![],
        features: st.engine.features().await,
        user,
    }
}

fn internal() -> AppError {
    AppError::plain(StatusCode::INTERNAL_SERVER_ERROR, "Internal server error")
}

fn user_agent(h: &HeaderMap) -> Option<&str> {
    h.get(header::USER_AGENT).and_then(|v| v.to_str().ok())
}

fn cookie(h: &HeaderMap, st: &AppState, token: &str) -> [(header::HeaderName, String); 1] {
    [(
        header::SET_COOKIE,
        access_cookie(h, token, st.jwt.access_ttl_secs),
    )]
}

fn non_empty(errs: &mut Vec<String>, field: &str, v: &str) {
    if v.is_empty() {
        errs.push(format!("{field} should not be empty"));
    }
}

fn check(errs: Vec<String>) -> Result<(), AppError> {
    if errs.is_empty() {
        Ok(())
    } else {
        Err(AppError::bad_request(errs))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct LoginDto {
    username: String,
    password: String,
    server_type: Option<String>,
}

#[utoipa::path(post, path = "/api/auth/login", responses((status = 200)))]
pub(crate) async fn login(
    State(st): State<AppState>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    ValidJson(dto): ValidJson<LoginDto>,
) -> Result<Response, AppError> {
    let mut errs = vec![];
    non_empty(&mut errs, "username", &dto.username);
    if dto.username.len() > MAX_USERNAME {
        errs.push(format!(
            "username must be shorter than or equal to {MAX_USERNAME} characters"
        ));
    }
    non_empty(&mut errs, "password", &dto.password);
    if dto
        .server_type
        .as_deref()
        .is_some_and(|t| !SERVER_TYPES.contains(&t))
    {
        errs.push(format!(
            "serverType must be one of the following values: {}",
            SERVER_TYPES.join(", ")
        ));
    }
    check(errs)?;
    if let Some(t) = dto.server_type.as_deref().filter(|t| *t != "local") {
        return Err(AppError::unauthorized(format!(
            "Media server login for {t} not yet implemented"
        )));
    }
    let ip = client_ip(
        &st,
        &headers,
        peer.as_ref().map(|Extension(ConnectInfo(a))| a),
    )
    .await;
    let row = verify_password(&st, ip, &dto.username, &dto.password).await?;
    sign_in(&st, &headers, row.id, SessionKind::Password(row.hash)).await
}

fn invalid_credentials() -> AppError {
    AppError::unauthorized("Invalid credentials").keyed("login.invalid_credentials", json!({}))
}

/// The account `username` names when `password` is its own and it may sign in with one: throttled by client
/// network (`auth.md` rule 39), a success clears the count.
pub(crate) async fn verify_password(
    st: &AppState,
    ip: Option<IpAddr>,
    username: &str,
    password: &str,
) -> Result<crate::users::LoginCandidate, AppError> {
    if !st.login_throttle.attempt(ip, username) {
        return Err(AppError::with_message(
            StatusCode::TOO_MANY_REQUESTS,
            "Too many failed login attempts, try again later",
        )
        .keyed("login.too_many_attempts", json!({})));
    }
    let mut verified = vec![];
    for c in crate::users::login_candidates(&st.db, username).await? {
        let Some(stored) = c.hash.clone() else {
            continue;
        };
        let password = password.to_owned();
        let ok = tokio::task::spawn_blocking(move || bcrypt::verify(password, &stored))
            .await
            .map_err(|_| internal())?
            .unwrap_or(false);
        if ok {
            verified.push(c);
        }
    }
    let [row] = verified.as_slice() else {
        return Err(invalid_credentials());
    };
    st.login_throttle.clear(ip, username);
    if !row.enabled {
        return Err(
            AppError::unauthorized("Account disabled").keyed("login.account_disabled", json!({}))
        );
    }
    if !row.is_admin && oidc::password_login_admins_only(&st.db).await? {
        return Err(AppError::unauthorized("Password login is disabled")
            .keyed("login.password_login_disabled", json!({})));
    }
    Ok(row.clone())
}

/// How a session was opened.
pub(crate) enum SessionKind {
    /// The hash the password matched.
    Password(Option<String>),
    Passkey,
    Oidc(db::OidcSession),
}

/// Everything after the credentials are accepted: `lastLogin`, the session, the token pair and the cookie.
pub(crate) async fn sign_in(
    st: &AppState,
    headers: &HeaderMap,
    user_id: i32,
    kind: SessionKind,
) -> Result<Response, AppError> {
    let now = Utc::now();
    sqlx::query!(
        r#"UPDATE users SET "lastLogin" = $1 WHERE id = $2"#,
        now,
        user_id
    )
    .execute(&st.db)
    .await?;
    let (user, role) = load_enabled(&st.db, user_id)
        .await?
        .ok_or_else(|| AppError::unauthorized("Account disabled"))?;
    let mut tx = st.db.begin().await?;
    let origin = match kind {
        SessionKind::Password(hash) => {
            // The lock makes a password change wait, then revoke this session too.
            sqlx::query(r#"SELECT 1 FROM users WHERE id = $1 AND "passwordHash" = $2 FOR SHARE"#)
                .bind(user_id)
                .bind(hash)
                .fetch_optional(&mut *tx)
                .await?
                .ok_or_else(invalid_credentials)?;
            db::Origin::New("password")
        }
        SessionKind::Passkey => db::Origin::New("passkey"),
        SessionKind::Oidc(o) => db::Origin::Oidc(o),
    };
    let refresh = db::issue(
        &mut tx,
        user.id,
        origin,
        user_agent(headers),
        st.cfg.refresh_token_ttl_days,
        now,
    )
    .await?;
    db::set_client(
        &mut *tx,
        refresh.session,
        crate::http::client::from_headers(headers).as_deref(),
    )
    .await?;
    tx.commit().await?;
    let access = st
        .jwt
        .sign_access_for(user.id, &user.username, refresh.session, refresh.token)?;
    let set = cookie(headers, st, &access.token);
    let body = LoginBody {
        pair: pair(access, refresh),
        user: safe_user(st, user, role).await,
    };
    Ok((StatusCode::CREATED, set, Json(body)).into_response())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RefreshDto {
    refresh_token: Option<Value>,
}

#[utoipa::path(post, path = "/api/auth/refresh", responses((status = 200)))]
pub(crate) async fn refresh(
    State(st): State<AppState>,
    headers: HeaderMap,
    ValidJson(dto): ValidJson<RefreshDto>,
) -> Result<Response, AppError> {
    let raw = match dto.refresh_token {
        // Every JSON falsy value is a missing token (`!refreshToken`).
        None | Some(Value::Null | Value::Bool(false)) => None,
        Some(Value::Number(n)) if n.as_f64() == Some(0.0) => None,
        Some(Value::String(s)) if s.is_empty() => None,
        Some(Value::String(s)) => Some(s),
        // A truthy non-string cannot be a token; 4.x answers 500 here.
        Some(_) => return Err(AppError::unauthorized("Invalid refresh token")),
    };
    let Some(raw) = raw else {
        tracing::info!(
            presented_user_agent = user_agent(&headers),
            "refresh refused: no token"
        );
        return Err(AppError::unauthorized("Missing refresh token"));
    };
    let r = db::refresh(
        &st.db,
        &raw,
        user_agent(&headers),
        st.cfg.refresh_token_ttl_days,
        Utc::now(),
    )
    .await?;
    let (user_id, username, issued) = match r {
        Refreshed::Ok {
            user_id,
            username,
            issued,
        } => (user_id, username, issued),
        Refreshed::Invalid => return Err(AppError::unauthorized("Invalid refresh token")),
        Refreshed::AlreadyRotated => {
            return Err(AppError::unauthorized("Refresh token already rotated"));
        }
        Refreshed::Reuse { session } => {
            st.hub.drop_connections_for_session(session);
            return Err(AppError::unauthorized("Refresh token reuse detected"));
        }
        Refreshed::Expired => return Err(AppError::unauthorized("Refresh token expired")),
        Refreshed::Disabled => return Err(AppError::unauthorized("Account disabled")),
    };
    db::set_client(
        &st.db,
        issued.session,
        crate::http::client::from_headers(&headers).as_deref(),
    )
    .await?;
    let access = st
        .jwt
        .sign_access_for(user_id, &username, issued.session, issued.token)?;
    let set = cookie(&headers, &st, &access.token);
    Ok((StatusCode::CREATED, set, Json(pair(access, issued))).into_response())
}

#[utoipa::path(post, path = "/api/auth/logout", responses((status = 200)))]
pub(crate) async fn logout(
    State(st): State<AppState>,
    headers: HeaderMap,
    ValidJson(body): ValidJson<Value>,
) -> impl IntoResponse {
    let clear = [(header::SET_COOKIE, clear_cookie(&headers))];
    let text = |k: &str| {
        body.get(k)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
    };
    if let Some(raw) = text("refreshToken") {
        match db::revoke(&st.db, raw, Utc::now()).await {
            Ok(Some(session)) => {
                st.hub.drop_connections_for_session(session);
                st.push.spawn_sweep(&st);
            }
            Ok(None) => {}
            Err(e) => tracing::debug!(error = %e, "logout revoke failed"),
        }
    }
    let claims = logout_token(&headers).and_then(|t| st.jwt.verify(&t));
    if let Some(c) = claims {
        match text("targetId") {
            Some(target) => {
                st.hub.drop_connections_for_target(c.sub, target);
            }
            None => tracing::warn!(
                user = c.sub,
                "logout carried no targetId: other devices' streams untouched"
            ),
        }
    }
    (StatusCode::NO_CONTENT, clear)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SessionItem {
    id: i32,
    method: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    provider_name: Option<String>,
    user_agent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    client: Option<String>,
    #[serde(with = "iso_ms")]
    created_at: DateTime<Utc>,
    #[serde(with = "iso_ms")]
    last_seen_at: DateTime<Utc>,
    current: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    approved_by: Option<String>,
}

#[utoipa::path(get, path = "/api/auth/sessions", responses((status = 200)))]
pub(crate) async fn sessions(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
) -> Result<Json<Vec<SessionItem>>, AppError> {
    let rows = db::list_sessions(&st.db, a.user.id, Utc::now()).await?;
    Ok(Json(
        rows.into_iter()
            .map(|r| SessionItem {
                current: Some(r.id) == a.session,
                id: r.id,
                method: r.method,
                provider_name: r.provider_name,
                user_agent: r.user_agent,
                client: r.client,
                created_at: r.created_at,
                last_seen_at: r.last_seen_at,
                approved_by: r.approved_by,
            })
            .collect(),
    ))
}

#[utoipa::path(delete, path = "/api/auth/sessions/{id}", responses((status = 204)))]
pub(crate) async fn revoke_session(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    id: Result<PathParams<i32>, AppError>,
) -> Result<StatusCode, AppError> {
    let id = id?.0;
    if db::revoke_user_session(&st.db, a.user.id, id, Utc::now()).await? {
        st.hub.drop_connections_for_session(id);
        st.push.spawn_sweep(&st);
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(AppError::not_found("Session not found"))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RegisterDto {
    username: String,
    password: String,
    email: Option<String>,
}

#[utoipa::path(post, path = "/api/auth/register", responses((status = 200)))]
pub(crate) async fn register(
    State(st): State<AppState>,
    authed: Authed,
    ValidJson(body): ValidJson<Value>,
) -> Result<Response, AppError> {
    authed.require(Action::Manage, Subject::User)?;
    let dto: RegisterDto = from_value(body)?;
    let mut errs = vec![];
    non_empty(&mut errs, "username", &dto.username);
    non_empty(&mut errs, "password", &dto.password);
    check(errs)?;
    let taken = crate::users::taken_error;
    if crate::users::username_taken(&mut *st.db.acquire().await?, &dto.username, None).await? {
        return Err(taken());
    }
    let password = dto.password;
    let hash = super::hash_password(password).await?;
    let mut tx = st.db.begin().await?;
    let id = crate::users::create_user(
        &mut tx,
        crate::users::NewUser {
            username: dto.username,
            email: dto.email,
            password_hash: Some(hash),
            role_id: None,
            is_admin: false,
            enabled: true,
            library_ids: None,
        },
    )
    .await
    .map_err(|e| match e {
        sqlx::Error::Database(d) if d.is_unique_violation() => taken(),
        e => e.into(),
    })?;
    tx.commit().await?;
    let (user, _) = load_enabled(&st.db, id).await?.ok_or_else(internal)?;
    // The saved entity has no loaded role: role/permissions follow `isAdmin` only (rule 37).
    Ok((StatusCode::CREATED, Json(safe_user(&st, user, None).await)).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SetupDto {
    username: String,
    password: String,
    code: Option<String>,
}

/// For everyone together: a device on the home network can claim any address.
const SETUP_TRIES: u32 = 10;
/// Wrong pairing codes of one account per window.
const PAIRING_TRIES: u32 = 5;

#[utoipa::path(get, path = "/api/auth/setup", responses((status = 200)))]
pub(crate) async fn setup_status(State(st): State<AppState>) -> Result<Json<Value>, AppError> {
    let required = users_empty(&st.db).await?;
    let mut out = json!({ "required": required });
    if required && st.cfg.setup_code.is_some() {
        out["codeRequired"] = json!(true);
    }
    Ok(Json(out))
}

async fn users_empty(db: impl sqlx::PgExecutor<'_>) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(r#"SELECT NOT EXISTS(SELECT 1 FROM users) AS "empty!""#)
        .fetch_one(db)
        .await
}

/// First-boot admin: allowed only while `users` is empty, serialised by an advisory lock.
#[utoipa::path(post, path = "/api/auth/setup", responses((status = 201)))]
pub(crate) async fn setup(
    State(st): State<AppState>,
    ValidJson(dto): ValidJson<SetupDto>,
) -> Result<StatusCode, AppError> {
    let mut errs = vec![];
    non_empty(&mut errs, "username", dto.username.trim());
    if dto.password.chars().count() < 8 {
        errs.push("password must be longer than or equal to 8 characters".into());
    }
    check(errs)?;
    if !users_empty(&st.db).await? {
        return Err(AppError::conflict("Setup already completed"));
    }
    if let Some(code) = &st.cfg.setup_code {
        if !st.setup_throttle.attempt_key("setup", SETUP_TRIES) {
            return Err(AppError::with_message(
                StatusCode::TOO_MANY_REQUESTS,
                "Too many failed attempts, try again later",
            )
            .keyed("login.too_many_attempts", json!({})));
        }
        let given = dto.code.as_deref().unwrap_or_default().trim();
        if !bool::from(given.as_bytes().ct_eq(code.expose().as_bytes())) {
            return Err(
                AppError::forbidden("Wrong setup code").keyed("create_admin.wrong_code", json!({}))
            );
        }
    }
    let password = dto.password;
    let hash = super::hash_password(password).await?;
    let mut tx = st.db.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('first_admin_setup'))")
        .execute(&mut *tx)
        .await?;
    if !users_empty(&mut *tx).await? {
        return Err(AppError::conflict("Setup already completed"));
    }
    sqlx::query!(
        r#"INSERT INTO users (username, "passwordHash", "isAdmin", enabled) VALUES ($1, $2, true, true)"#,
        dto.username.trim(),
        hash
    )
    .execute(&mut *tx)
    .await?;
    crate::settings::set_in(&mut tx, "users_public_mode", Some("hidden")).await?;
    tx.commit().await?;
    Ok(StatusCode::CREATED)
}

#[utoipa::path(get, path = "/api/auth/me", responses((status = 200)))]
pub(crate) async fn me(State(st): State<AppState>, a: Authed) -> Result<Json<SafeUser>, AppError> {
    let stale = a
        .user
        .last_login
        .is_none_or(|t| (Utc::now() - t).num_milliseconds() >= 60_000);
    if stale {
        sqlx::query!(
            r#"UPDATE users SET "lastLogin" = $1 WHERE id = $2"#,
            Utc::now(),
            a.user.id
        )
        .execute(&st.db)
        .await?;
    }
    Ok(Json(safe_user(&st, a.user, a.role).await))
}

/// Picker roster visibility: `everyone` (default), `lan`, `hidden` or `never` (setting `users_public_mode`).
#[utoipa::path(get, path = "/api/auth/users-public", responses((status = 200)))]
pub(crate) async fn users_public(
    State(st): State<AppState>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
) -> Result<Json<Value>, AppError> {
    let mode = crate::settings::text(&st.db, "users_public_mode").await?;
    let shown = match mode.as_deref() {
        Some("hidden" | "never") => false,
        Some("lan") => {
            crate::http::origin::is_lan(
                &st,
                &headers,
                peer.as_ref().map(|Extension(ConnectInfo(a))| a),
            )
            .await
        }
        _ => true,
    };
    if !shown {
        return Ok(Json(json!([])));
    }
    let rows = sqlx::query!(
        r#"SELECT id, username, avatar FROM users WHERE enabled = true ORDER BY username ASC"#
    )
    .fetch_all(&st.db)
    .await?;
    let ring = st.image_keys.ring().await;
    Ok(Json(
        rows.into_iter()
            .map(|r| json!({"id": r.id, "username": r.username, "avatar": ring.wrap_opt(r.avatar.as_deref())}))
            .collect(),
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileDto {
    media_file_id: Option<u32>,
}

/// The file a token binds to. Released clients post no body, or `{}`, with or without a JSON
/// content type: that asks for an unbound token.
fn bound_file(body: &[u8]) -> Result<Option<u32>, AppError> {
    if body.is_empty() {
        return Ok(None);
    }
    serde_json::from_slice::<FileDto>(body)
        .map(|d| d.media_file_id)
        .map_err(|e| AppError::bad_request(format!("Invalid body: {e}")))
}

#[utoipa::path(post, path = "/api/auth/cast-info", responses((status = 200)))]
pub(crate) async fn cast_info(
    State(st): State<AppState>,
    a: Authed,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Result<Response, AppError> {
    let file = bound_file(&body)?;
    let token = st
        .jwt
        .sign_cast(a.user.id, &a.user.username, a.session()?, file)?
        .token;
    let base = crate::http::public_base(&st, &headers).await;
    Ok((
        StatusCode::CREATED,
        Json(json!({"token": token, "streamBaseUrl": base})),
    )
        .into_response())
}

#[utoipa::path(post, path = "/api/auth/stream-token", responses((status = 200)))]
pub(crate) async fn stream_token(
    State(st): State<AppState>,
    a: Authed,
    body: axum::body::Bytes,
) -> Result<Response, AppError> {
    let file = bound_file(&body)?;
    let sid = a.session()?;
    let token = match file {
        Some(file) => st
            .jwt
            .sign_stream_for(a.user.id, &a.user.username, sid, file)?,
        None => st.jwt.sign_stream(a.user.id, &a.user.username, sid)?,
    }
    .token;
    let expires_at = Utc::now().timestamp_millis() + (st.jwt.stream_ttl_secs as i64) * 1000;
    Ok((
        StatusCode::CREATED,
        Json(json!({"streamToken": token, "expiresAt": expires_at})),
    )
        .into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct DownloadTokenDto {
    media_file_id: u32,
}

#[utoipa::path(post, path = "/api/auth/download-token", responses((status = 201)))]
pub(crate) async fn download_token(
    State(st): State<AppState>,
    a: Authed,
    ValidJson(dto): ValidJson<DownloadTokenDto>,
) -> Result<Response, AppError> {
    let file = crate::stream::resolve_file(&st, Some(&a), i64::from(dto.media_file_id)).await?;
    if let Err(refused) =
        crate::access::downloads::grant(&st.db, a.user.id, file.id, &a.policy()).await?
    {
        return Err(refused.into_error());
    }
    let signed =
        st.jwt
            .sign_download(a.user.id, &a.user.username, a.session()?, dto.media_file_id)?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"downloadToken": signed.token, "expiresAt": signed.exp * 1000})),
    )
        .into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct PairingRequestDto {
    user_id: Option<i32>,
    device_name: String,
    system_name: Option<String>,
}

fn device_id(h: &HeaderMap) -> Result<&str, AppError> {
    h.get("x-device-id")
        .and_then(|v| v.to_str().ok())
        .filter(|v| !v.is_empty())
        .ok_or_else(|| AppError::bad_request("Missing X-Device-Id header"))
}

#[utoipa::path(post, path = "/api/auth/pairing/request", responses((status = 200)))]
pub(crate) async fn pairing_request(
    State(st): State<AppState>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    ValidJson(dto): ValidJson<PairingRequestDto>,
) -> Result<Response, AppError> {
    let mut errs = vec![];
    non_empty(&mut errs, "deviceName", &dto.device_name);
    if dto.device_name.chars().count() > 80 {
        errs.push("deviceName must be shorter than or equal to 80 characters".into());
    }
    if dto
        .system_name
        .as_deref()
        .is_some_and(|s| s.chars().count() > 60)
    {
        errs.push("systemName must be shorter than or equal to 60 characters".into());
    }
    check(errs)?;
    let device = device_id(&headers)?;
    let ip = client_ip(
        &st,
        &headers,
        peer.as_ref().map(|Extension(ConnectInfo(a))| a),
    )
    .await;
    // Clients that show the code say so; older ones never display it, so the approver cannot be given it.
    let legacy = !headers.contains_key("x-fliks-pairing-code");
    let opened = db::open_pairing(
        &st.db,
        dto.user_id,
        ip.map(|a| a.to_string()).as_deref(),
        &net(ip),
        device,
        &dto.device_name,
        dto.system_name.as_deref(),
        legacy,
        Utc::now(),
    )
    .await?;
    let (id, code) = match opened {
        Opened::Created { id, code } => (id, code),
        Opened::NoUser => return Err(AppError::not_found("User not found")),
        Opened::TooMany => {
            return Err(AppError::bad_request(
                "Too many pending requests for this device",
            ));
        }
        Opened::UserFull => {
            return Err(AppError::bad_request(
                "Too many pending requests for this account",
            ));
        }
        Opened::NetFull => {
            return Err(AppError::bad_request(
                "Too many pending requests for this network",
            ));
        }
        Opened::Full => return Err(AppError::bad_request("Too many pending requests")),
    };
    if let Some(user_id) = dto.user_id {
        st.hub.emit_to_user(
            user_id,
            SseEvent::PairingRequested {
                user_id: user_id.into(),
                pairing_id: id.clone(),
                device_name: dto.device_name.clone(),
                device_id: device.to_owned(),
                legacy_client: legacy,
            },
        );
    }
    Ok((
        StatusCode::CREATED,
        Json(json!({"pairingId": id, "code": code, "expiresIn": db::PAIRING_TTL_SECS})),
    )
        .into_response())
}

#[utoipa::path(get, path = "/api/auth/pairing/status", responses((status = 200)))]
pub(crate) async fn pairing_status(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<Vec<(String, String)>>,
) -> Result<Response, AppError> {
    let id = q
        .iter()
        .find(|(k, _)| k == "pairingId")
        .map(|(_, v)| v.as_str())
        .filter(|v| !v.is_empty())
        .ok_or_else(|| AppError::bad_request("Missing pairingId"))?;
    let device = device_id(&headers)?;
    let s = db::pairing_status(
        &st.db,
        id,
        device,
        user_agent(&headers),
        st.cfg.refresh_token_ttl_days,
        Utc::now(),
    )
    .await?
    .ok_or_else(|| AppError::not_found("Pairing request not found"))?;
    match s {
        PairingStatus::Status(status) => Ok(Json(json!({"status": status})).into_response()),
        PairingStatus::Claimed {
            user_id,
            username,
            issued,
            approved_for,
        } => {
            if let Some((by, device_name)) = approved_for {
                st.hub.emit_to_user(
                    user_id,
                    SseEvent::DeviceSignedIn {
                        user_id: user_id.into(),
                        username: by,
                        device_name,
                    },
                );
            }
            let client = crate::http::client::from_headers(&headers);
            db::set_client(&st.db, issued.session, client.as_deref()).await?;
            let access =
                st.jwt
                    .sign_access_for(user_id, &username, issued.session, issued.token)?;
            let set = cookie(&headers, &st, &access.token);
            let mut body = serde_json::to_value(pair(access, issued)).map_err(|_| internal())?;
            body["status"] = "approved".into();
            Ok((set, Json(body)).into_response())
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Pending {
    pairing_id: String,
    device_id: String,
    device_name: String,
    system_name: Option<String>,
    legacy_client: bool,
    #[serde(with = "iso_ms")]
    requested_at: DateTime<Utc>,
    #[serde(with = "iso_ms")]
    expires_at: DateTime<Utc>,
}

#[utoipa::path(get, path = "/api/auth/pairing/pending", responses((status = 200)))]
pub(crate) async fn pairing_pending(
    State(st): State<AppState>,
    a: Authed,
) -> Result<Json<Vec<Pending>>, AppError> {
    let rows = db::pending(&st.db, a.user.id, Utc::now()).await?;
    Ok(Json(
        rows.into_iter()
            .map(|p| Pending {
                pairing_id: p.public_id,
                device_id: p.device_id,
                device_name: p.device_name,
                system_name: p.system_name,
                legacy_client: p.legacy_client,
                requested_at: p.created_at,
                expires_at: p.expires_at,
            })
            .collect(),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PairingCodeDto {
    code: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct PairingApproveDto {
    code: String,
    /// The `pairingId` `lookup` returned: required for an unhinted request.
    pairing_id: Option<String>,
    /// Sign the device in for this account instead of the approver's; administrators only.
    user_id: Option<i32>,
}

/// Digits of the typed code; every attempt counts, a hit is refunded by the caller.
async fn throttled_code(
    st: &AppState,
    user_id: i32,
    code: &str,
) -> Result<(String, String), AppError> {
    // Per account: the caller is signed in, and an address can be claimed.
    let key = format!("pairing:{user_id}");
    if !st.pairing_throttle.attempt_key(&key, PAIRING_TRIES) {
        return Err(AppError::with_message(
            StatusCode::TOO_MANY_REQUESTS,
            "Too many failed attempts, try again later",
        ));
    }
    Ok((key, code.chars().filter(char::is_ascii_digit).collect()))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PairingLookup {
    pairing_id: String,
    device_name: String,
    system_name: Option<String>,
    client_ip: Option<String>,
    #[serde(with = "iso_ms")]
    requested_at: DateTime<Utc>,
}

#[utoipa::path(post, path = "/api/auth/pairing/lookup", responses((status = 200)))]
pub(crate) async fn pairing_lookup(
    State(st): State<AppState>,
    a: Authed,
    ValidJson(dto): ValidJson<PairingCodeDto>,
) -> Result<Json<PairingLookup>, AppError> {
    let (key, code) = throttled_code(&st, a.user.id, &dto.code).await?;
    let p = db::lookup(&st.db, &code, a.user.id, Utc::now())
        .await?
        .ok_or_else(|| AppError::not_found("No pending request with this code"))?;
    st.pairing_throttle.refund_key(&key);
    Ok(Json(PairingLookup {
        pairing_id: p.public_id,
        device_name: p.device_name,
        system_name: p.system_name,
        client_ip: p.client_ip,
        requested_at: p.created_at,
    }))
}

#[utoipa::path(post, path = "/api/auth/pairing/approve", responses((status = 204)))]
pub(crate) async fn pairing_approve(
    State(st): State<AppState>,
    a: Authed,
    ValidJson(dto): ValidJson<PairingApproveDto>,
) -> Result<StatusCode, AppError> {
    let (key, code) = throttled_code(&st, a.user.id, &dto.code).await?;
    let for_user = dto.user_id.filter(|id| *id != a.user.id);
    if let Some(id) = for_user {
        // A session only: an API key must not open an account.
        if !a.unlimited() || a.session.is_none() {
            return Err(AppError::bare(StatusCode::FORBIDDEN));
        }
        let Some((target, _)) = load_enabled(&st.db, id).await? else {
            return Err(AppError::not_found("User not found"));
        };
        if target.is_admin && !a.user.is_admin {
            return Err(AppError::bare(StatusCode::FORBIDDEN));
        }
    }
    let approval = db::approve(
        &st.db,
        &code,
        dto.pairing_id.as_deref(),
        a.user.id,
        for_user,
        Utc::now(),
    )
    .await?;
    if !matches!(approval, Approval::NotFound) {
        st.pairing_throttle.refund_key(&key);
    }
    match approval {
        Approval::Approved => Ok(StatusCode::NO_CONTENT),
        Approval::NotFound => Err(AppError::not_found("No pending request with this code")),
        Approval::Expired => Err(AppError::bad_request("Pairing request expired")),
    }
}

#[utoipa::path(post, path = "/api/auth/pairing/{id}/deny", responses((status = 200)))]
pub(crate) async fn pairing_deny(
    State(st): State<AppState>,
    a: Authed,
    PathParams(id): PathParams<String>,
) -> Result<StatusCode, AppError> {
    if db::deny(&st.db, &id, a.user.id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(AppError::not_found("Pairing request not found"))
    }
}

#[utoipa::path(post, path = "/api/auth/pairing/{id}/cancel", responses((status = 200)))]
pub(crate) async fn pairing_cancel(
    State(st): State<AppState>,
    headers: HeaderMap,
    PathParams(id): PathParams<String>,
) -> Result<StatusCode, AppError> {
    let device = device_id(&headers)?;
    let user_id = db::cancel(&st.db, &id, device)
        .await?
        .ok_or_else(|| AppError::not_found("Pairing request not found"))?;
    if let Some(user_id) = user_id {
        st.hub.emit_to_user(
            user_id,
            SseEvent::PairingCancelled {
                user_id: user_id.into(),
                pairing_id: id,
            },
        );
    }
    Ok(StatusCode::NO_CONTENT)
}
