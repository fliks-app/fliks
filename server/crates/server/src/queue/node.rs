//! Playback nodes (`library-optimize-workers.md` "Playback nodes"): the key and token, the role rules and the
//! validation of the fields an admin sets on a worker token.
use crate::http::AppError;
use crate::{engine::Feed, state::AppState};
use axum::http::StatusCode;
use fliks_engine_core::api::{
    EngineEvent, NodeSettings, NodeState, UpdateUnavailable, WorkerPack, WorkerUpdate,
};
use hmac::{Hmac, KeyInit, Mac};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    net::{Ipv4Addr, Ipv6Addr},
    sync::Arc,
};

/// The release this server pins, embedded at build time (the Docker build stage and the dev mount copy it
/// to the same relative place).
const LOCK: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../engine.lock"));
const PLATFORMS: [&str; 5] = [
    "linux-x64",
    "linux-arm64",
    "darwin-arm64",
    "windows-x64",
    "windows-arm64",
];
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
    let mac = crate::hex(&m.finalize().into_bytes());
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

/// A node role without the URL the front dials.
pub fn url_required() -> AppError {
    refusal("playback_url_required")
}

/// `https`, or `http` for a host that stays on a private network.
pub fn check_url(raw: &str) -> Result<(), AppError> {
    let url = url::Url::parse(raw.trim())
        .map_err(|_| AppError::bad_request("playbackUrl must be an absolute URL"))?;
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(AppError::bad_request(
            "playbackUrl must not carry credentials, a query or a fragment",
        ));
    }
    match url.scheme() {
        "https" if url.host().is_some() => Ok(()),
        "http" if private_host(&url) => Ok(()),
        _ => Err(refusal("playback_url_needs_https")),
    }
}

/// A host only the same network reaches.
pub(crate) fn private_host(url: &url::Url) -> bool {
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
        None if plays(role) => Err(url_required()),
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
    if s.gpu_render_node
        .as_deref()
        .is_some_and(|n| n.trim().is_empty())
    {
        return Err(bad("gpuRenderNode must not be blank".into()));
    }
    if s.opencl_device
        .as_deref()
        .is_some_and(|d| !crate::engine::is_opencl_device(d.trim()))
    {
        return Err(bad(
            "openclDevice must be a platform and device index such as 0.0".into(),
        ));
    }
    let sizes = [s.cache_max_bytes, s.cache_ttl_ms, s.job_min_free_bytes];
    if sizes.iter().flatten().any(|n| !n.is_finite() || *n < 0.0)
        || [s.ffmpeg_slots, s.ort_threads].contains(&Some(0))
    {
        return Err(bad("counts must be at least 1, sizes not negative".into()));
    }
    Ok(s)
}

fn lock_value<'a>(lock: &'a str, key: &str) -> Option<&'a str> {
    lock.lines()
        .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
        .map(str::trim)
        .filter(|v| !v.is_empty())
}

/// The release a node is told to update to (`library-optimize-workers.md` N8): the front's version when the
/// lock pins it and holds a digest for the node's platform and each part of its pack.
fn offer_from(
    lock: &str,
    target: &str,
    platform: Option<&str>,
    pack: &[WorkerPack],
) -> Result<WorkerUpdate, UpdateUnavailable> {
    if lock_value(lock, "version") != Some(target) {
        return Err(UpdateUnavailable::FrontVersionUnpinned);
    }
    let platform = platform
        .filter(|p| PLATFORMS.contains(p))
        .ok_or(UpdateUnavailable::NoArtefact)?
        .replace('-', "_");
    let digest =
        |kind: &str| lock_value(lock, &format!("sha256_{kind}{platform}")).map(str::to_owned);
    let part = |p: WorkerPack, kind: &str| {
        if pack.contains(&p) {
            digest(kind).map(Some).ok_or(UpdateUnavailable::NoArtefact)
        } else {
            Ok(None)
        }
    };
    Ok(WorkerUpdate {
        version: target.to_owned(),
        sha256: digest("").ok_or(UpdateUnavailable::NoArtefact)?,
        tools_sha256: part(WorkerPack::Tools, "tools_")?,
        karaoke_sha256: part(WorkerPack::Karaoke, "karaoke_")?,
    })
}

/// `offer_from` the embedded lock.
pub fn offer(
    target: &str,
    platform: Option<&str>,
    pack: &[WorkerPack],
) -> Result<WorkerUpdate, UpdateUnavailable> {
    offer_from(LOCK, target, platform, pack)
}

