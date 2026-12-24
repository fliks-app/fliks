//! Environment configuration; defaults and parsing follow `docs/spec/config.md`.
use crate::auth_token::{positive_int_or, ttl_secs};
use sqlx::postgres::PgConnectOptions;
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;

const DEFAULT_PORT: u16 = 4849;
const DEFAULT_JWT_EXPIRATION_SECS: u64 = 3600;
const DEFAULT_STREAM_TOKEN_TTL_SECS: u64 = 6 * 3600;
const DEFAULT_REFRESH_TOKEN_TTL_DAYS: i64 = 60;

/// A value that must not reach a log through `{:?}`.
#[derive(Clone)]
pub struct Secret(String);

impl Secret {
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(..)")
    }
}

#[derive(Debug, Clone)]
pub struct Config {
    pub port: u16,
    /// `FLIKS_PUBLIC_PORT`: the port of the engine's public listener, which forwards to `port`.
    pub public_port: Option<u16>,
    /// `FLIKS_BIND`: listen address, 0.0.0.0 unless set (the image sets loopback).
    pub bind: IpAddr,
    pub db: PgConnectOptions,
    /// The pool's password, for `pg_dump` / `psql` (`PgConnectOptions` has no getter).
    pub db_password: Secret,
    pub cors_origin: Option<String>,
    pub serve_static_path: Option<PathBuf>,
    pub cast_dir: PathBuf,
    pub conf_dir: Option<PathBuf>,
    /// `FLIKS_PUSH_RELAY_URL`: the push relay of development builds and forks; the official one when unset.
    pub push_relay_url: Option<String>,
    /// `FLIKS_PLEX_TV_URL`: where the Plex import asks for users' tokens; `https://plex.tv` when unset.
    pub plex_tv_url: Option<String>,
    /// `FLIKS_SETUP_CODE`: asked by `POST /api/auth/setup`; anyone may create the first admin when unset.
    pub setup_code: Option<Secret>,
    /// `FLIKS_BROWSE_ROOT`: where the folder picker opens; the filesystem's root when unset.
    pub browse_root: Option<PathBuf>,
    pub jwt_secret: Option<String>,
    /// `JWT_EXPIRATION` in whole seconds (`ms()` grammar, unitless is milliseconds).
    pub jwt_ttl_secs: u64,
    pub stream_token_ttl_secs: u64,
    pub refresh_token_ttl_days: i64,
    pub engine_url: String,
    pub engine_token: String,
}

impl Config {
    /// The server's own listeners: its API, the engine's public gateway and control plane, and Postgres.
    pub fn own_ports(&self) -> std::sync::Arc<[u16]> {
        let engine = reqwest::Url::parse(&self.engine_url)
            .ok()
            .and_then(|u| u.port_or_known_default());
        [
            Some(self.port),
            self.public_port,
            engine,
            Some(self.db.get_port()),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    pub fn from_env() -> Self {
        Self::from_lookup(|k| std::env::var(k).ok())
    }

    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Self {
        let text = |k: &str| {
            get(k)
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
        };
        // `Number(x) || default`: unparsable and 0 fall back.
        let number = |k: &str, default: u16| {
            get(k)
                .and_then(|v| v.trim().parse().ok())
                .filter(|n| *n != 0)
                .unwrap_or(default)
        };
        let port = number("PORT", DEFAULT_PORT);
        let db_password = get("DB_PASSWORD").unwrap_or_else(|| "fliks".into());
        let db = PgConnectOptions::new_without_pgpass()
            .host(&get("DB_HOST").unwrap_or_else(|| "localhost".into()))
            .port(
                get("DB_PORT")
                    .and_then(|v| v.trim().parse().ok())
                    .unwrap_or(5432),
            )
            .username(&get("DB_USERNAME").unwrap_or_else(|| "fliks".into()))
            .password(&db_password)
            .database(&get("DB_NAME").unwrap_or_else(|| "fliks".into()));
        let bind = get("FLIKS_BIND")
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED));
        Self {
            port,
            public_port: get("FLIKS_PUBLIC_PORT")
                .and_then(|v| v.trim().parse().ok())
                .filter(|n| *n != 0),
            bind,
            db,
            db_password: Secret(db_password),
            cors_origin: text("CORS_ORIGIN"),
            serve_static_path: text("SERVE_STATIC_PATH").map(PathBuf::from),
            cast_dir: text("FLIKS_CAST_DIR").map_or_else(|| "public".into(), PathBuf::from),
            conf_dir: text("FLIKS_CONF_DIR").map(PathBuf::from),
            push_relay_url: text("FLIKS_PUSH_RELAY_URL"),
            plex_tv_url: text("FLIKS_PLEX_TV_URL"),
            setup_code: text("FLIKS_SETUP_CODE").map(Secret),
            browse_root: text("FLIKS_BROWSE_ROOT").map(PathBuf::from),
            jwt_secret: get("JWT_SECRET").filter(|v| !v.is_empty()),
            jwt_ttl_secs: ttl_secs(
                "JWT_EXPIRATION",
                get("JWT_EXPIRATION").as_deref(),
                DEFAULT_JWT_EXPIRATION_SECS,
            ),
            stream_token_ttl_secs: ttl_secs(
                "STREAM_TOKEN_TTL",
                get("STREAM_TOKEN_TTL").as_deref(),
                DEFAULT_STREAM_TOKEN_TTL_SECS,
            ),
            refresh_token_ttl_days: positive_int_or(
                get("REFRESH_TOKEN_TTL_DAYS").as_deref(),
                DEFAULT_REFRESH_TOKEN_TTL_DAYS,
            ),
            engine_url: get("FLIKS_ENGINE_URL").unwrap_or_default(),
            engine_token: get("FLIKS_ENGINE_TOKEN").unwrap_or_default(),
        }
    }
}

