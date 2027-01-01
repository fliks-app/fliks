//! Auth routes (`docs/spec/auth.md`): login, refresh, logout, register, me, pairing, stream tokens.
mod db;
mod jobs;
pub mod oidc;
pub mod passkeys;
mod password;
pub mod reset;
mod routes;
#[cfg(test)]
pub(crate) mod testing;
mod throttle;

pub(crate) use db::REFRESH_LOCK;
pub use jobs::{prune_refresh_tokens, spawn as spawn_jobs};
pub use password::{hash_password, password_matches};
pub(crate) use reset::forget as forget_reset;
pub use routes::*;
pub use throttle::LoginThrottle;
use throttle::net;
