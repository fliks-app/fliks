//! Session, refresh-token and pairing queries. Every time rule takes `now`, so tests age rows without sleeping;
//! rotation and the pairing claim run in one transaction over `SELECT ... FOR UPDATE`.
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Duration, Utc};
use fliks_plugin_manifest::archive::sha256_hex;
use sqlx::{PgConnection, PgPool};

/// A rotated token is answered "already rotated" this long, then it counts as theft (`auth.md` rule 34).
const REUSE_GRACE_MS: i64 = 30_000;
/// An `oidc` session is refused a refresh this long after its sign-in, however often it rotated.
pub const OIDC_SESSION_DAYS: i64 = 30;
pub const PAIRING_TTL_SECS: i64 = 600;
/// `accessToken` sentinel between approval and the issuing device's claim.
const APPROVED: &str = "__approved__";
const MAX_PENDING_PER_DEVICE: i64 = 3;
const MAX_PENDING_PER_USER: i64 = 10;
/// Unhinted requests only: the device id is the caller's choice, so the client network and the
/// global ceiling bound a flood.
const MAX_PENDING_PER_NET: i64 = 5;
const MAX_PENDING: i64 = 1000;

pub fn hash(raw: &str) -> String {
    sha256_hex(raw.as_bytes())
}

fn new_raw() -> String {
    let mut buf = [0u8; 48];
    getrandom::fill(&mut buf).expect("os rng");
    URL_SAFE_NO_PAD.encode(buf)
}

/// A freshly issued refresh token: plaintext (shown once), its expiry and the session it belongs to.
pub struct Issued {
    pub raw: String,
    pub expires_at: DateTime<Utc>,
    pub session: i32,
    /// The `refresh_tokens` row, carried by the access token signed with it.
    pub token: i32,
}

/// Where an issued refresh token comes from.
pub enum Origin {
    /// A new sign-in, recorded as a session of this `method`.
    New(&'static str),
    /// A new sign-in at an OpenID Connect provider.
    Oidc(OidcSession),
    /// The rotation of a token (id) of a session (id).
    Rotated { token: i32, session: i32 },
}

/// What a session keeps of its provider login: the logout matches on `subject` and `sid`, the
/// RP-initiated logout sends `id_token`.
pub struct OidcSession {
    pub provider_id: i32,
    pub subject: String,
    pub sid: Option<String>,
    pub id_token: Option<String>,
}

pub async fn issue(
    conn: &mut PgConnection,
    user_id: i32,
    from: Origin,
    user_agent: Option<&str>,
    ttl_days: i64,
    now: DateTime<Utc>,
) -> Result<Issued, sqlx::Error> {
    let raw = new_raw();
    let expires_at = now + Duration::days(ttl_days);
    let ua: Option<String> = user_agent.map(|u| u.chars().take(255).collect());
    let (session, parent) = match from {
        Origin::New(method) => {
            let id = sqlx::query_scalar!(
                r#"INSERT INTO sessions ("userId", method, "userAgent", "createdAt", "lastSeenAt")
                   VALUES ($1, $2, $3, $4, $4) RETURNING id"#,
                user_id,
                method,
                ua,
                now
            )
            .fetch_one(&mut *conn)
            .await?;
            (id, None)
        }
        Origin::Oidc(o) => {
            let id = sqlx::query_scalar!(
                r#"INSERT INTO sessions ("userId", method, "userAgent", "createdAt", "lastSeenAt",
                                         "providerId", subject, sid, "idToken")
                   VALUES ($1, 'oidc', $2, $3, $3, $4, $5, $6, $7) RETURNING id"#,
                user_id,
                ua,
                now,
                o.provider_id,
                o.subject,
                o.sid,
                o.id_token
            )
            .fetch_one(&mut *conn)
            .await?;
            (id, None)
        }
        Origin::Rotated { token, session } => (session, Some(token)),
    };
    let token = sqlx::query_scalar!(
        r#"INSERT INTO refresh_tokens ("sessionId", "parentId", "userId", "tokenHash", "expiresAt", "userAgent")
           VALUES ($1, $2, $3, $4, $5, $6) RETURNING id"#,
        session,
        parent,
        user_id,
        hash(&raw),
        expires_at,
        ua
    )
    .fetch_one(conn)
    .await?;
    Ok(Issued {
        raw,
        expires_at,
        session,
        token,
    })
}

pub enum Refreshed {
    /// Rotated: the new refresh token, for the user to sign an access token for.
    Ok {
        user_id: i32,
        username: String,
        issued: Issued,
    },
    Invalid,
    AlreadyRotated,
    Reuse {
        session: i32,
    },
    Expired,
    Disabled,
}

/// First key of the `lock_session` advisory lock, bound by every statement that takes it.
pub const REFRESH_LOCK: &str = "refresh";

/// The refreshes and revocations of one session take turns: they read and revoke its tokens.
pub async fn lock_session(conn: &mut PgConnection, session_id: i32) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1), $2)")
        .bind(REFRESH_LOCK)
        .bind(session_id)
        .execute(conn)
        .await?;
    Ok(())
}

