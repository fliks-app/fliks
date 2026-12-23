//! A provider plugin as a `MetadataProvider` (`docs/spec/provider-plugins.md`): calls on its
//! `provider` lane, errors mapped by rule 15, records validated by rule 14.
use super::outbound::Last;
use super::runtime::{
    Budget, CallError, Inst, PluginRt, State, fliks::plugin::types::ExternalId, wit_discovery,
    wit_images, wit_lyrics, wit_provider as wit,
};
use super::{Plugins, packages};
use crate::images::store::ImageSource;
use crate::metadata::{
    ArtistRef, Call, CandidateSlot, Credits, Discovery, EditionRef, ImageCandidate, ImageScope,
    LyricsHit, LyricsQuery, MetadataProvider, PersonDetails, Search, Target, TrackRef, Upstream,
};
use fliks_domain::{
    comics::provider as comics,
    external_id::{ExternalProvider, Namespace},
    media::kind::MediaKind,
    metadata::{
        language::Resolved,
        limiter::{Limits, Priority},
    },
    music::{
        discovery::{self, SimilarArtist, TopTrack},
        provider as music,
    },
    plugins::{image_ref, provider},
    podcasts::provider as podcasts,
    release::scene::Entry,
};
use futures_util::{FutureExt, future::BoxFuture};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, atomic::Ordering};
use std::time::Duration;

/// The gate of the latest request of an export, if it made one.
type Seen = Option<Last>;

/// Rule 49: a call that arrives while the provider starts waits this long for `ready`.
const READY_WAIT: Duration = Duration::from_secs(30);
/// Rule 14.
const MAX_RECORD: usize = 16 << 20;
/// Rule 14: elements of a list answer.
const MAX_LIST: usize = 10_000;
/// Rule 18a: the ids and the pairs a scene answer may hold.
const MAX_SCENE_IDS: usize = 200_000;
const MAX_SCENE_PAIRS: usize = 100_000;
/// `music.md` rule 68: the bytes of a lyrics document.
const MAX_LYRICS: usize = 1 << 20;

/// What the manifest's `provider` block says, read once.
struct Block {
    namespaces: Vec<String>,
    /// Declares a core namespace: registration allows that only to an `official` package.
    official: bool,
    kinds: Vec<(MediaKind, Vec<String>)>,
    find_by: Vec<String>,
    edition: Vec<String>,
    chapters: Vec<String>,
    series: Vec<String>,
    scene: Vec<String>,
    image_hosts: Vec<String>,
    /// `snapshotTtlSecs`: a resource it does not name is zero.
    ttl: HashMap<String, Option<Duration>>,
}

impl Block {
    fn own(&self) -> Vec<&str> {
        self.namespaces.iter().map(String::as_str).collect()
    }

    fn parse(b: &Value) -> Self {
        let strs = |v: &Value| -> Vec<String> {
            v.as_array()
                .into_iter()
                .flatten()
                .filter_map(|n| n.as_str().map(str::to_owned))
                .collect()
        };
        let namespaces: Vec<String> = b["namespaces"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|n| n["name"].as_str().map(str::to_owned))
            .collect();
        Block {
            official: namespaces
                .iter()
                .any(|n| matches!(provider::classify(n), Some(provider::Class::Core(_)))),
            namespaces,
            kinds: b["kinds"]
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(k, caps)| Some((MediaKind::parse(k)?, strs(caps))))
                .collect(),
            find_by: strs(&b["findBy"]),
            edition: strs(&b["editionNamespaces"]),
            chapters: strs(&b["chapterNamespaces"]),
            series: strs(&b["seriesNamespaces"]),
            scene: strs(&b["sceneNamespaces"]),
            image_hosts: strs(&b["imageHosts"]),
            ttl: b["snapshotTtlSecs"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(k, v)| (k.clone(), v.as_u64().map(Duration::from_secs)))
                .collect(),
        }
    }
}

pub struct PluginProvider {
    rt: Arc<PluginRt>,
    known: Arc<super::namespaces::Known>,
    key: Namespace,
    block: Block,
    gate: Arc<super::outbound::Gates>,
    /// A bundled plugin: its image hosts also cover their subdomains.
    bundled: bool,
}

fn bad(why: &str) -> Upstream {
    Upstream::new(None, format!("provider answered a malformed record: {why}"))
}

fn undeclared() -> Upstream {
    Upstream::new(Some(404), "the provider does not declare this call")
}

/// Rule 14: a JSON document of at most 16 MiB, an object or (`array`) an array.
fn parse(json: &str, array: bool) -> Result<Value, Upstream> {
    if json.len() > MAX_RECORD {
        return Err(bad("over 16 MiB"));
    }
    let v: Value = serde_json::from_str(json).map_err(|_| bad("not JSON"))?;
    if array != v.is_array() || !(v.is_array() || v.is_object()) {
        return Err(bad(if array {
            "not an array"
        } else {
            "not an object"
        }));
    }
    Ok(v)
}

fn parse_list(json: &str) -> Result<Vec<Value>, Upstream> {
    match parse(json, true)? {
        Value::Array(a) if a.len() > MAX_LIST => Err(bad("too many elements")),
        Value::Array(a) if a.iter().all(Value::is_object) => Ok(a),
        Value::Array(_) => Err(bad("an element is not an object")),
        _ => unreachable!("checked"),
    }
}

fn lang_of(l: &Resolved) -> wit::Lang {
    wit::Lang {
        language: l.iso1.to_owned(),
        region: Some(l.region.clone()).filter(|r| !r.is_empty()),
        locale: l.tmdb_locale.clone(),
    }
}

