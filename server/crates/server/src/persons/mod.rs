//! `/api/persons/*` (`docs/spec/persons.md`): person search, detail with a lazy provider refresh, provider credits.
mod edit;
mod routes;
pub mod service;

pub(crate) use edit::assert_credited;
pub use edit::{__path_patch_metadata, patch_metadata};
pub use routes::*;
