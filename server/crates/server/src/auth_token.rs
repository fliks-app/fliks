//! Access and stream JWTs (HS256, key = the secret's UTF-8 bytes, as 4.x signs them) and the TTL parsers.
use crate::http::AppError;
use chrono::Utc;
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Cast tokens live a fixed 4 h (`auth.md` rule 5): one item's whole LOAD, since the receiver bakes the token into its URLs.
pub const CAST_TTL_SECS: u64 = 4 * 3600;

/// A download token outlives its queue: a transfer paused, or waiting for Wi-Fi, resumes with the URL it was queued with.
pub const DOWNLOAD_TTL_SECS: u64 = 7 * 86_400;

/// A live token is minted once and never refreshed by released clients, so it keeps the former 12 h.
const LIVE_TTL_SECS: u64 = 12 * 3600;

/// Any claim value other than `stream` is still "scoped" (`auth.md` rule 10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TokenScope {
    Stream,
    /// Opens the stream and download purposes of its one file on the engine data plane, nothing else.
    Download,
    #[serde(other)]
    Other,
}

/// What a token is bound to besides its user: its session, and a live viewer session or a media file.
struct Bound<'a> {
    sid: Option<i32>,
    rid: Option<i32>,
    live: Option<&'a str>,
    mf: Option<u32>,
    /// The `subsonic` or `abs` device token that issued a stream credential, which then has no session, and
    /// its stamp.
    dt: Option<(i32, &'a str)>,
}

impl Bound<'_> {
    fn session(sid: i32) -> Self {
        Self {
            sid: Some(sid),
            rid: None,
            live: None,
            mf: None,
            dt: None,
        }
    }
}

#[derive(Serialize)]
struct SignClaims<'a> {
    sub: i32,
    username: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    scope: Option<TokenScope>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sid: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rid: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    live: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mf: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    dt: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ds: Option<&'a str>,
    iat: i64,
    exp: i64,
}

/// What the extractor reads: `username` is ignored (a renamed user's token stays valid).
#[derive(Debug, Deserialize)]
pub struct Claims {
    pub sub: i32,
    pub scope: Option<TokenScope>,
    /// The `sessions` row the token belongs to; a token without one is refused.
    pub sid: Option<i32>,
    /// The `refresh_tokens` row an access token was issued with: its first use shows the answer arrived.
    pub rid: Option<i32>,
    /// The live viewer session a token is bound to: it opens that data plane and nothing else.
    pub live: Option<String>,
    /// The media file a stream token opens on the data plane; absent on legacy tokens, which open any.
    pub mf: Option<u32>,
    /// The `subsonic` or `abs` device token a session-less stream credential comes from (`device-tokens.md` rule 16).
    pub dt: Option<i32>,
    /// The stamp of that row when the credential was issued: a renewal of its secret ends the credential.
    pub ds: Option<String>,
    pub exp: i64,
}

/// What a share token is for; only a file-bound one names it (`shares.md` rule 10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShareScope {
    Stream,
    Cast,
}

/// The claims of a share token. It has no `sub`, so `verify` and every route that takes a user refuse it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareClaims {
    pub share: i32,
    /// The share's stamp at issue: a new link or password ends the token.
    pub stamp: String,
    /// Random per visitor, 32 hex characters.
    pub guest: String,
    /// The member who opened the share, and their session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub member: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sid: Option<i32>,
    /// The media file the token is bound to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mf: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<ShareScope>,
    pub exp: i64,
}

/// The routes of the engine data plane, which resolves its own credentials (`engine/resolve.rs`) and so
/// takes a session token from the URL on all of them.
const DATA_PLANE_PATH: &str = "/api/stream/";

/// COMPAT, retired with the NAT-TVOS release: released native shells put their session token in the URL
/// of these routes until a stream token exists (playback, sidecars, session stop, Live TV logos, covers).
fn released_shell_route(path: &str) -> bool {
    path.starts_with(DATA_PLANE_PATH)
        || path == "/api/imports/orphans/cover"
        || path
            .strip_prefix("/api/livetv/channels/")
            .is_some_and(|rest| rest.ends_with("/logo"))
}

