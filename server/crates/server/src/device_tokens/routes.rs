use super::{Kind, issue, open, seal};
use crate::{
    http::{
        AppError,
        auth::{Authed, SessionAuthed},
        json::iso_ms,
        validate::{PathParams, ValidJson},
    },
    roles,
    state::AppState,
};
use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    routing::{delete, get, post},
};
use chrono::{DateTime, Utc};
use fliks_domain::acl::{Action, Permissions, Subject};
use serde::{Deserialize, Deserializer, Serialize};
use sqlx::types::Json as Jsonb;

const MAX_PER_USER: i64 = 20;
const MAX_NAME: usize = 80;
const UNKNOWN: &str = "device_tokens.error_unknown";
const BAD_SCOPE: &str = "device_tokens.error_scope";

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/device-tokens", get(list).post(create))
        .route("/api/device-tokens/{id}", delete(remove).patch(patch))
        .route("/api/device-tokens/{id}/renew", post(renew))
        .route("/api/admin/api-keys", get(admin_list))
        .route("/api/admin/api-keys/{id}", delete(admin_remove))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceToken {
    id: i32,
    name: String,
    kind: String,
    #[serde(with = "iso_ms")]
    created_at: DateTime<Utc>,
    #[serde(with = "iso_ms::opt")]
    last_used_at: Option<DateTime<Utc>>,
    scopes: Option<Jsonb<Vec<String>>>,
    #[serde(with = "iso_ms::opt")]
    expires_at: Option<DateTime<Utc>>,
}

