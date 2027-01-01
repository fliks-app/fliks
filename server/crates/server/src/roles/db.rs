use super::grants::PERMISSIONS;
use crate::access::Limits;
use crate::http::json::iso_ms;
use crate::libraries::order::Stored;
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::{PgConnection, PgPool, types::Json};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Library {
    pub id: i32,
    #[serde(with = "iso_ms")]
    pub created_at: DateTime<Utc>,
    #[serde(with = "iso_ms")]
    pub updated_at: DateTime<Utc>,
    pub name: String,
    pub icon: String,
    pub color: String,
    pub media_types: Json<Vec<String>>,
    pub preferred_provider: Option<String>,
    pub provider_order: crate::libraries::order::Stored,
    pub metadata_language: Option<String>,
    pub metadata_region: Option<String>,
    pub default_quality_profile_id: Option<i32>,
    pub default_language_profile_id: Option<i32>,
    pub path: Option<String>,
    pub label: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Role {
    pub id: i32,
    #[serde(with = "iso_ms")]
    pub created_at: DateTime<Utc>,
    #[serde(with = "iso_ms")]
    pub updated_at: DateTime<Utc>,
    pub name: String,
    pub permissions: Vec<String>,
    pub is_default: bool,
    pub default_libraries: Vec<Library>,
    pub default_library_ids: Vec<i32>,
    pub limits: Limits,
}

impl Role {
    /// Default libraries carry `path` only for callers who can manage libraries.
    pub fn json(self, paths: bool) -> Value {
        let mut v = serde_json::to_value(self).expect("role serialises");
        if !paths {
            for l in v["defaultLibraries"].as_array_mut().into_iter().flatten() {
                l.as_object_mut().map(|o| o.remove("path"));
            }
        }
        v
    }
}

struct RoleRow {
    id: i32,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    name: String,
    permissions: Json<Vec<String>>,
    is_default: bool,
    max_streams: Option<i32>,
    max_transcodes: Option<i32>,
    max_bitrate_kbps: Option<i32>,
    max_height: Option<i32>,
    max_age: Option<i16>,
    downloads_concurrent: Option<i32>,
    downloads_per_period: Option<i32>,
    download_period_days: Option<i32>,
    download_rate_kbps: Option<i32>,
    unrated_visible: bool,
    downloads_allowed: bool,
    share_members: bool,
    share_public: bool,
}

/// Roles (all, or one) with their default libraries, library id ascending (`roles.md` rule 3).
async fn load(pool: &PgPool, id: Option<i32>) -> sqlx::Result<Vec<Role>> {
    let rows = sqlx::query_as!(
        RoleRow,
        r#"SELECT id, "createdAt" AS created_at, "updatedAt" AS updated_at, name,
                  permissions AS "permissions: Json<Vec<String>>", "isDefault" AS is_default,
                  "maxStreams" AS max_streams,
                  "maxTranscodes" AS max_transcodes,
                  "maxBitrateKbps" AS max_bitrate_kbps,
                  "maxHeight" AS max_height,
                  "maxAge" AS max_age,
                  "downloadsConcurrent" AS downloads_concurrent,
                  "downloadsPerPeriod" AS downloads_per_period,
                  "downloadPeriodDays" AS download_period_days,
                  "downloadRateKbps" AS download_rate_kbps,
                  "unratedVisible" AS unrated_visible,
                  "downloadsAllowed" AS downloads_allowed,
                  "shareMembers" AS share_members,
                  "sharePublic" AS share_public
           FROM roles WHERE $1::int4 IS NULL OR id = $1 ORDER BY name ASC"#,
        id
    )
    .fetch_all(pool)
    .await?;
    let ids: Vec<i32> = rows.iter().map(|r| r.id).collect();
    let libs = sqlx::query!(
        r#"SELECT rdl."roleId" AS role_id,
                  l.id, l."createdAt" AS created_at, l."updatedAt" AS updated_at, l.name, l.icon, l.color,
                  l."mediaTypes" AS "media_types: Json<Vec<String>>", NULL::text AS preferred_provider,
                  l."providerOrder" AS "provider_order: Stored",
                  l."metadataLanguage" AS metadata_language, l."metadataRegion" AS metadata_region,
                  l."defaultQualityProfileId" AS default_quality_profile_id,
                  l."defaultLanguageProfileId" AS default_language_profile_id,
                  df.path AS "path?", NULL::text AS label
           FROM role_default_libraries rdl JOIN libraries l ON l.id = rdl."libraryId"
           LEFT JOIN library_default_folders df ON df."libraryId" = l.id
           WHERE rdl."roleId" = ANY($1) ORDER BY l.id"#,
        &ids
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            let default_libraries: Vec<Library> = libs
                .iter()
                .filter(|l| l.role_id == r.id)
                .map(|l| Library {
                    id: l.id,
                    created_at: l.created_at,
                    updated_at: l.updated_at,
                    name: l.name.clone(),
                    icon: l.icon.clone(),
                    color: l.color.clone(),
                    media_types: Json(l.media_types.0.clone()),
                    preferred_provider: l.preferred_provider.clone(),
                    provider_order: l.provider_order.clone(),
                    metadata_language: l.metadata_language.clone(),
                    metadata_region: l.metadata_region.clone(),
                    default_quality_profile_id: l.default_quality_profile_id,
                    default_language_profile_id: l.default_language_profile_id,
                    path: l.path.clone(),
                    label: l.label.clone(),
                })
                .collect();
            Role {
                id: r.id,
                created_at: r.created_at,
                updated_at: r.updated_at,
                name: r.name,
                permissions: r.permissions.0,
                is_default: r.is_default,
                limits: Limits {
                    max_streams: r.max_streams,
                    max_transcodes: r.max_transcodes,
                    max_bitrate_kbps: r.max_bitrate_kbps,
                    max_height: r.max_height,
                    max_age: r.max_age,
                    downloads_concurrent: r.downloads_concurrent,
                    downloads_per_period: r.downloads_per_period,
                    download_period_days: r.download_period_days,
                    download_rate_kbps: r.download_rate_kbps,
                    unrated_visible: Some(r.unrated_visible),
                    downloads_allowed: Some(r.downloads_allowed),
                    share_members: Some(r.share_members),
                    share_public: Some(r.share_public),
                },
                default_library_ids: default_libraries.iter().map(|l| l.id).collect(),
                default_libraries,
            }
        })
        .collect())
}

