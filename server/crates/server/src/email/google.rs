//! The connected Gmail account (`docs/spec/email-devices.md` rules 16-22): the pop-up sign-in, its
//! token and the sending through the Gmail API.
use super::{
    config::{Failure, Sent, budget},
    message::clean,
};
use crate::{
    auth::oidc::routes::random,
    device_tokens::{open, seal},
    http::{AppError, auth::SessionAuthed, validate::ValidJson},
    outbound,
    settings::{self, branding::NAME_KEY},
    state::AppState,
    sync::MutexExt,
};
use axum::{Json, extract::State, http::StatusCode};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use fliks_domain::acl::{Action, Subject};
use lettre::{Address, message::Mailbox};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

const ADDRESS: &str = "mail_account_address";
/// The refresh token, sealed. Absent beside an address: Google refused it, the admin signs in again.
pub const ACCOUNT_TOKEN: &str = "mail_account_token";
pub const ACCOUNT_KEYS: [&str; 2] = [ADDRESS, ACCOUNT_TOKEN];

/// The page that hands the code to the admin's own page; registered at Google, so it is fixed.
const REDIRECT: &str = "https://fliks.media/oauth/google";
const AUTHORIZE: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const SEND_SCOPE: &str = "https://www.googleapis.com/auth/gmail.send";
/// Gmail takes 25 MB once encoded.
pub const MAX_BYTES: u64 = 18 * 1024 * 1024;
const SIGN_IN_TTL: Duration = Duration::from_secs(600);
const TIMEOUT: Duration = Duration::from_secs(30);
const ERROR_MAX: usize = 300;

/// The Google app of this build, set at compile time; a build without it offers no Google sign-in.
const APP: (Option<&str>, Option<&str>) = (
    option_env!("FLIKS_GOOGLE_CLIENT_ID"),
    option_env!("FLIKS_GOOGLE_CLIENT_SECRET"),
);

struct App {
    id: String,
    secret: String,
}

struct Urls {
    token: String,
    send: String,
    revoke: String,
}

struct Access {
    /// The stored token this one came from, so another account never reuses it.
    sealed: String,
    token: String,
    expires: Instant,
}

struct Pending {
    user: i32,
    verifier: String,
    expires: Instant,
}

pub struct Google {
    app: Option<App>,
    urls: Urls,
    key: [u8; 32],
    /// Held over every refresh and every change of the account, so none overwrites another.
    access: tokio::sync::Mutex<Option<Access>>,
    /// Sign-ins under way, by `state`.
    pending: Mutex<HashMap<String, Pending>>,
}

/// `None` beside the address when it must be connected again.
struct Account {
    address: Address,
    token: Option<Token>,
}

struct Token {
    sealed: String,
    refresh: String,
}

#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    expires_in: u64,
    refresh_token: Option<String>,
    id_token: Option<String>,
    #[serde(default)]
    scope: String,
}

enum Refused {
    /// The sign-in itself is no longer valid: only a new one helps.
    Grant(String),
    Other(Failure),
}

impl Refused {
    fn detail(&self) -> &str {
        match self {
            Self::Grant(d) => d,
            Self::Other(f) => &f.detail,
        }
    }
}

fn unreachable(e: reqwest::Error) -> Failure {
    let code = if e.is_timeout() {
        "timeout"
    } else {
        "connection"
    };
    Failure::new(code, outbound::error_text(e))
}

fn must_reconnect() -> Failure {
    Failure::new(
        "not_configured",
        "the Google account must be connected again",
    )
}

fn internal(e: impl ToString) -> Failure {
    Failure::new("internal", e)
}

/// `error` is a word at the token endpoint and an object at the Gmail API.
fn refusal(status: StatusCode, body: &Value) -> String {
    let text = body["error"]["message"]
        .as_str()
        .or(body["error_description"].as_str())
        .or(body["error"].as_str())
        .unwrap_or_default();
    clean(&format!("Google answered {status}: {text}"), ERROR_MAX)
}

/// The claims of an id token read straight from Google over TLS, which needs no signature check.
fn claims<T: DeserializeOwned>(id_token: &str) -> Option<T> {
    let body = URL_SAFE_NO_PAD.decode(id_token.split('.').nth(1)?).ok()?;
    serde_json::from_slice(&body).ok()
}

