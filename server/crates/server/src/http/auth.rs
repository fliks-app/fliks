//! Request authentication (`docs/spec/auth.md` section B): `Authed` and its variants.
//! Cookie, else Bearer, else a scoped `?token=`; `fka_` API keys only pass `ApiAuthed`.
use super::{
    AppError, client_ip,
    cookies::{ACCESS_COOKIE, cookie_value},
    json::iso_ms,
    kinds::Kinds,
};
use crate::{
    access::{Limits, Policy},
    api_keys,
    auth_token::TokenScope,
    state::AppState,
};
use axum::{
    extract::{ConnectInfo, FromRef, FromRequestParts, Query},
    http::{HeaderMap, StatusCode, header::AUTHORIZATION, request::Parts},
};
use chrono::{DateTime, Utc};
use fliks_domain::{
    acl::{Action, Permissions, Subject},
    media::kind::MediaKind,
};
use serde::{Deserialize, Serialize, Serializer, ser::SerializeMap};
use sqlx::{PgPool, types::Json};
use std::{collections::HashMap, net::SocketAddr};

/// No username can hold a NUL, so this bucket of the login limiter is never a user's.
const THROTTLE_KEY: &str = "\0apikey";

/// A user's request limit per media kind, written flat as `<kind>QuotaLimit`; no entry is 0.
#[derive(Debug, Clone, Default)]
pub struct Quotas(HashMap<MediaKind, i32>);

impl Quotas {
    pub fn limit(&self, kind: MediaKind) -> i32 {
        self.0.get(&kind).copied().unwrap_or(0)
    }
}

impl Serialize for Quotas {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(Some(MediaKind::ALL.len()))?;
        for k in MediaKind::ALL {
            m.serialize_entry(&format!("{k}QuotaLimit"), &self.limit(k))?;
        }
        m.end()
    }
}

/// A home zone and whether it shows. Keys belong to the clients: one may not know another's.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HomeZone {
    pub key: String,
    pub visible: bool,
}

/// A `users` row without `passwordHash`; enums are read as text and JSON columns as typed lists.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserRow {
    pub id: i32,
    #[serde(with = "iso_ms")]
    pub created_at: DateTime<Utc>,
    #[serde(with = "iso_ms")]
    pub updated_at: DateTime<Utc>,
    pub username: String,
    pub email: Option<String>,
    pub role_id: Option<i32>,
    pub media_server_type: String,
    pub media_server_id: Option<String>,
    pub avatar: Option<String>,
    #[serde(with = "iso_ms::opt")]
    pub last_login: Option<DateTime<Utc>>,
    pub is_admin: bool,
    pub enabled: bool,
    pub require_password_change: bool,
    #[serde(flatten)]
    pub quotas: Quotas,
    pub quota_period_days: i32,
    pub library_order: Json<Vec<i32>>,
    pub hidden_library_ids: Json<Vec<i32>>,
    /// The home of every device; `None` leaves each device its own.
    pub home_layout: Option<Json<Vec<HomeZone>>>,
    pub profile_visibility: String,
    pub share_tastes: bool,
    pub share_recommendations: bool,
    pub share_watch_history: bool,
    pub share_likes: bool,
    pub share_stats: bool,
    pub share_disabled: bool,
    pub hide_spoilers: bool,
    pub edl_enabled: bool,
    pub edl_auto_skip_commercials: bool,
    pub spoiler_hide_stills: bool,
    pub spoiler_hide_overviews: bool,
    pub spoiler_hide_titles: bool,
    pub session_sync: bool,
    pub whats_new_enabled: bool,
    /// Newest client version whose notes the account has seen; set by the client.
    pub whats_new_seen: Option<String>,
    /// `None` is every kind (`session.md`).
    pub session_kinds: Option<Vec<String>>,
    /// Push categories this user does not want, any device.
    pub push_muted: Vec<String>,
    /// The user's own overrides of the role's limits; `None` inherits (`roles.md` rule 17).
    pub limits: Limits,
}

impl UserRow {
    /// Whether the account is never limited: `isAdmin` or a role holding `manage:all`.
    pub fn unlimited(&self, role: Option<&RoleRow>) -> bool {
        Permissions::from(role.map_or(&[][..], |r| &r.permissions), self.is_admin)
            .can(Action::Manage, &Subject::All)
    }
}

