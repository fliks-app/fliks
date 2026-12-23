//! Passkey sign-in and the account's passkeys (`docs/spec/auth.md` section N).
use super::{
    oidc::{
        ReturnTo, password_login_admins_only,
        routes::{is_challenge, is_verifier, peer_ip, random},
    },
    routes::{SessionKind, sign_in},
};
use crate::{
    http::{
        AppError,
        auth::{Authed, SessionAuthed},
        json::iso_ms,
        validate::{PathParams, ValidJson},
    },
    state::AppState,
    sync::MutexExt,
};
use axum::{
    Json, Router,
    extract::{ConnectInfo, Extension, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{delete, get, patch, post},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Utc};
use fliks_domain::acl::{Action, Subject};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::Mutex,
    time::{Duration, Instant},
};
use webauthn_rs::prelude::{
    DiscoverableAuthentication, Passkey, PasskeyRegistration, PublicKeyCredential,
    RegisterPublicKeyCredential, Url, Uuid, Webauthn, WebauthnBuilder,
};

const THROTTLE_KEY: &str = "passkey:";
/// Starts per network and 15 minutes; the login page starts one for autofill at each visit.
const START_LIMIT: u32 = 30;
const TTL: Duration = Duration::from_secs(600);
// Shorter than `TTL`: a sheet that timed out leaves time to try again.
const SHEET_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_PENDING: usize = 10_000;
const MAX_NAME: usize = 64;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/auth/passkeys", get(list))
        .route("/api/auth/passkeys/{id}", patch(rename).delete(remove))
        .route("/api/auth/passkeys/login/start", post(login_start))
        .route("/api/auth/passkeys/login/exchange", post(exchange))
        .route("/api/auth/passkeys/register/start", post(register_start))
        .route("/api/auth/passkeys/ceremony", post(ceremony))
        .route("/api/auth/passkeys/ceremony/finish", post(finish))
        .route("/api/users/{id}/passkeys", get(admin_list))
        .route(
            "/api/users/{id}/passkeys/{passkey_id}",
            delete(admin_remove),
        )
}

#[derive(Clone)]
enum Step {
    Login(DiscoverableAuthentication),
    Register {
        user_id: i32,
        handle: Uuid,
        reg: PasskeyRegistration,
    },
    /// A login verified on the handoff page, waiting for the app's exchange.
    SignedIn {
        user_id: i32,
    },
}

/// A ceremony run on the server's page for a shell that cannot run it itself.
#[derive(Clone)]
struct Handoff {
    return_to: ReturnTo,
    /// The S256 PKCE challenge of a login; a registration has none.
    challenge: Option<String>,
    code: String,
}

#[derive(Clone)]
struct Pending {
    step: Step,
    public_key: Value,
    handoff: Option<Handoff>,
    expires: Instant,
}

/// Ceremonies in flight, by `state`. A restart drops them: the user starts again.
#[derive(Default)]
pub struct Ceremonies(Mutex<HashMap<String, Pending>>);

impl Ceremonies {
    /// A full store drops the oldest ceremony, and a user keeps one pending registration, so a
    /// flood delays the oldest sign-ins instead of refusing every new one.
    fn insert(&self, state: String, p: Pending) {
        let mut m = self.0.lock_clean();
        if let Step::Register { user_id, .. } = p.step {
            m.retain(|_, q| !matches!(q.step, Step::Register { user_id: u, .. } if u == user_id));
        }
        if m.len() >= MAX_PENDING {
            let now = Instant::now();
            m.retain(|_, q| q.expires > now);
            if m.len() >= MAX_PENDING
                && let Some(oldest) = m
                    .iter()
                    .min_by_key(|(_, q)| q.expires)
                    .map(|(k, _)| k.clone())
            {
                m.remove(&oldest);
            }
        }
        m.insert(state, p);
    }

    /// Single use: an entry of the wanted step leaves the map whatever comes next; another stays.
    fn take(&self, state: &str, want: impl Fn(&Step) -> bool) -> Option<Pending> {
        let mut m = self.0.lock_clean();
        if !m.get(state).is_some_and(|p| want(&p.step)) {
            return None;
        }
        m.remove(state).filter(|p| p.expires > Instant::now())
    }

    fn view(&self, state: &str) -> Option<Value> {
        let m = self.0.lock_clean();
        let p = m.get(state).filter(|p| p.expires > Instant::now())?;
        let kind = match p.step {
            Step::Login(_) => "login",
            Step::Register { .. } => "register",
            Step::SignedIn { .. } => return None,
        };
        Some(json!({"kind": kind, "publicKey": p.public_key}))
    }
}

