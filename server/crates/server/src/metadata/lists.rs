//! The list routes' provider and stale-while-error cache (`provider-plugins.md` rule 44).
use super::{Metadata, Upstream};
use crate::sync::MutexExt;
use fliks_domain::{
    books::provider::{Volumes, volumes},
    external_id::{Namespace, Namespaces},
    media::kind::MediaKind,
    metadata::{language::Resolved, limiter::Priority},
};
use serde_json::Value;
use std::time::{Duration, SystemTime};

/// A stored list younger than this answers without calling the provider.
const FRESH: Duration = Duration::from_secs(3600);

/// Most copies the stale map keeps; the oldest goes first.
const STALE_CAP: usize = 512;

impl Metadata {
    /// The first available provider of the kind's order that serves lists.
    pub fn lister(&self, kind: MediaKind) -> Option<Namespace> {
        self.pick(None, self.order(kind), |p| p.has_lists(kind))
    }

    /// `name` of `id` for `kind`, except `discover`: a copy younger than [`FRESH`] answers without a call,
    /// and the last good copy answers when the live call fails.
    pub async fn list(
        &self,
        id: Namespace,
        kind: MediaKind,
        name: &str,
        params: &[(String, String)],
        lang: &Resolved,
        p: Priority,
    ) -> Result<Value, (Namespace, Upstream)> {
        if name == "discover" {
            return self
                .of(id)
                .list(kind, name, params, lang, p)
                .await
                .map_err(|e| (id, e));
        }
        let key = format!(
            "{}:{name}:{}:{params:?}:{}:{}",
            id.as_str(),
            kind.as_str(),
            lang.tmdb_locale,
            lang.region
        );
        self.fresh_or_stale(key, self.of(id).list(kind, name, params, lang, p))
            .await
            .map_err(|e| (id, e))
    }

    /// `call` unless a copy of `key` younger than [`FRESH`] exists; its answer replaces the copy, and the last
    /// good copy answers when it fails.
    pub(crate) async fn fresh_or_stale(
        &self,
        key: String,
        call: impl Future<Output = Result<Value, Upstream>>,
    ) -> Result<Value, Upstream> {
        // Off with the search cache, so a parity run counts every provider call.
        let fresh = super::search_cache::enabled()
            .then(|| {
                let stale = self.stale.lock_clean();
                let (at, v) = stale.get(&key)?;
                at.elapsed().is_ok_and(|age| age < FRESH).then(|| v.clone())
            })
            .flatten();
        if let Some(v) = fresh {
            return Ok(v);
        }
        match call.await {
            Ok(v) => {
                let mut stale = self.stale.lock_clean();
                while stale.len() >= STALE_CAP && !stale.contains_key(&key) {
                    let Some(oldest) = stale
                        .iter()
                        .min_by_key(|(_, (at, _))| *at)
                        .map(|(k, _)| k.clone())
                    else {
                        break;
                    };
                    stale.remove(&oldest);
                }
                stale.insert(key, (SystemTime::now(), v.clone()));
                Ok(v)
            }
            Err(e) => match self.stale.lock_clean().get(&key) {
                Some((_, v)) => {
                    tracing::warn!("{key} unavailable, serving last cached copy");
                    Ok(v.clone())
                }
                None => Err(e),
            },
        }
    }

    /// The volumes of the series `id` of `ns`, listed by the plugin that declares `ns`; an unavailable or
    /// absent plugin is an outage.
    pub async fn series_listing(
        &self,
        known: &Namespaces,
        ns: Namespace,
        id: &str,
        lang: &Resolved,
        p: Priority,
    ) -> Result<Volumes, Upstream> {
        let plugin = self
            .plugin_of(ns)
            .filter(|k| self.available(*k))
            .ok_or_else(|| Upstream::outage("no provider lists this series"))?;
        let id = known
            .normalize(ns, id)
            .ok_or_else(|| Upstream::new(Some(404), "not a series id"))?;
        let params = [
            ("namespace".to_owned(), ns.as_str().to_owned()),
            ("id".to_owned(), id),
        ];
        let list = self
            .list(plugin, MediaKind::Book, "series", &params, lang, p)
            .await
            .map_err(|(_, e)| e)?;
        let list = list.as_array().map_or(&[][..], Vec::as_slice);
        Ok(volumes(list, known, plugin))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metadata::{Call, Credits, MetadataProvider, PersonDetails, Search};
    use fliks_domain::metadata::limiter::Limits;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    };

    /// A TMDB-keyed provider whose lists fail on demand, counting its calls.
    struct Lists(AtomicBool, AtomicUsize);

