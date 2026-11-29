//! Podcast providers (`docs/spec/podcasts.md`): reads, the write shared by import and refresh, hits
//! and the `PodcastRefresh` job.
mod apply;
pub mod refresh;
pub mod routes;

pub use apply::{refresh as refresh_show, write};

use super::{MetaError, Upstream, fail, unavailable};
use crate::{http::AppError, state::AppState};
use fliks_domain::{
    external_id::Namespace,
    media::kind::MediaKind,
    metadata::{language::Resolved, limiter::Priority},
    podcasts::provider::{self, Episode, Show},
};

/// A show and its checked episodes, as the provider answered them.
pub struct Fetched {
    pub show: Show,
    pub episodes: Vec<Episode>,
}

pub(crate) fn meta_fail(p: Namespace, e: MetaError) -> AppError {
    match e {
        MetaError::Upstream(e) => fail(p, &e, true),
        MetaError::Db(e) => e.into(),
    }
}

/// The show and the episodes of `id`; a show that breaks the record rules fails the read, an
/// episode that does is dropped.
pub async fn fetch(
    st: &AppState,
    ns: Namespace,
    id: &str,
    lang: &Resolved,
    prio: Priority,
) -> Result<Fetched, AppError> {
    if !st.metadata.available(ns) {
        return Err(unavailable(
            "request",
            ns,
            &Upstream::new(None, "the provider is unavailable"),
        ));
    }
    let kind = MediaKind::Podcast;
    let record = st
        .metadata
        .work(ns, kind, id, lang, prio)
        .await
        .map_err(|e| meta_fail(ns, e))?;
    let show = provider::show(&record).map_err(|why| {
        unavailable(
            "request",
            ns,
            &Upstream::new(None, format!("malformed show record: {why}")),
        )
    })?;
    let children = st
        .metadata
        .children(ns, kind, id, None, lang, prio)
        .await
        .map_err(|e| meta_fail(ns, e))?;
    let got = provider::episodes(&children);
    if got.invalid + got.repeats > 0 {
        tracing::warn!(
            "{ns} show {id}: {} episodes dropped ({}), {} repeated",
            got.invalid,
            got.first_reason.unwrap_or("none"),
            got.repeats
        );
    }
    Ok(Fetched {
        show,
        episodes: got.kept,
    })
}
