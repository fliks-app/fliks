//! The access policy of roles and users: content age, playback and download limits (`roles.md` rules 17-21).
pub mod downloads;
pub mod policy;
pub mod share;

pub use policy::{Limits, LimitsPatch, Policy, policy};
