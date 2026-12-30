//! A music provider that answers what a test puts in it, for the apply and identify tests.
use crate::metadata::{
    ArtistRef, Call, Credits, Discovery, EditionRef, LyricsHit, LyricsQuery, MetadataProvider,
    PersonDetails, Search, TrackRef, Upstream,
};
use crate::sync::MutexExt;
use fliks_domain::{
    external_id::Namespace,
    media::kind::MediaKind,
    metadata::{
        language::Resolved,
        limiter::{Limits, Priority},
    },
    music::discovery::{SimilarArtist, TopTrack},
};
use serde_json::Value;
use std::{collections::HashMap, sync::Mutex};

pub(crate) const GROUP: &str = "5b11f4ce-a62d-471e-81fc-a69a8278c7da";
pub(crate) const RELEASE: &str = "b10bbbfc-cf9e-42e0-be17-e2c3e1d2600d";
pub(crate) const ARTIST: &str = "d1f7f2a4-3c0a-4f6e-9d27-0a3f7e2b9c11";

#[derive(Default)]
pub(crate) struct MusicFake {
    pub works: Mutex<HashMap<String, Value>>,
    pub children: Mutex<HashMap<String, Vec<Value>>>,
    pub editions: Mutex<HashMap<String, Value>>,
    pub found: Mutex<Vec<Value>>,
    /// The discography `person_credits` answers.
    pub albums: Mutex<Vec<Value>>,
    /// What the discovery calls answer; the provider declares each one only when set.
    pub top_tracks: Mutex<Option<Vec<TopTrack>>>,
    pub similar: Mutex<Option<Vec<SimilarArtist>>>,
    pub popularity: Mutex<Option<Vec<Option<f32>>>>,
    pub trends: Mutex<Option<Vec<Value>>>,
    /// Every discovery call fails with a 503.
    pub discovery_down: std::sync::atomic::AtomicBool,
    /// What `fetch_person` answers; a 404 when none.
    pub person: Mutex<Option<PersonDetails>>,
    /// The releases `recording_releases` answers per recording id.
    pub holders: Mutex<HashMap<String, Vec<String>>>,
    pub calls: Mutex<Vec<String>>,
    /// What `fetch_lyrics` answers; none means the provider declares no lyrics.
    pub lyrics: Mutex<Option<Option<LyricsHit>>>,
    /// `fetch_lyrics` fails with a 503.
    pub lyrics_down: std::sync::atomic::AtomicBool,
    /// The registry key; the MusicBrainz one when none.
    pub key: Mutex<Option<Namespace>>,
    /// What `search_target` answers for `musicSearch`; the provider declares it only when set.
    pub targeted: Mutex<Vec<Value>>,
    /// Declares no `work`: a search-only provider.
    pub no_work: std::sync::atomic::AtomicBool,
    /// The priority of each `fetch_work`.
    pub priorities: Mutex<Vec<Priority>>,
}

impl MusicFake {
    fn discovered<T: Send + 'static>(&self, v: Option<T>) -> Call<'static, T> {
        let down = self
            .discovery_down
            .load(std::sync::atomic::Ordering::SeqCst);
        Box::pin(async move {
            match v {
                Some(v) if !down => Ok(v),
                _ => Err(Upstream::new(Some(503), "down")),
            }
        })
    }
    pub fn calls(&self) -> Vec<String> {
        self.calls.lock_clean().clone()
    }
}

fn missing<T: Send + 'static>() -> Call<'static, T> {
    Box::pin(async { Err(Upstream::new(Some(404), "not found")) })
}

