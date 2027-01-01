//! `health.issues-set` (plugins.md rule 88): what the plugin finds broken, for the core's health checks.
//! Needs the scope `events:emit` and a manifest `fliks` range from the release that links `health`.

pub use crate::bindings::fliks::plugin::health::Issue;
use crate::host::HostError;

impl Issue {
    /// `text_key` names an entry of the manifest `i18n`.
    pub fn new(key: &str, text_key: &str) -> Self {
        Self {
            key: key.into(),
            text_key: text_key.into(),
            params: vec![],
            link: None,
        }
    }

    pub fn param(mut self, name: &str, value: impl ToString) -> Self {
        self.params.push((name.into(), value.to_string()));
        self
    }

    /// An in-app path where the admin can act.
    pub fn link(mut self, path: &str) -> Self {
        self.link = Some(path.into());
        self
    }
}

/// Replaces the plugin's open issues; an empty list closes them all.
pub fn issues_set(issues: &[Issue]) -> Result<(), HostError> {
    crate::bindings::fliks::plugin::health::issues_set(issues)
}