/// A `roles` row.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleRow {
    pub id: i32,
    #[serde(with = "iso_ms")]
    pub created_at: DateTime<Utc>,
    #[serde(with = "iso_ms")]
    pub updated_at: DateTime<Utc>,
    pub name: String,
    pub permissions: Vec<String>,
    pub is_default: bool,
    pub limits: Limits,
}

/// The user (if any) of `id` with its role, only when enabled: one query, no caching.
pub async fn load_enabled(
    db: &PgPool,
    id: i32,
) -> Result<Option<(UserRow, Option<RoleRow>)>, sqlx::Error> {
    Ok(load_users(db, Some(id), true).await?.pop())
}

/// `load_enabled` for a token of session `sid`: `None` too when that session is revoked or not the user's.
pub async fn load_session_user(
    db: &PgPool,
    id: i32,
    sid: i32,
    rid: Option<i32>,
) -> Result<Option<(UserRow, Option<RoleRow>)>, sqlx::Error> {
    let Some((user, role, unreceived)) = load_rows(db, Some(id), true, Some(sid), rid).await?.pop()
    else {
        return Ok(None);
    };
    // The access token came back, so its refresh answer arrived (`auth.md` rule 34a).
    if unreceived {
        sqlx::query(
            r#"UPDATE refresh_tokens SET "lastUsedAt" = now()
               WHERE id = $1 AND "sessionId" = $2 AND "lastUsedAt" IS NULL AND "revokedAt" IS NULL"#,
        )
        .bind(rid)
        .bind(sid)
        .execute(db)
        .await?;
    }
    Ok(Some((user, role)))
}

/// The users (all, or one by id) with their role, optionally only enabled ones, ordered by username.
pub async fn load_users(
    db: impl sqlx::PgExecutor<'_>,
    id: Option<i32>,
    enabled_only: bool,
) -> Result<Vec<(UserRow, Option<RoleRow>)>, sqlx::Error> {
    let rows = load_rows(db, id, enabled_only, None, None).await?;
    Ok(rows.into_iter().map(|(u, r, _)| (u, r)).collect())
}

