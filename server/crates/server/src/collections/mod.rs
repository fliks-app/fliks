//! `/api/collections`: series and other collections (`docs/spec/books-api.md` A7, A8).
pub mod edit;
mod routes;
pub mod service;
pub mod write;

pub use routes::*;