fn call_error(e: CallError) -> Upstream {
    match e {
        CallError::Unavailable(m) => Upstream::new(Some(503), format!("provider {m}")),
        CallError::Busy => Upstream::new(Some(503), "provider busy"),
        CallError::Timeout => Upstream::new(Some(504), "provider call timed out"),
        CallError::Crashed(trap) => {
            tracing::warn!("provider call trapped: {trap}");
            Upstream::new(None, "provider crashed")
        }
        CallError::Guest(m) => Upstream::new(None, m),
    }
}

impl PluginProvider {
    /// The provider of a plugin, keyed by its first declared namespace; `None` when it has none.
    pub fn new(
        rt: Arc<PluginRt>,
        known: Arc<super::namespaces::Known>,
        bundled: bool,
    ) -> Option<Self> {
        let b = rt.manifest.get("provider")?;
        let block = Block::parse(b);
        let key = known.get().parse(block.namespaces.first()?)?;
        let gate = rt.sh.gate.clone()?;
        Some(Self {
            rt,
            known,
            key,
            block,
            gate,
            bundled,
        })
    }

    /// `provider.imageHosts`: where the core may download this provider's images from.
    pub fn image_hosts(&self) -> &[String] {
        &self.block.image_hosts
    }

    fn declares(&self, kind: Option<MediaKind>, cap: &str) -> bool {
        self.block
            .kinds
            .iter()
            .any(|(k, caps)| kind.is_none_or(|w| w == *k) && caps.iter().any(|c| c == cap))
    }

    fn has(&self, kind: Option<MediaKind>, cap: &str) -> Result<(), Upstream> {
        self.declares(kind, cap)
            .then_some(())
            .ok_or_else(undeclared)
    }

    /// Rule 14, for the breaker: every record the plugin answered is counted once, by the host of the
    /// latest request of its export.
    fn checked<T>(&self, seen: &Seen, r: Result<T, Upstream>) -> Result<T, Upstream> {
        if let Some(gate) = seen {
            gate.record_checked(r.is_ok());
        }
        r
    }

    /// Rule 18e: the plugin serves its own `plugin:` images.
    fn image_bytes(&self) -> bool {
        self.declares(None, "imageBytes")
    }

    /// Rules 14, 18e, 26 and 28 on one record; a dropped id or image is warned by count, never value.
    fn sanitized(&self, mut v: Value) -> Value {
        let images = image_ref::stamp_record(&mut v, &self.rt.sh.id, self.image_bytes());
        if let Value::Object(o) = &mut v {
            let n = provider::sanitize_ids(
                o,
                self.block.official,
                &self.block.own(),
                &self.known.get(),
            );
            let n = n + provider::sanitize_collection(o, &self.block.own(), &self.known.get());
            let n = n + images;
            if n > 0 {
                tracing::warn!(
                    "plugin \"{}\": {n} id(s) or image reference(s) of a record dropped",
                    self.rt.sh.id
                );
            }
        }
        v
    }

    fn record(&self, seen: &Seen, json: &str, array: bool) -> Result<Value, Upstream> {
        self.checked(seen, parse(json, array))
            .map(|v| self.sanitized(v))
    }

    /// `record` for a work: a `comic` one that breaks rule 60 is malformed (rule 14).
    fn work_record(&self, seen: &Seen, kind: MediaKind, json: &str) -> Result<Value, Upstream> {
        let checked = parse(json, false).and_then(|v| {
            match kind {
                MediaKind::Comic => drop(comics::work(&v).map_err(bad)?),
                MediaKind::Album => drop(music::album(&v).map_err(bad)?),
                MediaKind::Podcast => drop(podcasts::show(&v).map_err(bad)?),
                _ => {}
            }
            Ok(v)
        });
        self.checked(seen, checked).map(|v| self.sanitized(v))
    }

    /// Rule 61: the children of a comic that pass, normalised; the rest is dropped and warned.
    fn comic_children(&self, list: Vec<Value>) -> Vec<Value> {
        let got = comics::issues(&list);
        if got.invalid + got.repeats > 0 {
            tracing::warn!(
                "plugin \"{}\": {} comic issues dropped ({}), {} repeated",
                self.rt.sh.id,
                got.invalid,
                got.first_reason.unwrap_or("none"),
                got.repeats
            );
        }
        got.kept.iter().map(comics::Issue::to_value).collect()
    }

    /// The episodes of a show that pass, normalised; the rest is dropped and warned.
    fn podcast_children(&self, list: Vec<Value>) -> Vec<Value> {
        let got = podcasts::episodes(&list);
        if got.invalid + got.repeats > 0 {
            tracing::warn!(
                "plugin \"{}\": {} episodes dropped ({}), {} repeated",
                self.rt.sh.id,
                got.invalid,
                got.first_reason.unwrap_or("none"),
                got.repeats
            );
        }
        got.kept.iter().map(podcasts::Episode::to_value).collect()
    }

    /// `music.md` rule on releases: the children of an album that pass; the rest is dropped and warned.
    fn album_children(&self, list: Vec<Value>) -> Vec<Value> {
        let before = list.len();
        let mut first = None;
        let kept: Vec<Value> = list
            .into_iter()
            .filter(|v| match music::release(v) {
                Ok(_) => true,
                Err(why) => {
                    first.get_or_insert(why);
                    false
                }
            })
            .collect();
        if kept.len() < before {
            tracing::warn!(
                "plugin \"{}\": {} releases dropped ({})",
                self.rt.sh.id,
                before - kept.len(),
                first.unwrap_or("none")
            );
        }
        kept
    }