async fn load_rows(
    db: impl sqlx::PgExecutor<'_>,
    id: Option<i32>,
    enabled_only: bool,
    session: Option<i32>,
    token: Option<i32>,
) -> Result<Vec<(UserRow, Option<RoleRow>, bool)>, sqlx::Error> {
    let rows = sqlx::query!(
        r#"SELECT
        u."id", u."createdAt" AS created_at, u."updatedAt" AS updated_at,
        u."username" AS username, u."email" AS email, u."roleId" AS role_id,
        u."mediaServerType"::text AS "media_server_type!",
        u."mediaServerId" AS media_server_id, u."avatar" AS avatar,
        u."lastLogin" AS last_login, u."isAdmin" AS is_admin, u."enabled" AS enabled,
        u."requirePasswordChange" AS require_password_change,
        COALESCE((SELECT jsonb_object_agg(q."kind", q."limit") FROM user_quotas q
            WHERE q."userId" = u."id"), '{}'::jsonb) AS "quotas!: Json<HashMap<MediaKind, i32>>",
        u."quotaPeriodDays" AS quota_period_days,
        u."libraryOrder" AS "library_order: Json<Vec<i32>>",
        u."hiddenLibraryIds" AS "hidden_library_ids: Json<Vec<i32>>",
        u."homeLayout" AS "home_layout: Json<Vec<HomeZone>>",
        u."profileVisibility"::text AS "profile_visibility!",
        u."shareTastes" AS share_tastes, u."shareRecommendations" AS share_recommendations,
        u."shareWatchHistory" AS share_watch_history, u."shareLikes" AS share_likes,
        u."shareStats" AS share_stats, u."shareDisabled" AS share_disabled,
        u."hideSpoilers" AS hide_spoilers, u."edlEnabled" AS edl_enabled,
        u."edlAutoSkipCommercials" AS edl_auto_skip_commercials,
        u."spoilerHideStills" AS spoiler_hide_stills,
        u."spoilerHideOverviews" AS spoiler_hide_overviews,
        u."spoilerHideTitles" AS spoiler_hide_titles,
        u."sessionSync" AS session_sync, u."sessionKinds" AS session_kinds,
        u."pushMuted" AS "push_muted!",
        u."whatsNewEnabled" AS whats_new_enabled, u."whatsNewSeen" AS whats_new_seen,
        u."maxStreams" AS u_max_streams,
        u."maxTranscodes" AS u_max_transcodes,
        u."maxBitrateKbps" AS u_max_bitrate_kbps,
        u."maxHeight" AS u_max_height,
        u."maxAge" AS u_max_age,
        u."downloadsConcurrent" AS u_downloads_concurrent,
        u."downloadsPerPeriod" AS u_downloads_per_period,
        u."downloadPeriodDays" AS u_download_period_days,
        u."downloadRateKbps" AS u_download_rate_kbps,
        u."unratedVisible" AS u_unrated_visible,
        u."downloadsAllowed" AS u_downloads_allowed,
        u."shareMembers" AS u_share_members,
        u."sharePublic" AS u_share_public,
        r."maxStreams" AS "r_max_streams?",
        r."maxTranscodes" AS "r_max_transcodes?",
        r."maxBitrateKbps" AS "r_max_bitrate_kbps?",
        r."maxHeight" AS "r_max_height?",
        r."maxAge" AS "r_max_age?",
        r."downloadsConcurrent" AS "r_downloads_concurrent?",
        r."downloadsPerPeriod" AS "r_downloads_per_period?",
        r."downloadPeriodDays" AS "r_download_period_days?",
        r."downloadRateKbps" AS "r_download_rate_kbps?",
        r."unratedVisible" AS "r_unrated_visible?",
        r."downloadsAllowed" AS "r_downloads_allowed?",
        r."shareMembers" AS "r_share_members?",
        r."sharePublic" AS "r_share_public?",
        r."id" AS "role_row_id?", r."createdAt" AS "role_created_at?", r."updatedAt" AS "role_updated_at?",
        r."name" AS "role_name?", r."permissions" AS "role_permissions?: Json<Vec<String>>", r."isDefault" AS "role_is_default?",
        EXISTS (SELECT 1 FROM refresh_tokens t WHERE t."id" = $4 AND t."sessionId" = $3
            AND t."lastUsedAt" IS NULL AND t."revokedAt" IS NULL) AS "unreceived!"
    FROM users u LEFT JOIN roles r ON r."id" = u."roleId"
    WHERE ($1::int IS NULL OR u."id" = $1) AND (NOT $2 OR u."enabled")
        AND ($3::int IS NULL OR EXISTS (SELECT 1 FROM sessions s
            WHERE s."id" = $3 AND s."userId" = u."id" AND s."revokedAt" IS NULL))
    ORDER BY u."username" ASC"#,
        id,
        enabled_only,
        session,
        token
    )
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            let role = r.role_row_id.map(|id| RoleRow {
                id,
                created_at: r.role_created_at.unwrap_or_default(),
                updated_at: r.role_updated_at.unwrap_or_default(),
                name: r.role_name.unwrap_or_default(),
                permissions: r.role_permissions.map(|p| p.0).unwrap_or_default(),
                is_default: r.role_is_default.unwrap_or_default(),
                limits: Limits {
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
                },
            });
            let user = UserRow {
                id: r.id,
                created_at: r.created_at,
                updated_at: r.updated_at,
                username: r.username,
                email: r.email,
                role_id: r.role_id,
                media_server_type: r.media_server_type,
                media_server_id: r.media_server_id,
                avatar: r.avatar,
                last_login: r.last_login,
                is_admin: r.is_admin,
                enabled: r.enabled,
                require_password_change: r.require_password_change,
                quotas: Quotas(r.quotas.0),
                quota_period_days: r.quota_period_days,
                library_order: r.library_order,
                hidden_library_ids: r.hidden_library_ids,
                home_layout: r.home_layout,
                profile_visibility: r.profile_visibility,
                share_tastes: r.share_tastes,
                share_recommendations: r.share_recommendations,
                share_watch_history: r.share_watch_history,
                share_likes: r.share_likes,
                share_stats: r.share_stats,
                share_disabled: r.share_disabled,
                hide_spoilers: r.hide_spoilers,
                edl_enabled: r.edl_enabled,
                edl_auto_skip_commercials: r.edl_auto_skip_commercials,
                spoiler_hide_stills: r.spoiler_hide_stills,
                spoiler_hide_overviews: r.spoiler_hide_overviews,
                spoiler_hide_titles: r.spoiler_hide_titles,
                session_sync: r.session_sync,
                whats_new_enabled: r.whats_new_enabled,
                whats_new_seen: r.whats_new_seen,
                session_kinds: r.session_kinds,
                push_muted: r.push_muted,
                limits: Limits {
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
                },
            };
            (user, role, r.unreceived)
        })
        .collect())
}

