//! Watched library folders (`docs/spec/library-watch.md`): a library option imports the video files
//! copied into its folders by anything but Fliks, once each file is complete.
pub mod body;
pub mod fstype;
mod notify;
mod routes;
mod service;
pub mod snapshot;
mod store;
pub mod track;

pub use routes::{__path_watch_confirm, __path_watch_status, watch_confirm, watch_status};
pub use service::{Service, ended};