/// `POST /auth/refresh` (rules 34-35): a token whose successors never arrived is answered again,
/// a replay after one did, or of a cancelled token, revokes the session.
pub async fn refresh(
    db: &PgPool,
    raw: &str,
    user_agent: Option<&str>,
    ttl_days: i64,
    now: DateTime<Utc>,
) -> Result<Refreshed, sqlx::Error> {
    let mut tx = db.begin().await?;
    let session: Option<i32> = sqlx::query_scalar(
        r#"SELECT "sessionId" FROM refresh_tokens WHERE "tokenHash" = $1 ORDER BY id LIMIT 1"#,
    )
    .bind(hash(raw))
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(id) = session {
        lock_session(&mut tx, id).await?;
    }
    let Some(t) = sqlx::query!(
        r#"SELECT t.id, t."parentId" AS parent_id, t."userId" AS user_id, t."sessionId" AS session_id, t."userAgent" AS user_agent,
                  t."revokedAt" AS revoked_at, t."expiresAt" AS expires_at, t."lastUsedAt" AS last_used_at,
                  s."revokedAt" IS NOT NULL AS "session_revoked!", s.method, s."createdAt" AS session_created_at
           FROM refresh_tokens t JOIN sessions s ON s.id = t."sessionId"
           WHERE t."tokenHash" = $1 ORDER BY t.id LIMIT 1 FOR UPDATE OF t"#,
        hash(raw)
    )
    .fetch_optional(&mut *tx)
    .await?
    else {
        tracing::info!(
            presented_user_agent = user_agent,
            "refresh refused: unknown token"
        );
        return Ok(Refreshed::Invalid);
    };
    if t.session_revoked {
        tracing::info!(
            user = t.user_id,
            token = t.id,
            session = t.session_id,
            presented_user_agent = user_agent,
            "refresh refused: session revoked"
        );
        return Ok(Refreshed::Invalid);
    }
    // `Some(in_grace)`: the answer to this token's rotation may be lost, so it is answered again.
    let mut recovery = None;
    if let Some(revoked) = t.revoked_at {
        let since_rotation_ms = (now - revoked).num_milliseconds();
        let in_grace = since_rotation_ms <= REUSE_GRACE_MS;
        // Revoked without ever being received: a later answer replaced it, so someone else holds that one.
        let cancelled = t.last_used_at.is_none();
        // Locked, so an access token cannot mark one received while it is being cancelled.
        let successors = sqlx::query_scalar!(
            r#"SELECT "lastUsedAt" IS NOT NULL AS "used!" FROM refresh_tokens WHERE "parentId" = $1 FOR UPDATE"#,
            t.id
        )
        .fetch_all(&mut *tx)
        .await?;
        if !cancelled && !successors.is_empty() && !successors.contains(&true) {
            tracing::info!(
                user = t.user_id,
                token = t.id,
                session = t.session_id,
                stored_user_agent = t.user_agent.as_deref(),
                presented_user_agent = user_agent,
                since_rotation_ms,
                "refresh token replayed, successor never received: lost response"
            );
            recovery = Some(in_grace);
        } else if in_grace && !cancelled {
            tracing::info!(
                user = t.user_id,
                token = t.id,
                session = t.session_id,
                presented_user_agent = user_agent,
                "refresh refused: rotated within the grace"
            );
            return Ok(Refreshed::AlreadyRotated);
        } else {
            tracing::warn!(
                user = t.user_id,
                token = t.id,
                session = t.session_id,
                stored_user_agent = t.user_agent.as_deref(),
                presented_user_agent = user_agent,
                since_rotation_ms,
                "refresh token reuse: session revoked"
            );
            revoke_session(&mut tx, t.session_id, now).await?;
            tx.commit().await?;
            return Ok(Refreshed::Reuse {
                session: t.session_id,
            });
        }
    }
    if t.expires_at < now {
        tracing::info!(
            user = t.user_id,
            token = t.id,
            presented_user_agent = user_agent,
            "refresh refused: expired"
        );
        return Ok(Refreshed::Expired);
    }
    if t.method.as_deref() == Some("oidc")
        && now - t.session_created_at > Duration::days(OIDC_SESSION_DAYS)
    {
        tracing::info!(
            user = t.user_id,
            session = t.session_id,
            "refresh refused: oidc session past its absolute lifetime"
        );
        return Ok(Refreshed::Expired);
    }
    match recovery {
        // First refresh: its twins from a replay within the grace are cancelled.
        None => {
            sqlx::query!(
                r#"UPDATE refresh_tokens SET "revokedAt" = $1, "lastUsedAt" = $1 WHERE id = $2"#,
                now,
                t.id
            )
            .execute(&mut *tx)
            .await?;
            sqlx::query!(
                r#"UPDATE refresh_tokens SET "revokedAt" = $1, "lastUsedAt" = NULL
                   WHERE "parentId" = $2 AND id <> $3 AND "revokedAt" IS NULL"#,
                now,
                t.parent_id,
                t.id
            )
            .execute(&mut *tx)
            .await?;
        }
        // A parallel refresh: the other answer may be the one the app keeps, so both stay live.
        Some(true) => {}
        // The successor never arrived: supersede it and restart the grace for parallel retries.
        Some(false) => {
            sqlx::query!(
                r#"UPDATE refresh_tokens SET "revokedAt" = $1
                   WHERE id = $2 OR ("parentId" = $2 AND "revokedAt" IS NULL)"#,
                now,
                t.id
            )
            .execute(&mut *tx)
            .await?;
        }
    }
    let user = sqlx::query!(
        r#"SELECT username, enabled FROM users WHERE id = $1"#,
        t.user_id
    )
    .fetch_one(&mut *tx)
    .await?;
    if !user.enabled {
        tracing::info!(
            user = t.user_id,
            token = t.id,
            "refresh refused: account disabled"
        );
        // A refused replay changes nothing: the dropped transaction rolls back.
        if recovery.is_none() {
            tx.commit().await?;
        }
        return Ok(Refreshed::Disabled);
    }
    sqlx::query!(
        r#"UPDATE sessions SET "lastSeenAt" = $2, "userAgent" = COALESCE($3, "userAgent") WHERE id = $1"#,
        t.session_id,
        now,
        user_agent.map(|u| u.chars().take(255).collect::<String>())
    )
    .execute(&mut *tx)
    .await?;
    let issued = issue(
        &mut tx,
        t.user_id,
        Origin::Rotated {
            token: t.id,
            session: t.session_id,
        },
        user_agent,
        ttl_days,
        now,
    )
    .await?;
    tx.commit().await?;
    Ok(Refreshed::Ok {
        user_id: t.user_id,
        username: user.username,
        issued,
    })
}

/// Marks the session revoked and every live token of it, so its access, stream and cast tokens stop
/// resolving at once; an already revoked session keeps its date.
pub async fn revoke_session(
    conn: &mut PgConnection,
    session_id: i32,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    lock_session(conn, session_id).await?;
    sqlx::query!(
        r#"UPDATE refresh_tokens SET "revokedAt" = $2 WHERE "sessionId" = $1 AND "revokedAt" IS NULL"#,
        session_id,
        now
    )
    .execute(&mut *conn)
    .await?;
    sqlx::query!(
        r#"UPDATE sessions SET "revokedAt" = $2 WHERE id = $1 AND "revokedAt" IS NULL"#,
        session_id,
        now
    )
    .execute(conn)
    .await?;
    Ok(())
}

/// Revokes a live session of `user_id`; false when it is not theirs or already revoked.
pub async fn revoke_user_session(
    db: &PgPool,
    user_id: i32,
    session_id: i32,
    now: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    let mut tx = db.begin().await?;
    lock_session(&mut tx, session_id).await?;
    sqlx::query!(
        r#"UPDATE refresh_tokens SET "revokedAt" = $3
           WHERE "sessionId" = $1 AND "userId" = $2 AND "revokedAt" IS NULL"#,
        session_id,
        user_id,
        now
    )
    .execute(&mut *tx)
    .await?;
    let live = sqlx::query_scalar!(
        r#"UPDATE sessions SET "revokedAt" = $3
           WHERE id = $1 AND "userId" = $2 AND "revokedAt" IS NULL RETURNING id"#,
        session_id,
        user_id,
        now
    )
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(live.is_some())
}