impl Google {
    pub fn new(jwt_secret: &str) -> Self {
        let app = match APP {
            (Some(id), Some(secret)) if !id.is_empty() && !secret.is_empty() => Some(App {
                id: id.into(),
                secret: secret.into(),
            }),
            _ => None,
        };
        let urls = Urls {
            token: "https://oauth2.googleapis.com/token".into(),
            send: "https://gmail.googleapis.com/upload/gmail/v1/users/me/messages/send?uploadType=media"
                .into(),
            revoke: "https://oauth2.googleapis.com/revoke".into(),
        };
        Self::with(jwt_secret, app, urls)
    }

    /// A Google played by the server at `base`.
    #[cfg(any(test, feature = "test-seams"))]
    pub fn fake(jwt_secret: &str, base: &str) -> Self {
        let app = App {
            id: "app-id".into(),
            secret: "app-secret".into(),
        };
        let urls = Urls {
            token: format!("{base}/token"),
            send: format!("{base}/send"),
            revoke: format!("{base}/revoke"),
        };
        Self::with(jwt_secret, Some(app), urls)
    }

    fn with(jwt_secret: &str, app: Option<App>, urls: Urls) -> Self {
        Self {
            app,
            urls,
            key: Sha256::digest(format!("fliks-mail-account:{jwt_secret}")).into(),
            access: Default::default(),
            pending: Default::default(),
        }
    }

    fn seal(&self, refresh: &str) -> String {
        URL_SAFE_NO_PAD.encode(seal(&self.key, 0, refresh))
    }

    async fn account(&self, st: &AppState) -> sqlx::Result<Option<Account>> {
        let mut rows = settings::texts(&st.db, &ACCOUNT_KEYS).await?;
        let Some(address) = rows.remove(ADDRESS).and_then(|a| a.parse().ok()) else {
            return Ok(None);
        };
        let token = rows
            .remove(ACCOUNT_TOKEN)
            .filter(|_| self.app.is_some())
            .and_then(|sealed| {
                let blob = URL_SAFE_NO_PAD.decode(&sealed).ok()?;
                let refresh = open(&self.key, 0, &blob)?;
                Some(Token { sealed, refresh })
            });
        Ok(Some(Account { address, token }))
    }

    async fn tokens(&self, form: &[(&str, &str)]) -> Result<Tokens, Refused> {
        let other = |f| Refused::Other(f);
        let app = self.app.as_ref().ok_or_else(|| other(must_reconnect()))?;
        let res = outbound::no_redirect_client()
            .post(&self.urls.token)
            .timeout(TIMEOUT)
            .form(
                &[
                    &[("client_id", &*app.id), ("client_secret", &*app.secret)],
                    form,
                ]
                .concat(),
            )
            .send()
            .await
            .map_err(|e| other(unreachable(e)))?;
        let status = res.status();
        if status.is_success() {
            return res.json().await.map_err(|e| other(unreachable(e)));
        }
        let body: Value = res.json().await.unwrap_or_default();
        let detail = refusal(status, &body);
        Err(match body["error"].as_str() {
            // The second: the token belongs to the Google app of another build.
            Some("invalid_grant" | "unauthorized_client") => Refused::Grant(detail),
            _ => other(Failure::new("rejected", detail)),
        })
    }

    /// An access token other than `stale`, refreshed when the one held has expired.
    async fn access(&self, st: &AppState, stale: Option<&str>) -> Result<String, Failure> {
        let mut held = self.access.lock().await;
        let token = self
            .account(st)
            .await
            .map_err(internal)?
            .and_then(|a| a.token)
            .ok_or_else(must_reconnect)?;
        if let Some(a) = held.as_ref().filter(|a| {
            a.sealed == token.sealed && a.expires > Instant::now() && stale != Some(&a.token)
        }) {
            return Ok(a.token.clone());
        }
        let form = [
            ("grant_type", "refresh_token"),
            ("refresh_token", token.refresh.as_str()),
        ];
        let fresh = match self.tokens(&form).await {
            Ok(t) => t,
            Err(Refused::Other(f)) => return Err(f),
            Err(Refused::Grant(detail)) => {
                tracing::warn!("mail account disconnected: {detail}");
                settings::write(st, &[(ACCOUNT_TOKEN.into(), None)], None)
                    .await
                    .map_err(internal)?;
                return Err(must_reconnect());
            }
        };
        let mut sealed = token.sealed;
        if let Some(next) = fresh.refresh_token.filter(|n| *n != token.refresh) {
            sealed = self.seal(&next);
            settings::write(st, &[(ACCOUNT_TOKEN.into(), Some(sealed.clone()))], None)
                .await
                .map_err(internal)?;
        }
        // A minute early, so it never expires on the way.
        let life = Duration::from_secs(fresh.expires_in.saturating_sub(60));
        *held = Some(Access {
            sealed,
            token: fresh.access_token.clone(),
            expires: Instant::now() + life,
        });
        Ok(fresh.access_token)
    }

