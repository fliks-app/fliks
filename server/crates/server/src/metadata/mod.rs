//! The provider registry and `/api/metadata/*` (`docs/spec/metadata.md`); other domains call `Metadata` in process.
pub mod attribution;
pub mod books;
pub mod catalog;
pub mod comics;
mod credits;
mod language;
mod lists;
pub mod music;
mod orchestrator;
pub mod podcasts;
mod provider;
pub(crate) mod ratings;
mod routes;
#[cfg(any(test, feature = "test-seams"))]
pub mod scene_stub;
mod search;
mod search_cache;
pub mod service;
mod types;

pub(crate) use catalog::artist_details;
pub use language::{LanguageCache, Override};
pub use orchestrator::{Key, prune_snapshots};
use provider::Absent;
pub use provider::{
    ArtistRef, Call, CandidateSlot, Discovery, EditionRef, ImageCandidate, ImageScope, LyricsHit,
    LyricsQuery, MetadataProvider, Search, Target, TrackRef,
};
pub use routes::*;
pub use search::*;
pub use types::{Credits, MetaError, PersonDetails, Upstream};

use crate::{http::AppError, sync::RwLockExt};
use axum::http::StatusCode;
use fliks_domain::{
    external_id::{Namespace, Namespaces},
    media::kind::MediaKind,
    metadata::merge::FieldOrder,
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, RwLock},
};

const ORDER_PREFIX: &str = "metadata.provider_order.";

/// The providers of provider plugins and the admin's order per kind.
#[derive(Default)]
struct Dynamic {
    providers: HashMap<Namespace, Arc<dyn MetadataProvider>>,
    /// Plugin keys in registration order: they follow the default order of their kinds.
    added: Vec<Namespace>,
    orders: HashMap<MediaKind, Vec<Namespace>>,
}

/// The providers by registry key (`metadata-orchestrator.md` rules 8-10).
pub struct Metadata {
    pub lang: LanguageCache,
    dynamic: RwLock<Dynamic>,
    db: sqlx::PgPool,
    flights: orchestrator::Flights,
    /// Last good copy of each global list and its fetch time (rule 17).
    stale: Mutex<HashMap<String, (std::time::SystemTime, serde_json::Value)>>,
    search_cache: search_cache::SearchCache,
}

impl Metadata {
    pub fn new(db: sqlx::PgPool) -> Self {
        Self {
            lang: LanguageCache::new(db.clone()),
            db,
            flights: Default::default(),
            stale: Mutex::default(),
            search_cache: Default::default(),
            dynamic: RwLock::default(),
        }
    }

    /// Registers the provider of a plugin that turned `ready`, replacing the one it registered before.
    pub fn add_plugin(&self, provider: Arc<dyn MetadataProvider>) {
        let mut d = self.dynamic.write_clean();
        let id = provider.id();
        if !d.added.contains(&id) {
            d.added.push(id);
        }
        d.providers.insert(id, provider);
        drop(d);
        self.search_cache.clear();
    }

    /// The provider of `id` and whether it is available: a plugin that went away stays, its calls fail 503.
    fn slot(&self, id: Namespace) -> Option<(bool, Arc<dyn MetadataProvider>)> {
        let p = self.dynamic.read_clean().providers.get(&id).cloned()?;
        Some((p.available(), p))
    }

    /// The first available provider, in registration order, that declares the scene capability.
    pub fn scene_provider(&self) -> Option<Arc<dyn MetadataProvider>> {
        let d = self.dynamic.read_clean();
        d.added
            .iter()
            .filter_map(|id| d.providers.get(id))
            .find(|p| p.available() && p.has_scene())
            .cloned()
    }

