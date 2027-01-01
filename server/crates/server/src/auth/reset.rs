//! "Forgot password?" (`docs/spec/auth.md`, section R): a single-use link mailed to the account's address.
use super::{
    db::hash,
    oidc::{
        password_login_admins_only,
        routes::{peer_ip, random},
    },
};
use crate::{
    email,
    http::{AppError, validate::ValidJson},
    push::Msg,
    state::AppState,
};
use axum::{
    Router,
    extract::{ConnectInfo, Extension, State},
    http::{HeaderMap, StatusCode},
    routing::post,
};
use serde::Deserialize;
use serde_json::{Map, json};
use sqlx::{PgConnection, PgPool};
use std::net::{IpAddr, SocketAddr};

const MINUTES: i32 = 30;
/// Per client network and 15 minutes, for the request and for the new password.
const PER_NETWORK: u32 = 10;
/// Mails per account and 15 minutes.
const PER_ACCOUNT: u32 = 3;
/// `users.email` is not unique.
const MAX_ACCOUNTS: i64 = 5;
const MAX_LOGIN: usize = 255;
const MIN_PASSWORD: usize = 8;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/auth/password-reset", post(request))
        .route("/api/auth/password-reset/confirm", post(confirm))
}

/// A link needs a way to be mailed and the public address it opens.
pub(crate) async fn available(st: &AppState) -> sqlx::Result<bool> {
    Ok(crate::settings::public_url(&st.db).await?.is_some() && email::enabled(&st.db).await?)
}

type Peer = Option<Extension<ConnectInfo<SocketAddr>>>;

