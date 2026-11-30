//! `/api/media` routes: reads (`media-query.md`) and writes (`media-write.md`).
pub(crate) mod aggregates;
pub(crate) mod books;
mod calendar;
pub(crate) mod comics;
pub mod details;
pub mod editions;
pub mod external_ids;
pub(crate) mod facets;
pub mod field_sources;
pub mod hydrate;
pub mod items;
pub(crate) mod list;
pub(crate) mod music;
pub(crate) mod params;
pub(crate) mod podcasts;
mod related;
mod routes;
pub mod service;
mod streams;
mod tracking;
pub mod wants;
pub(crate) mod watched;
pub mod write;

pub use routes::*;
pub use write::*;