/// Logout: revokes the session of the presented refresh token and returns its id; an unknown token
/// is a no-op.
pub async fn revoke(
    db: &PgPool,
    raw: &str,
    now: DateTime<Utc>,
) -> Result<Option<i32>, sqlx::Error> {
    let session = sqlx::query_scalar!(
        r#"SELECT "sessionId" FROM refresh_tokens WHERE "tokenHash" = $1 ORDER BY id LIMIT 1"#,
        hash(raw)
    )
    .fetch_optional(db)
    .await?;
    if let Some(id) = session {
        let mut tx = db.begin().await?;
        revoke_session(&mut tx, id, now).await?;
        tx.commit().await?;
    }
    Ok(session)
}

pub struct SessionRow {
    pub id: i32,
    pub method: Option<String>,
    pub provider_name: Option<String>,
    pub user_agent: Option<String>,
    pub client: Option<String>,
    pub created_at: DateTime<Utc>,
    pub last_seen_at: DateTime<Utc>,
    /// Who signed this device in for the account.
    pub approved_by: Option<String>,
}

/// Records the app a session was last seen from; a request without the header keeps the stored one.
pub async fn set_client(
    db: impl sqlx::PgExecutor<'_>,
    session: i32,
    client: Option<&str>,
) -> Result<(), sqlx::Error> {
    let Some(client) = client else { return Ok(()) };
    sqlx::query!(
        r#"UPDATE sessions SET client = $2 WHERE id = $1"#,
        session,
        client
    )
    .execute(db)
    .await?;
    Ok(())
}

/// The user's live sessions, most recently seen first; one whose refresh tokens all lapsed is gone.
pub async fn list_sessions(
    db: &PgPool,
    user_id: i32,
    now: DateTime<Utc>,
) -> Result<Vec<SessionRow>, sqlx::Error> {
    sqlx::query_as!(
        SessionRow,
        r#"SELECT s.id, s.method, p.name AS "provider_name?", s."userAgent" AS user_agent,
                  s.client, s."createdAt" AS created_at, s."lastSeenAt" AS last_seen_at,
                  ab.username AS "approved_by?"
           FROM sessions s LEFT JOIN oidc_providers p ON p.id = s."providerId"
           LEFT JOIN users ab ON ab.id = s."approvedByUserId"
           WHERE s."userId" = $1 AND session_is_live(s.id, $2)
           ORDER BY s."lastSeenAt" DESC, s.id DESC"#,
        user_id,
        now
    )
    .fetch_all(db)
    .await
}

/// Token rows expired or revoked more than 30 days ago, then the sessions left without any token.
/// A live session keeps its never received rows until they expire: presenting one is the alarm.
pub async fn prune_refresh_tokens(db: &PgPool, now: DateTime<Utc>) -> Result<u64, sqlx::Error> {
    let cutoff = now - Duration::days(30);
    let r = sqlx::query!(
        r#"DELETE FROM refresh_tokens t WHERE "expiresAt" < $1 OR ("revokedAt" < $1 AND ("lastUsedAt" IS NOT NULL
           OR EXISTS (SELECT 1 FROM sessions s WHERE s.id = t."sessionId" AND s."revokedAt" IS NOT NULL)))"#,
        cutoff
    )
    .execute(db)
    .await?;
    sqlx::query!(
        r#"DELETE FROM sessions s WHERE NOT EXISTS (SELECT 1 FROM refresh_tokens t WHERE t."sessionId" = s.id)"#
    )
    .execute(db)
    .await?;
    Ok(r.rows_affected())
}

/// Rows are removed 10 minutes after they expired (rule 60).
pub async fn cleanup_pairings(db: &PgPool, now: DateTime<Utc>) -> Result<u64, sqlx::Error> {
    let cutoff = now - Duration::minutes(10);
    let r = sqlx::query!(
        r#"DELETE FROM pairing_requests WHERE "expiresAt" < $1"#,
        cutoff
    )
    .execute(db)
    .await?;
    Ok(r.rows_affected())
}

pub enum Opened {
    Created { id: String, code: String },
    NoUser,
    TooMany,
    UserFull,
    NetFull,
    Full,
}

/// `pairing/request`. The device, user and network advisory locks make their caps hold under
/// concurrency (the global ceiling is approximate); expired rows do not count. `user_id` is the
/// optional hint: only that user may approve.
#[allow(clippy::too_many_arguments)]
pub async fn open_pairing(
    db: &PgPool,
    user_id: Option<i32>,
    client_ip: Option<&str>,
    client_net: &str,
    device_id: &str,
    device_name: &str,
    system_name: Option<&str>,
    legacy_client: bool,
    now: DateTime<Utc>,
) -> Result<Opened, sqlx::Error> {
    let mut tx = db.begin().await?;
    if let Some(user_id) = user_id {
        let exists = sqlx::query_scalar!(
            r#"SELECT 1 AS "one!" FROM users WHERE id = $1 AND enabled = true"#,
            user_id
        )
        .fetch_optional(&mut *tx)
        .await?;
        if exists.is_none() {
            return Ok(Opened::NoUser);
        }
    }
    sqlx::query!(
        "SELECT pg_advisory_xact_lock(hashtext('pairing-device'), hashtext($1))",
        device_id
    )
    .execute(&mut *tx)
    .await?;
    let pending = sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM pairing_requests
           WHERE "deviceId" = $1 AND status = 'pending' AND "expiresAt" >= $2"#,
        device_id,
        now
    )
    .fetch_one(&mut *tx)
    .await?;
    if pending >= MAX_PENDING_PER_DEVICE {
        return Ok(Opened::TooMany);
    }
    if let Some(user_id) = user_id {
        sqlx::query!(
            "SELECT pg_advisory_xact_lock(hashtext('pairing-user'), $1)",
            user_id
        )
        .execute(&mut *tx)
        .await?;
        let for_user = sqlx::query_scalar!(
            r#"SELECT count(*) AS "n!" FROM pairing_requests
               WHERE "userId" = $1 AND status = 'pending' AND "expiresAt" >= $2"#,
            user_id,
            now
        )
        .fetch_one(&mut *tx)
        .await?;
        if for_user >= MAX_PENDING_PER_USER {
            return Ok(Opened::UserFull);
        }
    } else {
        sqlx::query!(
            "SELECT pg_advisory_xact_lock(hashtext('pairing-net'), hashtext($1))",
            client_net
        )
        .execute(&mut *tx)
        .await?;
        let for_net = sqlx::query_scalar!(
            r#"SELECT count(*) AS "n!" FROM pairing_requests
               WHERE "clientNet" = $1 AND "userId" IS NULL AND status = 'pending' AND "expiresAt" >= $2"#,
            client_net,
            now
        )
        .fetch_one(&mut *tx)
        .await?;
        if for_net >= MAX_PENDING_PER_NET {
            return Ok(Opened::NetFull);
        }
        let total = sqlx::query_scalar!(
            r#"SELECT count(*) AS "n!" FROM pairing_requests
               WHERE "userId" IS NULL AND status = 'pending' AND "expiresAt" >= $1"#,
            now
        )
        .fetch_one(&mut *tx)
        .await?;
        if total >= MAX_PENDING {
            return Ok(Opened::Full);
        }
    }
    // A code is unique among all pending requests, so approving by code picks exactly one.
    for _ in 0..10 {
        let code = new_code();
        let id = sqlx::query_scalar!(
            r#"INSERT INTO pairing_requests ("publicId", "userId", "deviceId", "deviceName", "systemName", status, "expiresAt", code, "clientIp", "clientNet", "legacyClient")
               VALUES (gen_random_uuid()::text, $1, $2, $3, $4, 'pending', $5, $6, $7, $8, $9)
               ON CONFLICT (code) WHERE status = 'pending' DO NOTHING
               RETURNING "publicId""#,
            user_id,
            device_id,
            device_name,
            system_name,
            now + Duration::seconds(PAIRING_TTL_SECS),
            code,
            client_ip,
            client_net,
            legacy_client
        )
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(id) = id {
            tx.commit().await?;
            return Ok(Opened::Created { id, code });
        }
    }
    Ok(Opened::Full)
}