fn throttled(st: &AppState, ip: Option<IpAddr>, key: &str) -> Result<(), AppError> {
    if st.reset_throttle.attempt_with(ip, key, PER_NETWORK) {
        return Ok(());
    }
    Err(AppError::with_message(
        StatusCode::TOO_MANY_REQUESTS,
        "Too many attempts, try again later",
    )
    .keyed("login.too_many_attempts", json!({})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RequestDto {
    login: String,
    #[serde(default)]
    locale: String,
}

/// Always 202, and the lookup runs after the answer: neither says whether the account exists.
#[utoipa::path(post, path = "/api/auth/password-reset", responses((status = 202)))]
pub(crate) async fn request(
    State(st): State<AppState>,
    peer: Peer,
    headers: HeaderMap,
    ValidJson(dto): ValidJson<RequestDto>,
) -> Result<StatusCode, AppError> {
    let login = dto.login.trim().to_owned();
    if login.is_empty() || login.chars().count() > MAX_LOGIN {
        return Err(AppError::bad_request(vec![
            "login must be 1 to 255 characters",
        ]));
    }
    throttled(&st, peer_ip(&st, &peer, &headers).await, "request")?;
    if !available(&st).await? {
        return Err(AppError::conflict("Password reset is not available"));
    }
    tokio::spawn(async move {
        if let Err(e) = mail_links(&st, &login, &dto.locale).await {
            tracing::warn!(error = %e, "password reset request failed");
        }
    });
    Ok(StatusCode::ACCEPTED)
}

#[derive(sqlx::FromRow)]
struct Account {
    id: i32,
    username: String,
    email: String,
}

/// An account without a password is left out: a link must not add one beside SSO or a passkey.
async fn mail_links(st: &AppState, login: &str, locale: &str) -> sqlx::Result<()> {
    let Some(public) = crate::settings::public_url(&st.db).await? else {
        return Ok(());
    };
    let accounts: Vec<Account> = sqlx::query_as(
        r#"SELECT id, username, email FROM users
           WHERE enabled AND "passwordHash" IS NOT NULL AND email <> ''
             AND (lower(username) = lower($1) OR lower(email) = lower($1))
             AND ("isAdmin" OR NOT $2)
           ORDER BY id LIMIT $3"#,
    )
    .bind(login)
    .bind(password_login_admins_only(&st.db).await?)
    .bind(MAX_ACCOUNTS)
    .fetch_all(&st.db)
    .await?;
    let server = crate::settings::text(&st.db, crate::settings::branding::NAME_KEY)
        .await?
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| "Fliks".into());
    st.push.texts.warm().await;
    for a in accounts {
        if !st
            .reset_throttle
            .attempt_key(&a.id.to_string(), PER_ACCOUNT)
        {
            continue;
        }
        let token = random();
        // Nothing is written once the address moved: the link would go to the old one.
        let written = sqlx::query(
            r#"INSERT INTO password_resets ("userId", "tokenHash", "expiresAt")
               SELECT id, $2, now() + make_interval(mins => $3) FROM users
               WHERE id = $1 AND email = $4 AND enabled AND "passwordHash" IS NOT NULL FOR SHARE
               ON CONFLICT ("userId") DO UPDATE SET "tokenHash" = EXCLUDED."tokenHash",
                 "expiresAt" = EXCLUDED."expiresAt", "createdAt" = now()"#,
        )
        .bind(a.id)
        .bind(hash(&token))
        .bind(MINUTES)
        .bind(&a.email)
        .execute(&st.db)
        .await?;
        if written.rows_affected() == 0 {
            continue;
        }
        let params = Map::from_iter([
            ("server".to_owned(), json!(server)),
            ("username".to_owned(), json!(a.username)),
            ("minutes".to_owned(), json!(MINUTES)),
            // In the fragment, so the token never reaches a proxy log.
            (
                "link".to_owned(),
                json!(format!("{public}/reset-password#token={token}")),
            ),
        ]);
        let text = |path: &str| st.push.texts.render(&Msg::mail(path, &params), locale);
        let (subject, body) = (text("password_reset.subject"), text("password_reset.body"));
        match email::send_text(&st.db, &a.email, &subject, body).await {
            Ok(()) => tracing::info!(user = a.id, "password reset link mailed"),
            Err(e) => {
                st.reset_throttle.refund_key(&a.id.to_string());
                tracing::warn!(
                    user = a.id,
                    code = e.code,
                    "password reset mail: {}",
                    e.detail
                );
            }
        }
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ConfirmDto {
    token: String,
    password: String,
}

fn expired() -> AppError {
    AppError::bad_request("This link has expired").keyed("password_reset.expired", json!({}))
}

#[utoipa::path(post, path = "/api/auth/password-reset/confirm", responses((status = 204)))]
pub(crate) async fn confirm(
    State(st): State<AppState>,
    peer: Peer,
    headers: HeaderMap,
    ValidJson(dto): ValidJson<ConfirmDto>,
) -> Result<StatusCode, AppError> {
    if dto.password.chars().count() < MIN_PASSWORD {
        return Err(AppError::bad_request(vec![
            "password must be longer than or equal to 8 characters",
        ]));
    }
    let ip = peer_ip(&st, &peer, &headers).await;
    throttled(&st, ip, "confirm")?;
    let mut tx = st.db.begin().await?;
    let token = hash(&dto.token);
    // The user first, like an account edit; not FOR UPDATE, which a session refresh would deadlock with.
    sqlx::query(
        r#"SELECT 1 FROM users u JOIN password_resets r ON r."userId" = u.id
           WHERE r."tokenHash" = $1 FOR NO KEY UPDATE OF u"#,
    )
    .bind(&token)
    .execute(&mut *tx)
    .await?;
    // The delete is the single use: a second confirm waits above, then finds no row.
    let user: i32 = sqlx::query_scalar(
        r#"DELETE FROM password_resets WHERE "tokenHash" = $1 AND "expiresAt" > now()
           RETURNING "userId""#,
    )
    .bind(&token)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(expired)?;
    let password = super::hash_password(dto.password).await?;
    let username: String = sqlx::query_scalar(
        r#"UPDATE users SET "passwordHash" = $2, "requirePasswordChange" = false
           WHERE id = $1 AND enabled AND "passwordHash" IS NOT NULL RETURNING username"#,
    )
    .bind(user)
    .bind(password)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(expired)?;
    crate::users::revoke_other_sessions(&mut *tx, user, None).await?;
    tx.commit().await?;
    crate::users::signed_out(&st, user, true);
    // The failed guesses that led here would otherwise refuse the new password.
    st.login_throttle.clear(ip, &username);
    tracing::info!(user, "password reset by link");
    Ok(StatusCode::NO_CONTENT)
}

/// Drops the live link of a user whose password or e-mail changed another way.
pub(crate) async fn forget(c: &mut PgConnection, user: i32) -> sqlx::Result<()> {
    sqlx::query(r#"DELETE FROM password_resets WHERE "userId" = $1"#)
        .bind(user)
        .execute(c)
        .await
        .map(drop)
}

pub(super) async fn cleanup(db: &PgPool) -> sqlx::Result<()> {
    sqlx::query(r#"DELETE FROM password_resets WHERE "expiresAt" < now()"#)
        .execute(db)
        .await
        .map(drop)
}
