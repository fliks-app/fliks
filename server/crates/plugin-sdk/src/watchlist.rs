//! `watchlist.*` (plugins.md rule 87): a list of titles as a playlist of a user who linked this plugin, and requests
//! made as that user. Needs `watchlist:write` and a manifest `fliks` range from the release that links `watchlist`.

pub use crate::bindings::fliks::plugin::watchlist::{RequestOutcome, WatchTitle};
use crate::host::HostError;

/// Mirrors `titles` into the playlist `name`; one bool per title, whether a library the user can open holds it.
pub fn set(user: u32, name: &str, titles: &[WatchTitle]) -> Result<Vec<bool>, HostError> {
    crate::bindings::fliks::plugin::watchlist::watchlist_set(user, name, titles)
}

/// Asks for one title as the user: only when they chose so, and once per title.
pub fn request(user: u32, title: &WatchTitle) -> Result<RequestOutcome, HostError> {
    crate::bindings::fliks::plugin::watchlist::watchlist_request(user, title)
}
