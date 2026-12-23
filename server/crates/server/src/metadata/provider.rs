//! The one surface the server asks a metadata provider through (`metadata-orchestrator.md` rules 1-7).
use super::{Credits, PersonDetails, Upstream};
use fliks_domain::music::discovery::{SimilarArtist, TopTrack};
use fliks_domain::{
    external_id::Namespace,
    media::kind::MediaKind,
    metadata::{
        language::Resolved,
        limiter::{Limits, Priority},
    },
    release::scene::Entry,
};
use futures_util::future::BoxFuture;
use serde_json::Value;
use std::time::Duration;

pub type Call<'a, T> = BoxFuture<'a, Result<T, Upstream>>;

/// A title search; `year` is already dropped when it is not truthy (`metadata.md` rule 5).
pub struct Search<'a> {
    pub kind: MediaKind,
    pub query: &'a str,
    pub year: Option<i64>,
    pub title: Option<&'a str>,
    pub author: Option<&'a str>,
    pub author_id: Option<&'a str>,
    pub isbn: Option<&'a str>,
    pub language: Option<&'a str>,
    pub page: u32,
}

impl<'a> Search<'a> {
    /// A free-text search, the only form TMDB and TVDB read.
    pub fn text(kind: MediaKind, query: &'a str, year: Option<i64>) -> Self {
        Self {
            kind,
            query,
            year,
            title: None,
            author: None,
            author_id: None,
            isbn: None,
            language: None,
            page: 1,
        }
    }
}

/// What a provider's images are of (`provider-plugins.md` rule 18d).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageScope {
    Work,
    Season(u32),
    Episode(u32, u32),
    Person,
    Edition,
}

/// The slot an image candidate is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CandidateSlot {
    Poster,
    Fanart,
    Logo,
    Still,
    Cover,
    Photo,
}

impl CandidateSlot {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "poster" => Self::Poster,
            "fanart" => Self::Fanart,
            "logo" => Self::Logo,
            "still" => Self::Still,
            "cover" => Self::Cover,
            "photo" => Self::Photo,
            _ => return None,
        })
    }
}

/// One image a provider offers: an https `url` on its `imageHosts`, for `slot`.
#[derive(Debug, Clone, PartialEq)]
pub struct ImageCandidate {
    pub url: String,
    pub slot: CandidateSlot,
    pub language: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub score: Option<f64>,
}

/// What an album search looks for besides the albums themselves (`metadata.md` rule 52).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Target {
    Artist,
    Recording,
    /// Albums, artists and recordings in one call; each record names its kind in `hitType`.
    All,
}

impl Target {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Artist => "artist",
            Self::Recording => "recording",
            Self::All => "all",
        }
    }

    /// The capability a provider declares to be asked this target.
    pub fn capability(self) -> &'static str {
        match self {
            Self::Artist => "artistSearch",
            Self::Recording => "recordingSearch",
            Self::All => "musicSearch",
        }
    }
}

/// The artist a discovery call is about: its name, its MusicBrainz id and the ids the host holds for it.
#[derive(Debug, Clone, Default)]
pub struct ArtistRef {
    pub name: String,
    pub mbid: Option<String>,
    pub ids: Vec<(String, String)>,
}

/// The track a popularity call is about.
#[derive(Debug, Clone, Default)]
pub struct TrackRef {
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration_ms: Option<u32>,
    pub recording_id: Option<String>,
    pub isrc: Option<String>,
}

/// The calls of the `music-discovery` export, each declared as a capability under `album`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Discovery {
    TopTracks,
    SimilarArtists,
    TrackPopularity,
    Trending,
}

impl Discovery {
    pub fn capability(self) -> &'static str {
        match self {
            Self::TopTracks => "topTracks",
            Self::SimilarArtists => "similarArtists",
            Self::TrackPopularity => "trackPopularity",
            Self::Trending => "trending",
        }
    }
}

/// What a lyrics provider is asked: the track's facts (`music.md` rule 68).
#[derive(Debug, Clone, Default)]
pub struct LyricsQuery {
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration_ms: Option<u32>,
    pub recording_id: Option<String>,
    pub isrc: Option<String>,
    pub language: Option<String>,
}