/// An authenticated, enabled user. Plain `Authed` refuses `scope` tokens; see `StreamAuthed`.
#[derive(Debug, Clone)]
pub struct Authed {
    pub user: UserRow,
    pub role: Option<RoleRow>,
    pub perms: Permissions,
    pub scope: Option<TokenScope>,
    /// The `sessions` row of the token; `None` for an owner resolved from a device token.
    pub session: Option<i32>,
    /// The kinds the client declared (`X-Fliks-Kinds`); every kind off the request path.
    pub kinds: Kinds,
    /// The supported UI language the client declared (`X-Fliks-Language`), for provider metadata.
    pub lang: Option<&'static str>,
}

impl Authed {
    fn new(
        user: UserRow,
        role: Option<RoleRow>,
        scope: Option<TokenScope>,
        session: Option<i32>,
        kinds: Kinds,
        lang: Option<&'static str>,
    ) -> Self {
        let perms = Permissions::from(
            role.as_ref().map_or(&[][..], |r| &r.permissions),
            user.is_admin,
        );
        Self {
            user,
            role,
            perms,
            scope,
            session,
            kinds,
            lang,
        }
    }

    /// Whether the caller is unlimited: `isAdmin` or `manage:all`.
    pub fn unlimited(&self) -> bool {
        self.user.is_admin || self.perms.can(Action::Manage, &Subject::All)
    }

    /// What applies to the caller (`access::policy`), from the rows already loaded.
    pub fn policy(&self) -> Policy {
        let role = self.role.as_ref().map(|r| &r.limits);
        Policy::resolve(&self.user.limits, role, self.unlimited())
    }

    /// Whether an age limit applies: the external discover and search rows of movies and series carry no rating, so
    /// they are withheld.
    pub fn age_limited(&self) -> bool {
        self.policy().max_age().is_some()
    }

    /// The session a token minted for this caller is bound to; a device-token owner has none.
    pub fn session(&self) -> Result<i32, AppError> {
        self.session.ok_or_else(unauthorized)
    }

    /// The user `id` as a request of theirs would load them, with no token scope; `None` when
    /// disabled or gone.
    pub async fn load(db: &PgPool, id: i32) -> Result<Option<Self>, sqlx::Error> {
        Ok(load_enabled(db, id)
            .await?
            .map(|(user, role)| Self::new(user, role, None, None, Kinds::all(), None)))
    }

    /// The handler's first line: 403 with the 4.x policy body unless the role grants it at class level.
    pub fn require(&self, action: Action, subject: Subject) -> Result<(), AppError> {
        if self.perms.can(action, &subject) {
            Ok(())
        } else {
            Err(AppError::forbidden("Forbidden resource"))
        }
    }
}

/// Like `Authed` but also accepts `scope: 'stream'` tokens (never a download one): only for routes that deliver media.
#[derive(Debug, Clone)]
pub struct StreamAuthed(pub Authed);

/// `Authed` for routes behind the session-token guard: a scoped token is 403 `session_token_required`.
#[derive(Debug, Clone)]
pub struct SessionAuthed(pub Authed);

/// `Authed` that also takes a file-bound stream token (`mf`); the route must check `bound_file`
/// against what the request touches. Unbound stream tokens are 401.
#[derive(Debug, Clone)]
pub struct FileBoundAuthed {
    pub auth: Authed,
    pub bound_file: Option<u32>,
}

impl FileBoundAuthed {
    /// 401 when the token is bound to another file than the one the request touches.
    pub fn covers(&self, file: i64) -> Result<(), AppError> {
        match self.bound_file {
            Some(b) if i64::from(b) != file => Err(unauthorized()),
            _ => Ok(()),
        }
    }
}

/// The caller of a route opened to external services: a session token or a system API key (`auth.md` rule 88).
#[derive(Debug, Clone)]
pub enum ApiAuthed {
    User(Box<Authed>),
    Key(KeyAuthed),
}

/// A request made with a system API key: no user, its scopes and its libraries only (`api-keys.md`).
#[derive(Debug, Clone)]
pub struct KeyAuthed {
    pub id: i32,
    pub perms: Permissions,
    pub libraries: Vec<i32>,
    pub kinds: Kinds,
    pub lang: Option<&'static str>,
}