    /// `record` for an answer that may be absent (`fetch-edition`, `fetch-chapters`).
    fn optional_record(
        &self,
        seen: &Seen,
        json: Option<String>,
    ) -> Result<Option<Value>, Upstream> {
        let parsed = self.checked(seen, json.map(|j| parse(&j, false)).transpose())?;
        Ok(parsed.map(|v| self.sanitized(v)))
    }

    fn array(&self, seen: &Seen, json: &str) -> Result<Vec<Value>, Upstream> {
        let list = self.checked(seen, parse_list(json))?;
        Ok(list.into_iter().map(|v| self.sanitized(v)).collect())
    }

    async fn search_with(
        &self,
        q: &Search<'_>,
        extra: Vec<(String, String)>,
        lang: &Resolved,
        p: Priority,
    ) -> Result<Vec<Value>, Upstream> {
        let wq = wit::SearchQuery {
            kind: q.kind.as_str().to_owned(),
            query: q.query.to_owned(),
            year: q.year.and_then(|y| i32::try_from(y).ok()),
            title: q.title.map(str::to_owned),
            author: q.author.map(str::to_owned),
            author_id: q.author_id.map(str::to_owned),
            isbn: q.isbn.map(str::to_owned),
            language: q.language.map(str::to_owned),
            page: q.page,
            extra,
        };
        let lang = lang_of(lang);
        let (json, seen) = self
            .call(false, p, move |i| {
                Box::pin(async move {
                    let (g, s) = i.provider();
                    g.call_search(s, &wq, &lang).await
                })
            })
            .await?;
        self.array(&seen, &json)
    }

    /// An image address https on `imageHosts` (and their subdomains for a bundled plugin), or a `plugin:` reference
    /// stamped by rule 18e; anything else is `None`.
    fn image_url(&self, url: &str) -> Option<String> {
        if image_ref::is_reference(url) {
            return self
                .image_bytes()
                .then(|| image_ref::stamp(&self.rt.sh.id, url))
                .flatten();
        }
        let u = reqwest::Url::parse(url)
            .ok()
            .filter(|u| u.scheme() == "https")?;
        let host = u.host_str()?;
        self.block
            .image_hosts
            .iter()
            .any(|h| fliks_domain::net::host_listed(host, h, self.bundled))
            .then(|| url.to_owned())
    }

    /// An image candidate whose url is https on `imageHosts` (and their subdomains for a bundled plugin), or a
    /// `plugin:` reference stamped by rule 18e, and whose slot is known; anything else is `None`.
    fn candidate(&self, e: &Value) -> Option<ImageCandidate> {
        let url = self.image_url(e["url"].as_str()?)?;
        let n = |k: &str| e[k].as_u64().and_then(|n| u32::try_from(n).ok());
        Some(ImageCandidate {
            url,
            slot: CandidateSlot::parse(e["slot"].as_str()?)?,
            language: e["language"].as_str().map(str::to_owned),
            width: n("width"),
            height: n("height"),
            score: e["score"].as_f64().filter(|s| s.is_finite()),
        })
    }

    fn artist_ref(&self, a: &ArtistRef) -> wit_discovery::ArtistRef {
        wit_discovery::ArtistRef {
            name: a.name.clone(),
            mbid: a.mbid.clone(),
            ids: a
                .ids
                .iter()
                .map(|(provider, value)| ExternalId {
                    provider: provider.clone(),
                    value: value.clone(),
                })
                .collect(),
        }
    }

    fn own(&self, value: &str) -> ExternalId {
        ExternalId {
            provider: self.key.as_str().to_owned(),
            value: value.to_owned(),
        }
    }

    /// Rule 15 on top of the lane: the calls of one export, its deadline and queue wait by priority.
    async fn call<R: Send + 'static>(
        &self,
        long: bool,
        p: Priority,
        f: impl for<'a> FnOnce(
            &'a mut Inst,
        )
            -> BoxFuture<'a, wasmtime::Result<Result<R, wit::ProviderError>>>
        + Send
        + 'static,
    ) -> Result<(R, Seen), Upstream> {
        let (secs, queue) = match (p, long) {
            (Priority::Interactive, false) => (20, 5),
            (Priority::Interactive, true) => (120, 5),
            (Priority::Background, false) => (120, 60),
            (Priority::Background, true) => (600, 60),
        };
        let budget = Budget {
            deadline: Duration::from_secs(secs),
            queue_wait: Duration::from_secs(queue),
            inclusive: false,
            soft: false,
            background: p == Priority::Background,
        };
        let cfg_gen = self.rt.config_gen();
        match self.rt.provider_call(budget, READY_WAIT, p, f).await {
            Ok((Ok(r), seen)) => Ok((r, seen)),
            Ok((Err(e), seen)) => Err(self.upstream(e, cfg_gen, seen.as_ref())),
            Err(e) => Err(call_error(e)),
        }
    }

    /// Rule 18e: the bytes of one of this plugin's references, at the priority of a background refresh.
    pub async fn fetch_image(&self, reference: &str) -> Result<Vec<u8>, Upstream> {
        if !self.image_bytes() {
            return Err(undeclared());
        }
        let reference = reference.to_owned();
        let (bytes, seen) = self
            .call(false, Priority::Background, move |i| {
                Box::pin(async move {
                    let (g, s) = i.image_source();
                    g.call_fetch_image(s, &reference).await
                })
            })
            .await?;
        self.checked(&seen, Ok(bytes))
    }

    /// `cfg_gen`: the settings generation the call began under; a 401 of an older one is stale. `seen`: the
    /// export's latest request: its gate (a `rate-limited` is about it) and whether it failed in transport.
    fn upstream(&self, e: wit::ProviderError, cfg_gen: u64, seen: Option<&Last>) -> Upstream {
        use wit::ProviderError as E;
        match e {
            E::NotFound | E::Unsupported => Upstream::new(Some(404), "not found"),
            E::Unauthorized => {
                self.rt
                    .sh
                    .unauthorized
                    .fetch_max(cfg_gen + 1, Ordering::SeqCst);
                Upstream::new(Some(401), "unauthorized")
            }
            E::RateLimited(retry) => {
                if let (Some(secs), Some(last)) = (retry, seen) {
                    last.pause_secs(secs);
                }
                Upstream::new(Some(429), "rate limited")
            }
            E::Upstream(u) if u.status.is_none() && seen.is_some_and(Last::transport_failed) => {
                Upstream::outage(u.message)
            }
            E::Upstream(u) => Upstream::new(u.status, u.message),
        }
    }
}

