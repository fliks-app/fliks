//! One resolver for what a user may do: `user ?? role ?? unlimited`, admins unlimited (`roles.md` rule 18).
use crate::http::AppError;
use crate::http::json::present;
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgPool, Postgres, QueryBuilder};

/// The policy columns of a role (`NULL` = unlimited; the two flags are never `NULL`) or of a user (`NULL` = inherit).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Limits {
    /// Simultaneous streams (devices).
    pub max_streams: Option<i32>,
    /// Simultaneous transcodes.
    pub max_transcodes: Option<i32>,
    pub max_bitrate_kbps: Option<i32>,
    /// Highest video height in pixels.
    pub max_height: Option<i32>,
    /// Highest age rating of a movie or series, in years.
    pub max_age: Option<i16>,
    pub downloads_concurrent: Option<i32>,
    pub downloads_per_period: Option<i32>,
    pub download_period_days: Option<i32>,
    pub download_rate_kbps: Option<i32>,
    /// Whether an unrated movie or series passes `max_age`.
    pub unrated_visible: Option<bool>,
    pub downloads_allowed: Option<bool>,
    /// Whether the user may share titles with members, and through public links (`shares.md` rule 15).
    pub share_members: Option<bool>,
    pub share_public: Option<bool>,
}

/// Where a resolved value comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Role,
    User,
    Default,
}

/// `Source` of each field of `Limits`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sources {
    pub max_streams: Source,
    pub max_transcodes: Source,
    pub max_bitrate_kbps: Source,
    pub max_height: Source,
    pub max_age: Source,
    pub downloads_concurrent: Source,
    pub downloads_per_period: Source,
    pub download_period_days: Source,
    pub download_rate_kbps: Source,
    pub unrated_visible: Source,
    pub downloads_allowed: Source,
    pub share_members: Source,
    pub share_public: Source,
}

/// What applies to a user: the resolved limits and where each comes from. `None` is no limit; the four flags are
/// always set. Serialised as `effectiveLimits`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Policy {
    #[serde(flatten)]
    pub limits: Limits,
    pub source: Sources,
}

impl Policy {
    /// The user's own value, else the role's, else `default`; an admin takes the third value of each row.
    pub fn resolve(user: &Limits, role: Option<&Limits>, admin: bool) -> Self {
        macro_rules! pick {
            ($f:ident, $default:expr, $admin:expr) => {
                match (admin, user.$f, role.and_then(|r| r.$f)) {
                    (false, Some(v), _) => (Some(v), Source::User),
                    (false, None, Some(v)) => (Some(v), Source::Role),
                    (false, None, None) => ($default, Source::Default),
                    (true, ..) => ($admin, Source::Default),
                }
            };
        }
        macro_rules! build {
            ($(($f:ident, $default:expr, $admin:expr)),*) => {{
                $(let $f = pick!($f, $default, $admin);)*
                Self {
                    limits: Limits { $($f: $f.0),* },
                    source: Sources { $($f: $f.1),* },
                }
            }};
        }
        build!(
            (max_streams, None, None),
            (max_transcodes, None, None),
            (max_bitrate_kbps, None, None),
            (max_height, None, None),
            (max_age, None, None),
            (downloads_concurrent, None, None),
            (downloads_per_period, None, None),
            (download_period_days, None, None),
            (download_rate_kbps, None, None),
            (unrated_visible, Some(false), Some(false)),
            (downloads_allowed, Some(true), Some(true)),
            (share_members, Some(false), Some(true)),
            (share_public, Some(false), Some(true))
        )
    }

    /// The age limit in force: `None` for no limit, whether unset or an explicit `NO_LIMIT` override.
    pub fn max_age(&self) -> Option<i16> {
        self.limits
            .max_age
            .filter(|a| *a < fliks_domain::rating::NO_LIMIT)
    }

    /// Whether a title of `kind` and `age` passes the age limit; `libraries::Visibility::allows` uses the same rule.
    pub fn admits(&self, kind: &str, age: Option<i16>) -> bool {
        fliks_domain::rating::admits(self.max_age(), self.unrated_visible(), kind, age)
    }

    pub fn unrated_visible(&self) -> bool {
        self.limits.unrated_visible.unwrap_or(false)
    }

    pub fn share_members(&self) -> bool {
        self.limits.share_members.unwrap_or(false)
    }

    pub fn share_public(&self) -> bool {
        self.limits.share_public.unwrap_or(false)
    }
}