fn too_many() -> AppError {
    AppError::with_message(
        StatusCode::TOO_MANY_REQUESTS,
        "Too many sign-in attempts, try again later",
    )
    .keyed("login.too_many_attempts", json!({}))
}

fn disabled() -> AppError {
    AppError::forbidden("Passkeys are disabled").keyed("passkey.disabled", json!({}))
}

fn expired() -> AppError {
    AppError::bad_request("Passkey request expired").keyed("passkey.expired", json!({}))
}

fn invalid() -> AppError {
    AppError::unauthorized("Invalid passkey").keyed("passkey.invalid", json!({}))
}

fn internal<E: std::fmt::Display>(e: E) -> AppError {
    AppError::internal(e.to_string())
}

/// The relying party of `public_url`: its host is the RP ID. `None` for a URL that cannot host
/// passkeys: an IP address, or plain http anywhere but localhost.
pub(crate) fn relying_party(public_url: &str) -> Option<Webauthn> {
    let url = Url::parse(public_url).ok()?;
    let host = url.domain()?;
    if url.scheme() != "https" && !(url.scheme() == "http" && host == "localhost") {
        return None;
    }
    let origin = Url::parse(&url.origin().ascii_serialization()).ok()?;
    WebauthnBuilder::new(host, &origin)
        .ok()?
        .rp_name("Fliks")
        .timeout(SHEET_TIMEOUT)
        .build()
        .ok()
}

/// Whether the login page may offer passkeys.
pub(crate) async fn available(st: &AppState) -> Result<bool, AppError> {
    Ok(enabled(st).await.is_ok())
}

async fn enabled(st: &AppState) -> Result<(Webauthn, String), AppError> {
    if crate::settings::text(&st.db, "passkey_login")
        .await?
        .as_deref()
        == Some("false")
    {
        return Err(disabled());
    }
    let public = crate::settings::public_url(&st.db)
        .await?
        .ok_or_else(disabled)?;
    let rp = relying_party(&public).ok_or_else(disabled)?;
    Ok((rp, public))
}

fn handoff_target(return_to: &str) -> Result<ReturnTo, AppError> {
    ReturnTo::parse(return_to)
        .filter(|r| *r != ReturnTo::Web)
        .ok_or_else(|| AppError::bad_request(vec!["returnTo must be app or a loopback URL"]))
}

