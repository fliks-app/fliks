//! Request bodies. `null` on a non-nullable field is a 400.
use crate::http::json::present;
use crate::{
    access::LimitsPatch,
    http::{AppError, auth::HomeZone},
};
use fliks_domain::media::kind::MediaKind;
use serde::{Deserialize, Deserializer};

pub const MAX_HOME_ZONES: usize = 500;

/// Absent and `null` are both `None`.
fn nullable_flat<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    Option::<T>::deserialize(d)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CreateUser {
    pub username: String,
    /// Absent or null: the user has no password and signs in with SSO.
    #[serde(default, deserialize_with = "nullable_flat")]
    pub password: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub email: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    pub role_id: Option<Option<i32>>,
    #[serde(default, deserialize_with = "present")]
    pub is_admin: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    pub enabled: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    pub library_ids: Option<Vec<i32>>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct UpdateUser {
    #[serde(default, deserialize_with = "present")]
    pub username: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub email: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    pub password: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub current_password: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub role_id: Option<Option<i32>>,
    #[serde(default, deserialize_with = "present")]
    pub is_admin: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    pub enabled: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    pub require_password_change: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    pub movie_quota_limit: Option<i32>,
    #[serde(default, deserialize_with = "present")]
    pub series_quota_limit: Option<i32>,
    #[serde(default, deserialize_with = "present")]
    pub book_quota_limit: Option<i32>,
    #[serde(default, deserialize_with = "present")]
    pub comic_quota_limit: Option<i32>,
    #[serde(default, deserialize_with = "present")]
    pub album_quota_limit: Option<i32>,
    #[serde(default, deserialize_with = "present")]
    pub podcast_quota_limit: Option<i32>,
    #[serde(default, deserialize_with = "present")]
    pub quota_period_days: Option<i32>,
    #[serde(default, deserialize_with = "present")]
    pub library_ids: Option<Vec<i32>>,
    #[serde(default, deserialize_with = "present")]
    pub library_order: Option<Vec<i32>>,
    #[serde(default, deserialize_with = "present")]
    pub hidden_library_ids: Option<Vec<i32>>,
    /// `null` turns the synchronised home off.
    #[serde(default, deserialize_with = "present")]
    pub home_layout: Option<Option<Vec<HomeZone>>>,
    #[serde(default, deserialize_with = "present")]
    pub profile_visibility: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub share_tastes: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    pub share_recommendations: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    pub share_watch_history: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    pub share_likes: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    pub share_stats: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    pub share_disabled: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    pub hide_spoilers: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    pub edl_enabled: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    pub edl_auto_skip_commercials: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    pub spoiler_hide_stills: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    pub spoiler_hide_overviews: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    pub spoiler_hide_titles: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    pub session_sync: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    pub whats_new_enabled: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    pub whats_new_seen: Option<String>,
    /// `null` is every kind.
    #[serde(default, deserialize_with = "present")]
    pub session_kinds: Option<Option<Vec<MediaKind>>>,
    #[serde(default, deserialize_with = "present")]
    pub push_muted: Option<Vec<String>>,
    /// The user's overrides of the role's limits; `null` on a key inherits again.
    #[serde(default, deserialize_with = "present")]
    pub limits: Option<LimitsPatch>,
}

/// Email check: one `@`, a dotted domain, no whitespace.
fn is_email(s: &str) -> bool {
    let Some((local, domain)) = s.split_once('@') else {
        return false;
    };
    !s.contains(char::is_whitespace)
        && !local.is_empty()
        && !domain.contains('@')
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
}

fn check_all(rules: Vec<(bool, &str)>) -> Result<(), AppError> {
    let msgs: Vec<&str> = rules.into_iter().filter(|r| !r.0).map(|r| r.1).collect();
    if msgs.is_empty() {
        Ok(())
    } else {
        Err(AppError::bad_request(msgs))
    }
}

const EMAIL: &str = "email must be an email";
const PASSWORD: &str = "password must be longer than or equal to 8 characters";

impl CreateUser {
    pub fn validate(&self) -> Result<(), AppError> {
        check_all(vec![
            (
                self.password
                    .as_ref()
                    .is_none_or(|p| p.chars().count() >= 8),
                PASSWORD,
            ),
            (
                self.email
                    .as_ref()
                    .and_then(|e| e.as_deref())
                    .is_none_or(is_email),
                EMAIL,
            ),
        ])
    }
}

impl UpdateUser {
    pub fn validate(&self) -> Result<(), AppError> {
        if let Some(limits) = &self.limits {
            limits.validate(false)?;
        }
        let ge = |v: Option<i32>, min| v.is_none_or(|v| v >= min);
        check_all(vec![
            (
                self.email
                    .as_ref()
                    .and_then(|e| e.as_deref())
                    .is_none_or(is_email),
                EMAIL,
            ),
            (
                self.password
                    .as_ref()
                    .is_none_or(|p| p.chars().count() >= 8),
                PASSWORD,
            ),
            (
                ge(self.movie_quota_limit, 0),
                "movieQuotaLimit must not be less than 0",
            ),
            (
                ge(self.series_quota_limit, 0),
                "seriesQuotaLimit must not be less than 0",
            ),
            (
                ge(self.book_quota_limit, 0),
                "bookQuotaLimit must not be less than 0",
            ),
            (
                ge(self.comic_quota_limit, 0),
                "comicQuotaLimit must not be less than 0",
            ),
            (
                ge(self.album_quota_limit, 0),
                "albumQuotaLimit must not be less than 0",
            ),
            (
                ge(self.podcast_quota_limit, 0),
                "podcastQuotaLimit must not be less than 0",
            ),
            (
                ge(self.quota_period_days, 1),
                "quotaPeriodDays must not be less than 1",
            ),
            (
                self.whats_new_seen
                    .as_deref()
                    .is_none_or(|v| v.len() <= 32 && nodejs_semver::Version::parse(v).is_ok()),
                "whatsNewSeen must be a version of at most 32 characters",
            ),
            (
                self.library_ids.as_ref().is_none_or(|v| !v.contains(&0)),
                "libraryIds should not contain 0 values",
            ),
            (
                self.profile_visibility
                    .as_deref()
                    .is_none_or(|v| v == "public" || v == "private"),
                "profileVisibility must be one of the following values: public, private",
            ),
            (
                self.home_layout.iter().flatten().all(|v| {
                    v.len() <= MAX_HOME_ZONES && v.iter().all(|z| (1..=64).contains(&z.key.len()))
                }),
                "homeLayout must hold at most 500 zones with a key of 1 to 64 characters",
            ),
            (
                self.push_muted.as_ref().is_none_or(|v| {
                    v.len() <= 100
                        && v.iter()
                            .all(|c| c.len() <= 64 && fliks_domain::push::is_category(c))
                }),
                "pushMuted must contain notification categories",
            ),
        ])
    }

    /// The quota limit sent for `kind`.
    pub fn quota_limit(&self, kind: MediaKind) -> Option<i32> {
        match kind {
            MediaKind::Movie => self.movie_quota_limit,
            MediaKind::Series => self.series_quota_limit,
            MediaKind::Book => self.book_quota_limit,
            MediaKind::Comic => self.comic_quota_limit,
            MediaKind::Album => self.album_quota_limit,
            MediaKind::Podcast => self.podcast_quota_limit,
        }
    }

    /// Fields only `users.manage` may send (rule 14).
    pub fn has_managed_field(&self) -> bool {
        self.role_id.is_some()
            || self.is_admin.is_some()
            || self.enabled.is_some()
            || self.require_password_change.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whats_new_seen_is_a_short_version() {
        let ok = |v: &str| {
            UpdateUser {
                whats_new_seen: Some(v.into()),
                ..Default::default()
            }
            .validate()
            .is_ok()
        };
        assert!(ok("7.0.0") && ok("7.0.0-beta.1"));
        assert!(!ok("dev") && !ok(&format!("1.0.0-{}", "a".repeat(27))));
    }
}