impl MetadataProvider for PluginProvider {
    fn id(&self) -> Namespace {
        self.key
    }

    fn supports(&self, kind: MediaKind) -> bool {
        self.block.kinds.iter().any(|(k, caps)| {
            *k == kind
                && caps.iter().any(|c| {
                    !matches!(
                        c.as_str(),
                        "scene"
                            | "lyrics"
                            | "images"
                            | "imageBytes"
                            | "musicSearch"
                            | "topTracks"
                            | "similarArtists"
                            | "trackPopularity"
                            | "trending"
                    )
                })
        })
    }

    fn has_persons(&self) -> bool {
        self.declares(None, "person")
    }

    fn serves_persons_of(&self, kind: MediaKind, ns: Namespace) -> bool {
        self.declares(Some(kind), "person")
            && (self.key == ns || self.block.find_by.iter().any(|n| n == ns.as_str()))
    }

    fn series_namespaces(&self) -> &[String] {
        &self.block.series
    }

    fn limits(&self) -> Limits {
        self.gate.limits()
    }

    fn available(&self) -> bool {
        let sh = &self.rt.sh;
        self.rt.state() == State::Ready
            && sh.requires_ok.load(Ordering::SeqCst)
            && sh.unauthorized.load(Ordering::SeqCst) <= self.rt.config_gen()
    }

    fn snapshot_ttl(&self, resource: &str) -> Option<Duration> {
        self.block
            .ttl
            .get(resource)
            .copied()
            .unwrap_or(Some(Duration::ZERO))
    }