/// One document of a format of `fliks_domain::lyrics::Format`, or the word that the track is instrumental.
#[derive(Debug, Clone, PartialEq)]
pub struct LyricsHit {
    pub format: String,
    pub document: String,
    pub instrumental: bool,
    pub lang: Option<String>,
    pub source_ref: Option<String>,
}

/// An edition named by an id namespace: `(Isbn, "978...")`, `(Asin, "B0...")`, `(OpenLibrary, "OL...M")`.
pub struct EditionRef<'a> {
    pub namespace: Namespace,
    pub value: &'a str,
}

pub trait MetadataProvider: Send + Sync {
    /// The registry key, as `preferredProvider` stores it.
    fn id(&self) -> Namespace;
    fn supports(&self, kind: MediaKind) -> bool;
    /// Whether `fetch_person` and `person_credits` are answered.
    fn has_persons(&self) -> bool;
    /// Whether `fetch_person` answers the ids of `ns` for `kind`: the provider's own namespace, or one
    /// its `findBy` lists (an image provider keyed by the artist id of another).
    fn serves_persons_of(&self, _kind: MediaKind, _ns: Namespace) -> bool {
        false
    }
    fn limits(&self) -> Limits;
    /// The provider's own namespaces whose ids are series (`seriesNamespaces`); none by default.
    fn series_namespaces(&self) -> &[String] {
        &[]
    }
    /// Whether a call can be made now: a plugin while it is up.
    fn available(&self) -> bool {
        true
    }
    /// How long a fetched `resource` (`work`, `children`, `edition`) answers without a call; `None` never expires.
    fn snapshot_ttl(&self, _resource: &str) -> Option<Duration> {
        Some(Duration::ZERO)
    }
    fn search<'a>(
        &'a self,
        q: &'a Search<'a>,
        lang: &'a Resolved,
        p: Priority,
    ) -> Call<'a, Vec<Value>>;
    fn fetch_work<'a>(
        &'a self,
        kind: MediaKind,
        id: &'a str,
        lang: &'a Resolved,
        p: Priority,
    ) -> Call<'a, Value>;
    /// The seasons of a series with their episodes, only `season` when given (a provider may return more).
    fn fetch_children<'a>(
        &'a self,
        kind: MediaKind,
        id: &'a str,
        season: Option<u32>,
        lang: &'a Resolved,
        p: Priority,
    ) -> Call<'a, Vec<Value>>;
    /// Season numbers and episode counts in one call.
    fn child_stubs<'a>(
        &'a self,
        kind: MediaKind,
        id: &'a str,
        lang: &'a Resolved,
        p: Priority,
    ) -> Call<'a, Vec<Value>>;
    /// The id and kind this provider knows the work of `source`'s `id` by.
    fn find_by<'a>(
        &'a self,
        source: Namespace,
        id: &'a str,
        lang: &'a Resolved,
        p: Priority,
    ) -> Call<'a, Option<(String, MediaKind)>>;
    /// The id this provider knows the work of `kind` that `source`'s `id` names by; by default the
    /// answer of `find_by` when it is of that kind.
    fn find_by_kind<'a>(
        &'a self,
        source: Namespace,
        id: &'a str,
        kind: MediaKind,
        lang: &'a Resolved,
        p: Priority,
    ) -> Call<'a, Option<String>> {
        Box::pin(async move {
            Ok(self
                .find_by(source, id, lang, p)
                .await?
                .and_then(|(id, k)| (k == kind).then_some(id)))
        })
    }
    fn fetch_person<'a>(
        &'a self,
        id: &'a str,
        lang: &'a Resolved,
        p: Priority,
    ) -> Call<'a, PersonDetails>;
    fn person_credits<'a>(
        &'a self,
        id: &'a str,
        lang: &'a Resolved,
        p: Priority,
    ) -> Call<'a, Credits>;
    /// Whether `search` is answered for `kind`.
    fn has_search(&self, _kind: MediaKind) -> bool {
        true
    }
    /// Whether `fetch_work` answers for `kind`: the provider can serve the page of its own hits.
    fn has_work(&self, _kind: MediaKind) -> bool {
        true
    }
    /// Whether `search_target` is answered for `target`.
    fn has_target_search(&self, _target: Target) -> bool {
        false
    }
    /// The artists or recordings matching `q` (kind `album`), as the provider's records.
    fn search_target<'a>(
        &'a self,
        _target: Target,
        _q: &'a Search<'a>,
        _lang: &'a Resolved,
        _p: Priority,
    ) -> Call<'a, Vec<Value>> {
        Box::pin(async { Err(Upstream::new(Some(404), "the provider has no such search")) })
    }
    /// Whether `recording_releases` is answered (the `recordingReleases` capability under `album`).
    fn has_recording_releases(&self) -> bool {
        false
    }
    /// The releases holding the recording `id` of `source` (`musicbrainz` or `isrc`), in this provider's namespace.
    fn recording_releases<'a>(
        &'a self,
        _source: Namespace,
        _id: &'a str,
        _p: Priority,
    ) -> Call<'a, Vec<String>> {
        Box::pin(async {
            Err(Upstream::new(
                Some(404),
                "the provider has no recording releases",
            ))
        })
    }
    /// Whether `list` is answered for `kind`.
    fn has_lists(&self, _kind: MediaKind) -> bool {
        false
    }
    /// A global list (`trending`, `popular`, `upcoming`, `genres`, `discover`) as a JSON array.
    fn list<'a>(
        &'a self,
        _kind: MediaKind,
        _name: &'a str,
        _params: &'a [(String, String)],
        _lang: &'a Resolved,
        _p: Priority,
    ) -> Call<'a, Value> {
        Box::pin(async { Err(Upstream::new(Some(404), "the provider has no lists")) })
    }
    /// One edition record (`book-metadata.md` rule 4 keys); `None` for a namespace the provider cannot look up, without a call.
    fn fetch_edition<'a>(
        &'a self,
        _e: &'a EditionRef<'a>,
        _lang: &'a Resolved,
        _p: Priority,
    ) -> Call<'a, Option<Value>> {
        Box::pin(async { Ok(None) })
    }
    /// Whether `scene_mapped_ids` and `scene_mapping` answer for the `tvdb` origin.
    fn has_scene(&self) -> bool {
        false
    }
    /// The TVDB ids this provider has a scene mapping for (`scene-numbering.md` rule 3).
    fn scene_mapped_ids<'a>(&'a self, _p: Priority) -> Call<'a, Vec<String>> {
        Box::pin(async {
            Err(Upstream::new(
                Some(404),
                "the provider has no scene mapping",
            ))
        })
    }
    /// The scene to aired numbering of one TVDB id; `None` when the provider has none for it.
    fn scene_mapping<'a>(&'a self, _id: &'a str, _p: Priority) -> Call<'a, Option<Vec<Entry>>> {
        Box::pin(async {
            Err(Upstream::new(
                Some(404),
                "the provider has no scene mapping",
            ))
        })
    }
    /// Whether `fetch_lyrics` answers (the `lyrics` capability under `album`).
    /// The version of the plugin behind the provider: a new one makes its cached lyrics misses due.
    fn version(&self) -> &str {
        ""
    }
    fn has_lyrics(&self) -> bool {
        false
    }
    /// The lyrics of a track; `None` is a miss.
    fn fetch_lyrics<'a>(
        &'a self,
        _q: &'a LyricsQuery,
        _p: Priority,
    ) -> Call<'a, Option<LyricsHit>> {
        Box::pin(async { Err(Upstream::new(Some(404), "the provider has no lyrics")) })
    }
    /// Whether the discovery call `d` answers (its capability under `album`).
    fn has_discovery(&self, _d: Discovery) -> bool {
        false
    }
    /// The artist's most listened tracks, best first, at most `limit`.
    fn top_tracks<'a>(
        &'a self,
        _artist: &'a ArtistRef,
        _limit: usize,
        _p: Priority,
    ) -> Call<'a, Vec<TopTrack>> {
        Box::pin(async { Err(Upstream::new(Some(404), "the provider has no top tracks")) })
    }
    /// The artists closest to this one, closest first, at most `limit`.
    fn similar_artists<'a>(
        &'a self,
        _artist: &'a ArtistRef,
        _limit: usize,
        _p: Priority,
    ) -> Call<'a, Vec<SimilarArtist>> {
        Box::pin(async {
            Err(Upstream::new(
                Some(404),
                "the provider has no similar artists",
            ))
        })
    }
    /// One popularity (0 to 100) per track, in order; `None` when the provider does not know the track.
    fn track_popularity<'a>(
        &'a self,
        _tracks: &'a [TrackRef],
        _p: Priority,
    ) -> Call<'a, Vec<Option<f32>>> {
        Box::pin(async {
            Err(Upstream::new(
                Some(404),
                "the provider has no track popularity",
            ))
        })
    }
    /// The week's most listened albums, artists or recordings (`target`) as search records.
    fn trending<'a>(
        &'a self,
        _target: &'a str,
        _lang: &'a Resolved,
        _p: Priority,
    ) -> Call<'a, Vec<Value>> {
        Box::pin(async { Err(Upstream::new(Some(404), "the provider has no trends")) })
    }
    /// Whether `images` answers for `kind` (the `images` capability).
    fn has_images(&self, _kind: MediaKind) -> bool {
        false
    }
    /// The image candidates of `scope` of the work, person or edition `id` of this provider.
    fn images<'a>(
        &'a self,
        _kind: MediaKind,
        _id: &'a str,
        _scope: ImageScope,
        _lang: &'a Resolved,
        _p: Priority,
    ) -> Call<'a, Vec<ImageCandidate>> {
        Box::pin(async { Err(Upstream::new(Some(404), "the provider has no images")) })
    }
    /// Chapters of an audio edition (`audnexus::Chapters` JSON); `None` when unsupported.
    fn fetch_chapters<'a>(
        &'a self,
        _asin: &'a str,
        _lang: &'a Resolved,
        _p: Priority,
    ) -> Call<'a, Option<Value>> {
        Box::pin(async { Ok(None) })
    }
}