/// The policy of user `user`, read from its row and its role's; `admin` is `isAdmin` or `manage:all`.
pub async fn policy(db: &PgPool, user: i32, admin: bool) -> Result<Policy, sqlx::Error> {
    let row = sqlx::query!(
        r#"SELECT u."maxStreams" AS u_max_streams, u."maxTranscodes" AS u_max_transcodes,
                  u."maxBitrateKbps" AS u_max_bitrate_kbps, u."maxHeight" AS u_max_height, u."maxAge" AS u_max_age,
                  u."downloadsConcurrent" AS u_downloads_concurrent, u."downloadsPerPeriod" AS u_downloads_per_period,
                  u."downloadPeriodDays" AS u_download_period_days, u."downloadRateKbps" AS u_download_rate_kbps,
                  u."unratedVisible" AS u_unrated_visible, u."downloadsAllowed" AS u_downloads_allowed,
                  u."shareMembers" AS u_share_members, u."sharePublic" AS u_share_public,
                  r."maxStreams" AS "r_max_streams?", r."maxTranscodes" AS "r_max_transcodes?",
                  r."maxBitrateKbps" AS "r_max_bitrate_kbps?", r."maxHeight" AS "r_max_height?", r."maxAge" AS "r_max_age?",
                  r."downloadsConcurrent" AS "r_downloads_concurrent?", r."downloadsPerPeriod" AS "r_downloads_per_period?",
                  r."downloadPeriodDays" AS "r_download_period_days?", r."downloadRateKbps" AS "r_download_rate_kbps?",
                  r."unratedVisible" AS "r_unrated_visible?", r."downloadsAllowed" AS "r_downloads_allowed?",
                  r."shareMembers" AS "r_share_members?", r."sharePublic" AS "r_share_public?",
                  r.id AS "r_id?"
           FROM users u LEFT JOIN roles r ON r.id = u."roleId" WHERE u.id = $1"#,
        user
    )
    .fetch_optional(db)
    .await?;
    let Some(r) = row else {
        return Ok(Policy::resolve(&Limits::default(), None, admin));
    };
    let own = Limits {
        max_streams: r.u_max_streams,
        max_transcodes: r.u_max_transcodes,
        max_bitrate_kbps: r.u_max_bitrate_kbps,
        max_height: r.u_max_height,
        max_age: r.u_max_age,
        downloads_concurrent: r.u_downloads_concurrent,
        downloads_per_period: r.u_downloads_per_period,
        download_period_days: r.u_download_period_days,
        download_rate_kbps: r.u_download_rate_kbps,
        unrated_visible: r.u_unrated_visible,
        downloads_allowed: r.u_downloads_allowed,
        share_members: r.u_share_members,
        share_public: r.u_share_public,
    };
    let role = r.r_id.map(|_| Limits {
        max_streams: r.r_max_streams,
        max_transcodes: r.r_max_transcodes,
        max_bitrate_kbps: r.r_max_bitrate_kbps,
        max_height: r.r_max_height,
        max_age: r.r_max_age,
        downloads_concurrent: r.r_downloads_concurrent,
        downloads_per_period: r.r_downloads_per_period,
        download_period_days: r.r_download_period_days,
        download_rate_kbps: r.r_download_rate_kbps,
        unrated_visible: r.r_unrated_visible,
        downloads_allowed: r.r_downloads_allowed,
        share_members: r.r_share_members,
        share_public: r.r_share_public,
    });
    Ok(Policy::resolve(&own, role.as_ref(), admin))
}

/// The `limits` of a role or user request: each key present is written, `null` clears it (a role's flags take no
/// `null`).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct LimitsPatch {
    #[serde(default, deserialize_with = "present")]
    max_streams: Option<Option<i32>>,
    #[serde(default, deserialize_with = "present")]
    max_transcodes: Option<Option<i32>>,
    #[serde(default, deserialize_with = "present")]
    max_bitrate_kbps: Option<Option<i32>>,
    #[serde(default, deserialize_with = "present")]
    max_height: Option<Option<i32>>,
    #[serde(default, deserialize_with = "present")]
    max_age: Option<Option<i16>>,
    #[serde(default, deserialize_with = "present")]
    downloads_concurrent: Option<Option<i32>>,
    #[serde(default, deserialize_with = "present")]
    downloads_per_period: Option<Option<i32>>,
    #[serde(default, deserialize_with = "present")]
    download_period_days: Option<Option<i32>>,
    #[serde(default, deserialize_with = "present")]
    download_rate_kbps: Option<Option<i32>>,
    #[serde(default, deserialize_with = "present")]
    unrated_visible: Option<Option<bool>>,
    #[serde(default, deserialize_with = "present")]
    downloads_allowed: Option<Option<bool>>,
    #[serde(default, deserialize_with = "present")]
    share_members: Option<Option<bool>>,
    #[serde(default, deserialize_with = "present")]
    share_public: Option<Option<bool>>,
}