pub fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).expect("os rng");
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn cfg(pairs: &[(&str, &str)]) -> Config {
        let m: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        Config::from_lookup(|k| m.get(k).cloned())
    }

    #[test]
    fn defaults() {
        let c = cfg(&[]);
        assert_eq!(c.port, 4849);
        assert_eq!(c.db.get_host(), "localhost");
        assert_eq!(c.db.get_port(), 5432);
        assert_eq!(c.db.get_username(), "fliks");
        assert!(c.cors_origin.is_none() && c.jwt_secret.is_none());
        assert_eq!(
            (
                c.jwt_ttl_secs,
                c.stream_token_ttl_secs,
                c.refresh_token_ttl_days
            ),
            (3600, 21_600, 60)
        );
    }

    #[test]
    fn token_lifetimes_use_the_ms_grammar() {
        let c = cfg(&[
            ("JWT_EXPIRATION", "3600"),
            ("STREAM_TOKEN_TTL", "2 days"),
            ("REFRESH_TOKEN_TTL_DAYS", "14"),
        ]);
        assert_eq!(
            (
                c.jwt_ttl_secs,
                c.stream_token_ttl_secs,
                c.refresh_token_ttl_days
            ),
            (3, 172_800, 14)
        );
        assert_eq!(cfg(&[("JWT_EXPIRATION", "15m")]).jwt_ttl_secs, 900);
    }

    #[test]
    fn port_falls_back_like_number_or_default() {
        assert_eq!(cfg(&[("PORT", "abc")]).port, 4849);
        assert_eq!(cfg(&[("PORT", "0")]).port, 4849);
        assert_eq!(cfg(&[("PORT", "3001")]).port, 3001);
    }

    #[test]
    fn public_port_is_unset_unless_a_valid_port_is_given() {
        assert_eq!(cfg(&[]).public_port, None);
        assert_eq!(cfg(&[("FLIKS_PUBLIC_PORT", "abc")]).public_port, None);
        assert_eq!(
            cfg(&[("FLIKS_PUBLIC_PORT", "4848")]).public_port,
            Some(4848)
        );
    }

    #[test]
    fn the_engine_gateway_port_is_one_of_the_servers_own() {
        let c = cfg(&[
            ("PORT", "4849"),
            ("FLIKS_PUBLIC_PORT", "4848"),
            ("FLIKS_ENGINE_URL", "http://127.0.0.1:7400"),
        ]);
        let ports = c.own_ports();
        for p in [4848, 4849, 7400, 5432] {
            assert!(ports.contains(&p), "{p} in {ports:?}");
        }
    }

    #[test]
    fn bind_defaults_to_all_interfaces_and_the_env_overrides() {
        assert_eq!(cfg(&[]).bind.to_string(), "0.0.0.0");
        assert_eq!(
            cfg(&[("FLIKS_BIND", "127.0.0.1")]).bind.to_string(),
            "127.0.0.1"
        );
        assert_eq!(cfg(&[("FLIKS_BIND", "nope")]).bind.to_string(), "0.0.0.0");
    }

    #[test]
    fn empty_values_are_unset() {
        let c = cfg(&[("JWT_SECRET", ""), ("CORS_ORIGIN", " ")]);
        assert!(c.jwt_secret.is_none() && c.cors_origin.is_none());
    }
}
