//! Device tokens (`docs/spec/device-tokens.md`): credentials of readers and sync apps, stored as a hash.
mod reject;
mod routes;
mod sealed;

use fliks_domain::media::{family::Family, kind::MediaKind};
use fliks_engine_core::api::{ResolveCredentialSource as Source, ResolvePurpose as Purpose};
use md5::{Digest as _, Md5};
use sha2::Sha256;
use sqlx::PgPool;

pub use reject::Reject;
pub use routes::*;
pub use sealed::{open, seal};

/// The SELECT column that says `lastUsedAt` is due a stamp (`touch` writes at most once a minute).
const STALE: &str = r#"("lastUsedAt" IS NULL OR "lastUsedAt" < now() - interval '1 minute')"#;

pub(crate) const PREFIX: &str = "fkd_";
const TOKEN_LEN: usize = PREFIX.len() + 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Opds,
    Kosync,
    Kobo,
    Subsonic,
    Api,
    Abs,
}

impl Kind {
    pub const ALL: [Self; 6] = [
        Self::Opds,
        Self::Kosync,
        Self::Kobo,
        Self::Subsonic,
        Self::Api,
        Self::Abs,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Opds => "opds",
            Self::Kosync => "kosync",
            Self::Kobo => "kobo",
            Self::Subsonic => "subsonic",
            Self::Api => "api",
            Self::Abs => "abs",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }

    /// Whether a stream credential for this kind's rows carries no session (`device-tokens.md` rule 16).
    pub fn session_less(self) -> bool {
        matches!(self, Self::Subsonic | Self::Abs)
    }

    /// The credential sources that open the engine data plane with this kind.
    fn sources(self) -> &'static [Source] {
        match self {
            Self::Opds => &[Source::Basic],
            Self::Kosync => &[],
            Self::Kobo => &[Source::Path],
            Self::Subsonic | Self::Api | Self::Abs => &[],
        }
    }

    /// The file purposes this kind resolves: a Kobo reads book downloads only (`kobo.md` rule 2), a
    /// Subsonic or ABS stream credential streams and downloads (`device-tokens.md` rule 16).
    pub fn opens(self, purpose: Purpose) -> bool {
        match self {
            Self::Opds => !matches!(purpose, Purpose::Live | Purpose::Probe),
            Self::Kosync | Self::Api => false,
            Self::Kobo => purpose == Purpose::Download,
            Self::Subsonic | Self::Abs => matches!(purpose, Purpose::Stream | Purpose::Download),
        }
    }

    /// The families of content this kind may read: its token travels in URLs, so it opens the files of its
    /// catalogue only. `None` is no confinement. An OPDS catalogue serves books and comics.
    pub fn families(self) -> Option<Vec<Family>> {
        match self {
            Self::Kobo => Some(vec![Family::Text]),
            Self::Opds => Some(
                [MediaKind::Book, MediaKind::Comic]
                    .into_iter()
                    .flat_map(|k| k.families().iter().copied())
                    .collect(),
            ),
            Self::Abs => Some(vec![Family::Audio]),
            Self::Kosync | Self::Subsonic | Self::Api => None,
        }
    }

    /// What is hashed: a kosync client sends MD5(password), the password being the token.
    fn secret(self, token: &str) -> String {
        match self {
            Self::Kosync => hex(&Md5::digest(token)),
            Self::Opds | Self::Kobo | Self::Subsonic | Self::Api | Self::Abs => token.to_owned(),
        }
    }
}

pub(crate) fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn hash(secret: &str) -> String {
    hex(&Sha256::digest(secret))
}

/// A new token for `kind` and the hash to store.
pub fn issue(kind: Kind) -> (String, String) {
    let token = format!("{PREFIX}{}", crate::config::random_hex(32));
    let stored = hash(&kind.secret(&token));
    (token, stored)
}

/// `fkd_` + 64 lowercase hex: anything else cannot be a token, so it costs no lookup.
pub fn well_formed(s: &str) -> bool {
    s.len() == TOKEN_LEN
        && s.strip_prefix(PREFIX).is_some_and(|h| {
            h.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
}

/// The owner and kind of the token `secret` when its kind opens the data plane through `source`; a hit stamps
/// `lastUsedAt` at most once a minute.
pub async fn lookup(
    db: &PgPool,
    secret: &str,
    source: Source,
) -> Result<Option<(i32, Kind)>, sqlx::Error> {
    let kinds: Vec<&str> = Kind::ALL
        .into_iter()
        .filter(|k| k.sources().contains(&source))
        .map(Kind::as_str)
        .collect();
    let row: Option<(i32, i32, String, bool)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        r#"SELECT id, "userId", "kind"::text, {STALE} FROM device_tokens
           WHERE "hash" = $1 AND "kind"::text = ANY($2)"#
    )))
    .bind(hash(secret))
    .bind(&kinds)
    .fetch_optional(db)
    .await?;
    let Some((id, owner, kind, stale)) = row else {
        return Ok(None);
    };
    if stale {
        touch(db, id).await?;
    }
    Ok(Kind::parse(&kind).map(|k| (owner, k)))
}

