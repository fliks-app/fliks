//! `watched.*` (plugins.md rule 81): the completions of the users who linked this plugin.
//! Needs `watched:read` or `watched:write` and a manifest `fliks` range from the release that links `watched`.

pub use crate::bindings::fliks::plugin::watched::{WatchPage, WatchPlay};
use crate::host::HostError;

impl WatchPlay {
    /// The id this play carries in `provider` (`tmdb`, `tvdb`, `imdb`).
    pub fn id(&self, provider: &str) -> Option<&str> {
        let found = self.ids.iter().find(|i| i.provider == provider);
        found.map(|i| i.value.as_str())
    }

    /// The id of the episode itself in `provider` (`tmdb`, `tvdb`, `imdb`).
    pub fn episode_id(&self, provider: &str) -> Option<&str> {
        let found = self.episode_ids.iter().find(|i| i.provider == provider);
        found.map(|i| i.value.as_str())
    }
}

/// The users who linked this plugin.
pub fn linked_users() -> Result<Vec<u32>, HostError> {
    crate::bindings::fliks::plugin::watched::linked_users()
}

/// The core's completions of `user` after history id `after` (`WatchPage::next_after_id` of the previous page),
/// at most `limit`; fewer plays than `limit` is the end.
pub fn list(user: u32, after: u64, limit: u32) -> Result<WatchPage, HostError> {
    crate::bindings::fliks::plugin::watched::watched_list(user, after, limit)
}

/// `false` when nothing changed: no title matches, or it is already completed at that instant or later.
pub fn set(user: u32, play: &WatchPlay) -> Result<bool, HostError> {
    crate::bindings::fliks::plugin::watched::watched_set(user, play)
}