/// Follows the engine for the life of the process: a new front instance drops the `both` instances, so each
/// hears its new update target at once, and `NodeStateChanged` reaches the managers.
pub fn spawn(st: &AppState) {
    let (st, mut rx, mut adopted) = (st.clone(), st.engine.subscribe(), st.engine.adoptions());
    tokio::spawn(async move {
        loop {
            tokio::select! {
                changed = adopted.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    match super::tokens::node_ids(&st.db).await {
                        Ok(ids) => ids.into_iter().for_each(|id| st.queue.drop_token(id)),
                        Err(e) => tracing::warn!("playback node instances not dropped: {e}"),
                    }
                }
                feed = rx.recv() => match feed {
                    Ok(Feed::Event(ev)) => {
                        if let EngineEvent::NodeStateChanged { id, state, error } = &*ev {
                            relay(&st, id, *state, error.as_deref()).await;
                        }
                    }
                    Ok(Feed::Resync(..)) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
                        tracing::warn!("node state feed lagged by {n}: some state changes were not relayed");
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
                },
            }
        }
    });
}

/// `optimize.node_state` to the managers, and the log (`library-optimize-workers.md` N11).
async fn relay(st: &AppState, id: &str, state: NodeState, error: Option<&str>) {
    let Some(token_id) = id.strip_prefix('t').and_then(|n| n.parse::<i32>().ok()) else {
        return;
    };
    let name = serde_json::to_value(state)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default();
    if matches!(
        state,
        NodeState::Down
            | NodeState::Unauthorized
            | NodeState::Incompatible
            | NodeState::Misconfigured
    ) {
        tracing::warn!(node = id, state = %name, error, "playback node state changed");
    }
    super::emit_managers(
        st,
        crate::events::SseEvent::OptimizeNodeState {
            token_id,
            state: name,
            error: error.map(str::to_owned),
        },
    )
    .await;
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
            "https://user:pw@node.example.com",
            "https://node.example.com/?token=1",
            "https://node.example.com/#x",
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
            json!({"openclDevice": "gpu"}),
            json!({"gpuRenderNode": " "}),
            json!({"cacheTtlMs": -1}),
            json!([]),
        ] {
            assert!(check_settings(&bad).is_err(), "{bad}");
        }
    }

    #[sqlx::test(migrations = false)]
    async fn a_node_state_change_reaches_the_managers(pool: sqlx::PgPool) {
        crate::db::migrate(&pool).await.unwrap();
        sqlx::query(r#"INSERT INTO users (username, "isAdmin") VALUES ('admin', true)"#)
            .execute(&pool)
            .await
            .unwrap();
        let st = AppState::new(
            pool,
            crate::config::Config::from_lookup(|_| None),
            "0123456789abcdef0123456789abcdef",
        );
        let mut rx = st.hub.subscribe();
        relay(&st, "x7", NodeState::Down, None).await;
        relay(&st, "t7", NodeState::Down, Some("refused")).await;
        let seen = rx.try_recv().unwrap();
        assert!(matches!(
            &*seen,
            crate::events::Bus::Sse(crate::events::SseEvent::OptimizeNodeState { token_id: 7, state, error })
                if state == "down" && error.as_deref() == Some("refused")
        ));
        assert!(
            rx.try_recv().is_err(),
            "an id that is not a token's is ignored"
        );
    }

    const TEST_LOCK: &str = "version=1.39.0\nsha256_linux_x64=aa\nsha256_windows_x64=bb\n\
        sha256_tools_windows_x64=cc\nsha256_karaoke_windows_x64=dd\nsha256_darwin_arm64=ee\n\
        sha256_windows_arm64=ff\n";

    #[test]
    fn the_offer_follows_the_lock_the_platform_and_the_pack() {
        let o = |v, p, pack: &[WorkerPack]| offer_from(TEST_LOCK, v, p, pack);
        let u = o("1.39.0", Some("linux-x64"), &[]).unwrap();
        assert_eq!(
            (u.sha256.as_str(), u.tools_sha256, u.karaoke_sha256),
            ("aa", None, None)
        );
        let u = o(
            "1.39.0",
            Some("windows-x64"),
            &[WorkerPack::Tools, WorkerPack::Karaoke],
        )
        .unwrap();
        assert_eq!(
            (u.tools_sha256.as_deref(), u.karaoke_sha256.as_deref()),
            (Some("cc"), Some("dd"))
        );
        assert_eq!(
            o("1.39.0", Some("windows-arm64"), &[]).unwrap().sha256,
            "ff"
        );
        assert_eq!(
            o("1.40.0", Some("linux-x64"), &[]).unwrap_err(),
            UpdateUnavailable::FrontVersionUnpinned
        );
        // No digest for the platform, an unknown platform, or a part the lock does not hold.
        for (p, pack) in [
            (Some("linux-arm64"), vec![]),
            (Some("../x"), vec![]),
            (None, vec![]),
            (Some("darwin-arm64"), vec![WorkerPack::Tools]),
        ] {
            assert_eq!(
                o("1.39.0", p, &pack).unwrap_err(),
                UpdateUnavailable::NoArtefact
            );
        }
    }

    #[test]
    fn the_embedded_lock_pins_a_release_with_a_digest_per_platform() {
        let version = lock_value(LOCK, "version").unwrap();
        for p in PLATFORMS {
            assert!(offer(version, Some(p), &[]).is_ok(), "{p}");
        }
    }
}