fn new_code() -> String {
    let mut b = [0u8; 4];
    getrandom::fill(&mut b).expect("os rng");
    format!("{:06}", u32::from_le_bytes(b) % 1_000_000)
}

pub enum PairingStatus {
    Status(String),
    /// First poll of the issuing device after approval: tokens for `user_id`.
    Claimed {
        user_id: i32,
        username: String,
        issued: Issued,
        /// Who approved it and the device's name, when that is not the account itself.
        approved_for: Option<(String, String)>,
    },
}

/// `pairing/status`: lazy expiry plus the one-shot claim (rule 54), atomic under the row lock.
pub async fn pairing_status(
    db: &PgPool,
    public_id: &str,
    device_id: &str,
    user_agent: Option<&str>,
    ttl_days: i64,
    now: DateTime<Utc>,
) -> Result<Option<PairingStatus>, sqlx::Error> {
    let mut tx = db.begin().await?;
    let Some(mut p) = sqlx::query!(
        r#"SELECT id, "deviceId" AS device_id, "deviceName" AS device_name, status,
                  "approvedByUserId" AS approved_by, "forUserId" AS for_user, "accessToken" AS access_token, "expiresAt" AS expires_at
           FROM pairing_requests WHERE "publicId" = $1 FOR UPDATE"#,
        public_id
    )
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(None);
    };
    let unclaimed = p.status == "approved" && p.access_token.as_deref() == Some(APPROVED);
    // An approval not claimed before `expiresAt` expires like a pending request.
    if (p.status == "pending" || unclaimed) && p.expires_at < now {
        sqlx::query!(
            r#"UPDATE pairing_requests SET status = 'expired', "accessToken" = NULL WHERE id = $1"#,
            p.id
        )
        .execute(&mut *tx)
        .await?;
        p.status = "expired".into();
    }
    let claimable = p.status == "approved" && unclaimed && p.device_id == device_id;
    let (true, Some(approver)) = (claimable, p.approved_by) else {
        tx.commit().await?;
        return Ok(Some(PairingStatus::Status(p.status)));
    };
    let owner = p.for_user.unwrap_or(approver);
    let approved_by = (owner != approver).then_some(approver);
    // A named account disabled since the approval gets nothing.
    let Some(user) = sqlx::query_scalar!(
        r#"SELECT username FROM users WHERE id = $1 AND (enabled OR $2::int IS NULL)"#,
        owner,
        approved_by
    )
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(Some(PairingStatus::Status(p.status)));
    };
    sqlx::query!(
        r#"UPDATE pairing_requests SET "accessToken" = NULL WHERE id = $1"#,
        p.id
    )
    .execute(&mut *tx)
    .await?;
    let issued = issue(
        &mut tx,
        owner,
        Origin::New("pairing"),
        user_agent,
        ttl_days,
        now,
    )
    .await?;
    sqlx::query!(
        r#"UPDATE sessions SET "deviceId" = $2, "deviceName" = $3, "approvedByUserId" = $4 WHERE id = $1"#,
        issued.session,
        p.device_id,
        p.device_name,
        approved_by
    )
    .execute(&mut *tx)
    .await?;
    let approver_name = match approved_by {
        Some(id) => {
            sqlx::query_scalar!(r#"SELECT username FROM users WHERE id = $1"#, id)
                .fetch_optional(&mut *tx)
                .await?
        }
        None => None,
    };
    tx.commit().await?;
    Ok(Some(PairingStatus::Claimed {
        user_id: owner,
        username: user,
        issued,
        approved_for: approver_name.map(|by| (by, p.device_name)),
    }))
}

