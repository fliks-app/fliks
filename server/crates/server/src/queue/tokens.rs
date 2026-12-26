//! Remote worker tokens: shown once at creation, stored as a SHA-256, revocable.
use crate::{config::random_hex, device_tokens::hash, http::json::iso_ms};
use chrono::{DateTime, Utc};
use fliks_engine_core::api::{NodeMember, PathAccess, PathMapping};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{PgPool, Row};

const PREFIX: &str = "fkw_";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerToken {
    pub id: i32,
    pub name: String,
    pub enabled: bool,
    /// `shared`: the worker mounts the library; `none`: it reads over HTTP and uploads its output.
    pub path_access: String,
    pub path_mappings: Vec<PathMapping>,
    /// `jobs`, `playback` or `both` (`library-optimize-workers.md` N1).
    pub role: String,
    /// The URL the front dials for a playback node.
    pub playback_url: Option<String>,
    pub max_sessions: Option<i32>,
    pub max_transcodes: Option<i32>,
    pub node_settings: Value,
    #[serde(with = "iso_ms")]
    pub created_at: DateTime<Utc>,
    #[serde(with = "iso_ms::opt")]
    pub last_seen_at: Option<DateTime<Utc>>,
}

/// The id of the live token this secret belongs to.
pub async fn find(pool: &PgPool, token: &str) -> sqlx::Result<Option<i32>> {
    if !token.starts_with(PREFIX) {
        return Ok(None);
    }
    sqlx::query_scalar(
        r#"SELECT id FROM worker_tokens WHERE "tokenHash" = $1 AND enabled AND "revokedAt" IS NULL"#,
    )
    .bind(hash(token))
    .fetch_optional(pool)
    .await
}

/// A new token and its row; the plaintext is not recoverable afterwards.
pub async fn create(pool: &PgPool, name: &str) -> sqlx::Result<(WorkerToken, String)> {
    let token = format!("{PREFIX}{}", random_hex(32));
    let row = sqlx::query(
        r#"INSERT INTO worker_tokens (name, "tokenHash") VALUES ($1, $2)
           RETURNING id, "createdAt""#,
    )
    .bind(name)
    .bind(hash(&token))
    .fetch_one(pool)
    .await?;
    let t = WorkerToken {
        id: row.get("id"),
        name: name.to_owned(),
        enabled: true,
        path_access: "none".into(),
        path_mappings: vec![],
        role: "jobs".into(),
        playback_url: None,
        max_sessions: None,
        max_transcodes: None,
        node_settings: serde_json::json!({}),
        created_at: row.get("createdAt"),
        last_seen_at: None,
    };
    Ok((t, token))
}

pub async fn list(pool: &PgPool) -> sqlx::Result<Vec<WorkerToken>> {
    let rows = sqlx::query(
        r#"SELECT id, name, enabled, "pathAccess", "pathMappings", role, "playbackUrl", "maxSessions",
             "maxTranscodes", "nodeSettings", "createdAt", "lastSeenAt" FROM worker_tokens
           WHERE "revokedAt" IS NULL ORDER BY id"#,
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| WorkerToken {
            id: r.get("id"),
            name: r.get("name"),
            enabled: r.get("enabled"),
            path_access: r.get("pathAccess"),
            path_mappings: serde_json::from_value(r.get("pathMappings")).unwrap_or_default(),
            role: r.get("role"),
            playback_url: r.get("playbackUrl"),
            max_sessions: r.get("maxSessions"),
            max_transcodes: r.get("maxTranscodes"),
            node_settings: r.get("nodeSettings"),
            created_at: r.get("createdAt"),
            last_seen_at: r.get("lastSeenAt"),
        })
        .collect())
}

/// Whether a live token was revoked.
pub async fn revoke(pool: &PgPool, id: i32) -> sqlx::Result<bool> {
    let n = sqlx::query(
        r#"UPDATE worker_tokens SET "revokedAt" = now() WHERE id = $1 AND "revokedAt" IS NULL"#,
    )
    .bind(id)
    .execute(pool)
    .await?
    .rows_affected();
    Ok(n > 0)
}

pub async fn touch(pool: &PgPool, id: i32) -> sqlx::Result<()> {
    sqlx::query(r#"UPDATE worker_tokens SET "lastSeenAt" = now() WHERE id = $1"#)
        .bind(id)
        .execute(pool)
        .await
        .map(drop)
}

/// How a token's worker reaches the library: by path through `mappings`, or not at all.
pub struct Access {
    pub shared: bool,
    pub mappings: Vec<PathMapping>,
    /// The role takes optimization leases (not a `playback` node).
    pub leases: bool,
}

/// `None` once the token is disabled or revoked.
pub async fn access(pool: &PgPool, id: i32) -> sqlx::Result<Option<Access>> {
    let row = sqlx::query(
        r#"SELECT "pathAccess", "pathMappings", role FROM worker_tokens
           WHERE id = $1 AND enabled AND "revokedAt" IS NULL"#,
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| Access {
        shared: r.get::<String, _>("pathAccess") == "shared",
        mappings: serde_json::from_value(r.get("pathMappings")).unwrap_or_default(),
        leases: super::node::leases(&r.get::<String, _>("role")),
    }))
}

/// The role and playback URL of a live token, which a patch is checked against.
pub async fn node_fields(pool: &PgPool, id: i32) -> sqlx::Result<Option<(String, Option<String>)>> {
    sqlx::query_as(
        r#"SELECT role, "playbackUrl" FROM worker_tokens WHERE id = $1 AND "revokedAt" IS NULL"#,
    )
    .bind(id)
    .fetch_optional(pool)
    .await
}

