//! `ratings.*` (plugins.md rule 85): the ratings of the users who linked this plugin (`watched::linked_users`).
//! Needs `ratings:read` or `ratings:write` and a manifest `fliks` range from the release that links `ratings`.

pub use crate::bindings::fliks::plugin::ratings::{Rating, RatingPage};
use crate::host::HostError;

/// The ratings `user` made or cleared in Fliks after the cursor `after` (`RatingPage::next_after` of the previous
/// page), at most `limit`; fewer than `limit` is the end.
pub fn list(user: u32, after: u64, limit: u32) -> Result<RatingPage, HostError> {
    crate::bindings::fliks::plugin::ratings::ratings_list(user, after, limit)
}

/// `false` when nothing changed: nothing matches, or its rating there is as recent.
pub fn set(user: u32, rating: &Rating) -> Result<bool, HostError> {
    crate::bindings::fliks::plugin::ratings::rating_set(user, rating)
}
