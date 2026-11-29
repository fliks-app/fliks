//! Download grants: a file counts once per user and period against `downloadsPerPeriod` (`roles.md` rule 20).
use super::Policy;
use crate::http::AppError;
use axum::http::StatusCode;
use chrono::{DateTime, TimeZone, Utc};
use serde_json::json;
use sqlx::PgPool;

/// The period length when the policy sets a count but no length.
const DEFAULT_PERIOD_DAYS: i32 = 7;

/// What the engine's download limits are for `policy`: bytes per second and concurrent downloads, 0 = unlimited.
pub fn engine_limits(policy: &Policy) -> (u64, u32) {
    let l = &policy.limits;
    (
        l.download_rate_kbps.map_or(0, |k| k.max(0) as u64 * 125),
        l.downloads_concurrent.map_or(0, |n| n.max(0) as u32),
    )
}

/// The refusal of a download: the policy forbids downloads, or the period's count is used up.
#[derive(Debug)]
pub enum Refused {
    NotAllowed,
    Quota {
        limit: i32,
        period_days: i32,
        resets_at: DateTime<Utc>,
    },
}

impl Refused {
    /// `403 downloads_not_allowed` or `409 download_quota_reached {limit, periodDays, resetsAt}`.
    pub fn into_error(self) -> AppError {
        match self {
            Self::NotAllowed => {
                AppError::coded(StatusCode::FORBIDDEN, "downloads_not_allowed", json!({}))
            }
            Self::Quota {
                limit,
                period_days,
                resets_at,
            } => AppError::coded(
                StatusCode::CONFLICT,
                "download_quota_reached",
                json!({"limit": limit, "periodDays": period_days, "resetsAt": resets_at}),
            ),
        }
    }
}

/// Records the grant of `file` to `user` for the current period, or refuses it. Idempotent: a file already
/// granted in the period is allowed without counting again.
pub async fn grant(
    db: &PgPool,
    user: i32,
    file: i32,
    policy: &Policy,
) -> Result<Result<(), Refused>, sqlx::Error> {
    decide(db, user, file, policy, true).await
}

/// What `grant` would answer, recording nothing.
pub async fn check(
    db: &PgPool,
    user: i32,
    file: i32,
    policy: &Policy,
) -> Result<Result<(), Refused>, sqlx::Error> {
    decide(db, user, file, policy, false).await
}

async fn decide(
    db: &PgPool,
    user: i32,
    file: i32,
    policy: &Policy,
    record: bool,
) -> Result<Result<(), Refused>, sqlx::Error> {
    if policy.limits.downloads_allowed == Some(false) {
        return Ok(Err(Refused::NotAllowed));
    }
    let Some(limit) = policy.limits.downloads_per_period else {
        return Ok(Ok(()));
    };
    let days = policy
        .limits
        .download_period_days
        .unwrap_or(DEFAULT_PERIOD_DAYS);
    let length = i64::from(days) * 86_400;
    let now = Utc::now().timestamp();
    let start = now - now.rem_euclid(length);
    let period = Utc.timestamp_opt(start, 0).single().unwrap_or_default();
    let mut tx = db.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('download_grants:' || $1::text))")
        .bind(user)
        .execute(&mut *tx)
        .await?;
    let (known, used): (bool, i64) = sqlx::query_as(
        r#"SELECT bool_or("mediaFileId" = $2) IS TRUE, count(*)
           FROM download_grants WHERE "userId" = $1 AND "periodStart" = $3"#,
    )
    .bind(user)
    .bind(file)
    .bind(period)
    .fetch_one(&mut *tx)
    .await?;
    if !known && used >= i64::from(limit) {
        return Ok(Err(Refused::Quota {
            limit,
            period_days: days,
            resets_at: period + chrono::Duration::seconds(length),
        }));
    }
    if !known && record {
        sqlx::query(
            r#"INSERT INTO download_grants ("userId", "mediaFileId", "periodStart") VALUES ($1, $2, $3)"#,
        )
        .bind(user)
        .bind(file)
        .bind(period)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(Ok(()))
}