pub async fn list(pool: &PgPool) -> sqlx::Result<Vec<Role>> {
    load(pool, None).await
}

pub async fn find(pool: &PgPool, id: i32) -> sqlx::Result<Option<Role>> {
    Ok(load(pool, Some(id)).await?.pop())
}

pub async fn name_taken(pool: &PgPool, name: &str) -> sqlx::Result<bool> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS(SELECT 1 FROM roles WHERE name = $1) AS "e!""#,
        name
    )
    .fetch_one(pool)
    .await
}

pub async fn clear_default(c: &mut PgConnection) -> sqlx::Result<()> {
    sqlx::query!(r#"UPDATE roles SET "isDefault" = false, "updatedAt" = now() WHERE "isDefault""#)
        .execute(c)
        .await?;
    Ok(())
}

pub async fn insert(
    c: &mut PgConnection,
    name: &str,
    permissions: &[String],
    is_default: bool,
) -> sqlx::Result<i32> {
    let permissions = Value::from(permissions);
    sqlx::query_scalar!(
        r#"INSERT INTO roles (name, permissions, "isDefault") VALUES ($1, $2, $3) RETURNING id"#,
        name,
        permissions,
        is_default
    )
    .fetch_one(c)
    .await
}

pub async fn update(
    c: &mut PgConnection,
    id: i32,
    name: Option<&str>,
    permissions: Option<&[String]>,
    is_default: Option<bool>,
) -> sqlx::Result<()> {
    let permissions = permissions.map(Value::from);
    sqlx::query!(
        r#"UPDATE roles SET name = COALESCE($2, name), permissions = COALESCE($3, permissions),
               "isDefault" = COALESCE($4, "isDefault"), "updatedAt" = now() WHERE id = $1"#,
        id,
        name,
        permissions,
        is_default
    )
    .execute(c)
    .await?;
    Ok(())
}

/// Replaces the join set; ids with no library are dropped (`roles.md` rules 6-7).
pub async fn set_libraries(c: &mut PgConnection, id: i32, library_ids: &[i32]) -> sqlx::Result<()> {
    sqlx::query!(
        r#"DELETE FROM role_default_libraries WHERE "roleId" = $1"#,
        id
    )
    .execute(&mut *c)
    .await?;
    sqlx::query!(
        r#"INSERT INTO role_default_libraries ("roleId", "libraryId")
           SELECT $1, id FROM libraries WHERE id = ANY($2)"#,
        id,
        library_ids
    )
    .execute(c)
    .await?;
    Ok(())
}

pub async fn user_count(pool: &PgPool, id: i32) -> sqlx::Result<i64> {
    sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM users WHERE "roleId" = $1"#,
        id
    )
    .fetch_one(pool)
    .await
}

pub async fn delete(pool: &PgPool, id: i32) -> sqlx::Result<()> {
    sqlx::query!(
        r#"DELETE FROM role_default_libraries WHERE "roleId" = $1"#,
        id
    )
    .execute(pool)
    .await?;
    sqlx::query!("DELETE FROM roles WHERE id = $1", id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn plugin_manifests(pool: &PgPool) -> sqlx::Result<Vec<(String, Value)>> {
    let rows = sqlx::query!(
        r#"SELECT "pluginId" AS plugin_id, manifest FROM plugin_packages
           WHERE enabled AND status = 'active'"#
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| (r.plugin_id, r.manifest))
        .collect())
}

/// Admin, User, Readonly when `roles` is empty (`roles.md` rule 11); idempotent.
pub async fn seed(pool: &PgPool) -> sqlx::Result<()> {
    let mut tx = pool.begin().await?;
    let empty = sqlx::query_scalar!(r#"SELECT NOT EXISTS(SELECT 1 FROM roles) AS "e!""#)
        .fetch_one(&mut *tx)
        .await?;
    if empty {
        let admin: Vec<_> = PERMISSIONS.iter().map(|p| p.to_string()).collect();
        let user = [
            "media.read",
            "livetv.read",
            "requests.create",
            "parties.create",
            "parties.read_public",
        ]
        .map(String::from);
        let readonly = ["media.read", "livetv.read", "parties.read_public"].map(String::from);
        for (name, perms, default) in [
            ("Admin", &admin[..], false),
            ("User", &user[..], true),
            ("Readonly", &readonly[..], false),
        ] {
            let perms = Value::from(perms);
            sqlx::query!(
                r#"INSERT INTO roles (name, permissions, "isDefault") VALUES ($1, $2, $3)"#,
                name,
                perms,
                default
            )
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await
}