    fn search<'a>(
        &'a self,
        q: &'a Search<'a>,
        lang: &'a Resolved,
        p: Priority,
    ) -> Call<'a, Vec<Value>> {
        async move {
            self.has(Some(q.kind), "search")?;
            self.search_with(q, vec![], lang, p).await
        }
        .boxed()
    }

    fn search_target<'a>(
        &'a self,
        target: Target,
        q: &'a Search<'a>,
        lang: &'a Resolved,
        p: Priority,
    ) -> Call<'a, Vec<Value>> {
        async move {
            self.has(Some(MediaKind::Album), target.capability())?;
            let extra = vec![("target".to_owned(), target.as_str().to_owned())];
            self.search_with(q, extra, lang, p).await
        }
        .boxed()
    }

    fn fetch_work<'a>(
        &'a self,
        kind: MediaKind,
        id: &'a str,
        lang: &'a Resolved,
        p: Priority,
    ) -> Call<'a, Value> {
        async move {
            self.has(Some(kind), "work")?;
            let (id, lang) = (self.own(id), lang_of(lang));
            let (json, seen) = self
                .call(false, p, move |i| {
                    Box::pin(async move {
                        let (g, s) = i.provider();
                        g.call_fetch_work(s, &kind.as_str().to_owned(), &id, &lang)
                            .await
                    })
                })
                .await?;
            self.work_record(&seen, kind, &json)
        }
        .boxed()
    }

    fn fetch_children<'a>(
        &'a self,
        kind: MediaKind,
        id: &'a str,
        season: Option<u32>,
        lang: &'a Resolved,
        p: Priority,
    ) -> Call<'a, Vec<Value>> {
        async move {
            self.has(Some(kind), "children")?;
            let (id, lang) = (self.own(id), lang_of(lang));
            let (json, seen) = self
                .call(true, p, move |i| {
                    Box::pin(async move {
                        let (g, s) = i.provider();
                        g.call_fetch_children(s, &kind.as_str().to_owned(), &id, season, &lang)
                            .await
                    })
                })
                .await?;
            let list = self.array(&seen, &json)?;
            Ok(match kind {
                MediaKind::Comic => self.comic_children(list),
                MediaKind::Album => self.album_children(list),
                MediaKind::Podcast => self.podcast_children(list),
                _ => list,
            })
        }
        .boxed()
    }

    fn child_stubs<'a>(
        &'a self,
        kind: MediaKind,
        id: &'a str,
        lang: &'a Resolved,
        p: Priority,
    ) -> Call<'a, Vec<Value>> {
        async move {
            self.has(Some(kind), "childStubs")?;
            let (id, lang) = (self.own(id), lang_of(lang));
            let (json, seen) = self
                .call(false, p, move |i| {
                    Box::pin(async move {
                        let (g, s) = i.provider();
                        g.call_child_stubs(s, &kind.as_str().to_owned(), &id, &lang)
                            .await
                    })
                })
                .await?;
            self.array(&seen, &json)
        }
        .boxed()
    }

    fn find_by<'a>(
        &'a self,
        source: Namespace,
        id: &'a str,
        lang: &'a Resolved,
        p: Priority,
    ) -> Call<'a, Option<(String, MediaKind)>> {
        async move {
            if !self.declares(None, "findBy")
                || !self
                    .block
                    .find_by
                    .iter()
                    .any(|n| n.as_str() == source.as_str())
            {
                return Ok(None);
            }
            let source = ExternalId {
                provider: source.as_str().to_owned(),
                value: id.to_owned(),
            };
            let lang = lang_of(lang);
            let (found, _) = self
                .call(false, p, move |i| {
                    Box::pin(async move {
                        let (g, s) = i.provider();
                        g.call_find_by(s, &source, &lang).await
                    })
                })
                .await?;
            Ok(found.and_then(|(id, kind)| {
                let value = (id.provider == self.key.as_str())
                    .then(|| provider::answered_id(&self.known.get(), self.key, &id.value))
                    .flatten()?;
                Some((value, MediaKind::parse(&kind)?))
            }))
        }
        .boxed()
    }

    fn find_by_kind<'a>(
        &'a self,
        source: Namespace,
        id: &'a str,
        kind: MediaKind,
        lang: &'a Resolved,
        p: Priority,
    ) -> Call<'a, Option<String>> {
        async move {
            if !self.declares(Some(kind), "findByKind") {
                return Ok(self
                    .find_by(source, id, lang, p)
                    .await?
                    .and_then(|(id, k)| (k == kind).then_some(id)));
            }
            if !self
                .block
                .find_by
                .iter()
                .any(|n| n.as_str() == source.as_str())
            {
                return Ok(None);
            }
            let source = ExternalId {
                provider: source.as_str().to_owned(),
                value: id.to_owned(),
            };
            let (lang, wanted) = (lang_of(lang), kind.as_str().to_owned());
            let (found, _) = self
                .call(false, p, move |i| {
                    Box::pin(async move {
                        let (g, s) = i.kind_finder();
                        g.call_find_by_kind(s, &wanted, &source, &lang).await
                    })
                })
                .await?;
            Ok(found.and_then(|id| {
                (id.provider == self.key.as_str())
                    .then(|| provider::answered_id(&self.known.get(), self.key, &id.value))
                    .flatten()
            }))
        }
        .boxed()
    }

    fn fetch_person<'a>(
        &'a self,
        id: &'a str,
        lang: &'a Resolved,
        p: Priority,
    ) -> Call<'a, PersonDetails> {
        async move {
            self.has(None, "person")?;
            let (id, lang) = (self.own(id), lang_of(lang));
            let (json, seen) = self
                .call(false, p, move |i| {
                    Box::pin(async move {
                        let (g, s) = i.provider();
                        g.call_fetch_person(s, &id, &lang).await
                    })
                })
                .await?;
            let v = self.record(&seen, &json, false)?;
            if self.declares(Some(MediaKind::Album), "person") {
                let m = self.checked(&seen, music::person(&v).map_err(bad))?;
                let day = |d: Option<chrono::NaiveDate>| d.map(|d| d.to_string());
                return Ok(PersonDetails {
                    name: m.name,
                    biography: m.biography,
                    birthday: day(m.birthday),
                    deathday: day(m.deathday),
                    place_of_birth: m.place_of_birth,
                    avatar_url: m.avatar_url,
                    known_for_department: None,
                    sort_name: m.sort_name,
                    disambiguation: m.disambiguation,
                    artist_type: m.kind.map(str::to_owned),
                    canonical_id: m.id,
                    external_ids: m.external_ids,
                });
            }
            let s = |k: &str| v[k].as_str().map(str::to_owned);
            Ok(PersonDetails {
                name: s("name"),
                biography: s("biography"),
                birthday: s("birthday"),
                deathday: s("deathday"),
                place_of_birth: s("placeOfBirth"),
                avatar_url: s("avatarUrl"),
                known_for_department: s("knownForDepartment"),
                ..PersonDetails::default()
            })
        }
        .boxed()
    }

    fn person_credits<'a>(
        &'a self,
        id: &'a str,
        lang: &'a Resolved,
        p: Priority,
    ) -> Call<'a, Credits> {
        async move {
            self.has(None, "credits")?;
            let (id, lang) = (self.own(id), lang_of(lang));
            let (json, seen) = self
                .call(false, p, move |i| {
                    Box::pin(async move {
                        let (g, s) = i.provider();
                        g.call_person_credits(s, &id, &lang).await
                    })
                })
                .await?;
            let v = self.record(&seen, &json, false)?;
            if self.declares(Some(MediaKind::Album), "credits") {
                let albums = v["albums"]
                    .as_array()
                    .filter(|a| a.len() <= MAX_LIST)
                    .ok_or_else(|| bad("credits without albums"));
                return self.checked(
                    &seen,
                    albums.map(|a| Credits {
                        albums: a
                            .iter()
                            .filter(|r| music::album(r).is_ok())
                            .cloned()
                            .collect(),
                        ..Credits::default()
                    }),
                );
            }
            let side = |k: &str| {
                v[k].as_array()
                    .cloned()
                    .ok_or_else(|| bad("credits without cast and crew"))
            };
            self.checked(
                &seen,
                side("cast").and_then(|cast| {
                    Ok(Credits {
                        cast,
                        crew: side("crew")?,
                        ..Credits::default()
                    })
                }),
            )
        }
        .boxed()
    }

    fn has_search(&self, kind: MediaKind) -> bool {
        self.declares(Some(kind), "search")
    }

    fn has_work(&self, kind: MediaKind) -> bool {
        self.declares(Some(kind), "work")
    }

    fn has_target_search(&self, target: Target) -> bool {
        self.declares(Some(MediaKind::Album), target.capability())
    }

    fn has_discovery(&self, d: Discovery) -> bool {
        self.declares(Some(MediaKind::Album), d.capability())
    }

    fn top_tracks<'a>(
        &'a self,
        artist: &'a ArtistRef,
        limit: usize,
        p: Priority,
    ) -> Call<'a, Vec<TopTrack>> {
        async move {
            self.has(Some(MediaKind::Album), "topTracks")?;
            let (wire, n) = (
                self.artist_ref(artist),
                u32::try_from(limit).unwrap_or(u32::MAX),
            );
            let (json, seen) = self
                .call(false, p, move |i| {
                    Box::pin(async move {
                        let (g, s) = i.discovery();
                        g.call_top_tracks(s, &wire, n).await
                    })
                })
                .await?;
            let list = parse(&json, true)
                .and_then(|v| discovery::top_tracks(&v, limit).map_err(|e| bad(&e)));
            let mut list = self.checked(&seen, list)?;
            for t in &mut list {
                t.cover_url = t.cover_url.take().and_then(|u| self.image_url(&u));
            }
            Ok(list)
        }
        .boxed()
    }

    fn similar_artists<'a>(
        &'a self,
        artist: &'a ArtistRef,
        limit: usize,
        p: Priority,
    ) -> Call<'a, Vec<SimilarArtist>> {
        async move {
            self.has(Some(MediaKind::Album), "similarArtists")?;
            let (wire, n) = (
                self.artist_ref(artist),
                u32::try_from(limit).unwrap_or(u32::MAX),
            );
            let (json, seen) = self
                .call(false, p, move |i| {
                    Box::pin(async move {
                        let (g, s) = i.discovery();
                        g.call_similar_artists(s, &wire, n).await
                    })
                })
                .await?;
            let list = parse(&json, true)
                .and_then(|v| discovery::similar_artists(&v, limit).map_err(|e| bad(&e)));
            let mut list = self.checked(&seen, list)?;
            for a in &mut list {
                a.image_url = a.image_url.take().and_then(|u| self.image_url(&u));
            }
            Ok(list)
        }
        .boxed()
    }

    fn track_popularity<'a>(
        &'a self,
        tracks: &'a [TrackRef],
        p: Priority,
    ) -> Call<'a, Vec<Option<f32>>> {
        async move {
            self.has(Some(MediaKind::Album), "trackPopularity")?;
            let wire: Vec<wit_discovery::TrackRef> = tracks
                .iter()
                .map(|t| wit_discovery::TrackRef {
                    title: t.title.clone(),
                    artist: t.artist.clone(),
                    album: t.album.clone(),
                    duration_ms: t.duration_ms,
                    recording_id: t.recording_id.clone(),
                    isrc: t.isrc.clone(),
                })
                .collect();
            let (values, seen) = self
                .call(false, p, move |i| {
                    Box::pin(async move {
                        let (g, s) = i.discovery();
                        g.call_track_popularity(s, &wire).await
                    })
                })
                .await?;
            let checked = discovery::popularity(values, tracks.len()).map_err(|e| bad(&e));
            self.checked(&seen, checked)
        }
        .boxed()
    }

    fn trending<'a>(
        &'a self,
        target: &'a str,
        lang: &'a Resolved,
        p: Priority,
    ) -> Call<'a, Vec<Value>> {
        async move {
            self.has(Some(MediaKind::Album), "trending")?;
            let (target, lang) = (target.to_owned(), lang_of(lang));
            let (json, seen) = self
                .call(false, p, move |i| {
                    Box::pin(async move {
                        let (g, s) = i.discovery();
                        g.call_trending(s, &target, &lang).await
                    })
                })
                .await?;
            self.array(&seen, &json)
        }
        .boxed()
    }

    fn has_recording_releases(&self) -> bool {
        self.declares(Some(MediaKind::Album), "recordingReleases")
    }

    fn recording_releases<'a>(
        &'a self,
        source: Namespace,
        id: &'a str,
        p: Priority,
    ) -> Call<'a, Vec<String>> {
        async move {
            self.has(Some(MediaKind::Album), "recordingReleases")?;
            let recording = ExternalId {
                provider: source.as_str().to_owned(),
                value: id.to_owned(),
            };
            let (ids, seen) = self
                .call(false, p, move |i| {
                    Box::pin(async move {
                        let (g, s) = i.provider();
                        g.call_recording_releases(s, &recording).await
                    })
                })
                .await?;
            let own = self.key.as_str();
            let ids = if ids.len() > MAX_LIST {
                Err(bad("too many releases"))
            } else {
                ids.iter()
                    .map(|r| {
                        (r.provider == own)
                            .then(|| ExternalProvider::MusicBrainz.normalize(&r.value))
                            .flatten()
                            .ok_or_else(|| bad("a release id is not a UUID"))
                    })
                    .collect()
            };
            self.checked(&seen, ids)
        }
        .boxed()
    }

    fn has_scene(&self) -> bool {
        self.declares(None, "scene") && self.block.scene.iter().any(|n| n == "tvdb")
    }

    fn scene_mapped_ids<'a>(&'a self, p: Priority) -> Call<'a, Vec<String>> {
        async move {
            if !self.has_scene() {
                return Err(undeclared());
            }
            let (ids, seen) = self
                .call(false, p, move |i| {
                    Box::pin(async move {
                        let (g, s) = i.scene();
                        g.call_scene_mapped_ids(s, "tvdb").await
                    })
                })
                .await?;
            self.checked(
                &seen,
                if ids.len() > MAX_SCENE_IDS {
                    Err(bad("too many ids"))
                } else {
                    Ok(ids)
                },
            )
        }
        .boxed()
    }

    fn scene_mapping<'a>(&'a self, id: &'a str, p: Priority) -> Call<'a, Option<Vec<Entry>>> {
        async move {
            if !self.has_scene() {
                return Err(undeclared());
            }
            let source = ExternalId {
                provider: "tvdb".to_owned(),
                value: id.to_owned(),
            };
            let (pairs, seen) = self
                .call(false, p, move |i| {
                    Box::pin(async move {
                        let (g, s) = i.scene();
                        g.call_scene_mapping(s, &source).await
                    })
                })
                .await?;
            let pairs = self.checked(
                &seen,
                match pairs {
                    Some(p) if p.len() > MAX_SCENE_PAIRS => Err(bad("too many pairs")),
                    p => Ok(p),
                },
            )?;
            Ok(pairs.filter(|p| !p.is_empty()).map(|p| {
                p.into_iter()
                    .map(|x| Entry {
                        scene_season: x.scene_season.into(),
                        scene_episode: x.scene_episode.into(),
                        season: x.season.into(),
                        episode: x.episode.into(),
                    })
                    .collect()
            }))
        }
        .boxed()
    }

    fn version(&self) -> &str {
        self.rt.manifest["version"].as_str().unwrap_or("")
    }
    fn has_lyrics(&self) -> bool {
        self.declares(Some(MediaKind::Album), "lyrics")
    }

    fn fetch_lyrics<'a>(&'a self, q: &'a LyricsQuery, p: Priority) -> Call<'a, Option<LyricsHit>> {
        async move {
            self.has(Some(MediaKind::Album), "lyrics")?;
            let query = wit_lyrics::LyricsQuery {
                title: q.title.clone(),
                artist: q.artist.clone(),
                album: q.album.clone(),
                duration_ms: q.duration_ms,
                recording_id: q.recording_id.clone(),
                isrc: q.isrc.clone(),
                language: q.language.clone(),
            };
            let (hit, seen) = self
                .call(false, p, move |i| {
                    Box::pin(async move {
                        let (g, s) = i.lyrics();
                        g.call_fetch_lyrics(s, &query).await
                    })
                })
                .await?;
            let hit = hit.map(|h| LyricsHit {
                format: h.format,
                document: h.document,
                instrumental: h.instrumental,
                lang: h.lang,
                source_ref: h.source_ref,
            });
            let checked = match hit {
                Some(h) if h.document.len() > MAX_LYRICS => Err(bad("lyrics over 1 MiB")),
                Some(h) => match fliks_domain::lyrics::Format::parse(&h.format) {
                    None => Err(bad("unknown lyrics format")),
                    Some(_) if h.instrumental => Ok(Some(h)),
                    Some(f) => fliks_domain::lyrics::parse(f, &h.document)
                        .map(|_| Some(h))
                        .map_err(|e| bad(&format!("unreadable lyrics: {e}"))),
                },
                None => Ok(None),
            };
            self.checked(&seen, checked)
        }
        .boxed()
    }

    fn has_images(&self, kind: MediaKind) -> bool {
        self.declares(Some(kind), "images")
    }

    fn images<'a>(
        &'a self,
        kind: MediaKind,
        id: &'a str,
        scope: ImageScope,
        lang: &'a Resolved,
        p: Priority,
    ) -> Call<'a, Vec<ImageCandidate>> {
        async move {
            self.has(Some(kind), "images")?;
            let (id, lang) = (self.own(id), lang_of(lang));
            let scope = match scope {
                ImageScope::Work => wit_images::ImageScope::Work,
                ImageScope::Season(s) => wit_images::ImageScope::Season(s),
                ImageScope::Episode(s, e) => wit_images::ImageScope::Episode((s, e)),
                ImageScope::Person => wit_images::ImageScope::Person,
                ImageScope::Edition => wit_images::ImageScope::Edition,
            };
            let (json, seen) = self
                .call(false, p, move |i| {
                    Box::pin(async move {
                        let (g, s) = i.images();
                        g.call_fetch_images(s, &kind.as_str().to_owned(), &id, scope, &lang)
                            .await
                    })
                })
                .await?;
            let v = self.checked(&seen, parse(&json, true))?;
            let list = v.as_array().expect("an array");
            if list.len() > MAX_LIST {
                return self.checked(&seen, Err(bad("too many images")));
            }
            let found: Vec<_> = list.iter().filter_map(|e| self.candidate(e)).collect();
            if found.len() < list.len() {
                tracing::warn!(
                    "provider {} dropped {} of {} image candidates",
                    self.key.as_str(),
                    list.len() - found.len(),
                    list.len()
                );
            }
            self.checked(&seen, Ok(found))
        }
        .boxed()
    }

    fn has_lists(&self, kind: MediaKind) -> bool {
        self.declares(Some(kind), "lists")
    }

    fn list<'a>(
        &'a self,
        kind: MediaKind,
        name: &'a str,
        params: &'a [(String, String)],
        lang: &'a Resolved,
        p: Priority,
    ) -> Call<'a, Value> {
        async move {
            self.has(Some(kind), "lists")?;
            let (name, params, lang) = (name.to_owned(), params.to_vec(), lang_of(lang));
            let (json, seen) = self
                .call(false, p, move |i| {
                    Box::pin(async move {
                        let (g, s) = i.provider();
                        g.call_list(s, &kind.as_str().to_owned(), &name, &params, &lang)
                            .await
                    })
                })
                .await?;
            self.array(&seen, &json).map(Value::Array)
        }
        .boxed()
    }

    fn fetch_edition<'a>(
        &'a self,
        e: &'a EditionRef<'a>,
        lang: &'a Resolved,
        p: Priority,
    ) -> Call<'a, Option<Value>> {
        async move {
            if !self.declares(None, "edition")
                || !self
                    .block
                    .edition
                    .iter()
                    .any(|n| n.as_str() == e.namespace.as_str())
            {
                return Ok(None);
            }
            let edition = ExternalId {
                provider: e.namespace.as_str().to_owned(),
                value: e.value.to_owned(),
            };
            let lang = lang_of(lang);
            let (json, seen) = self
                .call(false, p, move |i| {
                    Box::pin(async move {
                        let (g, s) = i.provider();
                        g.call_fetch_edition(s, &edition, &lang).await
                    })
                })
                .await?;
            let record = self.optional_record(&seen, json)?;
            if let (Some(r), true) = (&record, e.namespace == Namespace::MUSICBRAINZ) {
                self.checked(&seen, music::edition(r).map(drop).map_err(bad))?;
            }
            Ok(record)
        }
        .boxed()
    }

    fn fetch_chapters<'a>(
        &'a self,
        asin: &'a str,
        lang: &'a Resolved,
        p: Priority,
    ) -> Call<'a, Option<Value>> {
        async move {
            let ns = Namespace::ASIN.as_str();
            if !self.declares(None, "chapters") || !self.block.chapters.iter().any(|n| n == ns) {
                return Ok(None);
            }
            let edition = ExternalId {
                provider: ns.to_owned(),
                value: asin.to_owned(),
            };
            let lang = lang_of(lang);
            let (json, seen) = self
                .call(false, p, move |i| {
                    Box::pin(async move {
                        let (g, s) = i.provider();
                        g.call_fetch_chapters(s, &edition, &lang).await
                    })
                })
                .await?;
            self.optional_record(&seen, json)
        }
        .boxed()
    }
}