impl MetadataProvider for MusicFake {
    fn id(&self) -> Namespace {
        self.key.lock_clean().unwrap_or(Namespace::MUSICBRAINZ)
    }
    fn supports(&self, kind: MediaKind) -> bool {
        kind == MediaKind::Album
    }
    fn has_persons(&self) -> bool {
        false
    }
    fn has_work(&self, _: MediaKind) -> bool {
        !self.no_work.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn has_target_search(&self, t: crate::metadata::Target) -> bool {
        let searchable = t == crate::metadata::Target::All
            || !self.no_work.load(std::sync::atomic::Ordering::SeqCst);
        searchable && !self.targeted.lock_clean().is_empty()
    }
    fn search_target<'a>(
        &'a self,
        _: crate::metadata::Target,
        _: &'a Search<'a>,
        _: &'a Resolved,
        _: Priority,
    ) -> Call<'a, Vec<Value>> {
        let r = self.targeted.lock_clean().clone();
        Box::pin(async move { Ok(r) })
    }
    fn serves_persons_of(&self, _: MediaKind, ns: Namespace) -> bool {
        ns == Namespace::MUSICBRAINZ
    }
    fn has_lyrics(&self) -> bool {
        self.lyrics.lock_clean().is_some()
    }
    fn fetch_lyrics<'a>(&'a self, q: &'a LyricsQuery, _: Priority) -> Call<'a, Option<LyricsHit>> {
        self.calls.lock_clean().push(format!("lyrics {}", q.title));
        let r = self.lyrics.lock_clean().clone().flatten();
        let down = self.lyrics_down.load(std::sync::atomic::Ordering::SeqCst);
        Box::pin(async move {
            if down {
                return Err(Upstream::new(Some(503), "down"));
            }
            Ok(r)
        })
    }
    fn has_discovery(&self, d: Discovery) -> bool {
        match d {
            Discovery::TopTracks => self.top_tracks.lock_clean().is_some(),
            Discovery::SimilarArtists => self.similar.lock_clean().is_some(),
            Discovery::TrackPopularity => self.popularity.lock_clean().is_some(),
            Discovery::Trending => self.trends.lock_clean().is_some(),
        }
    }
    fn top_tracks<'a>(
        &'a self,
        a: &'a ArtistRef,
        _: usize,
        _: Priority,
    ) -> Call<'a, Vec<TopTrack>> {
        self.calls
            .lock_clean()
            .push(format!("top_tracks {}", a.name));
        self.discovered(self.top_tracks.lock_clean().clone())
    }
    fn similar_artists<'a>(
        &'a self,
        a: &'a ArtistRef,
        _: usize,
        _: Priority,
    ) -> Call<'a, Vec<SimilarArtist>> {
        self.calls.lock_clean().push(format!("similar {}", a.name));
        self.discovered(self.similar.lock_clean().clone())
    }
    fn track_popularity<'a>(
        &'a self,
        t: &'a [TrackRef],
        _: Priority,
    ) -> Call<'a, Vec<Option<f32>>> {
        self.calls
            .lock_clean()
            .push(format!("popularity {}", t.len()));
        self.discovered(self.popularity.lock_clean().clone())
    }
    fn trending<'a>(
        &'a self,
        target: &'a str,
        _: &'a Resolved,
        _: Priority,
    ) -> Call<'a, Vec<Value>> {
        self.calls.lock_clean().push(format!("trending {target}"));
        self.discovered(self.trends.lock_clean().clone())
    }
    fn recording_releases<'a>(
        &'a self,
        _: Namespace,
        id: &'a str,
        _: Priority,
    ) -> Call<'a, Vec<String>> {
        self.calls
            .lock_clean()
            .push(format!("recording_releases {id}"));
        let r = self.holders.lock_clean().get(id).cloned();
        match r {
            Some(v) => Box::pin(async move { Ok(v) }),
            None => missing(),
        }
    }
    fn limits(&self) -> Limits {
        Limits::new(100.0, 100)
    }
    fn search<'a>(
        &'a self,
        q: &'a Search<'a>,
        _: &'a Resolved,
        _: Priority,
    ) -> Call<'a, Vec<Value>> {
        self.calls.lock_clean().push(format!("search {}", q.query));
        let r = self.found.lock_clean().clone();
        Box::pin(async move { Ok(r) })
    }
    fn fetch_work<'a>(
        &'a self,
        _: MediaKind,
        id: &'a str,
        _: &'a Resolved,
        prio: Priority,
    ) -> Call<'a, Value> {
        self.calls.lock_clean().push(format!("work {id}"));
        self.priorities.lock_clean().push(prio);
        match self.works.lock_clean().get(id).cloned() {
            Some(v) => Box::pin(async move { Ok(v) }),
            None => missing(),
        }
    }
    fn fetch_children<'a>(
        &'a self,
        _: MediaKind,
        id: &'a str,
        _: Option<u32>,
        _: &'a Resolved,
        _: Priority,
    ) -> Call<'a, Vec<Value>> {
        let r = self
            .children
            .lock_clean()
            .get(id)
            .cloned()
            .unwrap_or_default();
        Box::pin(async move { Ok(r) })
    }
    fn child_stubs<'a>(
        &'a self,
        _: MediaKind,
        _: &'a str,
        _: &'a Resolved,
        _: Priority,
    ) -> Call<'a, Vec<Value>> {
        Box::pin(async { Ok(vec![]) })
    }
    fn find_by<'a>(
        &'a self,
        _: Namespace,
        _: &'a str,
        _: &'a Resolved,
        _: Priority,
    ) -> Call<'a, Option<(String, MediaKind)>> {
        Box::pin(async { Ok(None) })
    }
    fn fetch_person<'a>(
        &'a self,
        _: &'a str,
        _: &'a Resolved,
        _: Priority,
    ) -> Call<'a, PersonDetails> {
        self.calls.lock_clean().push("person".into());
        match self.person.lock_clean().clone() {
            Some(d) => Box::pin(async move { Ok(d) }),
            None => missing(),
        }
    }
    fn person_credits<'a>(&'a self, _: &'a str, _: &'a Resolved, _: Priority) -> Call<'a, Credits> {
        let albums = self.albums.lock_clean().clone();
        Box::pin(async move {
            Ok(Credits {
                albums,
                ..Credits::default()
            })
        })
    }
    fn fetch_edition<'a>(
        &'a self,
        e: &'a EditionRef<'a>,
        _: &'a Resolved,
        _: Priority,
    ) -> Call<'a, Option<Value>> {
        self.calls.lock_clean().push(format!("edition {}", e.value));
        let r = self.editions.lock_clean().get(e.value).cloned();
        match r {
            Some(v) => Box::pin(async move { Ok(Some(v)) }),
            None => missing(),
        }
    }
}