    pub(super) async fn send(&self, st: &AppState, raw: Vec<u8>) -> Result<Sent, Failure> {
        let limit = budget(raw.len());
        tokio::time::timeout(limit, self.deliver(st, raw.into()))
            .await
            .map_err(|_| Failure::new("timeout", "Google took too long"))?
    }

    async fn deliver(&self, st: &AppState, raw: bytes::Bytes) -> Result<Sent, Failure> {
        let post = |token: &str| {
            outbound::no_redirect_client()
                .post(&self.urls.send)
                .bearer_auth(token)
                .header("content-type", "message/rfc822")
                .body(raw.clone())
                .send()
        };
        let token = self.access(st, None).await?;
        let mut res = post(&token).await.map_err(unreachable)?;
        if res.status() == StatusCode::UNAUTHORIZED {
            let token = self.access(st, Some(&token)).await?;
            res = post(&token).await.map_err(unreachable)?;
        }
        let status = res.status();
        if status.is_success() {
            return Ok(Sent::closed());
        }
        let body = res.json().await.unwrap_or_default();
        Err(Failure::new("rejected", refusal(status, &body)))
    }

    /// Single use, and only for the admin who started it.
    fn take(&self, state: &str, user: i32) -> Option<Pending> {
        let mut m = self.pending.lock_clean();
        m.retain(|_, p| p.expires > Instant::now());
        if m.get(state)?.user != user {
            return None;
        }
        m.remove(state)
    }
}

/// The connected account as a sender: `None` without one, `Some(None)` when it must be connected again.
pub(super) async fn from(st: &AppState) -> sqlx::Result<Option<Option<Mailbox>>> {
    let Some(account) = st.google.account(st).await? else {
        return Ok(None);
    };
    if account.token.is_none() {
        return Ok(Some(None));
    }
    let name = settings::text(&st.db, NAME_KEY).await?.unwrap_or_default();
    let name = Some(clean(&name, 100)).filter(|n| !n.is_empty());
    let name = name.unwrap_or_else(|| "Fliks".into());
    Ok(Some(Some(Mailbox::new(Some(name), account.address))))
}

/// An account is set but can no longer send.
pub async fn disconnected(st: &AppState) -> sqlx::Result<bool> {
    let account = st.google.account(st).await?;
    Ok(account.is_some_and(|a| a.token.is_none()))
}

