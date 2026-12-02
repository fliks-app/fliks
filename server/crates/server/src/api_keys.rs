//! System API keys of external services (`docs/spec/api-keys.md`): owned by no user, managed by admins.
use crate::{
    device_tokens::{hash, name_errors, shaped},
    http::{
        AppError,
        auth::SessionAuthed,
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
    routing::{get, post},
};
use chrono::{DateTime, Utc};
use fliks_domain::acl::{Action, Subject};
use serde::{Deserialize, Deserializer, Serialize};
use sqlx::{PgPool, types::Json as Jsonb};

pub const PREFIX: &str = "fka_";
const UNKNOWN: &str = "api_keys.error_unknown";
const BAD_SCOPE: &str = "api_keys.error_scope";
const BAD_LIBRARY: &str = "api_keys.error_library";

/// `fka_` + 64 lowercase hex: anything else cannot be a key, so it costs no lookup.
pub fn well_formed(s: &str) -> bool {
    shaped(s, PREFIX)
}

/// A live key: what a request made with it may do and see.
#[derive(Debug, Clone)]
pub struct Grant {
    pub id: i32,
    pub scopes: Vec<String>,
    pub libraries: Vec<i32>,
}

/// The unexpired key `token`; a hit stamps `lastUsedAt` at most once a minute.
pub async fn find(db: &PgPool, token: &str) -> Result<Option<Grant>, sqlx::Error> {
    let Some(r) = sqlx::query!(
        r#"SELECT k.id, k.scopes AS "scopes!: Jsonb<Vec<String>>",
                  ARRAY(SELECT "libraryId" FROM api_key_libraries WHERE "apiKeyId" = k.id) AS "libraries!",
                  (k."lastUsedAt" IS NULL OR k."lastUsedAt" < now() - interval '1 minute') AS "stale!"
           FROM api_keys k WHERE k."hash" = $1 AND (k."expiresAt" IS NULL OR k."expiresAt" > now())"#,
        hash(token)
    )
    .fetch_optional(db)
    .await?
    else {
        return Ok(None);
    };
    if r.stale {
        sqlx::query!(
            r#"UPDATE api_keys SET "lastUsedAt" = now() WHERE id = $1"#,
            r.id
        )
        .execute(db)
        .await?;
    }
    Ok(Some(Grant {
        id: r.id,
        scopes: r.scopes.0,
        libraries: r.libraries,
    }))
}

/// The unexpired key `id`, as `find` reads it but without stamping `lastUsedAt`: a running task's
/// recheck of a key that authenticated its request.
pub async fn grant(db: &PgPool, id: i32) -> Result<Option<Grant>, sqlx::Error> {
    let row: Option<(i32, Jsonb<Vec<String>>, Vec<i32>)> = sqlx::query_as(
        r#"SELECT k.id, k.scopes, ARRAY(SELECT "libraryId" FROM api_key_libraries WHERE "apiKeyId" = k.id)
           FROM api_keys k WHERE k.id = $1 AND (k."expiresAt" IS NULL OR k."expiresAt" > now())"#,
    )
    .bind(id)
    .fetch_optional(db)
    .await?;
    Ok(row.map(|(id, scopes, libraries)| Grant {
        id,
        scopes: scopes.0,
        libraries,
    }))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/admin/api-keys", get(list).post(create))
        .route(
            "/api/admin/api-keys/{id}",
            axum::routing::patch(patch).delete(remove),
        )
        .route("/api/admin/api-keys/{id}/renew", post(renew))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiKey {
    id: i32,
    name: String,
    scopes: Jsonb<Vec<String>>,
    library_ids: Vec<i32>,
    #[serde(with = "iso_ms")]
    created_at: DateTime<Utc>,
    #[serde(with = "iso_ms::opt")]
    last_used_at: Option<DateTime<Utc>>,
    #[serde(with = "iso_ms::opt")]
    expires_at: Option<DateTime<Utc>>,
}

/// The plaintext key, shown once.
#[derive(Serialize)]
pub struct Issued {
    #[serde(flatten)]
    key: ApiKey,
    token: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CreateDto {
    name: String,
    scopes: Vec<String>,
    library_ids: Vec<i32>,
    expires_at: Option<DateTime<Utc>>,
}

/// `Some(None)` is an explicit `null`, `None` an absent key.
pub(crate) fn nullable<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PatchDto {
    name: Option<String>,
    scopes: Option<Vec<String>>,
    library_ids: Option<Vec<i32>>,
    #[serde(default, deserialize_with = "nullable")]
    expires_at: Option<Option<DateTime<Utc>>>,
}

/// Keys grant any scope, `manage:all` included, so only an unlimited admin manages them.
fn admin(a: &crate::http::auth::Authed) -> Result<(), AppError> {
    a.require(Action::Manage, Subject::All)
}

fn errors(
    name: Option<&str>,
    scopes: Option<&[String]>,
    expires: Option<DateTime<Utc>>,
) -> Vec<String> {
    let mut errs = vec![];
    if let Some(n) = name {
        name_errors(n, &mut errs);
    }
    if scopes.is_some_and(<[String]>::is_empty) {
        errs.push("scopes should not be empty".to_owned());
    }
    if expires.is_some_and(|t| t <= Utc::now()) {
        errs.push("expiresAt must be in the future".to_owned());
    }
    errs
}

/// The scopes deduplicated, 400 `api_keys.error_scope` unless each is a role permission or `manage:all`.
async fn checked_scopes(st: &AppState, scopes: &[String]) -> Result<Jsonb<Vec<String>>, AppError> {
    let mut known = roles::grantable(st).await?;
    known.push("manage:all".to_owned());
    let mut out: Vec<String> = vec![];
    for s in scopes {
        if !known.contains(s) {
            return Err(AppError::bad_request(BAD_SCOPE));
        }
        if !out.contains(s) {
            out.push(s.clone());
        }
    }
    Ok(Jsonb(out))
}

/// The library ids deduplicated, 400 `api_keys.error_library` when one does not exist. The rows stay
/// locked until `tx` ends, so a library cannot vanish before `set_libraries` inserts.
async fn checked_libraries(tx: &mut sqlx::PgConnection, ids: &[i32]) -> Result<Vec<i32>, AppError> {
    let mut out = ids.to_vec();
    out.sort_unstable();
    out.dedup();
    let found = sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM (SELECT id FROM libraries WHERE id = ANY($1) FOR KEY SHARE) l"#,
        &out
    )
    .fetch_one(&mut *tx)
    .await?;
    if usize::try_from(found).ok() != Some(out.len()) {
        return Err(AppError::bad_request(BAD_LIBRARY));
    }
    Ok(out)
}

async fn load(db: &PgPool, id: Option<i32>) -> Result<Vec<ApiKey>, sqlx::Error> {
    sqlx::query_as!(
        ApiKey,
        r#"SELECT k.id, k.name, k.scopes AS "scopes!: Jsonb<Vec<String>>",
                  ARRAY(SELECT "libraryId" FROM api_key_libraries WHERE "apiKeyId" = k.id ORDER BY "libraryId")
                    AS "library_ids!",
                  k."createdAt" AS created_at, k."lastUsedAt" AS last_used_at, k."expiresAt" AS expires_at
           FROM api_keys k WHERE $1::int IS NULL OR k.id = $1 ORDER BY k.id"#,
        id
    )
    .fetch_all(db)
    .await
}

async fn one(db: &PgPool, id: i32) -> Result<ApiKey, AppError> {
    load(db, Some(id))
        .await?
        .pop()
        .ok_or_else(|| AppError::not_found(UNKNOWN))
}

async fn set_libraries(
    tx: &mut sqlx::PgConnection,
    id: i32,
    libraries: &[i32],
) -> Result<(), sqlx::Error> {
    sqlx::query!(r#"DELETE FROM api_key_libraries WHERE "apiKeyId" = $1"#, id)
        .execute(&mut *tx)
        .await?;
    sqlx::query!(
        r#"INSERT INTO api_key_libraries ("apiKeyId", "libraryId") SELECT $1, unnest($2::int[])"#,
        id,
        libraries
    )
    .execute(&mut *tx)
    .await?;
    Ok(())
}

fn issue() -> (String, String) {
    let token = format!("{PREFIX}{}", crate::config::random_hex(32));
    let stored = hash(&token);
    (token, stored)
}

#[utoipa::path(get, path = "/api/admin/api-keys", responses((status = 200)))]
pub async fn list(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
) -> Result<Json<Vec<ApiKey>>, AppError> {
    admin(&a)?;
    Ok(Json(load(&st.db, None).await?))
}

#[utoipa::path(post, path = "/api/admin/api-keys", responses((status = 201)))]
pub async fn create(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    ValidJson(dto): ValidJson<CreateDto>,
) -> Result<(StatusCode, Json<Issued>), AppError> {
    admin(&a)?;
    let name = dto.name.trim();
    let errs = errors(Some(name), Some(&dto.scopes), dto.expires_at);
    if !errs.is_empty() {
        return Err(AppError::bad_request(errs));
    }
    let scopes = checked_scopes(&st, &dto.scopes).await?;
    let (token, stored) = issue();
    let mut tx = st.db.begin().await?;
    let libraries = checked_libraries(&mut tx, &dto.library_ids).await?;
    let id = sqlx::query_scalar!(
        r#"INSERT INTO api_keys (name, "hash", scopes, "expiresAt") VALUES ($1, $2, $3, $4) RETURNING id"#,
        name,
        stored,
        scopes as _,
        dto.expires_at
    )
    .fetch_one(&mut *tx)
    .await?;
    set_libraries(&mut tx, id, &libraries).await?;
    tx.commit().await?;
    let key = one(&st.db, id).await?;
    Ok((StatusCode::CREATED, Json(Issued { key, token })))
}

#[utoipa::path(patch, path = "/api/admin/api-keys/{id}", responses((status = 200)))]
pub async fn patch(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    PathParams(id): PathParams<i32>,
    ValidJson(dto): ValidJson<PatchDto>,
) -> Result<Json<ApiKey>, AppError> {
    admin(&a)?;
    let name = dto.name.as_deref().map(str::trim);
    let errs = errors(name, dto.scopes.as_deref(), dto.expires_at.flatten());
    if !errs.is_empty() {
        return Err(AppError::bad_request(errs));
    }
    let scopes = match &dto.scopes {
        Some(s) => Some(checked_scopes(&st, s).await?),
        None => None,
    };
    let mut tx = st.db.begin().await?;
    let libraries = match &dto.library_ids {
        Some(l) => Some(checked_libraries(&mut tx, l).await?),
        None => None,
    };
    let found = sqlx::query!(
        r#"UPDATE api_keys SET name = COALESCE($2, name), scopes = COALESCE($3, scopes),
             "expiresAt" = CASE WHEN $4 THEN $5 ELSE "expiresAt" END
           WHERE id = $1"#,
        id,
        name,
        scopes as _,
        dto.expires_at.is_some(),
        dto.expires_at.flatten()
    )
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if found == 0 {
        return Err(AppError::not_found(UNKNOWN));
    }
    if let Some(l) = &libraries {
        set_libraries(&mut tx, id, l).await?;
    }
    tx.commit().await?;
    Ok(Json(one(&st.db, id).await?))
}

#[utoipa::path(post, path = "/api/admin/api-keys/{id}/renew", responses((status = 201)))]
pub async fn renew(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    PathParams(id): PathParams<i32>,
) -> Result<(StatusCode, Json<Issued>), AppError> {
    admin(&a)?;
    let (token, stored) = issue();
    let found = sqlx::query!(
        r#"UPDATE api_keys SET "hash" = $2, "lastUsedAt" = NULL WHERE id = $1"#,
        id,
        stored
    )
    .execute(&st.db)
    .await?
    .rows_affected();
    if found == 0 {
        return Err(AppError::not_found(UNKNOWN));
    }
    let key = one(&st.db, id).await?;
    Ok((StatusCode::CREATED, Json(Issued { key, token })))
}

#[utoipa::path(delete, path = "/api/admin/api-keys/{id}", responses((status = 204)))]
pub async fn remove(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    PathParams(id): PathParams<i32>,
) -> Result<StatusCode, AppError> {
    admin(&a)?;
    let gone = sqlx::query!(r#"DELETE FROM api_keys WHERE id = $1"#, id)
        .execute(&st.db)
        .await?
        .rows_affected();
    if gone == 0 {
        return Err(AppError::not_found(UNKNOWN));
    }
    Ok(StatusCode::NO_CONTENT)
}