/// The owner of the `kosync` row whose token has the MD5 `key` (`kosync.md` rule 3); a hit stamps `lastUsedAt`
/// at most once a minute.
pub async fn kosync_owner(db: &PgPool, key: &str) -> Result<Option<i32>, sqlx::Error> {
    let row: Option<(i32, i32, bool)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        r#"SELECT id, "userId", {STALE} FROM device_tokens WHERE "hash" = $1 AND "kind" = 'kosync'"#
    )))
    .bind(hash(key))
    .fetch_optional(db)
    .await?;
    let Some((id, owner, stale)) = row else {
        return Ok(None);
    };
    if stale {
        touch(db, id).await?;
    }
    Ok(Some(owner))
}

/// `(row id, owner)` of the `kind` token `token` (`kobo.md` rule 1, `abs.md` rule 2); `lastUsedAt` is stamped at
/// most once a minute.
pub async fn owner_of(
    db: &PgPool,
    kind: Kind,
    token: &str,
) -> Result<Option<(i32, i32)>, sqlx::Error> {
    let row: Option<(i32, i32, bool)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        r#"SELECT id, "userId", {STALE} FROM device_tokens WHERE "hash" = $1 AND "kind"::text = $2"#
    )))
    .bind(hash(token))
    .bind(kind.as_str())
    .fetch_optional(db)
    .await?;
    let Some((id, owner, stale)) = row else {
        return Ok(None);
    };
    if stale {
        touch(db, id).await?;
    }
    Ok(Some((id, owner)))
}

/// A live `api` row: its id, owner and granted scopes (`device-tokens.md` rules 17-21).
pub struct ApiKey {
    pub id: i32,
    pub owner: i32,
    pub scopes: Vec<String>,
}

/// The unexpired `api` row of the token `token`; a hit stamps `lastUsedAt` at most once a minute.
pub async fn api_key(db: &PgPool, token: &str) -> Result<Option<ApiKey>, sqlx::Error> {
    let row = sqlx::query!(
        r#"SELECT id, "userId" AS owner, scopes AS "scopes!: sqlx::types::Json<Vec<String>>",
                  ("lastUsedAt" IS NULL OR "lastUsedAt" < now() - interval '1 minute') AS "stale!"
           FROM device_tokens
           WHERE "hash" = $1 AND "kind"::text = 'api' AND ("expiresAt" IS NULL OR "expiresAt" > now())"#,
        hash(token)
    )
    .fetch_optional(db)
    .await?;
    let Some(r) = row else {
        return Ok(None);
    };
    if r.stale {
        touch(db, r.id).await?;
    }
    Ok(Some(ApiKey {
        id: r.id,
        owner: r.owner,
        scopes: r.scopes.0,
    }))
}

/// A `subsonic` row: its id, owner, and the sealed secret (`device-tokens.md` rule 15).
pub struct SubsonicRow {
    pub id: i32,
    pub owner: i32,
    pub secret: Option<Vec<u8>>,
}

/// The `subsonic` row of the app password or key `secret`, by hash.
pub async fn subsonic_by_hash(
    db: &PgPool,
    secret: &str,
) -> Result<Option<SubsonicRow>, sqlx::Error> {
    let row: Option<(i32, i32)> = sqlx::query_as(
        r#"SELECT id, "userId" FROM device_tokens WHERE "hash" = $1 AND "kind" = 'subsonic'"#,
    )
    .bind(hash(secret))
    .fetch_optional(db)
    .await?;
    Ok(row.map(|(id, owner)| SubsonicRow {
        id,
        owner,
        secret: None,
    }))
}

/// Every `subsonic` row of the user named `username` (without case), for token-and-salt checks.
pub async fn subsonic_of_username(
    db: &PgPool,
    username: &str,
) -> Result<Vec<SubsonicRow>, sqlx::Error> {
    let rows: Vec<(i32, i32, Option<Vec<u8>>)> = sqlx::query_as(
        r#"SELECT d.id, d."userId", d."secret" FROM device_tokens d JOIN users u ON u.id = d."userId"
           WHERE d."kind" = 'subsonic' AND lower(u.username) = lower($1) ORDER BY d.id"#,
    )
    .bind(username)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, owner, secret)| SubsonicRow { id, owner, secret })
        .collect())
}

/// Stamps `lastUsedAt` of a row, at most once a minute (`opensubsonic.md` rule 10).
pub async fn touch(db: &PgPool, id: i32) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"UPDATE device_tokens SET "lastUsedAt" = now()
           WHERE id = $1 AND ("lastUsedAt" IS NULL OR "lastUsedAt" < now() - interval '1 minute')"#,
    )
    .bind(id)
    .execute(db)
    .await
    .map(drop)
}