pub struct PendingPairing {
    pub public_id: String,
    pub device_id: String,
    pub device_name: String,
    pub system_name: Option<String>,
    pub legacy_client: bool,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

pub async fn pending(
    db: &PgPool,
    user_id: i32,
    now: DateTime<Utc>,
) -> Result<Vec<PendingPairing>, sqlx::Error> {
    sqlx::query_as!(
        PendingPairing,
        r#"SELECT "publicId" AS public_id, "deviceId" AS device_id, "deviceName" AS device_name,
                  "systemName" AS system_name, "legacyClient" AS legacy_client,
                  "createdAt" AS created_at, "expiresAt" AS expires_at
           FROM pairing_requests WHERE "userId" = $1 AND status = 'pending' AND "expiresAt" >= $2
           ORDER BY "createdAt" DESC"#,
        user_id,
        now
    )
    .fetch_all(db)
    .await
}

pub enum Approval {
    NotFound,
    Expired,
    Approved,
}

/// `pairing/approve`: the code shown on the requesting device, among the pending requests the caller
/// may approve: hinted to them, or unhinted; an unhinted one needs the `pairing_id` that `lookup`
/// returned, and a sent `pairing_id` must match either way.
pub async fn approve(
    db: &PgPool,
    code: &str,
    pairing_id: Option<&str>,
    user_id: i32,
    for_user: Option<i32>,
    now: DateTime<Utc>,
) -> Result<Approval, sqlx::Error> {
    let mut tx = db.begin().await?;
    let Some(p) = sqlx::query!(
        r#"SELECT id, "expiresAt" AS expires_at FROM pairing_requests
           WHERE code = $1 AND status = 'pending'
             AND ("userId" = $2 OR "userId" IS NULL) AND ($3::text IS NULL OR "publicId" = $3)
             AND ("userId" IS NOT NULL OR $3::text IS NOT NULL) FOR UPDATE"#,
        code,
        user_id,
        pairing_id
    )
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(Approval::NotFound);
    };
    if p.expires_at < now {
        sqlx::query!(
            r#"UPDATE pairing_requests SET status = 'expired' WHERE id = $1"#,
            p.id
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        return Ok(Approval::Expired);
    }
    sqlx::query!(
        r#"UPDATE pairing_requests SET status = 'approved', "approvedByUserId" = $2, "accessToken" = $3, "forUserId" = $4 WHERE id = $1"#,
        p.id,
        user_id,
        APPROVED,
        for_user
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Approval::Approved)
}

pub struct PairingLookup {
    pub public_id: String,
    pub device_name: String,
    pub system_name: Option<String>,
    pub client_ip: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// `pairing/lookup`: what `approve` would approve for this code, without changing anything.
pub async fn lookup(
    db: &PgPool,
    code: &str,
    user_id: i32,
    now: DateTime<Utc>,
) -> Result<Option<PairingLookup>, sqlx::Error> {
    sqlx::query_as!(
        PairingLookup,
        r#"SELECT "publicId" AS public_id, "deviceName" AS device_name, "systemName" AS system_name,
                  "clientIp" AS client_ip, "createdAt" AS created_at
           FROM pairing_requests
           WHERE code = $1 AND ("userId" = $2 OR "userId" IS NULL) AND status = 'pending'
             AND "expiresAt" >= $3"#,
        code,
        user_id,
        now
    )
    .fetch_optional(db)
    .await
}

/// `pairing/:id/deny`: false when the row is not the caller's; a non-pending row is left as is.
pub async fn deny(db: &PgPool, public_id: &str, user_id: i32) -> Result<bool, sqlx::Error> {
    let mut tx = db.begin().await?;
    let Some(p) = sqlx::query!(
        r#"SELECT id, status FROM pairing_requests WHERE "publicId" = $1 AND "userId" = $2 FOR UPDATE"#,
        public_id,
        user_id
    )
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(false);
    };
    if p.status == "pending" {
        sqlx::query!(
            r#"UPDATE pairing_requests SET status = 'denied', "approvedByUserId" = $2 WHERE id = $1"#,
            p.id,
            user_id
        )
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(true)
}

/// The requesting device withdraws its own pending request; returns the hinted user, if any.
pub async fn cancel(
    db: &PgPool,
    public_id: &str,
    device_id: &str,
) -> Result<Option<Option<i32>>, sqlx::Error> {
    sqlx::query_scalar(
        r#"DELETE FROM pairing_requests
           WHERE "publicId" = $1 AND "deviceId" = $2 AND status = 'pending'
           RETURNING "userId""#,
    )
    .bind(public_id)
    .bind(device_id)
    .fetch_optional(db)
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn setup(pool: &PgPool) -> i32 {
        crate::db::migrate(pool).await.unwrap();
        sqlx::query_scalar(r#"INSERT INTO users (username) VALUES ('u') RETURNING id"#)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    async fn token(pool: &PgPool, user: i32, now: DateTime<Utc>) -> String {
        let mut c = pool.acquire().await.unwrap();
        issue(&mut c, user, Origin::New("password"), None, 60, now)
            .await
            .unwrap()
            .raw
    }

    async fn rotate(pool: &PgPool, raw: &str, now: DateTime<Utc>) -> Refreshed {
        refresh(pool, raw, None, 60, now).await.unwrap()
    }

    /// Rotates `raw` and then its successor, so replaying `raw` is a fork.
    async fn spend_chain(pool: &PgPool, raw: &str, now: DateTime<Utc>) {
        let Refreshed::Ok { issued, .. } = rotate(pool, raw, now).await else {
            panic!("rotation failed")
        };
        assert!(matches!(
            rotate(pool, &issued.raw, now).await,
            Refreshed::Ok { .. }
        ));
    }

    #[sqlx::test(migrations = false)]
    async fn rotation_grace_is_inclusive_then_reuse_revokes_the_session(pool: PgPool) {
        let u = setup(&pool).await;
        let t0 = Utc::now();
        let a = token(&pool, u, t0).await;
        token(&pool, u, t0).await;
        spend_chain(&pool, &a, t0).await;
        let edge = t0 + Duration::milliseconds(REUSE_GRACE_MS);
        assert!(matches!(
            rotate(&pool, &a, edge).await,
            Refreshed::AlreadyRotated
        ));
        let live: i64 =
            sqlx::query_scalar(r#"SELECT count(*) FROM refresh_tokens WHERE "revokedAt" IS NULL"#)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(live, 2, "grace leaves the session alone");
        let late = edge + Duration::milliseconds(1);
        assert!(matches!(
            rotate(&pool, &a, late).await,
            Refreshed::Reuse { .. }
        ));
        let live: i64 =
            sqlx::query_scalar(r#"SELECT count(*) FROM refresh_tokens WHERE "revokedAt" IS NULL"#)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(live, 1, "only the other session survives");
        assert!(matches!(
            rotate(&pool, "nope", late).await,
            Refreshed::Invalid
        ));
    }

    #[sqlx::test(migrations = false)]
    async fn reuse_revokes_only_its_own_session(pool: PgPool) {
        let u = setup(&pool).await;
        let t0 = Utc::now();
        let a = token(&pool, u, t0).await;
        let b = token(&pool, u, t0).await;
        spend_chain(&pool, &a, t0).await;
        let late = t0 + Duration::milliseconds(REUSE_GRACE_MS + 1);
        assert!(matches!(
            rotate(&pool, &a, late).await,
            Refreshed::Reuse { .. }
        ));
        assert!(matches!(
            rotate(&pool, &b, late).await,
            Refreshed::Ok { .. }
        ));
    }

    async fn pair(pool: &PgPool, raw: &str, now: DateTime<Utc>) -> String {
        match rotate(pool, raw, now).await {
            Refreshed::Ok { issued, .. } => issued.raw,
            _ => panic!("rotation failed"),
        }
    }

    async fn live(pool: &PgPool) -> i64 {
        sqlx::query_scalar(r#"SELECT count(*) FROM refresh_tokens WHERE "revokedAt" IS NULL"#)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    fn past_grace(t: DateTime<Utc>) -> DateTime<Utc> {
        t + Duration::milliseconds(REUSE_GRACE_MS + 1)
    }

    #[sqlx::test(migrations = false)]
    async fn a_lost_answer_is_answered_again_until_a_successor_is_used(pool: PgPool) {
        let u = setup(&pool).await;
        let t0 = Utc::now();
        let a = token(&pool, u, t0).await;
        pair(&pool, &a, t0).await;
        let t1 = past_grace(t0);
        pair(&pool, &a, t1).await;
        assert_eq!(live(&pool).await, 1, "the lost successor is revoked");
        let t2 = past_grace(t1);
        let c = pair(&pool, &a, t2).await;
        pair(&pool, &c, t2).await;
        assert!(matches!(
            rotate(&pool, &a, past_grace(t2)).await,
            Refreshed::Reuse { .. }
        ));
        assert_eq!(live(&pool).await, 0);
    }

    #[sqlx::test(migrations = false)]
    async fn a_second_holder_of_an_old_token_gets_the_session_revoked(pool: PgPool) {
        let u = setup(&pool).await;
        let t0 = Utc::now();
        let (t1, t2) = (past_grace(t0), past_grace(past_grace(t0)));
        // Device first, then thief first: the superseded one comes back, inside the grace or past it.
        for back in [t1, t2] {
            let a = token(&pool, u, t0).await;
            let first = pair(&pool, &a, t0).await;
            let second = pair(&pool, &a, t1).await;
            assert!(matches!(
                rotate(&pool, &first, back).await,
                Refreshed::Reuse { .. }
            ));
            assert!(matches!(
                rotate(&pool, &second, back).await,
                Refreshed::Invalid
            ));
        }
        // Thief first and already using its pair: the device's old token is a replay.
        let a = token(&pool, u, t0).await;
        spend_chain(&pool, &a, t0).await;
        assert!(matches!(
            rotate(&pool, &a, t1).await,
            Refreshed::Reuse { .. }
        ));
        assert_eq!(live(&pool).await, 0);
    }

    #[sqlx::test(migrations = false)]
    async fn an_old_token_is_refused_once_the_new_access_token_was_used(pool: PgPool) {
        let u = setup(&pool).await;
        let t0 = Utc::now();
        let a = token(&pool, u, t0).await;
        let Refreshed::Ok { issued, .. } = rotate(&pool, &a, t0).await else {
            panic!("rotation failed")
        };
        crate::http::auth::load_session_user(&pool, u, issued.session, Some(issued.token))
            .await
            .unwrap();
        assert!(matches!(
            rotate(&pool, &a, t0).await,
            Refreshed::AlreadyRotated
        ));
        assert!(matches!(
            rotate(&pool, &a, past_grace(t0)).await,
            Refreshed::Reuse { .. }
        ));
    }

    #[sqlx::test(migrations = false)]
    async fn a_cancelled_access_token_does_not_mark_its_pair_received(pool: PgPool) {
        let u = setup(&pool).await;
        let t0 = Utc::now();
        let a = token(&pool, u, t0).await;
        let (Refreshed::Ok { issued: x, .. }, Refreshed::Ok { issued: y, .. }) =
            (rotate(&pool, &a, t0).await, rotate(&pool, &a, t0).await)
        else {
            panic!("rotation failed")
        };
        pair(&pool, &x.raw, t0).await;
        crate::http::auth::load_session_user(&pool, u, y.session, Some(y.token))
            .await
            .unwrap();
        assert!(matches!(
            rotate(&pool, &y.raw, t0).await,
            Refreshed::Reuse { .. }
        ));
    }

    #[sqlx::test(migrations = false)]
    async fn a_device_back_after_the_cleaning_job_still_raises_the_alarm(pool: PgPool) {
        let u = setup(&pool).await;
        let t0 = Utc::now();
        let a = token(&pool, u, t0).await;
        let lost = pair(&pool, &a, t0).await;
        let c = pair(&pool, &a, past_grace(t0)).await;
        let back = t0 + Duration::days(32);
        pair(&pool, &c, back).await;
        prune_refresh_tokens(&pool, back).await.unwrap();
        assert!(matches!(
            rotate(&pool, &lost, back).await,
            Refreshed::Reuse { .. }
        ));
    }

    #[sqlx::test(migrations = false)]
    async fn logout_racing_two_live_pairs_leaves_none(pool: PgPool) {
        let u = setup(&pool).await;
        let t0 = Utc::now();
        for _ in 0..20 {
            let a = token(&pool, u, t0).await;
            let x = pair(&pool, &a, t0).await;
            let y = pair(&pool, &a, t0).await;
            let (out, _) = tokio::join!(revoke(&pool, &x, t0), rotate(&pool, &y, t0));
            out.unwrap();
            assert_eq!(live(&pool).await, 0);
        }
    }

    #[sqlx::test(migrations = false)]
    async fn parallel_refreshes_keep_both_pairs_until_one_is_used(pool: PgPool) {
        let u = setup(&pool).await;
        let t0 = Utc::now();
        // Within the grace of the rotation, then within the grace a lost answer restarts.
        for (lost, keep) in [(false, 0), (false, 2), (true, 1)] {
            let a = token(&pool, u, t0).await;
            let now = if lost {
                pair(&pool, &a, t0).await;
                past_grace(t0)
            } else {
                t0
            };
            let (x, y, z) = tokio::join!(
                pair(&pool, &a, now),
                pair(&pool, &a, now),
                pair(&pool, &a, now)
            );
            let all = [x, y, z];
            let next = pair(&pool, &all[keep], now).await;
            pair(&pool, &next, now).await;
            assert!(matches!(
                rotate(&pool, &all[(keep + 1) % 3], now).await,
                Refreshed::Reuse { .. }
            ));
        }
    }

    #[sqlx::test(migrations = false)]
    async fn a_replay_racing_the_successor_never_leaves_two_chains(pool: PgPool) {
        let u = setup(&pool).await;
        for _ in 0..20 {
            let t0 = Utc::now();
            let a = token(&pool, u, t0).await;
            let b = pair(&pool, &a, t0).await;
            let late = past_grace(t0);
            let (replay, successor) =
                tokio::join!(rotate(&pool, &a, late), rotate(&pool, &b, late));
            let won = [replay, successor]
                .iter()
                .filter(|r| matches!(r, Refreshed::Ok { .. }))
                .count();
            assert_eq!(won, 1);
            sqlx::query("DELETE FROM refresh_tokens")
                .execute(&pool)
                .await
                .unwrap();
        }
    }

    #[sqlx::test(migrations = false)]
    async fn a_lost_answer_is_still_refused_when_expired_disabled_or_revoked(pool: PgPool) {
        let u = setup(&pool).await;
        let t0 = Utc::now();
        let a = token(&pool, u, t0).await;
        let b = pair(&pool, &a, t0).await;
        let far = t0 + Duration::days(61);
        assert!(matches!(rotate(&pool, &a, far).await, Refreshed::Expired));
        sqlx::query("UPDATE users SET enabled = false")
            .execute(&pool)
            .await
            .unwrap();
        for now in [t0, past_grace(t0)] {
            assert!(matches!(rotate(&pool, &a, now).await, Refreshed::Disabled));
        }
        assert_eq!(live(&pool).await, 1, "the successor is left alone");
        revoke(&pool, &b, t0).await.unwrap();
        assert!(matches!(rotate(&pool, &a, t0).await, Refreshed::Invalid));
    }

    #[sqlx::test(migrations = false)]
    async fn expired_is_not_revoked_and_disabled_consumes_the_token(pool: PgPool) {
        let u = setup(&pool).await;
        let t0 = Utc::now();
        let a = token(&pool, u, t0).await;
        let far = t0 + Duration::days(61);
        assert!(matches!(rotate(&pool, &a, far).await, Refreshed::Expired));
        let revoked: Option<DateTime<Utc>> =
            sqlx::query_scalar(r#"SELECT "revokedAt" FROM refresh_tokens"#)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert!(revoked.is_none());
        sqlx::query("UPDATE users SET enabled = false")
            .execute(&pool)
            .await
            .unwrap();
        assert!(matches!(rotate(&pool, &a, t0).await, Refreshed::Disabled));
        assert!(matches!(
            rotate(&pool, &a, t0).await,
            Refreshed::AlreadyRotated
        ));
    }

    #[sqlx::test(migrations = false)]
    async fn prune_and_cleanup_use_their_cutoffs(pool: PgPool) {
        let u = setup(&pool).await;
        let now = Utc::now();
        let orphan: i32 =
            sqlx::query_scalar(r#"INSERT INTO sessions ("userId") VALUES ($1) RETURNING id"#)
                .bind(u)
                .fetch_one(&pool)
                .await
                .unwrap();
        let kept: i32 =
            sqlx::query_scalar(r#"INSERT INTO sessions ("userId") VALUES ($1) RETURNING id"#)
                .bind(u)
                .fetch_one(&pool)
                .await
                .unwrap();
        for (exp, rev) in [
            (-31, None),
            (-1, None),
            (10, Some(-31)),
            (10, Some(-1)),
            (10, None),
        ] {
            sqlx::query(r#"INSERT INTO refresh_tokens ("userId","tokenHash","expiresAt","revokedAt","lastUsedAt","sessionId") VALUES ($1, md5(random()::text), $2, $3, $3, $4)"#)
                .bind(u)
                .bind(now + Duration::days(exp))
                .bind(rev.map(|d| now + Duration::days(d)))
                .bind(kept)
                .execute(&pool)
                .await
                .unwrap();
        }
        assert_eq!(prune_refresh_tokens(&pool, now).await.unwrap(), 2);
        let sessions: Vec<i32> = sqlx::query_scalar("SELECT id FROM sessions")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(sessions, vec![kept], "{orphan} had no token left");
    }

    #[sqlx::test(migrations = false)]
    async fn logout_revokes_the_session_and_its_refresh_is_invalid_past_the_grace(pool: PgPool) {
        let u = setup(&pool).await;
        let t0 = Utc::now();
        let a = token(&pool, u, t0).await;
        let b = token(&pool, u, t0).await;
        let Refreshed::Ok { issued, .. } = rotate(&pool, &a, t0).await else {
            panic!("rotation failed")
        };
        revoke(&pool, &issued.raw, t0).await.unwrap();
        let late = t0 + Duration::milliseconds(REUSE_GRACE_MS + 1);
        assert!(matches!(
            rotate(&pool, &issued.raw, t0).await,
            Refreshed::Invalid
        ));
        assert!(matches!(rotate(&pool, &a, late).await, Refreshed::Invalid));
        assert!(matches!(
            rotate(&pool, &b, late).await,
            Refreshed::Ok { .. }
        ));
        assert_eq!(list_sessions(&pool, u, late).await.unwrap().len(), 1);
    }

    #[sqlx::test(migrations = false)]
    async fn a_user_revokes_only_their_own_live_sessions(pool: PgPool) {
        let u = setup(&pool).await;
        let other: i32 =
            sqlx::query_scalar(r#"INSERT INTO users (username) VALUES ('v') RETURNING id"#)
                .fetch_one(&pool)
                .await
                .unwrap();
        let now = Utc::now();
        token(&pool, u, now).await;
        let id = list_sessions(&pool, u, now).await.unwrap()[0].id;
        assert!(!revoke_user_session(&pool, other, id, now).await.unwrap());
        assert!(revoke_user_session(&pool, u, id, now).await.unwrap());
        assert!(!revoke_user_session(&pool, u, id, now).await.unwrap());
        assert!(list_sessions(&pool, u, now).await.unwrap().is_empty());
    }

    async fn open(pool: &PgPool, u: i32, dev: &str, at: DateTime<Utc>) -> Opened {
        open_from(pool, Some(u), dev, "n", at).await
    }

    async fn open_from(
        pool: &PgPool,
        u: Option<i32>,
        dev: &str,
        net: &str,
        at: DateTime<Utc>,
    ) -> Opened {
        open_pairing(pool, u, None, net, dev, "TV", None, false, at)
            .await
            .unwrap()
    }

    fn created(o: Opened) -> (String, String) {
        match o {
            Opened::Created { id, code } => (id, code),
            _ => panic!("not created"),
        }
    }

    #[sqlx::test(migrations = false)]
    async fn pairing_caps_ignore_expired_rows(pool: PgPool) {
        let u = setup(&pool).await;
        let old = Utc::now() - Duration::hours(2);
        for _ in 0..3 {
            created(open(&pool, u, "d", old).await);
        }
        assert!(matches!(
            open(&pool, u, "d", Utc::now()).await,
            Opened::Created { .. }
        ));
        for _ in 0..2 {
            created(open(&pool, u, "d", Utc::now()).await);
        }
        assert!(matches!(
            open(&pool, u, "d", Utc::now()).await,
            Opened::TooMany
        ));
        assert!(matches!(
            open(&pool, u, "other", Utc::now()).await,
            Opened::Created { .. }
        ));
        assert!(matches!(
            open(&pool, 999, "x", Utc::now()).await,
            Opened::NoUser
        ));
        assert_eq!(cleanup_pairings(&pool, Utc::now()).await.unwrap(), 3);
    }

    #[sqlx::test(migrations = false)]
    async fn pairing_cap_per_network_counts_unhinted_rows_only(pool: PgPool) {
        let u = setup(&pool).await;
        let now = Utc::now();
        for i in 0..MAX_PENDING_PER_NET {
            created(open_from(&pool, None, &format!("d{i}"), "n", now).await);
        }
        assert!(matches!(
            open_from(&pool, None, "fresh", "n", now).await,
            Opened::NetFull
        ));
        assert!(matches!(
            open_from(&pool, None, "fresh", "other", now).await,
            Opened::Created { .. }
        ));
        created(open_from(&pool, Some(u), "hinted", "n", now).await);
    }

    #[sqlx::test(migrations = false)]
    async fn pairing_cap_per_user_applies_to_hinted_rows(pool: PgPool) {
        let u = setup(&pool).await;
        let now = Utc::now();
        for i in 0..MAX_PENDING_PER_USER {
            created(open(&pool, u, &format!("d{i}"), now).await);
        }
        assert!(matches!(
            open(&pool, u, "fresh", now).await,
            Opened::UserFull
        ));
    }

    #[sqlx::test(migrations = false)]
    async fn pairing_global_cap(pool: PgPool) {
        setup(&pool).await;
        sqlx::query(
            r#"INSERT INTO pairing_requests ("publicId","deviceId","deviceName",status,"expiresAt",code,"clientNet")
               SELECT g::text, g::text, 'TV', 'pending', now() + interval '1 hour', lpad(g::text, 6, '0'), g::text
               FROM generate_series(1, $1) g"#,
        )
        .bind(MAX_PENDING)
        .execute(&pool)
        .await
        .unwrap();
        assert!(matches!(
            open_from(&pool, None, "d", "n", Utc::now()).await,
            Opened::Full
        ));
    }

    #[sqlx::test(migrations = false)]
    async fn codes_are_unique_across_pending_users_and_free_once_settled(pool: PgPool) {
        let u = setup(&pool).await;
        let sql = r#"INSERT INTO pairing_requests ("publicId","userId","deviceId","deviceName",status,"expiresAt",code)
                     VALUES ($1, $2, 'd', 'TV', 'pending', now() + interval '1 hour', '123456')"#;
        sqlx::query(sql)
            .bind("a")
            .bind(u)
            .execute(&pool)
            .await
            .unwrap();
        assert!(
            sqlx::query(sql)
                .bind("b")
                .bind(None::<i32>)
                .execute(&pool)
                .await
                .is_err()
        );
        sqlx::query("UPDATE pairing_requests SET status = 'denied'")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(sql)
            .bind("c")
            .bind(None::<i32>)
            .execute(&pool)
            .await
            .unwrap();
    }

    #[sqlx::test(migrations = false)]
    async fn hinted_rows_approve_only_for_their_user_and_unhinted_for_anyone(pool: PgPool) {
        let u = setup(&pool).await;
        let v: i32 =
            sqlx::query_scalar(r#"INSERT INTO users (username) VALUES ('v') RETURNING id"#)
                .fetch_one(&pool)
                .await
                .unwrap();
        let now = Utc::now();
        let (_, hinted) = created(open(&pool, u, "d", now).await);
        let (id, free) = created(open_from(&pool, None, "e", "n", now).await);
        assert!(lookup(&pool, &hinted, v, now).await.unwrap().is_none());
        assert!(lookup(&pool, &hinted, u, now).await.unwrap().is_some());
        assert!(matches!(
            approve(&pool, &hinted, None, v, None, now).await.unwrap(),
            Approval::NotFound
        ));
        assert_eq!(
            lookup(&pool, &free, v, now)
                .await
                .unwrap()
                .unwrap()
                .public_id,
            id
        );
        assert!(matches!(
            approve(&pool, &free, None, v, None, now).await.unwrap(),
            Approval::NotFound
        ));
        assert!(matches!(
            approve(&pool, &free, Some("wrong"), v, None, now)
                .await
                .unwrap(),
            Approval::NotFound
        ));
        assert!(matches!(
            approve(&pool, &hinted, Some("wrong"), u, None, now)
                .await
                .unwrap(),
            Approval::NotFound
        ));
        assert!(matches!(
            approve(&pool, &free, Some(&id), v, None, now)
                .await
                .unwrap(),
            Approval::Approved
        ));
        let claimed = pairing_status(&pool, &id, "e", None, 60, now)
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(claimed, PairingStatus::Claimed { user_id, .. } if user_id == v));
    }

    #[sqlx::test(migrations = false)]
    async fn pairing_claims_once_on_the_issuing_device_and_not_after_expiry(pool: PgPool) {
        let u = setup(&pool).await;
        let now = Utc::now();
        let (id, code) = created(open(&pool, u, "d", now).await);
        let st = |dev: &'static str, at| {
            let (pool, id) = (pool.clone(), id.clone());
            async move {
                pairing_status(&pool, &id, dev, None, 60, at)
                    .await
                    .unwrap()
                    .unwrap()
            }
        };
        assert!(matches!(st("d", now).await, PairingStatus::Status(s) if s == "pending"));
        assert!(matches!(
            approve(&pool, &code, None, u + 1, None, now).await.unwrap(),
            Approval::NotFound
        ));
        assert!(matches!(
            approve(&pool, &code, None, u, None, now).await.unwrap(),
            Approval::Approved
        ));
        assert!(matches!(
            approve(&pool, &code, None, u, None, now).await.unwrap(),
            Approval::NotFound
        ));
        assert!(matches!(st("other", now).await, PairingStatus::Status(s) if s == "approved"));
        assert!(matches!(st("d", now).await, PairingStatus::Claimed { .. }));
        assert!(matches!(st("d", now).await, PairingStatus::Status(_)));
    }

    #[sqlx::test(migrations = false)]
    async fn approved_claim_checks_expiry(pool: PgPool) {
        let u = setup(&pool).await;
        let now = Utc::now();
        let (id, code) = created(open(&pool, u, "d", now).await);
        approve(&pool, &code, None, u, None, now).await.unwrap();
        let late = now + Duration::seconds(PAIRING_TTL_SECS + 1);
        let s = pairing_status(&pool, &id, "d", None, 60, late)
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(s, PairingStatus::Status(s) if s == "expired"));
        let tokens: i64 = sqlx::query_scalar("SELECT count(*) FROM refresh_tokens")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(tokens, 0);
    }

    #[sqlx::test(migrations = false)]
    async fn concurrent_claims_mint_one_pair(pool: PgPool) {
        let u = setup(&pool).await;
        let now = Utc::now();
        let (id, code) = created(open(&pool, u, "d", now).await);
        approve(&pool, &code, None, u, None, now).await.unwrap();
        let claim = |pool: PgPool, id: String| {
            tokio::spawn(async move {
                pairing_status(&pool, &id, "d", None, 60, now)
                    .await
                    .unwrap()
                    .unwrap()
            })
        };
        let (a, b) = tokio::join!(claim(pool.clone(), id.clone()), claim(pool.clone(), id));
        let n = [a.unwrap(), b.unwrap()]
            .iter()
            .filter(|s| matches!(s, PairingStatus::Claimed { .. }))
            .count();
        assert_eq!(n, 1);
    }

    #[sqlx::test(migrations = false)]
    async fn expired_pending_is_flipped_and_approve_refuses(pool: PgPool) {
        let u = setup(&pool).await;
        let t0 = Utc::now();
        let (_, code) = created(open(&pool, u, "d", t0).await);
        let late = t0 + Duration::seconds(PAIRING_TTL_SECS + 1);
        assert!(matches!(
            approve(&pool, &code, None, u, None, late).await.unwrap(),
            Approval::Expired
        ));
        assert!(matches!(
            approve(&pool, &code, None, u, None, late).await.unwrap(),
            Approval::NotFound
        ));
        let (id2, _) = created(open(&pool, u, "e", t0).await);
        assert!(pending(&pool, u, late).await.unwrap().is_empty());
        assert!(deny(&pool, &id2, u).await.unwrap());
        assert!(!deny(&pool, &id2, u + 1).await.unwrap());
    }
}