/// The plaintext token, shown once.
#[derive(Serialize)]
pub struct Issued {
    #[serde(flatten)]
    row: DeviceToken,
    pub token: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CreateDto {
    name: String,
    kind: String,
    scopes: Option<Vec<String>>,
    expires_at: Option<DateTime<Utc>>,
}

/// `Some(None)` is an explicit `null`, `None` an absent key.
fn nullable<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PatchDto {
    name: Option<String>,
    scopes: Option<Vec<String>>,
    #[serde(default, deserialize_with = "nullable")]
    expires_at: Option<Option<DateTime<Utc>>>,
}

fn name_errors(name: &str, errs: &mut Vec<String>) {
    if name.is_empty() {
        errs.push("name should not be empty".to_owned());
    } else if name.encode_utf16().count() > MAX_NAME {
        errs.push(format!(
            "name must be shorter than or equal to {MAX_NAME} characters"
        ));
    }
}

fn expiry_error(at: Option<DateTime<Utc>>, errs: &mut Vec<String>) {
    if at.is_some_and(|t| t <= Utc::now()) {
        errs.push("expiresAt must be in the future".to_owned());
    }
}

/// The scopes deduplicated, 400 `device_tokens.error_scope` unless each is a known permission the caller holds.
async fn checked_scopes(
    st: &AppState,
    a: &Authed,
    scopes: &[String],
) -> Result<Vec<String>, AppError> {
    let mut known = roles::grantable(st).await?;
    known.push("manage:all".to_owned());
    let held = Permissions::key_scopes(scopes, &a.perms);
    if scopes
        .iter()
        .any(|s| !known.contains(s) || !held.contains(s))
    {
        return Err(AppError::bad_request(BAD_SCOPE));
    }
    Ok(held)
}

#[utoipa::path(get, path = "/api/device-tokens", responses((status = 200)))]
pub async fn list(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
) -> Result<Json<Vec<DeviceToken>>, AppError> {
    let rows = sqlx::query_as!(
        DeviceToken,
        r#"SELECT id, name, kind::text AS "kind!", "createdAt" AS created_at, "lastUsedAt" AS last_used_at,
           scopes AS "scopes: Jsonb<Vec<String>>", "expiresAt" AS expires_at
           FROM device_tokens WHERE "userId" = $1 ORDER BY id"#,
        a.user.id
    )
    .fetch_all(&st.db)
    .await?;
    Ok(Json(rows))
}

#[utoipa::path(post, path = "/api/device-tokens", responses((status = 201)))]
pub async fn create(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    ValidJson(dto): ValidJson<CreateDto>,
) -> Result<(StatusCode, Json<Issued>), AppError> {
    let name = dto.name.trim();
    let mut errs = vec![];
    name_errors(name, &mut errs);
    let kind = Kind::parse(&dto.kind);
    if kind.is_none() {
        let all: Vec<_> = Kind::ALL.iter().map(|k| k.as_str()).collect();
        errs.push(format!(
            "kind must be one of the following values: {}",
            all.join(", ")
        ));
    }
    let is_api = kind == Some(Kind::Api);
    if is_api && dto.scopes.is_none() {
        errs.push("scopes should not be empty".to_owned());
    }
    if kind.is_some() && !is_api && (dto.scopes.is_some() || dto.expires_at.is_some()) {
        errs.push("scopes and expiresAt are only for the api kind".to_owned());
    }
    expiry_error(dto.expires_at, &mut errs);
    let Some(kind) = kind.filter(|_| errs.is_empty()) else {
        return Err(AppError::bad_request(errs));
    };
    let scopes = match &dto.scopes {
        Some(s) => Some(serde_json::json!(checked_scopes(&st, &a, s).await?)),
        None => None,
    };
    let issued = issue_row(&st, a.user.id, name, kind, scopes, dto.expires_at).await?;
    Ok((StatusCode::CREATED, Json(issued)))
}

/// Inserts a row of `kind` for `user` under the per-user cap and returns it with its plaintext token.
pub async fn issue_row(
    st: &AppState,
    user: i32,
    name: &str,
    kind: Kind,
    scopes: Option<serde_json::Value>,
    expires_at: Option<DateTime<Utc>>,
) -> Result<Issued, AppError> {
    insert(
        st,
        user,
        name,
        kind,
        scopes,
        expires_at,
        kind == Kind::Subsonic,
    )
    .await
}

fn sealing_key(st: &AppState, kind: Kind) -> &[u8] {
    if kind == Kind::Abs {
        &st.abs_secret_key
    } else {
        &st.subsonic_key
    }
}

/// The token an Audiobookshelf login hands out: the user's one login-issued `abs` row, created on the first
/// login and read back from its sealed secret afterwards (`abs.md` rule 4).
pub async fn abs_login_token(st: &AppState, user: i32, name: &str) -> Result<String, AppError> {
    let mut tx = st.db.begin().await?;
    lock_user(&mut tx, user).await?;
    let held: Option<(i32, Vec<u8>)> = sqlx::query_as(
        r#"SELECT id, "secret" FROM device_tokens
           WHERE "userId" = $1 AND "kind"::text = 'abs' AND "secret" IS NOT NULL ORDER BY id LIMIT 1"#,
    )
    .bind(user)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((id, blob)) = held else {
        let issued = insert_in(&mut tx, st, user, name, Kind::Abs, None, None, true).await?;
        tx.commit().await?;
        return Ok(issued.token);
    };
    if let Some(token) = open(&st.abs_secret_key, user, &blob) {
        return Ok(token);
    }
    // A rotated JWT secret leaves the blob unreadable: the row takes a new token in place.
    let (token, stored) = issue(Kind::Abs);
    sqlx::query(
        r#"UPDATE device_tokens SET "hash" = $2, "secret" = $3, "lastUsedAt" = NULL WHERE id = $1"#,
    )
    .bind(id)
    .bind(stored)
    .bind(seal(&st.abs_secret_key, user, &token))
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(token)
}

/// The user row serialises two creations, so the cap and the one-login-row rule hold.
async fn lock_user(tx: &mut sqlx::PgConnection, user: i32) -> Result<(), sqlx::Error> {
    sqlx::query_scalar!(r#"SELECT id FROM users WHERE id = $1 FOR UPDATE"#, user)
        .fetch_one(tx)
        .await
        .map(drop)
}

async fn insert(
    st: &AppState,
    user: i32,
    name: &str,
    kind: Kind,
    scopes: Option<serde_json::Value>,
    expires_at: Option<DateTime<Utc>>,
    sealed: bool,
) -> Result<Issued, AppError> {
    let mut tx = st.db.begin().await?;
    lock_user(&mut tx, user).await?;
    let issued = insert_in(&mut tx, st, user, name, kind, scopes, expires_at, sealed).await?;
    tx.commit().await?;
    Ok(issued)
}

/// Inserts under the caller's lock on the user row.
#[allow(clippy::too_many_arguments)]
async fn insert_in(
    tx: &mut sqlx::PgConnection,
    st: &AppState,
    user: i32,
    name: &str,
    kind: Kind,
    scopes: Option<serde_json::Value>,
    expires_at: Option<DateTime<Utc>>,
    sealed: bool,
) -> Result<Issued, AppError> {
    let (token, stored) = issue(kind);
    let sealed = sealed.then(|| seal(sealing_key(st, kind), user, &token));
    let held = sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM device_tokens WHERE "userId" = $1"#,
        user
    )
    .fetch_one(&mut *tx)
    .await?;
    if held >= MAX_PER_USER {
        return Err(AppError::bad_request("device_tokens.error_too_many"));
    }
    let row = sqlx::query_as!(
        DeviceToken,
        r#"INSERT INTO device_tokens ("userId", name, kind, "hash", "secret", scopes, "expiresAt")
           VALUES ($1, $2, $3::text::device_token_kind, $4, $5, $6, $7)
           RETURNING id, name, kind::text AS "kind!", "createdAt" AS created_at, "lastUsedAt" AS last_used_at,
           scopes AS "scopes: Jsonb<Vec<String>>", "expiresAt" AS expires_at"#,
        user,
        name,
        kind.as_str(),
        stored,
        sealed,
        scopes,
        expires_at
    )
    .fetch_one(&mut *tx)
    .await?;
    Ok(Issued { row, token })
}

#[utoipa::path(patch, path = "/api/device-tokens/{id}", responses((status = 200)))]
pub async fn patch(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    PathParams(id): PathParams<i32>,
    ValidJson(dto): ValidJson<PatchDto>,
) -> Result<Json<DeviceToken>, AppError> {
    let unknown = || AppError::not_found(UNKNOWN);
    let kind = sqlx::query_scalar!(
        r#"SELECT kind::text AS "kind!" FROM device_tokens WHERE id = $1 AND "userId" = $2"#,
        id,
        a.user.id
    )
    .fetch_optional(&st.db)
    .await?
    .and_then(|k| Kind::parse(&k))
    .ok_or_else(unknown)?;
    let name = dto.name.as_deref().map(str::trim);
    let mut errs = vec![];
    if let Some(n) = name {
        name_errors(n, &mut errs);
    }
    if kind != Kind::Api && (dto.scopes.is_some() || dto.expires_at.is_some()) {
        errs.push("scopes and expiresAt are only for the api kind".to_owned());
    }
    expiry_error(dto.expires_at.flatten(), &mut errs);
    if !errs.is_empty() {
        return Err(AppError::bad_request(errs));
    }
    let scopes = match &dto.scopes {
        Some(s) => Some(serde_json::json!(checked_scopes(&st, &a, s).await?)),
        None => None,
    };
    let row = sqlx::query_as!(
        DeviceToken,
        r#"UPDATE device_tokens SET name = COALESCE($3, name), scopes = COALESCE($4, scopes),
             "expiresAt" = CASE WHEN $5 THEN $6 ELSE "expiresAt" END
           WHERE id = $1 AND "userId" = $2
           RETURNING id, name, kind::text AS "kind!", "createdAt" AS created_at, "lastUsedAt" AS last_used_at,
           scopes AS "scopes: Jsonb<Vec<String>>", "expiresAt" AS expires_at"#,
        id,
        a.user.id,
        name,
        scopes,
        dto.expires_at.is_some(),
        dto.expires_at.flatten()
    )
    .fetch_optional(&st.db)
    .await?
    .ok_or_else(unknown)?;
    Ok(Json(row))
}

#[utoipa::path(post, path = "/api/device-tokens/{id}/renew", responses((status = 201)))]
pub async fn renew(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    PathParams(id): PathParams<i32>,
) -> Result<(StatusCode, Json<Issued>), AppError> {
    let unknown = || AppError::not_found(UNKNOWN);
    let (kind, was_sealed): (String, bool) = sqlx::query_as(
        r#"SELECT kind::text, "secret" IS NOT NULL FROM device_tokens WHERE id = $1 AND "userId" = $2"#,
    )
    .bind(id)
    .bind(a.user.id)
    .fetch_optional(&st.db)
    .await?
    .ok_or_else(unknown)?;
    let kind = Kind::parse(&kind).ok_or_else(unknown)?;
    let (token, stored) = issue(kind);
    let sealed = (kind == Kind::Subsonic || was_sealed)
        .then(|| seal(sealing_key(&st, kind), a.user.id, &token));
    let row = sqlx::query_as!(
        DeviceToken,
        r#"UPDATE device_tokens SET "hash" = $3, "secret" = $4, "lastUsedAt" = NULL WHERE id = $1 AND "userId" = $2
           RETURNING id, name, kind::text AS "kind!", "createdAt" AS created_at, "lastUsedAt" AS last_used_at,
           scopes AS "scopes: Jsonb<Vec<String>>", "expiresAt" AS expires_at"#,
        id,
        a.user.id,
        stored,
        sealed
    )
    .fetch_optional(&st.db)
    .await?
    .ok_or_else(unknown)?;
    Ok((StatusCode::CREATED, Json(Issued { row, token })))
}

#[utoipa::path(delete, path = "/api/device-tokens/{id}", responses((status = 204)))]
pub async fn remove(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    PathParams(id): PathParams<i32>,
) -> Result<StatusCode, AppError> {
    let gone = sqlx::query!(
        r#"DELETE FROM device_tokens WHERE id = $1 AND "userId" = $2"#,
        id,
        a.user.id
    )
    .execute(&st.db)
    .await?
    .rows_affected();
    if gone == 0 {
        return Err(AppError::not_found(UNKNOWN));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
struct KeyOwner {
    id: i32,
    username: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminKey {
    id: i32,
    name: String,
    scopes: Jsonb<Vec<String>>,
    #[serde(with = "iso_ms")]
    created_at: DateTime<Utc>,
    #[serde(with = "iso_ms::opt")]
    last_used_at: Option<DateTime<Utc>>,
    #[serde(with = "iso_ms::opt")]
    expires_at: Option<DateTime<Utc>>,
    owner: KeyOwner,
}

#[utoipa::path(get, path = "/api/admin/api-keys", responses((status = 200)))]
pub async fn admin_list(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
) -> Result<Json<Vec<AdminKey>>, AppError> {
    a.require(Action::Manage, Subject::User)?;
    let rows = sqlx::query!(
        r#"SELECT d.id, d.name, d.scopes AS "scopes!: Jsonb<Vec<String>>", d."createdAt" AS created_at,
                  d."lastUsedAt" AS last_used_at, d."expiresAt" AS expires_at, u.id AS owner_id, u.username
           FROM device_tokens d JOIN users u ON u.id = d."userId"
           WHERE d."kind"::text = 'api' ORDER BY d.id"#
    )
    .fetch_all(&st.db)
    .await?;
    Ok(Json(
        rows.into_iter()
            .map(|r| AdminKey {
                id: r.id,
                name: r.name,
                scopes: r.scopes,
                created_at: r.created_at,
                last_used_at: r.last_used_at,
                expires_at: r.expires_at,
                owner: KeyOwner {
                    id: r.owner_id,
                    username: r.username,
                },
            })
            .collect(),
    ))
}

#[utoipa::path(delete, path = "/api/admin/api-keys/{id}", responses((status = 204)))]
pub async fn admin_remove(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    PathParams(id): PathParams<i32>,
) -> Result<StatusCode, AppError> {
    a.require(Action::Manage, Subject::User)?;
    let gone = sqlx::query!(
        r#"DELETE FROM device_tokens WHERE id = $1 AND "kind"::text = 'api'"#,
        id
    )
    .execute(&st.db)
    .await?
    .rows_affected();
    if gone == 0 {
        return Err(AppError::not_found(UNKNOWN));
    }
    Ok(StatusCode::NO_CONTENT)
}