impl Claims {
    /// Whether the token may arrive in the URL of `path` (it ends up in logs): a scoped one always, a session
    /// token only on a route a released native shell calls that way. The data plane's routes are all in it.
    pub fn may_travel_in_url(&self, path: &str) -> bool {
        self.scope.is_some() || released_shell_route(path)
    }
}

#[derive(Debug, Clone)]
pub struct Signed {
    pub token: String,
    /// Unix seconds, `iat + ttl`.
    pub exp: i64,
}

pub struct Jwt {
    enc: EncodingKey,
    dec: DecodingKey,
    validation: Validation,
    /// `JWT_EXPIRATION`: access token lifetime and cookie `Max-Age`.
    pub access_ttl_secs: u64,
    /// `STREAM_TOKEN_TTL`.
    pub stream_ttl_secs: u64,
}

impl Jwt {
    pub fn new(secret: &str, access_ttl_secs: u64, stream_ttl_secs: u64) -> Self {
        let mut validation = Validation::new(Algorithm::HS256);
        validation.leeway = 0;
        // A token is rejected at now >= exp.
        validation.reject_tokens_expiring_in_less_than = 1;
        validation.validate_nbf = true;
        validation.validate_aud = false;
        validation.required_spec_claims = HashSet::from(["exp".to_owned()]);
        Self {
            // Both refuse only an empty key, which `jwt_secret::resolve` never returns.
            enc: EncodingKey::from_secret(secret.as_bytes()).expect("non-empty JWT secret"),
            dec: DecodingKey::from_secret(secret.as_bytes()).expect("non-empty JWT secret"),
            validation,
            access_ttl_secs,
            stream_ttl_secs,
        }
    }

    pub fn sign_access(&self, user_id: i32, username: &str, sid: i32) -> Result<Signed, AppError> {
        self.sign(
            user_id,
            username,
            None,
            self.access_ttl_secs,
            Bound::session(sid),
        )
    }

    /// The access token of a freshly issued refresh token.
    pub fn sign_access_for(
        &self,
        user_id: i32,
        username: &str,
        sid: i32,
        rid: i32,
    ) -> Result<Signed, AppError> {
        self.sign(
            user_id,
            username,
            None,
            self.access_ttl_secs,
            Bound {
                rid: Some(rid),
                ..Bound::session(sid)
            },
        )
    }

    pub fn sign_stream(&self, user_id: i32, username: &str, sid: i32) -> Result<Signed, AppError> {
        self.sign(
            user_id,
            username,
            Some(TokenScope::Stream),
            self.stream_ttl_secs,
            Bound::session(sid),
        )
    }

    pub fn sign_stream_for(
        &self,
        user_id: i32,
        username: &str,
        sid: i32,
        media_file_id: u32,
    ) -> Result<Signed, AppError> {
        self.sign(
            user_id,
            username,
            Some(TokenScope::Stream),
            self.stream_ttl_secs,
            Bound {
                mf: Some(media_file_id),
                ..Bound::session(sid)
            },
        )
    }

    /// A download credential: file-bound, on the login session (so a sign-out ends it), with a days-long TTL.
    pub fn sign_download(
        &self,
        user_id: i32,
        username: &str,
        sid: i32,
        media_file_id: u32,
    ) -> Result<Signed, AppError> {
        self.sign(
            user_id,
            username,
            Some(TokenScope::Download),
            DOWNLOAD_TTL_SECS,
            Bound {
                mf: Some(media_file_id),
                ..Bound::session(sid)
            },
        )
    }

    /// A file-bound stream credential for a `subsonic` or `abs` device token: no session behind it.
    pub fn sign_stream_for_device(
        &self,
        user_id: i32,
        username: &str,
        device_token: i32,
        stamp: &str,
        media_file_id: u32,
        ttl_secs: u64,
    ) -> Result<Signed, AppError> {
        self.sign(
            user_id,
            username,
            Some(TokenScope::Stream),
            ttl_secs,
            Bound {
                sid: None,
                rid: None,
                live: None,
                mf: Some(media_file_id),
                dt: Some((device_token, stamp)),
            },
        )
    }

    pub fn sign_live(
        &self,
        user_id: i32,
        username: &str,
        sid: i32,
        viewer: &str,
    ) -> Result<Signed, AppError> {
        self.sign(
            user_id,
            username,
            Some(TokenScope::Stream),
            LIVE_TTL_SECS,
            Bound {
                live: Some(viewer),
                ..Bound::session(sid)
            },
        )
    }