impl ImageSource for PluginProvider {
    fn fetch_image<'a>(&'a self, reference: &'a str) -> BoxFuture<'a, Result<Vec<u8>, String>> {
        async move { self.fetch_image(reference).await.map_err(|e| e.to_string()) }.boxed()
    }
}

/// Re-reads whether every key of `requires` resolves non-empty.
pub async fn refresh_availability(rt: Arc<PluginRt>) {
    let sh = &rt.sh;
    let cfg = super::imports::config_for(&sh.env.core, &sh.id, &sh.defaults, None)
        .await
        .unwrap_or_default();
    let ok = rt.manifest["provider"]["requires"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .all(|k| cfg.iter().any(|(n, v)| n == k && !v.is_empty()));
    sh.requires_ok.store(ok, Ordering::SeqCst);
}

impl Plugins {
    /// A provider that turned `ready` joins the metadata registry (rule 41).
    pub(super) async fn offer_provider(&self, id: &str, rt: Option<&Arc<PluginRt>>, bundled: bool) {
        let Some(rt) = rt.filter(|r| r.sh.provider) else {
            return;
        };
        refresh_availability(rt.clone()).await;
        // No await from here to the insert: a runtime replaced meanwhile must not overwrite the newer one.
        if !self.rt(id).is_some_and(|r| Arc::ptr_eq(&r, rt)) {
            return;
        }
        if let Some(app) = self.app() {
            match PluginProvider::new(rt.clone(), self.namespaces.clone(), bundled) {
                Some(provider) => {
                    let provider = Arc::new(provider);
                    let source = provider
                        .image_bytes()
                        .then(|| provider.clone() as Arc<dyn ImageSource>);
                    let hosts = provider.image_hosts().to_vec();
                    app.images.allow_hosts(id, hosts, bundled, source);
                    let scene = provider.has_scene();
                    app.metadata.add_plugin(provider);
                    crate::ingest::books::wake_drain(app);
                    if scene {
                        crate::scene::spawn_boot_refresh(app);
                    }
                }
                None => {
                    tracing::info!(
                        "provider \"{id}\" has no declared first namespace: not registered"
                    )
                }
            }
        }
    }

    /// Rule 48: once `failed`, the package registers again after the first delay, then every later one,
    /// unless an admin's restart or a removal got there first.
    pub(super) fn reregister_after_breaker(&self, rt: Arc<PluginRt>) {
        let Some(st) = self.app().cloned() else {
            return;
        };
        tokio::spawn(async move {
            let id = rt.sh.id.to_string();
            let mut w = rt.watch();
            match w
                .wait_for(|s| matches!(s, State::Failed | State::Stopped))
                .await
            {
                Ok(s) if *s == State::Failed => {}
                _ => return,
            }
            let (first, every) = rt.sh.env.cfg.breaker_retry;
            let me = &st.plugins;
            let mut ours = Some(rt);
            let mut delay = first;
            loop {
                tokio::time::sleep(delay).await;
                delay = every;
                let pending = {
                    let _l = me.lock(&id).await;
                    // Still our runtime (a late start still settling waits a round), or gone.
                    match (&ours, me.rt(&id)) {
                        (Some(o), Some(l)) if Arc::ptr_eq(o, &l) => match *l.watch().borrow() {
                            State::Failed => {}
                            State::Ready | State::Degraded | State::Stopped => return,
                            _ => continue,
                        },
                        (None, None) => {}
                        _ => return,
                    }
                    let Ok(Some(pkg)) = packages::find(&me.db, &id).await else {
                        return;
                    };
                    if !pkg.enabled {
                        return;
                    }
                    me.register(&pkg).await
                };
                match pending {
                    Ok(p) => {
                        if me.settle(p).await.is_ok() {
                            return;
                        }
                    }
                    Err(f) => {
                        tracing::warn!("provider \"{id}\" not registered again: {}", f.reason)
                    }
                }
                ours = me.rt(&id);
            }
        });
    }
}