/// The role of the live token this secret belongs to, whatever its `enabled` flag.
pub async fn role(pool: &PgPool, id: i32) -> sqlx::Result<Option<String>> {
    sqlx::query_scalar(r#"SELECT role FROM worker_tokens WHERE id = $1 AND "revokedAt" IS NULL"#)
        .bind(id)
        .fetch_optional(pool)
        .await
}

/// The live `both` tokens: only they hold a registered instance to drop when the front restarts.
pub async fn node_ids(pool: &PgPool) -> sqlx::Result<Vec<i32>> {
    sqlx::query_scalar(
        r#"SELECT id FROM worker_tokens WHERE "revokedAt" IS NULL AND role = 'both'"#,
    )
    .fetch_all(pool)
    .await
}

/// The members of `nodes` the front is pushed: the enabled `playback` and `both` tokens, by id.
pub async fn members(pool: &PgPool, key: &[u8]) -> sqlx::Result<Vec<NodeMember>> {
    let rows = sqlx::query(
        r#"SELECT id, name, "playbackUrl", "pathAccess", "pathMappings", "maxSessions", "maxTranscodes",
             "nodeSettings" FROM worker_tokens
           WHERE enabled AND "revokedAt" IS NULL AND role <> 'jobs' AND "playbackUrl" IS NOT NULL
           ORDER BY id"#,
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            let id: i32 = r.get("id");
            let shared = r.get::<String, _>("pathAccess") == "shared";
            let cap = |c: &str| {
                r.get::<Option<i32>, _>(c)
                    .and_then(|n| u32::try_from(n).ok())
            };
            NodeMember {
                id: format!("t{id}"),
                name: r.get("name"),
                url: r.get("playbackUrl"),
                token: super::node::token(key, id),
                path_access: if shared {
                    PathAccess::Shared
                } else {
                    PathAccess::None
                },
                // Mappings are for a node that reads the library by path (`shared`).
                path_mappings: if shared {
                    serde_json::from_value(r.get("pathMappings")).unwrap_or_default()
                } else {
                    Default::default()
                },
                max_sessions: cap("maxSessions"),
                max_transcodes: cap("maxTranscodes"),
                settings: serde_json::from_value(r.get("nodeSettings")).unwrap_or_default(),
            }
        })
        .collect())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Patch {
    pub name: Option<String>,
    pub enabled: Option<bool>,
    pub path_access: Option<String>,
    pub path_mappings: Option<Vec<PathMapping>>,
    pub role: Option<String>,
    /// `null` clears it.
    #[serde(default, deserialize_with = "crate::http::json::present")]
    pub playback_url: Option<Option<String>>,
    #[serde(default, deserialize_with = "crate::http::json::present")]
    pub max_sessions: Option<Option<i32>>,
    #[serde(default, deserialize_with = "crate::http::json::present")]
    pub max_transcodes: Option<Option<i32>>,
    /// Replaces the whole object.
    pub node_settings: Option<Value>,
}

/// What a patch did beyond the row: the leases taken under the old terms end, the token's instances go.
pub struct Changed {
    /// Disabled, or another access or mapping.
    pub ended: bool,
    /// Another role, playback URL or `enabled` state: the node must say hello again.
    pub node: bool,
}

/// `None` without a live token.
pub async fn update(pool: &PgPool, id: i32, p: &Patch) -> sqlx::Result<Option<Changed>> {
    let url = p.playback_url.as_ref();
    let cap = |c: &Option<Option<i32>>| (c.is_some(), c.flatten());
    let (set_sessions, sessions) = cap(&p.max_sessions);
    let (set_transcodes, transcodes) = cap(&p.max_transcodes);
    let row: Option<(bool, bool)> = sqlx::query_as(
        r#"WITH old AS (SELECT "pathAccess", "pathMappings", enabled, role, "playbackUrl" FROM worker_tokens
             WHERE id = $1 AND "revokedAt" IS NULL)
           UPDATE worker_tokens SET name = COALESCE($2, name), enabled = COALESCE($3, enabled),
             "pathAccess" = COALESCE($4, "pathAccess"), "pathMappings" = COALESCE($5, "pathMappings"),
             role = COALESCE($6, role),
             "playbackUrl" = CASE WHEN $7 THEN $8 ELSE "playbackUrl" END,
             "maxSessions" = CASE WHEN $9 THEN $10 ELSE "maxSessions" END,
             "maxTranscodes" = CASE WHEN $11 THEN $12 ELSE "maxTranscodes" END,
             "nodeSettings" = COALESCE($13, "nodeSettings")
           WHERE id = $1 AND "revokedAt" IS NULL
           RETURNING (NOT enabled OR "pathAccess" IS DISTINCT FROM (SELECT "pathAccess" FROM old)
             OR "pathMappings" IS DISTINCT FROM (SELECT "pathMappings" FROM old)),
             (enabled IS DISTINCT FROM (SELECT enabled FROM old)
             OR role IS DISTINCT FROM (SELECT role FROM old)
             OR "playbackUrl" IS DISTINCT FROM (SELECT "playbackUrl" FROM old))"#,
    )
    .bind(id)
    .bind(&p.name)
    .bind(p.enabled)
    .bind(&p.path_access)
    .bind(p.path_mappings.as_ref().map(|m| serde_json::json!(m)))
    .bind(&p.role)
    .bind(url.is_some())
    .bind(url.and_then(Option::as_deref))
    .bind(set_sessions)
    .bind(sessions)
    .bind(set_transcodes)
    .bind(transcodes)
    .bind(&p.node_settings)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(ended, node)| Changed { ended, node }))
}