    /// A stream credential for one Cast LOAD, bound to a file when the caller names one.
    pub fn sign_cast(
        &self,
        user_id: i32,
        username: &str,
        sid: i32,
        media_file_id: Option<u32>,
    ) -> Result<Signed, AppError> {
        self.sign(
            user_id,
            username,
            Some(TokenScope::Stream),
            CAST_TTL_SECS,
            Bound {
                mf: media_file_id,
                ..Bound::session(sid)
            },
        )
    }

    fn sign(
        &self,
        sub: i32,
        username: &str,
        scope: Option<TokenScope>,
        ttl_secs: u64,
        bound: Bound,
    ) -> Result<Signed, AppError> {
        self.sign_at(
            Utc::now().timestamp(),
            sub,
            username,
            scope,
            ttl_secs,
            bound,
        )
    }

    fn sign_at(
        &self,
        iat: i64,
        sub: i32,
        username: &str,
        scope: Option<TokenScope>,
        ttl_secs: u64,
        bound: Bound,
    ) -> Result<Signed, AppError> {
        let exp = iat.saturating_add(i64::try_from(ttl_secs).unwrap_or(i64::MAX));
        let claims = SignClaims {
            sub,
            username,
            scope,
            sid: bound.sid,
            rid: bound.rid,
            live: bound.live,
            mf: bound.mf,
            dt: bound.dt.map(|(id, _)| id),
            ds: bound.dt.map(|(_, stamp)| stamp),
            iat,
            exp,
        };
        Ok(Signed {
            token: self.encode(&claims)?,
            exp,
        })
    }

    pub fn sign_share(&self, claims: &ShareClaims) -> Result<String, AppError> {
        self.encode(claims)
    }

    /// HS256 only, `exp` required and enforced with no leeway; `None` for anything else.
    pub fn verify(&self, token: &str) -> Option<Claims> {
        jsonwebtoken::decode::<Claims>(token, &self.dec, &self.validation)
            .ok()
            .map(|d| d.claims)
    }

    /// `verify` for a share token: `share`, `stamp` and `guest` are required, which no account token has.
    pub fn verify_share(&self, token: &str) -> Option<ShareClaims> {
        jsonwebtoken::decode::<ShareClaims>(token, &self.dec, &self.validation)
            .ok()
            .map(|d| d.claims)
    }

    fn encode(&self, claims: &impl Serialize) -> Result<String, AppError> {
        jsonwebtoken::encode(&Header::new(Algorithm::HS256), claims, &self.enc).map_err(|e| {
            tracing::error!(error = %e, "jwt signing failed");
            AppError::plain(
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                "Internal server error",
            )
        })
    }
}

/// The `ms()` grammar (`ms@2.1`): a number then an optional unit, a bare number is milliseconds.
pub fn parse_ms(s: &str) -> Option<f64> {
    if s.len() > 100 {
        return None;
    }
    let digits = |from: usize| s[from..].bytes().take_while(u8::is_ascii_digit).count();
    let neg = usize::from(s.starts_with('-'));
    let int = digits(neg);
    let mut end = neg + int;
    if s[end..].starts_with('.') {
        let frac = digits(end + 1);
        if frac == 0 {
            return None;
        }
        end += 1 + frac;
    } else if int == 0 {
        return None;
    }
    let n: f64 = s[..end].parse().ok()?;
    let rest = s[end..].trim_start_matches(' ').to_ascii_lowercase();
    const SEC: f64 = 1000.0;
    const DAY: f64 = 86_400.0 * SEC;
    let unit = match rest.as_str() {
        "" | "ms" | "msec" | "msecs" | "millisecond" | "milliseconds" => 1.0,
        "s" | "sec" | "secs" | "second" | "seconds" => SEC,
        "m" | "min" | "mins" | "minute" | "minutes" => 60.0 * SEC,
        "h" | "hr" | "hrs" | "hour" | "hours" => 3600.0 * SEC,
        "d" | "day" | "days" => DAY,
        "w" | "week" | "weeks" => 7.0 * DAY,
        "y" | "yr" | "yrs" | "year" | "years" => 365.25 * DAY,
        _ => return None,
    };
    Some(n * unit)
}