/// Stands in for a provider that is not registered: every call fails 503.
pub(super) struct Absent(pub Namespace);

impl Absent {
    fn off<T: Send + 'static>(&self) -> Call<'static, T> {
        let e = Upstream::outage(format!("the {} provider is not installed", self.0));
        Box::pin(async move { Err(e) })
    }
}

impl MetadataProvider for Absent {
    fn id(&self) -> Namespace {
        self.0
    }
    fn supports(&self, _: MediaKind) -> bool {
        false
    }
    fn has_persons(&self) -> bool {
        false
    }
    fn limits(&self) -> Limits {
        Limits::new(1.0, 1)
    }
    fn available(&self) -> bool {
        false
    }
    fn search<'a>(
        &'a self,
        _: &'a Search<'a>,
        _: &'a Resolved,
        _: Priority,
    ) -> Call<'a, Vec<Value>> {
        self.off()
    }
    fn fetch_work<'a>(
        &'a self,
        _: MediaKind,
        _: &'a str,
        _: &'a Resolved,
        _: Priority,
    ) -> Call<'a, Value> {
        self.off()
    }
    fn fetch_children<'a>(
        &'a self,
        _: MediaKind,
        _: &'a str,
        _: Option<u32>,
        _: &'a Resolved,
        _: Priority,
    ) -> Call<'a, Vec<Value>> {
        self.off()
    }
    fn child_stubs<'a>(
        &'a self,
        _: MediaKind,
        _: &'a str,
        _: &'a Resolved,
        _: Priority,
    ) -> Call<'a, Vec<Value>> {
        self.off()
    }
    fn find_by<'a>(
        &'a self,
        _: Namespace,
        _: &'a str,
        _: &'a Resolved,
        _: Priority,
    ) -> Call<'a, Option<(String, MediaKind)>> {
        self.off()
    }
    fn fetch_person<'a>(
        &'a self,
        _: &'a str,
        _: &'a Resolved,
        _: Priority,
    ) -> Call<'a, PersonDetails> {
        self.off()
    }
    fn person_credits<'a>(&'a self, _: &'a str, _: &'a Resolved, _: Priority) -> Call<'a, Credits> {
        self.off()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn an_unregistered_provider_answers_503_instead_of_panicking() {
        let db = sqlx::PgPool::connect_lazy("postgres://x@127.0.0.1:1/x").unwrap();
        let md = super::super::Metadata::new(db);
        let p = md.of(Namespace::TMDB);
        let lang = fliks_domain::metadata::language::resolve(None, None);
        let e = p
            .fetch_work(MediaKind::Movie, "1", &lang, Priority::Interactive)
            .await
            .unwrap_err();
        assert!(e.is_outage() && !p.available());
    }
}