    impl MetadataProvider for Lists {
        fn id(&self) -> Namespace {
            Namespace::TMDB
        }
        fn supports(&self, _: MediaKind) -> bool {
            true
        }
        fn has_persons(&self) -> bool {
            false
        }
        fn limits(&self) -> Limits {
            Limits {
                rate_per_sec: 1.0,
                burst: 1,
                daily_quota: None,
                background_share: 0.75,
            }
        }
        fn has_lists(&self, _: MediaKind) -> bool {
            true
        }
        fn list<'a>(
            &'a self,
            _: MediaKind,
            name: &'a str,
            _: &'a [(String, String)],
            _: &'a Resolved,
            _: Priority,
        ) -> Call<'a, Value> {
            Box::pin(async move {
                self.1.fetch_add(1, Ordering::SeqCst);
                if self.0.load(Ordering::SeqCst) {
                    Err(Upstream::new(Some(503), "down"))
                } else {
                    Ok(serde_json::json!([{ "title": name }]))
                }
            })
        }
        fn search<'a>(
            &'a self,
            _: &'a Search<'a>,
            _: &'a Resolved,
            _: Priority,
        ) -> Call<'a, Vec<Value>> {
            unreachable!()
        }
        fn fetch_work<'a>(
            &'a self,
            _: MediaKind,
            _: &'a str,
            _: &'a Resolved,
            _: Priority,
        ) -> Call<'a, Value> {
            unreachable!()
        }
        fn fetch_children<'a>(
            &'a self,
            _: MediaKind,
            _: &'a str,
            _: Option<u32>,
            _: &'a Resolved,
            _: Priority,
        ) -> Call<'a, Vec<Value>> {
            unreachable!()
        }
        fn child_stubs<'a>(
            &'a self,
            _: MediaKind,
            _: &'a str,
            _: &'a Resolved,
            _: Priority,
        ) -> Call<'a, Vec<Value>> {
            unreachable!()
        }
        fn find_by<'a>(
            &'a self,
            _: Namespace,
            _: &'a str,
            _: &'a Resolved,
            _: Priority,
        ) -> Call<'a, Option<(String, MediaKind)>> {
            unreachable!()
        }
        fn fetch_person<'a>(
            &'a self,
            _: &'a str,
            _: &'a Resolved,
            _: Priority,
        ) -> Call<'a, PersonDetails> {
            unreachable!()
        }
        fn person_credits<'a>(
            &'a self,
            _: &'a str,
            _: &'a Resolved,
            _: Priority,
        ) -> Call<'a, Credits> {
            unreachable!()
        }
    }

    #[tokio::test]
    async fn a_fresh_list_skips_the_provider_and_a_failed_one_serves_its_last_copy() {
        let pool = sqlx::PgPool::connect_lazy("postgres://unused").unwrap();
        let md = Metadata::new(pool);
        let down = Arc::new(Lists(AtomicBool::new(false), AtomicUsize::new(0)));
        md.add_plugin(down.clone());
        let lang = fliks_domain::metadata::language::resolve(None, None);
        let ask = |name: &'static str, params: Vec<(String, String)>| {
            let (md, lang) = (&md, &lang);
            async move {
                md.list(
                    Namespace::TMDB,
                    MediaKind::Movie,
                    name,
                    &params,
                    lang,
                    Priority::Interactive,
                )
                .await
            }
        };
        let day = vec![("window".to_owned(), "day".to_owned())];
        ask("trending", day.clone()).await.unwrap();
        ask("trending", day.clone()).await.unwrap();
        assert_eq!(down.1.load(Ordering::SeqCst), 1, "the fresh copy answered");
        ask("discover", vec![]).await.unwrap();
        ask("discover", vec![]).await.unwrap();
        assert_eq!(down.1.load(Ordering::SeqCst), 3, "discover is never stored");
        down.0.store(true, Ordering::SeqCst);
        for (at, _) in md.stale.lock_clean().values_mut() {
            *at -= FRESH;
        }
        assert_eq!(ask("trending", day).await.unwrap()[0]["title"], "trending");
        let week = vec![("window".to_owned(), "week".to_owned())];
        assert!(ask("trending", week).await.is_err(), "another key is cold");
        assert!(ask("discover", vec![]).await.is_err());
    }

    #[tokio::test]
    async fn the_stale_map_drops_its_oldest_copy_at_the_cap() {
        let pool = sqlx::PgPool::connect_lazy("postgres://unused").unwrap();
        let md = Metadata::new(pool);
        md.add_plugin(Arc::new(Lists(AtomicBool::new(false), AtomicUsize::new(0))));
        let lang = fliks_domain::metadata::language::resolve(None, None);
        for n in 0..STALE_CAP + 3 {
            let params = vec![("page".to_owned(), n.to_string())];
            md.list(
                Namespace::TMDB,
                MediaKind::Movie,
                "popular",
                &params,
                &lang,
                Priority::Interactive,
            )
            .await
            .unwrap();
        }
        let stale = md.stale.lock_clean();
        assert_eq!(stale.len(), STALE_CAP);
        assert!(!stale.keys().any(|k| k.contains(r#"("page", "0")"#)));
    }
}