fn session_less_kinds() -> Vec<&'static str> {
    Kind::ALL
        .into_iter()
        .filter(|k| k.session_less())
        .map(Kind::as_str)
        .collect()
}

/// What a stream credential binds to: the start of the row's hash, which a renewal replaces.
pub async fn stream_stamp(db: &PgPool, id: i32) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(
        r#"SELECT left("hash", 16) FROM device_tokens WHERE id = $1 AND "kind"::text = ANY($2)"#,
    )
    .bind(id)
    .bind(session_less_kinds())
    .fetch_optional(db)
    .await
}

/// The kind of the `subsonic` or `abs` row `id` when it still belongs to `owner` and has not been renewed
/// since `stamp`.
pub async fn stream_alive(
    db: &PgPool,
    id: i32,
    owner: i32,
    stamp: &str,
) -> Result<Option<Kind>, sqlx::Error> {
    let kind: Option<String> = sqlx::query_scalar(
        r#"SELECT "kind"::text FROM device_tokens
           WHERE id = $1 AND "userId" = $2 AND "kind"::text = ANY($4) AND left("hash", 16) = $3"#,
    )
    .bind(id)
    .bind(owner)
    .bind(stamp)
    .bind(session_less_kinds())
    .fetch_optional(db)
    .await?;
    Ok(kind.and_then(|k| Kind::parse(&k)))
}

/// A stream credential lives an hour: a player keeps one URL for the length of a track.
const STREAM_TTL_SECS: u64 = 3600;

/// 302 to the engine's data plane with a stream credential bound to the `subsonic` or `abs` row `device`, so
/// the engine stays unchanged.
pub fn stream_redirect(
    st: &crate::state::AppState,
    user: &crate::http::auth::Authed,
    device: i32,
    stamp: &str,
    file: i32,
    download: bool,
) -> Result<axum::response::Response, crate::http::AppError> {
    use axum::{
        http::{
            HeaderValue, StatusCode,
            header::{CACHE_CONTROL, LOCATION},
        },
        response::IntoResponse,
    };
    let token = st.jwt.sign_stream_for_device(
        user.user.id,
        &user.user.username,
        device,
        stamp,
        file as u32,
        STREAM_TTL_SECS,
    )?;
    let location = format!(
        "/api/stream/{file}?token={}{}",
        token.token,
        if download { "&download=1" } else { "" }
    );
    Ok((
        StatusCode::FOUND,
        [
            (
                LOCATION,
                HeaderValue::from_str(&location).expect("a token is header-safe"),
            ),
            (CACHE_CONTROL, HeaderValue::from_static("no-store")),
        ],
    )
        .into_response())
}

/// Whether some kind opens the data plane through `source`.
pub fn accepts(source: Source) -> bool {
    Kind::ALL.iter().any(|k| k.sources().contains(&source))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_hash_is_stored_and_kosync_hashes_the_md5_of_the_token() {
        let (token, stored) = issue(Kind::Opds);
        assert!(well_formed(&token));
        assert_eq!(stored.len(), 64);
        assert!(!stored.contains(&token));
        assert_eq!(stored, hash(&token));
        let (token, stored) = issue(Kind::Kosync);
        let md5 = hex(&Md5::digest(&token));
        assert_eq!(stored, hash(&md5));
        assert_ne!(stored, hash(&token));
        assert!(!well_formed(&md5), "the x-auth-key is no token");
    }

    #[test]
    fn tokens_are_random_and_shaped() {
        assert_ne!(issue(Kind::Opds).0, issue(Kind::Opds).0);
        let good = format!("{PREFIX}{}", "a".repeat(64));
        assert!(well_formed(&good));
        for bad in [
            "",
            "fkd_",
            &good[..TOKEN_LEN - 1],
            &format!("{good}0"),
            &good.to_uppercase(),
            &format!("{PREFIX}{}", "g".repeat(64)),
            &format!("xxx_{}", "a".repeat(64)),
        ] {
            assert!(!well_formed(bad), "{bad:?}");
        }
    }

    #[test]
    fn opds_opens_the_data_plane_through_basic_and_kobo_through_the_path() {
        assert!(accepts(Source::Basic) && accepts(Source::Path));
        for s in [Source::Cookie, Source::Bearer, Source::Query] {
            assert!(!accepts(s), "{s:?}");
        }
        assert_eq!(Kind::Kobo.sources(), &[Source::Path]);
        assert!(Kind::Kosync.sources().is_empty());
        assert_eq!(Kind::parse("opds"), Some(Kind::Opds));
        assert_eq!(Kind::parse("kobo"), Some(Kind::Kobo));
        assert_eq!(Kind::parse("nope"), None);
    }
}