/// The daily refresh: Google ends a sign-in left unused for 6 months.
pub async fn keep_alive(st: &AppState) {
    if !matches!(from(st).await, Ok(Some(Some(_)))) {
        return;
    }
    *st.google.access.lock().await = None;
    if let Err(e) = st.google.access(st, None).await {
        tracing::warn!("mail account refresh: {}", e.detail);
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountInfo {
    google_available: bool,
    address: Option<String>,
    disconnected: bool,
}

#[utoipa::path(get, path = "/api/email/account", responses((status = 200)))]
pub async fn account(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
) -> Result<Json<AccountInfo>, AppError> {
    a.require(Action::Manage, Subject::All)?;
    let account = st.google.account(&st).await?;
    Ok(Json(AccountInfo {
        google_available: st.google.app.is_some(),
        disconnected: account.as_ref().is_some_and(|a| a.token.is_none()),
        address: account.map(|a| a.address.to_string()),
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectDto {
    origin: String,
}

/// An http(s) origin exactly as a browser writes it: our page sends the code there and nowhere else.
fn is_origin(s: &str) -> bool {
    reqwest::Url::parse(s).is_ok_and(|u| {
        matches!(u.scheme(), "http" | "https") && u.origin().ascii_serialization() == s
    })
}

#[utoipa::path(post, path = "/api/email/account/connect", responses((status = 200)))]
pub async fn connect(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    ValidJson(dto): ValidJson<ConnectDto>,
) -> Result<Json<Value>, AppError> {
    a.require(Action::Manage, Subject::All)?;
    let app = st
        .google
        .app
        .as_ref()
        .ok_or_else(|| AppError::conflict("This build has no Google app"))?;
    if !is_origin(&dto.origin) {
        return Err(AppError::bad_request(vec!["origin must be a web origin"]));
    }
    let state = URL_SAFE_NO_PAD.encode(json!({ "id": random(), "origin": dto.origin }).to_string());
    let verifier = random();
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier));
    let scope = format!("openid email {SEND_SCOPE}");
    let url = reqwest::Url::parse_with_params(
        AUTHORIZE,
        [
            ("response_type", "code"),
            ("client_id", &app.id),
            ("redirect_uri", REDIRECT),
            ("scope", &scope),
            ("state", &state),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            // Google gives a refresh token only for these two.
            ("access_type", "offline"),
            ("prompt", "consent select_account"),
        ],
    )
    .map_err(|e| AppError::internal(e.to_string()))?;
    let mut pending = st.google.pending.lock_clean();
    // A new sign-in replaces the admin's previous one.
    pending.retain(|_, p| p.expires > Instant::now() && p.user != a.user.id);
    pending.insert(
        state.clone(),
        Pending {
            user: a.user.id,
            verifier,
            expires: Instant::now() + SIGN_IN_TTL,
        },
    );
    Ok(Json(json!({ "url": url.as_str(), "state": state })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FinishDto {
    state: String,
    code: String,
}

#[derive(Deserialize)]
struct Identity {
    email: String,
}

fn refused(message: &str, key: &str) -> AppError {
    AppError::bad_request(message).keyed(&format!("settings.email.{key}"), json!({}))
}

#[utoipa::path(post, path = "/api/email/account/finish", responses((status = 200)))]
pub async fn finish(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    ValidJson(dto): ValidJson<FinishDto>,
) -> Result<Json<AccountInfo>, AppError> {
    a.require(Action::Manage, Subject::All)?;
    let failed = || refused("The Google sign-in failed", "google_failed");
    let p = st
        .google
        .take(&dto.state, a.user.id)
        .ok_or_else(|| refused("This sign-in has expired", "google_expired"))?;
    let form = [
        ("grant_type", "authorization_code"),
        ("code", dto.code.trim()),
        ("code_verifier", &p.verifier),
        ("redirect_uri", REDIRECT),
    ];
    let t = st.google.tokens(&form).await.map_err(|e| {
        tracing::warn!("mail account sign-in: {}", e.detail());
        failed()
    })?;
    // Google lets the admin leave the box unticked and still answers a valid token.
    if !t.scope.split(' ').any(|s| s == SEND_SCOPE) {
        return Err(refused("Sending was not allowed", "google_scope"));
    }
    let identity = t.id_token.as_deref().and_then(claims::<Identity>);
    let address = identity.and_then(|i| i.email.parse::<Address>().ok());
    let (Some(address), Some(refresh)) = (address, t.refresh_token) else {
        tracing::warn!("mail account sign-in: no address or refresh token");
        return Err(failed());
    };
    {
        let _held = st.google.access.lock().await;
        let entries = [
            (ADDRESS.to_owned(), Some(address.to_string())),
            (ACCOUNT_TOKEN.to_owned(), Some(st.google.seal(&refresh))),
        ];
        settings::write(&st, &entries, None).await?;
    }
    tracing::info!(user = a.user.id, "mail account connected");
    account(State(st), SessionAuthed(a)).await
}

#[utoipa::path(delete, path = "/api/email/account", responses((status = 204)))]
pub async fn disconnect(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
) -> Result<StatusCode, AppError> {
    a.require(Action::Manage, Subject::All)?;
    let token = {
        let _held = st.google.access.lock().await;
        let account = st.google.account(&st).await?;
        settings::write(&st, &ACCOUNT_KEYS.map(|k| (k.to_owned(), None)), None).await?;
        account.and_then(|a| a.token)
    };
    tracing::info!(user = a.user.id, "mail account disconnected by an admin");
    if let Some(t) = token {
        // Best effort: the token is already gone from here.
        let res = outbound::no_redirect_client()
            .post(&st.google.urls.revoke)
            .timeout(TIMEOUT)
            .form(&[("token", t.refresh)])
            .send()
            .await;
        match res {
            Ok(r) if r.status().is_success() => {}
            Ok(r) => tracing::warn!("mail account revoke: Google answered {}", r.status()),
            Err(e) => tracing::warn!("mail account revoke: {}", outbound::error_text(e)),
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_plain_web_origin_gets_the_code() {
        for ok in [
            "https://fliks.example.com",
            "http://192.168.1.20:3000",
            "http://[::1]:3000",
        ] {
            assert!(is_origin(ok), "{ok}");
        }
        for bad in [
            "https://a.example/",
            "https://a.example:443",
            "https://A.example",
            "https://u@a.example",
            "javascript:alert(1)",
            "null",
            "",
        ] {
            assert!(!is_origin(bad), "{bad}");
        }
    }
}