    /// The available providers for which `has` holds, less those listed in the setting `off_key`: the ones named
    /// by the setting `order_key` first (in that order), then the rest in registration order.
    pub async fn capable(
        &self,
        db: &sqlx::PgPool,
        order_key: &str,
        off_key: &str,
        has: impl Fn(&dyn MetadataProvider) -> bool,
    ) -> Vec<Arc<dyn MetadataProvider>> {
        let named = crate::settings::list(db, order_key).await;
        let off = crate::settings::list(db, off_key).await;
        let d = self.dynamic.read_clean();
        let ready = |id: &Namespace| {
            d.providers
                .get(id)
                .filter(|p| {
                    p.available() && has(p.as_ref()) && !off.iter().any(|n| n == p.id().as_str())
                })
                .cloned()
        };
        let mut ids: Vec<Namespace> = vec![];
        for id in named
            .iter()
            .filter_map(|n| Namespace::parse(n))
            .chain(d.added.iter().copied())
        {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        ids.iter().filter_map(ready).collect()
    }

    /// The available providers that declare `musicSearch`, in the album order.
    pub fn music_search_providers(&self) -> Vec<Namespace> {
        let order = self.order(MediaKind::Album);
        let d = self.dynamic.read_clean();
        order
            .into_iter()
            .filter(|id| {
                d.providers
                    .get(id)
                    .is_some_and(|p| p.available() && p.has_target_search(Target::All))
            })
            .collect()
    }

    /// The registry key of the plugin whose `seriesNamespaces` list `series`, available or not.
    pub fn plugin_of(&self, series: Namespace) -> Option<Namespace> {
        let d = self.dynamic.read_clean();
        d.added
            .iter()
            .find(|id| {
                d.providers[*id]
                    .series_namespaces()
                    .iter()
                    .any(|n| n == series.as_str())
            })
            .copied()
    }

    /// The available plugins that declare `seriesNamespaces`, with those namespaces: independent of the
    /// admin provider order.
    pub fn series_plugins(&self) -> Vec<(Namespace, Vec<String>)> {
        let d = self.dynamic.read_clean();
        d.added
            .iter()
            .filter_map(|id| {
                let p = d.providers.get(id).filter(|p| p.available())?;
                let own = p.series_namespaces();
                (!own.is_empty()).then(|| (*id, own.to_vec()))
            })
            .collect()
    }

    /// The provider registered under `id`, available or not.
    pub fn get(&self, id: Namespace) -> Option<Arc<dyn MetadataProvider>> {
        self.slot(id).map(|(_, p)| p)
    }

    /// A provider `resolve` returned; one that is not registered answers every call 503.
    pub fn of(&self, id: Namespace) -> Arc<dyn MetadataProvider> {
        self.get(id).unwrap_or_else(|| Arc::new(Absent(id)))
    }

    pub fn available(&self, id: Namespace) -> bool {
        self.slot(id).is_some_and(|(on, _)| on)
    }

    /// The providers of `kind`, first to last: the admin's setting, else the default order then the plugins.
    pub fn order(&self, kind: MediaKind) -> Vec<Namespace> {
        let d = self.dynamic.read_clean();
        if let Some(o) = d.orders.get(&kind) {
            return o.clone();
        }
        let mut order = FieldOrder::new(kind, &[]).providers().to_vec();
        let plugins: Vec<_> = d
            .added
            .iter()
            .filter(|p| !order.contains(p) && d.providers[*p].supports(kind))
            .copied()
            .collect();
        order.extend(plugins);
        order
    }

    /// The first available provider of `order` that `wanted` accepts, the one named first.
    fn pick(
        &self,
        name: Option<&str>,
        order: Vec<Namespace>,
        wanted: impl Fn(&dyn MetadataProvider) -> bool,
    ) -> Option<Namespace> {
        let usable = |p: &Namespace| self.available(*p) && wanted(&*self.of(*p));
        name.and_then(Namespace::parse)
            .filter(usable)
            .or_else(|| order.into_iter().find(usable))
    }

    /// The providers that may describe people: every kind's order, each provider once.
    fn person_order(&self) -> Vec<Namespace> {
        let mut all = vec![];
        for p in MediaKind::ALL.into_iter().flat_map(|k| self.order(k)) {
            if !all.contains(&p) {
                all.push(p);
            }
        }
        all
    }

    /// The available providers of the kind's order that support it.
    pub fn serving(&self, kind: MediaKind) -> Vec<Namespace> {
        self.order(kind)
            .into_iter()
            .filter(|p| self.available(*p) && self.of(*p).supports(kind))
            .collect()
    }

    /// The named provider iff it is available and supports `kind`, else the first of the kind's order.
    pub fn resolve(&self, name: Option<&str>, kind: MediaKind) -> Option<Namespace> {
        self.pick(name, self.order(kind), |p| p.supports(kind))
    }

    /// The first of `names` that is available and supports `kind`: a library's preference for it.
    pub fn first_serving(&self, names: &[String], kind: MediaKind) -> Option<Namespace> {
        names
            .iter()
            .filter_map(|n| Namespace::parse(n))
            .find(|p| self.available(*p) && self.of(*p).supports(kind))
    }

    /// The providers that answer ids of `ns`: an ASIN is Audible's and Audnexus's, an ISBN the
    /// edition read of the book providers whose manifests declare it.
    fn owners(ns: Namespace) -> Vec<Namespace> {
        match ns {
            Namespace::ASIN => vec![Namespace::AUDIBLE, Namespace::AUDNEXUS],
            Namespace::ISBN => vec![
                Namespace::OPENLIBRARY,
                Namespace::BNF,
                Namespace::GOOGLEBOOKS,
            ],
            ns => vec![ns],
        }
    }

    /// Whether a registered provider serves `kind` under the id namespace `ns`.
    pub fn serves(&self, ns: Namespace, kind: MediaKind) -> bool {
        Self::owners(ns)
            .into_iter()
            .any(|p| self.get(p).is_some_and(|x| x.supports(kind)))
    }

    /// Whether a provider answering ids of `ns` is available.
    pub fn answers(&self, ns: Namespace) -> bool {
        Self::owners(ns).into_iter().any(|p| self.available(p))
    }

    /// The named provider iff it is available.
    pub fn named(&self, name: Option<&str>) -> Option<Namespace> {
        name.and_then(Namespace::parse)
            .filter(|p| self.available(*p))
    }

    /// The named provider (TMDB when unnamed): 400 when unknown, 503 naming it when not available.
    pub fn require(&self, known: &Namespaces, name: Option<&str>) -> Result<Namespace, AppError> {
        let name = name.unwrap_or(Namespace::TMDB.as_str());
        let ns = known
            .parse(name)
            .ok_or_else(|| AppError::bad_request(format!("Unknown provider: {name}")))?;
        match self.answers(ns) {
            true => Ok(ns),
            false => Err(AppError::with_message(
                StatusCode::SERVICE_UNAVAILABLE,
                format!("The {} provider is not available", ns.as_str()),
            )),
        }
    }

    /// The first other provider, over the orders of every kind, that is available and describes people.
    pub fn person_fallback(&self, id: Namespace) -> Option<Namespace> {
        let order = self.person_order();
        self.pick(
            None,
            order.into_iter().filter(|o| *o != id).collect(),
            |p| p.has_persons(),
        )
    }

    /// The available providers of `kind` that describe the people of `ns`: the one keyed by `ns` first (it
    /// holds the whole record), then the others in the kind's order (they fill what it lacks).
    pub fn person_providers(&self, kind: MediaKind, ns: Namespace) -> Vec<Namespace> {
        let mut order = self.serving(kind);
        order.sort_by_key(|p| *p != ns);
        order.retain(|p| self.of(*p).serves_persons_of(kind, ns));
        order
    }

    /// Reads `metadata.provider_order.<kind>` of every kind; an entry that names no known provider is skipped.
    pub async fn load_orders(&self, known: &Namespaces) -> sqlx::Result<()> {
        let rows = crate::settings::with_prefix(&self.db, ORDER_PREFIX).await?;
        let orders = rows
            .into_iter()
            .filter_map(|(k, v)| {
                let kind = MediaKind::parse(k.strip_prefix(ORDER_PREFIX)?)?;
                let names: Vec<String> = serde_json::from_str(&v?).ok()?;
                let mut order: Vec<Namespace> = vec![];
                for p in names.iter().filter_map(|n| known.parse(n)) {
                    if !order.contains(&p) {
                        order.push(p);
                    }
                }
                Some((kind, order))
            })
            .collect();
        self.dynamic.write_clean().orders = orders;
        self.search_cache.clear();
        Ok(())
    }

    pub async fn settings_changed(&self, known: &Namespaces, keys: &[String]) {
        if keys.iter().any(|k| k.starts_with(ORDER_PREFIX))
            && let Err(e) = self.load_orders(known).await
        {
            tracing::warn!("metadata provider order not reloaded: {e}");
        }
    }
}

/// The metadata language of a library.
pub(crate) async fn library_language(
    st: &crate::state::AppState,
    library: i32,
) -> Result<fliks_domain::metadata::language::Resolved, AppError> {
    let over: (Option<String>, Option<String>) = sqlx::query_as(
        r#"SELECT "metadataLanguage", "metadataRegion" FROM libraries WHERE id = $1"#,
    )
    .bind(library)
    .fetch_one(&st.db)
    .await?;
    Ok(st
        .metadata
        .lang
        .resolve(Some(&Override {
            language: over.0,
            region: over.1,
        }))
        .await?)
}
