//! `/api/requests/*`, `/api/auto-approval-rules/*` and the request lifecycle (`docs/spec/requests.md`).
mod db;
pub(crate) use db::{IN_FLIGHT, link_if_unlinked, lock_titles, lock_user_quota};
#[cfg(test)]
mod book_tests;
pub(crate) mod dto;
pub(crate) mod flow;
mod lifecycle;
mod routes;
pub(crate) mod series;
mod timeline;
pub use timeline::timeline;
mod rules;
#[cfg(test)]
mod series_tests;
pub mod services;
#[cfg(test)]
mod tests;
#[cfg(test)]
pub(crate) mod track_tests;

use crate::{events::ExternalId, state::AppState};
use axum::{
    Router,
    routing::{get, post},
};
use fliks_domain::{external_id::Namespace, media::kind::MediaKind};

pub use lifecycle::{Lifecycle, MediaRef, spawn, spawn_reconcile};
pub use routes::*;
pub use rules::{
    __path_rule_create, __path_rule_get, __path_rule_list, __path_rule_remove, __path_rule_update,
    rule_create, rule_get, rule_list, rule_remove, rule_update,
};

/// A failure of a service owned by another module, with the HTTP status it answers.
#[derive(Debug, Clone)]
pub struct PortError {
    pub status: u16,
    pub message: String,
}

/// The title a request names: its kind and an id of a provider whose ids are unique per kind (rule 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitleKey {
    pub media_type: MediaKind,
    pub provider: Namespace,
    pub external_id: String,
}

impl TitleKey {
    pub fn tmdb(media_type: MediaKind, tmdb_id: i32) -> Self {
        Self {
            media_type,
            provider: Namespace::TMDB,
            external_id: tmdb_id.to_string(),
        }
    }

    pub fn refs(&self) -> Vec<ExternalId> {
        vec![ExternalId {
            provider: self.provider.as_str().into(),
            value: self.external_id.clone(),
        }]
    }
}

/// The TMDB facts auto-approval reads (rule 29).
#[derive(Debug, Clone, Default)]
pub struct TitleFacts {
    /// `None` when the provider serves no genres.
    pub genre_ids: Option<Vec<i32>>,
    pub year: Option<i32>,
    pub season_count: Option<i32>,
    /// The certification label and minimum age for the metadata region; `None` when the provider gives none.
    pub rating: Option<(String, Option<i16>)>,
}

/// The local `/api/images/request/<key>/...` paths of a title's art (rule 16).
#[derive(Debug, Clone, Default)]
pub struct Art {
    pub poster: Option<String>,
    pub fanart: Option<String>,
}

/// What `importFromTmdb` is asked for (rule 24); `seasons` scopes the monitoring of a series, `wants` the
/// editions of a book.
#[derive(Debug, Clone)]
pub struct ImportSpec {
    pub title: TitleKey,
    pub quality_profile_id: Option<i32>,
    pub language_profile_id: Option<i32>,
    pub library_id: Option<i32>,
    pub folder_id: Option<i32>,
    pub seasons: Option<Vec<i64>>,
    pub wants: Option<Vec<fliks_domain::media::wants::WantSpec>>,
    /// The recordings of an album request scoped to some tracks.
    pub recordings: Option<Vec<String>>,
    /// A series request's "follow new seasons"; `None` derives it (rule 33).
    pub monitor_new_seasons: Option<bool>,
    /// `Background` once the answer is gone: the provider's rate limit is then waited out.
    pub prio: fliks_domain::metadata::limiter::Priority,
}

/// The media a delete request removed: its title, the folder to purge when it has one, and the media
/// lock that stays held until that folder is gone.
pub struct Removed {
    pub title: String,
    pub disk_paths: Vec<crate::ingest::fsx::Removal>,
    pub lock: tokio::sync::OwnedMutexGuard<()>,
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/requests", get(routes::list).post(routes::create))
        .route("/api/requests/allowance", get(routes::allowance))
        .route("/api/requests/auto-approval", get(routes::auto_approval))
        .route("/api/requests/title-state", get(routes::title_state))
        .route(
            "/api/requests/{id}",
            get(routes::get_one)
                .patch(routes::update)
                .delete(routes::remove),
        )
        .route("/api/requests/{id}/approve", post(routes::approve))
        .route("/api/requests/{id}/decline", post(routes::decline))
        .route(
            "/api/requests/{id}/watch",
            post(routes::watch).delete(routes::unwatch),
        )
        .route(
            "/api/requests/{id}/comments",
            get(routes::comments_list).post(routes::comment_create),
        )
        .route(
            "/api/requests/comments/{commentId}",
            axum::routing::delete(routes::comment_remove),
        )
        .route(
            "/api/auto-approval-rules",
            get(rules::rule_list).post(rules::rule_create),
        )
        .route(
            "/api/auto-approval-rules/{id}",
            get(rules::rule_get)
                .put(rules::rule_update)
                .delete(rules::rule_remove),
        )
}

/// A request of a book or an album names its work by id and wishes it per want, not per profile.
pub(crate) fn is_work(kind: fliks_domain::media::kind::MediaKind) -> bool {
    matches!(
        kind,
        fliks_domain::media::kind::MediaKind::Book | fliks_domain::media::kind::MediaKind::Album
    )
}