/// Who a caller is, for the code shared by session and key requests.
pub enum Principal<'a> {
    User(&'a Authed),
    Key(&'a KeyAuthed),
}

/// What the routes opened to API keys read of their caller.
pub trait Caller {
    fn principal(&self) -> Principal<'_>;

    fn perms(&self) -> &Permissions {
        match self.principal() {
            Principal::User(a) => &a.perms,
            Principal::Key(k) => &k.perms,
        }
    }

    fn kinds(&self) -> &Kinds {
        match self.principal() {
            Principal::User(a) => &a.kinds,
            Principal::Key(k) => &k.kinds,
        }
    }

    fn lang(&self) -> Option<&'static str> {
        match self.principal() {
            Principal::User(a) => a.lang,
            Principal::Key(k) => k.lang,
        }
    }

    /// The signed-in user; `None` for a key.
    fn user(&self) -> Option<&Authed> {
        match self.principal() {
            Principal::User(a) => Some(a),
            Principal::Key(_) => None,
        }
    }

    fn user_id(&self) -> Option<i32> {
        self.user().map(|a| a.user.id)
    }

    /// `isAdmin` or `manage:all`; a key holds it only as a scope.
    fn unlimited(&self) -> bool {
        match self.principal() {
            Principal::User(a) => a.unlimited(),
            Principal::Key(k) => k.perms.can(Action::Manage, &Subject::All),
        }
    }

    /// A key carries no age limit.
    fn age_limited(&self) -> bool {
        self.user().is_some_and(Authed::age_limited)
    }

    fn require(&self, action: Action, subject: Subject) -> Result<(), AppError> {
        if self.perms().can(action, &subject) {
            Ok(())
        } else {
            Err(AppError::forbidden("Forbidden resource"))
        }
    }
}

impl Caller for Authed {
    fn principal(&self) -> Principal<'_> {
        Principal::User(self)
    }
}

impl Caller for ApiAuthed {
    fn principal(&self) -> Principal<'_> {
        match self {
            Self::User(a) => Principal::User(a),
            Self::Key(k) => Principal::Key(k),
        }
    }
}

/// No credentials at all is `None`; credentials that fail are still 401, never downgraded to anonymous.
#[derive(Debug, Clone)]
pub struct OptionalAuthed(pub Option<Authed>);

fn unauthorized() -> AppError {
    AppError::bare(StatusCode::UNAUTHORIZED)
}

const API_KEY_HEADER: &str = "x-api-key";

/// `Authorization: Bearer <t>` as passport-jwt reads it: scheme case-insensitive, token the next word.
pub(crate) fn bearer(headers: &HeaderMap) -> Option<&str> {
    let mut words = headers
        .get(AUTHORIZATION)?
        .to_str()
        .ok()?
        .split_whitespace();
    let (scheme, token) = (words.next()?, words.next()?);
    scheme.eq_ignore_ascii_case("bearer").then_some(token)
}

pub(crate) fn query_token(parts: &Parts) -> Option<String> {
    let Query(pairs) = Query::<Vec<(String, String)>>::try_from_uri(&parts.uri).ok()?;
    pairs
        .into_iter()
        .find(|(k, _)| k == "token")
        .map(|(_, v)| v)
}

/// Whether a request carries a cookie, Bearer, API key or `?token=` (valid or not).
pub fn carries_credentials<B>(req: &axum::http::Request<B>) -> bool {
    let h = req.headers();
    cookie_value(h, ACCESS_COOKIE).is_some_and(|t| !t.is_empty())
        || bearer(h).is_some()
        || h.contains_key(API_KEY_HEADER)
        || Query::<Vec<(String, String)>>::try_from_uri(req.uri())
            .is_ok_and(|Query(p)| p.iter().any(|(k, _)| k == "token"))
}

/// Where a credential came from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Via {
    Cookie,
    Bearer,
    Query,
    ApiKeyHeader,
}

/// What an extractor that takes no API key answers to one.
#[derive(Clone, Copy, PartialEq, Eq)]
enum KeyPolicy {
    /// 401, as for any credential the route does not take.
    Unauthorized,
    /// 403 `session_token_required`, as for a scoped token.
    SessionRequired,
}