/// `expiresIn` seconds as jsonwebtoken computes them (`floor(ms / 1000)`); unset, empty, unparsable or
/// shorter than 1 s falls back to `default` with a warning.
pub fn ttl_secs(name: &str, raw: Option<&str>, default: u64) -> u64 {
    let Some(raw) = raw.filter(|r| !r.is_empty()) else {
        return default;
    };
    match parse_ms(raw).map(|ms| (ms / 1000.0).floor()) {
        Some(s) if s >= 1.0 && s < u64::MAX as f64 => s as u64,
        _ => {
            tracing::warn!("{name}={raw:?} is not a duration of at least 1 s, using {default} s");
            default
        }
    }
}

/// `parseInt(raw, 10)` must be finite and `> 0`, else `default` (`refresh-token.service.ts:51`).
pub fn positive_int_or(raw: Option<&str>, default: i64) -> i64 {
    let s = raw.unwrap_or_default().trim_start();
    let end = s
        .char_indices()
        .find(|&(i, c)| !(c.is_ascii_digit() || (i == 0 && (c == '-' || c == '+'))))
        .map_or(s.len(), |(i, _)| i);
    s[..end].parse().ok().filter(|n| *n > 0).unwrap_or(default)
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use jsonwebtoken::{Algorithm, EncodingKey, Header};
    use serde_json::json;

    const SECRET: &str = "0123456789abcdef";

    fn jwt() -> Jwt {
        Jwt::new(SECRET, 3600, 43_200)
    }

    fn forge(alg: Algorithm, key: &str, claims: serde_json::Value) -> String {
        jsonwebtoken::encode(
            &Header::new(alg),
            &claims,
            &EncodingKey::from_secret(key.as_bytes()).unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn ms_grammar() {
        for (s, ms) in [
            ("3600", 3600.0),
            ("1h", 3_600_000.0),
            ("1 hour", 3_600_000.0),
            ("2 Hours", 7_200_000.0),
            ("1.5h", 5_400_000.0),
            (".5s", 500.0),
            ("7d", 604_800_000.0),
            ("1w", 604_800_000.0),
            ("1y", 31_557_600_000.0),
            ("30m", 1_800_000.0),
            ("90 secs", 90_000.0),
            ("-1h", -3_600_000.0),
        ] {
            assert_eq!(parse_ms(s), Some(ms), "{s}");
        }
        for s in [
            "", "h", "1 x", "1.", " 1h", "1h ", "1 h m", "--1", "1e3", "1\n",
        ] {
            assert_eq!(parse_ms(s), None, "{s:?}");
        }
        assert_eq!(parse_ms(&"1".repeat(101)), None);
    }

    #[test]
    fn jwt_expiration_is_milliseconds_when_unitless() {
        assert_eq!(ttl_secs("JWT_EXPIRATION", Some("3600"), 3600), 3);
        assert_eq!(ttl_secs("JWT_EXPIRATION", Some("3600s"), 1), 3600);
        assert_eq!(ttl_secs("JWT_EXPIRATION", Some("15m"), 1), 900);
        assert_eq!(ttl_secs("JWT_EXPIRATION", Some("1.9s"), 1), 1);
        assert_eq!(ttl_secs("JWT_EXPIRATION", None, 3600), 3600);
        assert_eq!(ttl_secs("JWT_EXPIRATION", Some(""), 3600), 3600);
    }

    #[test]
    fn unusable_durations_fall_back() {
        for raw in ["soon", "0", "999", "-1h", "0s"] {
            assert_eq!(ttl_secs("X", Some(raw), 77), 77, "{raw}");
        }
    }

    #[test]
    fn refresh_days_follow_parse_int() {
        for (raw, want) in [
            (Some("30"), 30),
            (Some(" 14 "), 14),
            (Some("7days"), 7),
            (Some("1.9"), 1),
            (Some("0"), 60),
            (Some("-5"), 60),
            (Some("abc"), 60),
            (Some(""), 60),
            (None, 60),
        ] {
            assert_eq!(positive_int_or(raw, 60), want, "{raw:?}");
        }
    }

    #[test]
    fn signed_access_token_round_trips_without_scope() {
        let j = jwt();
        let s = j.sign_access(7, "ana", 3).unwrap();
        let c = j.verify(&s.token).unwrap();
        assert_eq!((c.sub, c.scope, c.exp, c.sid), (7, None, s.exp, Some(3)));
        let raw = jsonwebtoken::dangerous::insecure_decode::<serde_json::Value>(&s.token)
            .unwrap()
            .claims;
        assert_eq!(raw["username"], "ana");
        assert!(raw.get("scope").is_none());
        assert_eq!(
            raw["exp"].as_i64().unwrap() - raw["iat"].as_i64().unwrap(),
            3600
        );
    }

    #[test]
    fn a_session_token_travels_in_a_url_only_on_the_routes_released_shells_call() {
        let j = jwt();
        let claims = |t: Signed| j.verify(&t.token).unwrap();
        let session = claims(j.sign_access(1, "a", 2).unwrap());
        let stream = claims(j.sign_stream(1, "a", 2).unwrap());
        for path in [
            "/api/stream/9/master.m3u8",
            "/api/stream/sessions/x",
            "/api/imports/orphans/cover",
            "/api/livetv/channels/3/logo",
        ] {
            assert!(session.may_travel_in_url(path), "{path}");
        }
        for path in [
            "/api/auth/me",
            "/api/livetv/channels/3/prefs",
            "/api/system/events",
        ] {
            assert!(!session.may_travel_in_url(path), "{path}");
            assert!(stream.may_travel_in_url(path), "{path}");
        }
    }

    #[test]
    fn stream_and_cast_tokens_carry_the_scope() {
        let j = jwt();
        let before = Utc::now().timestamp();
        let (s, c) = (
            j.sign_stream(1, "a", 2).unwrap(),
            j.sign_cast(1, "a", 2, Some(9)).unwrap(),
        );
        let after = Utc::now().timestamp();
        assert_eq!(j.verify(&s.token).unwrap().scope, Some(TokenScope::Stream));
        assert_eq!(j.verify(&c.token).unwrap().scope, Some(TokenScope::Stream));
        assert!((before..=after).contains(&(c.exp - CAST_TTL_SECS as i64)));
        assert_eq!(j.verify(&c.token).unwrap().sid, Some(2));
        assert_eq!(j.verify(&c.token).unwrap().mf, Some(9));
    }

    #[test]
    fn a_download_token_is_scoped_file_bound_and_lives_days() {
        let j = jwt();
        let before = Utc::now().timestamp();
        let t = j.sign_download(1, "a", 2, 42).unwrap();
        let after = Utc::now().timestamp();
        let c = j.verify(&t.token).unwrap();
        assert_eq!(
            (c.scope, c.mf, c.sid),
            (Some(TokenScope::Download), Some(42), Some(2))
        );
        assert!((before..=after).contains(&(t.exp - DOWNLOAD_TTL_SECS as i64)));
        assert!(c.may_travel_in_url("/api/auth/me"));
    }

    #[test]
    fn a_file_bound_stream_token_carries_mf_and_a_legacy_one_does_not() {
        let j = jwt();
        let bound = j
            .verify(&j.sign_stream_for(1, "a", 2, 42).unwrap().token)
            .unwrap();
        assert_eq!(
            (bound.scope, bound.mf),
            (Some(TokenScope::Stream), Some(42))
        );
        assert_eq!(
            j.verify(&j.sign_stream(1, "a", 2).unwrap().token)
                .unwrap()
                .mf,
            None
        );
        assert_eq!(
            j.verify(&j.sign_access(1, "a", 2).unwrap().token)
                .unwrap()
                .mf,
            None
        );
    }

    #[test]
    fn rejects_bad_signature_expiry_algorithm_and_shape() {
        let j = jwt();
        let now = Utc::now().timestamp();
        let ok = json!({"sub": 1, "exp": now + 60});
        assert!(
            j.verify(&forge(Algorithm::HS256, SECRET, ok.clone()))
                .is_some()
        );
        assert!(
            j.verify(&forge(Algorithm::HS256, "other", ok.clone()))
                .is_none()
        );
        assert!(j.verify(&forge(Algorithm::HS384, SECRET, ok)).is_none());
        let expired = json!({"sub": 1, "exp": now - 1});
        assert!(
            j.verify(&forge(Algorithm::HS256, SECRET, expired))
                .is_none()
        );
        let no_exp = json!({"sub": 1});
        assert!(j.verify(&forge(Algorithm::HS256, SECRET, no_exp)).is_none());
        let nbf = json!({"sub": 1, "exp": now + 60, "nbf": now + 30});
        assert!(j.verify(&forge(Algorithm::HS256, SECRET, nbf)).is_none());
        for sub in [json!("1"), json!(1.5), json!(null)] {
            let bad = json!({"sub": sub, "exp": now + 60});
            assert!(j.verify(&forge(Algorithm::HS256, SECRET, bad)).is_none());
        }
        assert!(
            j.verify(&forge(Algorithm::HS256, SECRET, json!({"exp": now + 60})))
                .is_none()
        );
        let b64 = |b: &[u8]| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b);
        let none = format!(
            "{}.{}.",
            b64(br#"{"alg":"none","typ":"JWT"}"#),
            b64(br#"{"sub":1,"exp":9999999999}"#)
        );
        assert!(j.verify(&none).is_none());
        assert!(j.verify("").is_none() && j.verify("a.b.c").is_none());
    }

    #[test]
    fn share_and_account_tokens_never_stand_for_each_other() {
        let j = jwt();
        let share = ShareClaims {
            share: 1,
            stamp: "s".into(),
            guest: "g".into(),
            member: Some(7),
            sid: Some(3),
            mf: Some(9),
            scope: Some(ShareScope::Cast),
            exp: Utc::now().timestamp() + 60,
        };
        let t = j.sign_share(&share).unwrap();
        assert!(j.verify(&t).is_none());
        assert_eq!(j.verify_share(&t), Some(share.clone()));
        let expired = ShareClaims {
            exp: Utc::now().timestamp() - 1,
            ..share
        };
        assert!(j.verify_share(&j.sign_share(&expired).unwrap()).is_none());
        for t in [
            j.sign_access(1, "a", 2).unwrap().token,
            j.sign_stream_for(1, "a", 2, 9).unwrap().token,
            j.sign_cast(1, "a", 2, Some(9)).unwrap().token,
        ] {
            assert!(j.verify_share(&t).is_none());
        }
    }

    #[test]
    fn unknown_scope_is_still_scoped() {
        let j = jwt();
        let t = forge(
            Algorithm::HS256,
            SECRET,
            json!({"sub": 1, "exp": Utc::now().timestamp() + 60, "scope": "cast"}),
        );
        assert_eq!(j.verify(&t).unwrap().scope, Some(TokenScope::Other));
        let t = forge(
            Algorithm::HS256,
            SECRET,
            json!({"sub": 1, "exp": Utc::now().timestamp() + 60, "scope": null}),
        );
        assert_eq!(j.verify(&t).unwrap().scope, None);
    }

    /// HS256 built with Python's `hmac`: a token already issued stays valid across library bumps.
    #[test]
    fn verifies_a_token_signed_outside_the_library() {
        let t = "eyJ0eXAiOiJKV1QiLCJhbGciOiJIUzI1NiJ9.eyJzdWIiOjcsInVzZXJuYW1lIjoiYSIsInNpZCI6MywiaWF0IjoxNzAwMDAwMDAwLCJleHAiOjQxMDI0NDQ4MDB9.FHSNkn9G_3RfDsS-FciDrDfAsC2frjJe7fmQD6qjbX4";
        let claims = Jwt::new("pinned-secret", 60, 60).verify(t).unwrap();
        assert_eq!((claims.sub, claims.sid), (7, Some(3)));
    }

    #[test]
    fn key_is_the_utf8_bytes_of_the_secret_not_hex_decoded() {
        let hex = "00ff00ff";
        let t = Jwt::new(hex, 60, 60).sign_access(1, "a", 1).unwrap().token;
        assert!(Jwt::new(hex, 60, 60).verify(&t).is_some());
        let decoded = String::from_utf8_lossy(&[0, 255, 0, 255]).into_owned();
        assert!(Jwt::new(&decoded, 60, 60).verify(&t).is_none());
    }
}
