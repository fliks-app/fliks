//! Credentials of a call (`docs/spec/opensubsonic.md` rules 7-12): `apiKey`, `u` + `p`, `u` + `t` + `s`.
use super::{Params, render::SubError};
use crate::{
    device_tokens::{self},
    http::auth::Authed,
    state::AppState,
};
use fliks_domain::acl::{Action, Subject};
use md5::{Digest as _, Md5};
use std::net::IpAddr;
use subtle::ConstantTimeEq;

/// The limiter bucket of `apiKey` calls; a NUL prefix keeps it apart from every username's.
const THROTTLE_KEY: &str = "\0subsonic";
/// A sync opens many calls at once, so only failures add up.
const MAX_FAILS: u32 = 60;
const WRONG: &str = "Wrong username or password";

/// The limiter bucket of a call; the NUL keeps it off the web login's and the other protocols' buckets.
fn bucket(user: Option<&str>) -> String {
    user.map_or_else(
        || THROTTLE_KEY.to_owned(),
        |u| format!("{THROTTLE_KEY}:{u}"),
    )
}

fn wrong() -> SubError {
    SubError::new(40, WRONG)
}

fn hex_decode(s: &str) -> Option<String> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    let bytes: Option<Vec<u8>> = (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect();
    String::from_utf8(bytes?).ok()
}

/// The authenticated caller and the id of the `subsonic` row that vouched for them.
pub async fn authenticate(
    st: &AppState,
    ip: Option<IpAddr>,
    p: &Params,
) -> Result<(Authed, i32), SubError> {
    let key = p.get("apiKey");
    let user = p.get("u");
    if key.is_some() && ["u", "p", "t", "s"].iter().any(|n| p.get(n).is_some()) {
        return Err(SubError::new(
            43,
            "Multiple conflicting authentication mechanisms provided",
        ));
    }
    let bucket = bucket(user);
    let bucket = bucket.as_str();
    if st.login_throttle.blocked(ip, bucket, MAX_FAILS) {
        return Err(SubError::new(
            40,
            "Too many failed attempts, try again later",
        ));
    }
    let fail = |e: SubError| {
        st.login_throttle.fail(ip, bucket, MAX_FAILS);
        e
    };
    let (row, owner_name) = match (key, user) {
        (Some(key), _) => (
            by_secret(st, key)
                .await?
                .ok_or_else(|| fail(SubError::new(44, "Invalid API key")))?,
            None,
        ),
        (None, Some(u)) => (
            by_password(st, u, p).await?.ok_or_else(|| fail(wrong()))?,
            Some(u),
        ),
        (None, None) => return Err(SubError::missing("u")),
    };
    let a = Authed::load(&st.db, row.owner)
        .await?
        .filter(|a| owner_name.is_none_or(|u| a.user.username.to_lowercase() == u.to_lowercase()))
        .ok_or_else(|| fail(wrong()))?;
    a.require(Action::Read, Subject::Media)
        .map_err(|_| SubError::new(50, "User is not authorized for the given operation"))?;
    device_tokens::touch(&st.db, row.id).await?;
    Ok((a, row.id))
}

/// The row whose secret is `secret`, found by hash.
async fn by_secret(
    st: &AppState,
    secret: &str,
) -> Result<Option<device_tokens::SubsonicRow>, SubError> {
    if !device_tokens::well_formed(secret) {
        return Ok(None);
    }
    Ok(device_tokens::subsonic_by_hash(&st.db, secret).await?)
}

async fn by_password(
    st: &AppState,
    username: &str,
    p: &Params,
) -> Result<Option<device_tokens::SubsonicRow>, SubError> {
    if let Some(pw) = p.get("p") {
        let secret = match pw.strip_prefix("enc:") {
            Some(h) => hex_decode(h),
            None => Some(pw.to_owned()),
        };
        return Ok(match secret {
            Some(s) => by_secret(st, &s).await?,
            None => None,
        });
    }
    let (Some(t), Some(salt)) = (p.get("t"), p.get("s")) else {
        return Err(SubError::missing("p"));
    };
    let t = t.to_ascii_lowercase();
    let mut found = None;
    for row in device_tokens::subsonic_of_username(&st.db, username).await? {
        let secret = row
            .secret
            .as_deref()
            .and_then(|blob| device_tokens::open(&st.subsonic_key, row.owner, blob));
        let Some(secret) = secret else { continue };
        let expected = crate::hex(&Md5::digest(format!("{secret}{salt}")));
        if bool::from(expected.as_bytes().ct_eq(t.as_bytes())) {
            found = Some(row);
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::{MAX_FAILS, bucket, hex_decode};
    use crate::auth::LoginThrottle;

    #[test]
    fn subsonic_failures_never_fill_another_protocols_bucket() {
        let t = LoginThrottle::default();
        for u in ["kosync", "opds", "kobo", "subsonic", "bob"] {
            for _ in 0..MAX_FAILS {
                t.fail(None, &bucket(Some(u)), MAX_FAILS);
            }
            assert!(t.attempt(None, &format!("\0{u}")), "{u}");
            assert!(t.attempt(None, u), "{u}");
        }
        assert_ne!(bucket(None), bucket(Some("subsonic")));
    }

    #[test]
    fn enc_values_decode_from_hex() {
        assert_eq!(hex_decode("6162").as_deref(), Some("ab"));
        assert_eq!(hex_decode("616"), None);
        assert_eq!(hex_decode("zz"), None);
        assert_eq!(hex_decode("ff"), None, "not UTF-8");
    }
}