/// First non-empty of cookie, Bearer, `?token=`: an empty cookie is absent, a stale one shadows Bearer.
/// `X-Api-Key` carries a key only, and a different value in another place is a 401.
fn token_of(parts: &Parts) -> Result<Option<(String, Via)>, AppError> {
    let found = cookie_value(&parts.headers, ACCESS_COOKIE)
        .filter(|t| !t.is_empty())
        .map(|t| (t, Via::Cookie))
        .or_else(|| bearer(&parts.headers).map(|t| (t.to_owned(), Via::Bearer)))
        .or_else(|| query_token(parts).map(|t| (t, Via::Query)))
        .filter(|(t, _)| !t.is_empty());
    let Some(key) = parts
        .headers
        .get(API_KEY_HEADER)
        .map(|v| v.to_str().unwrap_or_default())
        .filter(|v| !v.is_empty())
    else {
        return Ok(found);
    };
    match found {
        Some((t, _)) if t != key => Err(unauthorized()),
        Some(f) => Ok(Some(f)),
        None if key.starts_with(api_keys::PREFIX) => Ok(Some((key.to_owned(), Via::ApiKeyHeader))),
        None => Err(unauthorized()),
    }
}

/// The token `POST /auth/logout` attributes the SSE drop to (`auth.md` rule 50): the cookie even when
/// empty (which then suppresses Bearer), else a header starting exactly `Bearer `; never `?token=`.
pub fn logout_token(headers: &HeaderMap) -> Option<String> {
    cookie_value(headers, ACCESS_COOKIE).or_else(|| {
        let h = headers.get(AUTHORIZATION)?.to_str().ok()?;
        h.strip_prefix("Bearer ").map(str::to_owned)
    })
}

/// `Ok(None)`: no token. Any failure after a token is present is 401.
async fn authenticate(
    parts: &Parts,
    state: &AppState,
    keys: KeyPolicy,
) -> Result<Option<Authed>, AppError> {
    Ok(authenticate_bound(parts, state, keys)
        .await?
        .map(|(a, _)| a))
}

/// `authenticate` plus the media file the token is bound to (`mf`).
async fn authenticate_bound(
    parts: &Parts,
    state: &AppState,
    keys: KeyPolicy,
) -> Result<Option<(Authed, Option<u32>)>, AppError> {
    let Some((token, via)) = token_of(parts)? else {
        return Ok(None);
    };
    if token.starts_with(api_keys::PREFIX) {
        return Err(match keys {
            KeyPolicy::Unauthorized => unauthorized(),
            KeyPolicy::SessionRequired => AppError::forbidden("session_token_required"),
        });
    }
    session_authed(parts, state, &token, via).await.map(Some)
}

/// The kinds and language the client declared (`X-Fliks-Kinds`, `X-Fliks-Language`).
fn client_hints(parts: &Parts) -> (Kinds, Option<&'static str>) {
    let lang = parts
        .headers
        .get("x-fliks-language")
        .and_then(|v| v.to_str().ok())
        .and_then(fliks_domain::metadata::language::supported);
    (Kinds::from_headers(&parts.headers), lang)
}

/// The user of the session token `token` and the media file it is bound to (`mf`).
async fn session_authed(
    parts: &Parts,
    state: &AppState,
    token: &str,
    via: Via,
) -> Result<(Authed, Option<u32>), AppError> {
    let (kinds, lang) = client_hints(parts);
    let in_query = via == Via::Query;
    // A URL ends up in logs: only a scoped token may travel there.
    let claims = state
        .jwt
        .verify(token)
        .filter(|c| c.live.is_none() && (!in_query || c.may_travel_in_url(parts.uri.path())))
        .ok_or_else(unauthorized)?;
    let sid = claims.sid.ok_or_else(unauthorized)?;
    let (user, role) = load_session_user(&state.db, claims.sub, sid, claims.rid)
        .await?
        .ok_or_else(unauthorized)?;
    Ok((
        Authed::new(user, role, claims.scope, Some(sid), kinds, lang),
        claims.mf,
    ))
}