fn started(
    st: &AppState,
    public: &str,
    step: Step,
    public_key: Value,
    handoff: Option<Handoff>,
) -> Result<Response, AppError> {
    let state = random();
    let url = handoff
        .is_some()
        .then(|| format!("{public}/passkey#state={state}"));
    let body = json!({"state": state, "publicKey": public_key, "url": url});
    st.passkeys.insert(
        state,
        Pending {
            step,
            public_key,
            handoff,
            expires: Instant::now() + TTL,
        },
    );
    Ok((StatusCode::CREATED, Json(body)).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct LoginStartDto {
    return_to: Option<String>,
    challenge: Option<String>,
}

#[utoipa::path(post, path = "/api/auth/passkeys/login/start", responses((status = 201)))]
pub(crate) async fn login_start(
    State(st): State<AppState>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    ValidJson(dto): ValidJson<LoginStartDto>,
) -> Result<Response, AppError> {
    let (rp, public) = enabled(&st).await?;
    let handoff = match (dto.return_to, dto.challenge) {
        (None, None) => None,
        (Some(r), Some(c)) if is_challenge(&c) => Some(Handoff {
            return_to: handoff_target(&r)?,
            challenge: Some(c),
            code: random(),
        }),
        _ => {
            return Err(AppError::bad_request(vec![
                "returnTo needs a challenge, a base64url SHA-256",
            ]));
        }
    };
    let ip = peer_ip(&st, &peer, &headers).await;
    if !st
        .login_throttle
        .attempt_with(ip, THROTTLE_KEY, START_LIMIT)
    {
        return Err(too_many());
    }
    let (rcr, auth) = rp.start_discoverable_authentication().map_err(internal)?;
    let public_key = serde_json::to_value(rcr.public_key).map_err(internal)?;
    started(&st, &public, Step::Login(auth), public_key, handoff)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct RegisterStartDto {
    current_password: Option<String>,
    return_to: Option<String>,
}

#[utoipa::path(post, path = "/api/auth/passkeys/register/start", responses((status = 201)))]
pub(crate) async fn register_start(
    State(st): State<AppState>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    SessionAuthed(a): SessionAuthed,
    ValidJson(dto): ValidJson<RegisterStartDto>,
) -> Result<Response, AppError> {
    let (rp, public) = enabled(&st).await?;
    let handoff = match dto.return_to {
        None => None,
        Some(r) => Some(Handoff {
            return_to: handoff_target(&r)?,
            challenge: None,
            code: random(),
        }),
    };
    crate::users::check_current_password(
        &st,
        &a,
        dto.current_password.as_deref(),
        &headers,
        peer.as_ref().map(|Extension(ConnectInfo(p))| *p),
    )
    .await?;
    let rows = sqlx::query!(
        r#"SELECT "credentialId" AS id, "userHandle" AS handle FROM passkeys WHERE "userId" = $1"#,
        a.user.id
    )
    .fetch_all(&st.db)
    .await?;
    let handle = rows
        .first()
        .and_then(|r| Uuid::from_slice(&r.handle).ok())
        .unwrap_or_else(Uuid::new_v4);
    let exclude = rows.into_iter().map(|r| r.id).collect();
    let (ccr, reg) = rp
        .start_passkey_registration(handle, &a.user.username, &a.user.username, Some(exclude))
        .map_err(internal)?;
    let mut public_key = serde_json::to_value(ccr.public_key).map_err(internal)?;
    // Discoverable, so signing in needs no username.
    public_key["authenticatorSelection"]["residentKey"] = json!("required");
    public_key["authenticatorSelection"]["requireResidentKey"] = json!(true);
    let step = Step::Register {
        user_id: a.user.id,
        handle,
        reg,
    };
    started(&st, &public, step, public_key, handoff)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StateDto {
    state: String,
}

// The state travels in bodies, never in a path a proxy logs.
#[utoipa::path(post, path = "/api/auth/passkeys/ceremony", responses((status = 200)))]
pub(crate) async fn ceremony(
    State(st): State<AppState>,
    ValidJson(dto): ValidJson<StateDto>,
) -> Result<Json<Value>, AppError> {
    st.passkeys.view(&dto.state).map(Json).ok_or_else(expired)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FinishDto {
    state: String,
    credential: Value,
    name: Option<String>,
}

#[utoipa::path(post, path = "/api/auth/passkeys/ceremony/finish", responses((status = 201)))]
pub(crate) async fn finish(
    State(st): State<AppState>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    ValidJson(dto): ValidJson<FinishDto>,
) -> Result<Response, AppError> {
    let state = dto.state;
    let p = st
        .passkeys
        .take(&state, |s| !matches!(s, Step::SignedIn { .. }))
        .ok_or_else(expired)?;
    let retry = p.clone();
    let res = complete(&st, &peer, &headers, &state, p, dto.credential, dto.name).await;
    if res.is_err() {
        st.passkeys.insert(state, retry);
    }
    res
}

/// Verifies the credential of a taken ceremony; the caller puts it back when this fails.
async fn complete(
    st: &AppState,
    peer: &Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: &HeaderMap,
    state: &str,
    p: Pending,
    credential: Value,
    name: Option<String>,
) -> Result<Response, AppError> {
    let (rp, public) = enabled(st).await?;
    let done = |h: &Handoff| {
        let to = h
            .return_to
            .redirect(&public, &[("code", &h.code), ("state", state)]);
        Json(json!({"redirect": to})).into_response()
    };
    match p.step {
        Step::Login(auth) => {
            let cred: PublicKeyCredential =
                serde_json::from_value(credential).map_err(|_| invalid())?;
            let user_id = verify_login(st, &rp, &cred, auth).await?;
            let Some(h) = p.handoff else {
                let ip = peer_ip(st, peer, headers).await;
                st.login_throttle.forget(ip, THROTTLE_KEY);
                return sign_in(st, headers, user_id, SessionKind::Passkey).await;
            };
            let res = done(&h);
            st.passkeys.insert(
                state.to_owned(),
                Pending {
                    step: Step::SignedIn { user_id },
                    public_key: Value::Null,
                    handoff: Some(h),
                    expires: Instant::now() + TTL,
                },
            );
            Ok(res)
        }
        Step::Register {
            user_id,
            handle,
            reg,
        } => {
            let cred: RegisterPublicKeyCredential =
                serde_json::from_value(credential).map_err(|_| invalid())?;
            let key = rp.finish_passkey_registration(&cred, &reg).map_err(|e| {
                tracing::debug!(error = %e, "passkey registration refused");
                invalid()
            })?;
            let name = clean_name(name.as_deref().unwrap_or("Passkey"))?;
            let row = insert(st, user_id, handle, &key, &name).await?;
            Ok(match p.handoff {
                Some(h) => done(&h),
                None => (StatusCode::CREATED, Json(row)).into_response(),
            })
        }
        Step::SignedIn { .. } => Err(expired()),
    }
}

/// The account a discoverable assertion proves, after the sign-in policy.
async fn verify_login(
    st: &AppState,
    rp: &Webauthn,
    cred: &PublicKeyCredential,
    auth: DiscoverableAuthentication,
) -> Result<i32, AppError> {
    let (handle, cred_id) = rp
        .identify_discoverable_authentication(cred)
        .map_err(|_| invalid())?;
    let row = sqlx::query!(
        r#"SELECT p.id, p."userId" AS user_id, p."userHandle" AS handle, p.credential,
                  u.enabled, u."isAdmin" AS is_admin
           FROM passkeys p JOIN users u ON u.id = p."userId" WHERE p."credentialId" = $1"#,
        cred_id
    )
    .fetch_optional(&st.db)
    .await?
    .ok_or_else(invalid)?;
    if row.handle != handle.as_bytes() {
        return Err(invalid());
    }
    let mut key: Passkey = serde_json::from_value(row.credential).map_err(internal)?;
    let res = rp
        .finish_discoverable_authentication_v2(cred, auth, &key)
        .map_err(|e| {
            tracing::debug!(error = %e, passkey = row.id, "passkey assertion refused");
            invalid()
        })?;
    if !row.enabled {
        return Err(
            AppError::unauthorized("Account disabled").keyed("login.account_disabled", json!({}))
        );
    }
    if !row.is_admin && password_login_admins_only(&st.db).await? {
        return Err(AppError::unauthorized("Passkey login is disabled")
            .keyed("passkey.disabled", json!({})));
    }
    let stored = match key.update_credential(&res) {
        Some(true) => Some(serde_json::to_value(&key).map_err(internal)?),
        _ => None,
    };
    sqlx::query!(
        r#"UPDATE passkeys SET "lastUsedAt" = now(), credential = COALESCE($2, credential)
           WHERE id = $1"#,
        row.id,
        stored
    )
    .execute(&st.db)
    .await?;
    Ok(row.user_id)
}

#[utoipa::path(post, path = "/api/auth/passkeys/login/exchange", responses((status = 201)))]
pub(crate) async fn exchange(
    State(st): State<AppState>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    ValidJson(dto): ValidJson<ExchangeDto>,
) -> Result<Response, AppError> {
    let Some(Pending {
        step: Step::SignedIn { user_id },
        handoff: Some(h),
        ..
    }) = st
        .passkeys
        .take(&dto.state, |s| matches!(s, Step::SignedIn { .. }))
    else {
        return Err(expired());
    };
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(dto.verifier.as_bytes()));
    if !is_verifier(&dto.verifier)
        || h.code != dto.code
        || h.challenge.as_deref() != Some(challenge.as_str())
    {
        return Err(invalid());
    }
    enabled(&st).await?;
    let ip = peer_ip(&st, &peer, &headers).await;
    st.login_throttle.forget(ip, THROTTLE_KEY);
    sign_in(&st, &headers, user_id, SessionKind::Passkey).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ExchangeDto {
    state: String,
    code: String,
    verifier: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PasskeyOut {
    id: i32,
    name: String,
    #[serde(with = "iso_ms")]
    created_at: DateTime<Utc>,
    #[serde(with = "iso_ms::opt")]
    last_used_at: Option<DateTime<Utc>>,
}

fn clean_name(name: &str) -> Result<String, AppError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME {
        return Err(AppError::bad_request(vec![format!(
            "name must be 1 to {MAX_NAME} characters"
        )]));
    }
    Ok(name.to_owned())
}

async fn insert(
    st: &AppState,
    user_id: i32,
    handle: Uuid,
    key: &Passkey,
    name: &str,
) -> Result<PasskeyOut, AppError> {
    let credential = serde_json::to_value(key).map_err(internal)?;
    let id: &[u8] = key.cred_id().as_ref();
    sqlx::query_as!(
        PasskeyOut,
        r#"INSERT INTO passkeys ("userId", "credentialId", "userHandle", credential, name)
           VALUES ($1, $2, $3, $4, $5) ON CONFLICT ("credentialId") DO NOTHING
           RETURNING id, name, "createdAt" AS created_at, "lastUsedAt" AS last_used_at"#,
        user_id,
        id,
        handle.as_bytes(),
        credential,
        name
    )
    .fetch_optional(&st.db)
    .await?
    .ok_or_else(|| {
        AppError::conflict("Passkey already registered")
            .keyed("passkey.already_registered", json!({}))
    })
}

#[utoipa::path(get, path = "/api/auth/passkeys", responses((status = 200)))]
pub(crate) async fn list(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
) -> Result<Json<Vec<PasskeyOut>>, AppError> {
    let rows = sqlx::query_as!(
        PasskeyOut,
        r#"SELECT id, name, "createdAt" AS created_at, "lastUsedAt" AS last_used_at
           FROM passkeys WHERE "userId" = $1 ORDER BY id"#,
        a.user.id
    )
    .fetch_all(&st.db)
    .await?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RenameDto {
    name: String,
}

#[utoipa::path(patch, path = "/api/auth/passkeys/{id}", responses((status = 200)))]
pub(crate) async fn rename(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    PathParams(id): PathParams<i32>,
    ValidJson(dto): ValidJson<RenameDto>,
) -> Result<Json<PasskeyOut>, AppError> {
    let name = clean_name(&dto.name)?;
    sqlx::query_as!(
        PasskeyOut,
        r#"UPDATE passkeys SET name = $3 WHERE id = $1 AND "userId" = $2
           RETURNING id, name, "createdAt" AS created_at, "lastUsedAt" AS last_used_at"#,
        id,
        a.user.id,
        name
    )
    .fetch_optional(&st.db)
    .await?
    .map(Json)
    .ok_or_else(|| AppError::bare(StatusCode::NOT_FOUND))
}

#[utoipa::path(delete, path = "/api/auth/passkeys/{id}", responses((status = 204)))]
pub(crate) async fn remove(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    PathParams(id): PathParams<i32>,
) -> Result<StatusCode, AppError> {
    let n = sqlx::query!(
        r#"DELETE FROM passkeys WHERE id = $1 AND "userId" = $2"#,
        id,
        a.user.id
    )
    .execute(&st.db)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(AppError::bare(StatusCode::NOT_FOUND));
    }
    Ok(StatusCode::NO_CONTENT)
}

/// The target of an admin route: an admin's passkeys stay out of a manager's reach.
async fn managed_user(st: &AppState, a: &Authed, user: i32) -> Result<(), AppError> {
    a.require(Action::Manage, Subject::User)?;
    let is_admin =
        sqlx::query_scalar!(r#"SELECT "isAdmin" AS "a!" FROM users WHERE id = $1"#, user)
            .fetch_optional(&st.db)
            .await?
            .ok_or_else(|| crate::users::not_found(user))?;
    if is_admin && !a.user.is_admin {
        return Err(AppError::bare(StatusCode::FORBIDDEN));
    }
    Ok(())
}

#[utoipa::path(get, path = "/api/users/{id}/passkeys", responses((status = 200)))]
pub(crate) async fn admin_list(
    State(st): State<AppState>,
    a: Authed,
    PathParams(user): PathParams<i32>,
) -> Result<Json<Vec<PasskeyOut>>, AppError> {
    managed_user(&st, &a, user).await?;
    let rows = sqlx::query_as!(
        PasskeyOut,
        r#"SELECT id, name, "createdAt" AS created_at, "lastUsedAt" AS last_used_at
           FROM passkeys WHERE "userId" = $1 ORDER BY id"#,
        user
    )
    .fetch_all(&st.db)
    .await?;
    Ok(Json(rows))
}

#[utoipa::path(delete, path = "/api/users/{id}/passkeys/{passkey_id}", responses((status = 204)))]
pub(crate) async fn admin_remove(
    State(st): State<AppState>,
    a: Authed,
    PathParams((user, id)): PathParams<(i32, i32)>,
) -> Result<StatusCode, AppError> {
    managed_user(&st, &a, user).await?;
    let n = sqlx::query!(
        r#"DELETE FROM passkeys WHERE id = $1 AND "userId" = $2"#,
        id,
        user
    )
    .execute(&st.db)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(AppError::bare(StatusCode::NOT_FOUND));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::relying_party;

    #[test]
    fn only_a_domain_over_https_or_localhost_hosts_passkeys() {
        assert!(relying_party("https://fliks.example.com").is_some());
        assert!(relying_party("https://fliks.example.com:8443/base").is_some());
        assert!(relying_party("http://localhost:4200").is_some());
        assert!(relying_party("http://fliks.example.com").is_none());
        assert!(relying_party("https://192.168.1.10").is_none());
        assert!(relying_party("https://[::1]").is_none());
        assert!(relying_party("not a url").is_none());
    }
}
