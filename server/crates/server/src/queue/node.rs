//! Playback nodes (`library-optimize-workers.md` "Playback nodes"): the key and token, the role rules and the
//! validation of the fields an admin sets on a worker token.
use crate::http::AppError;
use axum::http::StatusCode;
use fliks_engine_core::api::NodeSettings;
use hmac::{Hmac, KeyInit, Mac};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    net::{Ipv4Addr, Ipv6Addr},
    sync::Arc,
};

const TOKEN_PREFIX: &str = "fkn_";
const SETTINGS_KEYS: [&str; 8] = [
    "ffmpegSlots",
    "gpuRenderNode",
    "openclDevice",
    "ortThreads",
    "cacheMaxBytes",
    "cacheTtlMs",
    "optimizePauseRestart",
    "jobMinFreeBytes",
];

/// The signing key of node tokens: derived from the server secret, so tokens outlive a restart.
pub fn key(jwt_secret: &str) -> Arc<[u8]> {
    Sha256::digest(format!("fliks-playback-nodes:{jwt_secret}"))
        .to_vec()
        .into()
}

/// What the front presents to a node: stateless, so it only changes with the token row or the server secret.
pub fn token(key: &[u8], token_id: i32) -> String {
    let mut m = Hmac::<Sha256>::new_from_slice(key).expect("hmac takes any key length");
    m.update(format!("node:{token_id}").as_bytes());
    let mac: String = m
        .finalize()
        .into_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("{TOKEN_PREFIX}{mac}")
}

pub fn valid_role(role: &str) -> bool {
    matches!(role, "jobs" | "playback" | "both")
}

/// The roles that take optimization leases.
pub fn leases(role: &str) -> bool {
    role != "playback"
}

/// The roles the front places playback sessions on.
pub fn plays(role: &str) -> bool {
    role != "jobs"
}

fn refusal(code: &str) -> AppError {
    AppError::coded(StatusCode::BAD_REQUEST, code, json!({}))
}

/// `https`, or `http` for a host that stays on a private network.
pub fn check_url(raw: &str) -> Result<(), AppError> {
    let url = url::Url::parse(raw.trim())
        .map_err(|_| AppError::bad_request("playbackUrl must be an absolute URL"))?;
    match url.scheme() {
        "https" if url.host().is_some() => Ok(()),
        "http" if private_host(&url) => Ok(()),
        _ => Err(refusal("playback_url_needs_https")),
    }
}

fn private_host(url: &url::Url) -> bool {
    match url.host() {
        Some(url::Host::Ipv4(ip)) => private_v4(ip),
        Some(url::Host::Ipv6(ip)) => private_v6(ip),
        Some(url::Host::Domain(d)) => {
            let d = d.trim_end_matches('.').to_ascii_lowercase();
            !d.contains('.')
                || d.ends_with(".local")
                || d.ends_with(".lan")
                || d.ends_with(".home.arpa")
        }
        None => false,
    }
}

fn private_v4(ip: Ipv4Addr) -> bool {
    ip.is_loopback() || ip.is_private() || ip.is_link_local()
}

fn private_v6(ip: Ipv6Addr) -> bool {
    let first = ip.segments()[0];
    ip.is_loopback() || first & 0xfe00 == 0xfc00 || first & 0xffc0 == 0xfe80
}

/// `role` and `playbackUrl` of a row after a patch: a node needs the URL the front dials.
pub fn check_role(role: &str, url: Option<&str>) -> Result<(), AppError> {
    if !valid_role(role) {
        return Err(AppError::bad_request("role must be jobs, playback or both"));
    }
    match url {
        Some(u) => check_url(u),
        None if plays(role) => Err(refusal("playback_url_required")),
        None => Ok(()),
    }
}

/// `maxSessions` / `maxTranscodes`: absent or at least 1.
pub fn check_cap(name: &str, n: Option<i32>) -> Result<(), AppError> {
    if n.is_some_and(|n| n < 1) {
        return Err(AppError::bad_request(format!(
            "{name} must be at least 1 or null"
        )));
    }
    Ok(())
}

/// The host-local fields of a node: known keys of the right type, positive counts and non-negative sizes.
pub fn check_settings(v: &Value) -> Result<NodeSettings, AppError> {
    let bad = |m: String| AppError::bad_request(format!("nodeSettings: {m}"));
    let Some(o) = v.as_object() else {
        return Err(bad("must be an object".into()));
    };
    if let Some(k) = o.keys().find(|k| !SETTINGS_KEYS.contains(&k.as_str())) {
        return Err(bad(format!("unknown key {k}")));
    }
    let s: NodeSettings =
        serde_json::from_value(v.clone()).map_err(|e| bad(format!("invalid value ({e})")))?;
    let sizes = [s.cache_max_bytes, s.cache_ttl_ms, s.job_min_free_bytes];
    if sizes.iter().flatten().any(|n| !n.is_finite() || *n < 0.0)
        || [s.ffmpeg_slots, s.ort_threads].contains(&Some(0))
    {
        return Err(bad("counts must be at least 1, sizes not negative".into()));
    }
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_token_is_stable_per_id_and_key() {
        let k = key("secret");
        assert_eq!(token(&k, 7), token(&k, 7));
        assert_ne!(token(&k, 7), token(&k, 8));
        assert_ne!(token(&k, 7), token(&key("other"), 7));
        assert!(token(&k, 7).starts_with("fkn_") && token(&k, 7).len() == 4 + 64);
    }

    #[test]
    fn plain_http_is_for_private_hosts_only() {
        for ok in [
            "https://node.example.com:8443",
            "http://127.0.0.1:4850",
            "http://10.0.0.5",
            "http://192.168.1.2:4850",
            "http://169.254.1.1",
            "http://[::1]:4850",
            "http://[fd00::1]",
            "http://[fe80::1]",
            "http://gpubox:4850",
            "http://gpubox.local",
            "http://box.lan",
            "http://box.home.arpa",
        ] {
            assert!(check_url(ok).is_ok(), "{ok}");
        }
        for bad in [
            "http://node.example.com",
            "http://8.8.8.8",
            "http://172.32.0.1",
            "http://[2001:db8::1]",
            "ftp://box",
        ] {
            assert!(check_url(bad).is_err(), "{bad}");
        }
        assert!(check_url("not a url").is_err());
    }

    #[test]
    fn a_node_role_needs_its_url() {
        assert!(check_role("jobs", None).is_ok());
        assert!(check_role("playback", None).is_err());
        assert!(check_role("both", Some("https://n.example.com")).is_ok());
        assert!(check_role("other", None).is_err());
        assert!(leases("both") && !leases("playback") && plays("playback") && !plays("jobs"));
    }

    #[test]
    fn node_settings_refuse_unknown_keys_and_wrong_types() {
        assert!(check_settings(&json!({})).is_ok());
        let s = check_settings(&json!({"ffmpegSlots": 4, "cacheMaxBytes": 1e9})).unwrap();
        assert_eq!(s.ffmpeg_slots, Some(4));
        for bad in [
            json!({"nope": 1}),
            json!({"ffmpegSlots": "4"}),
            json!({"ffmpegSlots": 0}),
            json!({"cacheTtlMs": -1}),
            json!([]),
        ] {
            assert!(check_settings(&bad).is_err(), "{bad}");
        }
    }
}