/// The system API key `token`. A malformed or unknown key counts against the client network (`auth.md`
/// rule 90); a URL ends up in logs and a cookie rides along with a browser, so a key travels in neither.
async fn key_authed(
    parts: &Parts,
    state: &AppState,
    token: &str,
    via: Via,
) -> Result<KeyAuthed, AppError> {
    if matches!(via, Via::Bearer | Via::ApiKeyHeader)
        && api_keys::well_formed(token)
        && let Some(key) = api_keys::find(&state.db, token).await?
    {
        let (kinds, lang) = client_hints(parts);
        return Ok(KeyAuthed {
            id: key.id,
            perms: Permissions::for_key(&key.scopes),
            libraries: key.libraries,
            kinds,
            lang,
        });
    }
    let peer = parts
        .extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| &c.0);
    let ip = client_ip(state, &parts.headers, peer).await;
    Err(if state.login_throttle.attempt(ip, THROTTLE_KEY) {
        unauthorized()
    } else {
        AppError::plain(
            StatusCode::TOO_MANY_REQUESTS,
            "Too many failed attempts, try again later",
        )
        .retry_after(900)
    })
}

async fn required<S>(parts: &Parts, state: &S, keys: KeyPolicy) -> Result<Authed, AppError>
where
    AppState: FromRef<S>,
{
    authenticate(parts, &AppState::from_ref(state), keys)
        .await?
        .ok_or_else(unauthorized)
}

impl<S: Send + Sync> FromRequestParts<S> for Authed
where
    AppState: FromRef<S>,
{
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, AppError> {
        let a = required(parts, state, KeyPolicy::Unauthorized).await?;
        if a.scope.is_some() {
            return Err(unauthorized());
        }
        Ok(a)
    }
}

impl<S: Send + Sync> FromRequestParts<S> for StreamAuthed
where
    AppState: FromRef<S>,
{
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, AppError> {
        let a = required(parts, state, KeyPolicy::Unauthorized).await?;
        if a.scope == Some(TokenScope::Download) {
            return Err(unauthorized());
        }
        Ok(Self(a))
    }
}

impl<S: Send + Sync> FromRequestParts<S> for FileBoundAuthed
where
    AppState: FromRef<S>,
{
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, AppError> {
        let (auth, mf) =
            authenticate_bound(parts, &AppState::from_ref(state), KeyPolicy::Unauthorized)
                .await?
                .ok_or_else(unauthorized)?;
        let Some(scope) = auth.scope else {
            return Ok(Self {
                auth,
                bound_file: None,
            });
        };
        let bound_file = (scope == TokenScope::Stream)
            .then_some(mf)
            .flatten()
            .ok_or_else(unauthorized)?;
        Ok(Self {
            auth,
            bound_file: Some(bound_file),
        })
    }
}

impl<S: Send + Sync> FromRequestParts<S> for SessionAuthed
where
    AppState: FromRef<S>,
{
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, AppError> {
        let a = required(parts, state, KeyPolicy::SessionRequired).await?;
        if a.scope.is_some() {
            return Err(AppError::forbidden("session_token_required"));
        }
        Ok(Self(a))
    }
}

impl<S: Send + Sync> FromRequestParts<S> for ApiAuthed
where
    AppState: FromRef<S>,
{
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, AppError> {
        let st = AppState::from_ref(state);
        let (token, via) = token_of(parts)?.ok_or_else(unauthorized)?;
        if token.starts_with(api_keys::PREFIX) {
            return key_authed(parts, &st, &token, via).await.map(Self::Key);
        }
        match session_authed(parts, &st, &token, via).await? {
            (a, _) if a.scope.is_none() => Ok(Self::User(Box::new(a))),
            _ => Err(unauthorized()),
        }
    }
}

impl<S: Send + Sync> FromRequestParts<S> for OptionalAuthed
where
    AppState: FromRef<S>,
{
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, AppError> {
        match authenticate(parts, &AppState::from_ref(state), KeyPolicy::Unauthorized).await? {
            Some(a) if a.scope.is_some() => Err(unauthorized()),
            a => Ok(Self(a)),
        }
    }
}

/// `SessionAuthed` for a handler that reads its body first and only then knows it needs a session.
pub async fn session_from_headers(
    headers: &HeaderMap,
    state: &AppState,
) -> Result<Authed, AppError> {
    let (mut parts, ()) = axum::http::Request::new(()).into_parts();
    parts.headers = headers.clone();
    let a = authenticate(&parts, state, KeyPolicy::SessionRequired)
        .await?
        .ok_or_else(unauthorized)?;
    if a.scope.is_some() {
        return Err(AppError::forbidden("session_token_required"));
    }
    Ok(a)
}