impl LimitsPatch {
    /// The 400 messages of a patch; `role` refuses `null` on the two flags.
    pub fn validate(&self, role: bool) -> Result<(), AppError> {
        let min1 = |v: Option<Option<i32>>, k: &str| {
            (!v.flatten().is_some_and(|n| n < 1))
                .then_some(())
                .ok_or_else(|| format!("limits.{k} must not be less than 1"))
        };
        let mut msgs: Vec<String> = [
            min1(self.max_streams, "maxStreams"),
            min1(self.max_transcodes, "maxTranscodes"),
            min1(self.max_bitrate_kbps, "maxBitrateKbps"),
            min1(self.max_height, "maxHeight"),
            min1(self.downloads_concurrent, "downloadsConcurrent"),
            min1(self.downloads_per_period, "downloadsPerPeriod"),
            min1(self.download_period_days, "downloadPeriodDays"),
            min1(self.download_rate_kbps, "downloadRateKbps"),
        ]
        .into_iter()
        .filter_map(Result::err)
        .collect();
        if self
            .max_age
            .flatten()
            .is_some_and(|n| !(0..=99).contains(&n))
        {
            msgs.push("limits.maxAge must be between 0 and 99".into());
        }
        if role && (self.unrated_visible == Some(None) || self.downloads_allowed == Some(None)) {
            msgs.push(
                "limits.unratedVisible and limits.downloadsAllowed must be a boolean value".into(),
            );
        }
        if role && (self.share_members == Some(None) || self.share_public == Some(None)) {
            msgs.push("limits.shareMembers and limits.sharePublic must be a boolean value".into());
        }
        if msgs.is_empty() {
            Ok(())
        } else {
            Err(AppError::bad_request(msgs))
        }
    }

    /// Writes the keys present on `table` (`roles` or `users`) row `id`; nothing is written for an empty patch.
    pub async fn apply(
        &self,
        c: &mut PgConnection,
        table: &'static str,
        id: i32,
    ) -> sqlx::Result<()> {
        let mut qb =
            QueryBuilder::<Postgres>::new(format!("UPDATE {table} SET \"updatedAt\" = now()"));
        let mut any = false;
        macro_rules! set {
            ($col:literal, $v:expr) => {
                if let Some(v) = $v {
                    any = true;
                    qb.push(concat!(", \"", $col, "\" = ")).push_bind(v);
                }
            };
        }
        set!("maxStreams", self.max_streams);
        set!("maxTranscodes", self.max_transcodes);
        set!("maxBitrateKbps", self.max_bitrate_kbps);
        set!("maxHeight", self.max_height);
        set!("maxAge", self.max_age);
        set!("downloadsConcurrent", self.downloads_concurrent);
        set!("downloadsPerPeriod", self.downloads_per_period);
        set!("downloadPeriodDays", self.download_period_days);
        set!("downloadRateKbps", self.download_rate_kbps);
        set!("unratedVisible", self.unrated_visible);
        set!("downloadsAllowed", self.downloads_allowed);
        set!("shareMembers", self.share_members);
        set!("sharePublic", self.share_public);
        if any {
            qb.push(" WHERE id = ").push_bind(id);
            qb.build().execute(c).await?;
        }
        Ok(())
    }

    pub fn is_empty(&self) -> bool {
        let Self {
            max_streams,
            max_transcodes,
            max_bitrate_kbps,
            max_height,
            max_age,
            downloads_concurrent,
            downloads_per_period,
            download_period_days,
            download_rate_kbps,
            unrated_visible,
            downloads_allowed,
            share_members,
            share_public,
        } = self;
        max_streams.is_none()
            && max_transcodes.is_none()
            && max_bitrate_kbps.is_none()
            && max_height.is_none()
            && max_age.is_none()
            && downloads_concurrent.is_none()
            && downloads_per_period.is_none()
            && download_period_days.is_none()
            && download_rate_kbps.is_none()
            && unrated_visible.is_none()
            && downloads_allowed.is_none()
            && share_members.is_none()
            && share_public.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_then_role_then_default_and_admins_unlimited() {
        let role = Limits {
            max_streams: Some(3),
            max_age: Some(12),
            unrated_visible: Some(false),
            downloads_allowed: Some(true),
            ..Default::default()
        };
        let user = Limits {
            max_age: Some(7),
            downloads_allowed: Some(false),
            ..Default::default()
        };
        let p = Policy::resolve(&user, Some(&role), false);
        assert_eq!(
            (p.limits.max_streams, p.source.max_streams),
            (Some(3), Source::Role)
        );
        assert_eq!(
            (p.limits.max_age, p.source.max_age),
            (Some(7), Source::User)
        );
        assert_eq!(p.limits.max_height, None);
        assert_eq!(p.source.max_height, Source::Default);
        assert_eq!(p.limits.downloads_allowed, Some(false));
        let a = Policy::resolve(&user, Some(&role), true);
        assert_eq!((a.limits.max_streams, a.limits.max_age), (None, None));
        assert_eq!(a.limits.downloads_allowed, Some(true));
        assert!(!Policy::resolve(&Limits::default(), None, false).unrated_visible());
    }

    #[test]
    fn a_patch_distinguishes_absent_from_null_and_checks_ranges() {
        let p: LimitsPatch = serde_json::from_str(r#"{"maxStreams": null, "maxAge": 0}"#).unwrap();
        assert_eq!(
            (p.max_streams, p.max_age, p.max_height),
            (Some(None), Some(Some(0)), None)
        );
        assert!(p.validate(false).is_ok() && !p.is_empty());
        let bad: LimitsPatch =
            serde_json::from_str(r#"{"maxStreams": 0, "downloadsAllowed": null}"#).unwrap();
        assert!(bad.validate(true).is_err());
        assert!(bad.validate(false).is_err());
        assert!(serde_json::from_str::<LimitsPatch>(r#"{"nope": 1}"#).is_err());
    }
}
