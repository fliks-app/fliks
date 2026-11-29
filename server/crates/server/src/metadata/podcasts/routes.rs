//! Podcast hits (`docs/spec/podcasts.md`).
use crate::{
    http::AppError,
    metadata::{books::routes::unknown_provider, hit_core},
    state::AppState,
};
use fliks_domain::{
    external_id::{Namespace, Namespaces},
    media::kind::MediaKind,
    podcasts::provider,
};
use serde_json::{Value, json};

/// A registered provider that supports podcasts.
pub(crate) fn podcast_provider(st: &AppState, name: &str) -> Result<Namespace, AppError> {
    st.namespaces()
        .parse(name)
        .filter(|p| {
            st.metadata
                .get(*p)
                .is_some_and(|x| x.supports(MediaKind::Podcast))
        })
        .ok_or_else(|| unknown_provider(name))
}

/// A hit as a card; `None` for one with no id or title, or an id the namespace refuses.
pub(crate) fn hit(known: &Namespaces, p: Namespace, v: &Value) -> Option<Value> {
    let s = provider::show(v).ok()?;
    let id = known.normalize(p, &s.external_id)?;
    let mut h = hit_core(
        p,
        &id,
        MediaKind::Podcast,
        &s.title,
        None,
        s.poster_url.as_deref(),
    );
    for (k, v) in [
        ("author", json!(s.author)),
        ("overview", json!(s.overview)),
        ("episodeCount", json!(s.episode_count)),
        ("language", json!(s.language)),
    ] {
        h.insert(k.into(), v);
    }
    Some(Value::Object(h))
}
