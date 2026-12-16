//! `GET /api/music/search` and `POST /api/music/resolve`: the music scopes' search in one request, and
//! the move of a search-only hit into the namespace that serves its page (`docs/spec/metadata.md` rule 52).
use super::catalog::{AlbumRef, Kind, pick};
use crate::{
    http::{
        AppError,
        auth::{Authed, Caller},
        validate::ValidJson,
    },
    libraries::{paths_visible, visibility},
    media::{list, params::Search as MediaSearch},
    metadata::{
        DEGRADED_HEADER, Search, Target, Walk, attach_track_counts, bare, cache_key, keyed, lang,
        mark_artists, mark_existing, mark_recordings, walk_cached, walk_with,
    },
    state::AppState,
};
use axum::{
    Json, Router,
    extract::{Query, State},
    http::{HeaderMap, HeaderValue, StatusCode},
    routing::{get, post},
};
use fliks_domain::{
    acl::{Action, Subject},
    external_id::Namespace,
    media::kind::MediaKind,
    metadata::limiter::Priority,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;

type Pairs = Query<Vec<(String, String)>>;

/// How long one catalog walk gets, rate waits included, before the library parts answer alone; each
/// provider gets half, so a failover still has time.
const CATALOG_CUT: Duration = Duration::from_secs(3);
/// How long a resolve waits for a provider.
const RESOLVE_CUT: Duration = Duration::from_secs(10);

pub fn routes(r: Router<AppState>) -> Router<AppState> {
    r.route("/api/music/search", get(search))
        .route("/api/music/resolve", post(resolve))
}

fn pairs(v: &[(&str, &str)]) -> Query<Vec<(String, String)>> {
    Query(
        v.iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
    )
}

#[derive(Default)]
struct Catalog {
    albums: Vec<Value>,
    artists: Vec<Value>,
    recordings: Vec<Value>,
    provider: Option<Namespace>,
    failed: bool,
    degraded: bool,
}

/// One walk through the search cache: `first` then, unless `alone`, the providers serving the kind.
async fn cached(
    st: &AppState,
    search: &Search<'_>,
    target: Option<Target>,
    (first, alone): (Vec<Namespace>, bool),
    (locale, viewer_lang): (&str, Option<&'static str>),
) -> Result<(Vec<Value>, Option<Namespace>, bool), AppError> {
    let key = cache_key(search, target, (None, None), locale);
    let walk = Walk::search(target, CATALOG_CUT / 2, viewer_lang, alone);
    walk_cached(st, first.into_iter(), search, &walk, key, |_| {}).await
}

/// Which buckets a search asks for: `albums`, `artists` and `tracks` (the catalog's recordings).
#[derive(Clone, Copy)]
struct Kinds {
    albums: bool,
    artists: bool,
    tracks: bool,
}

impl Kinds {
    fn parse(list: Option<&str>) -> Self {
        let has = |k: &str| list.is_none_or(|l| l.split(',').any(|x| x.trim() == k));
        Self {
            albums: has("albums"),
            artists: has("artists"),
            tracks: has("tracks"),
        }
    }
}

async fn catalog(st: &AppState, a: &Authed, text: &str, k: Kinds) -> Catalog {
    let Ok(lang) = lang(st, a).await else {
        return Catalog {
            failed: true,
            ..Catalog::default()
        };
    };
    let search = &Search::text(MediaKind::Album, text, None);
    let locale = lang.tmdb_locale.as_str();
    let walk = |target, first| async move {
        let asked = cached(st, search, target, first, (locale, a.lang()));
        tokio::time::timeout(CATALOG_CUT, asked)
            .await
            .unwrap_or_else(|_| {
                Err(AppError::with_message(
                    StatusCode::GATEWAY_TIMEOUT,
                    "timed out",
                ))
            })
    };
    let mut c = Catalog::default();
    let all = st.metadata.music_search_providers();
    if !all.is_empty() {
        match walk(Some(Target::All), (all, true)).await {
            Ok((hits, provider, degraded)) => {
                (c.provider, c.degraded) = (provider, degraded);
                for h in hits {
                    match h["hitType"].as_str() {
                        Some("album") if k.albums => c.albums.push(h),
                        Some("artist") if k.artists => c.artists.push(h),
                        Some("album" | "artist") => {}
                        _ if k.tracks => c.recordings.push(h),
                        _ => {}
                    }
                }
            }
            Err(_) => c.failed = true,
        }
        return c;
    }
    let some = |on: bool, target| {
        let walk = &walk;
        async move {
            match on {
                true => walk(target, (vec![], false)).await,
                false => Ok((vec![], None, false)),
            }
        }
    };
    let (albums, artists, recordings) = tokio::join!(
        some(k.albums, None),
        some(k.artists, Some(Target::Artist)),
        some(k.tracks, Some(Target::Recording)),
    );
    c.failed = albums.is_err() || artists.is_err() || recordings.is_err();
    c.degraded = [&albums, &artists, &recordings]
        .iter()
        .any(|r| r.as_ref().is_ok_and(|r| r.2));
    if let Ok((hits, provider, _)) = albums {
        (c.albums, c.provider) = (hits, provider);
    }
    c.artists = artists.map(|r| r.0).unwrap_or_default();
    c.recordings = recordings.map(|r| r.0).unwrap_or_default();
    c
}

/// `GET /api/music/search`: the library's albums, tracks and artists and the catalog's albums, artists and
/// recordings matching `q`, marked like the separate searches. `library=0` leaves the library part empty.
#[utoipa::path(get, path = "/api/music/search", responses((status = 200)))]
pub async fn search(
    State(st): State<AppState>,
    a: Authed,
    Query(q): Pairs,
) -> Result<(HeaderMap, Json<Value>), AppError> {
    a.require(Action::Read, Subject::Media)?;
    let text = bare(&q, "q")
        .map(|t| t.trim().to_owned())
        .unwrap_or_default();
    let limit = bare(&q, "limit")
        .and_then(|l| l.parse::<usize>().ok())
        .map_or(20, |l| l.clamp(1, 50));
    let k = Kinds::parse(bare(&q, "kinds").as_deref());
    let external = bare(&q, "catalog").as_deref() != Some("0") && text.chars().count() >= 2;
    let library = bare(&q, "library").as_deref() != Some("0");
    if text.is_empty() || !a.kinds().has(MediaKind::Album) {
        return Ok((
            HeaderMap::new(),
            Json(shape([json!([]), json!([]), json!([])], Catalog::default())),
        ));
    }
    let albums = async {
        if !k.albums || !library {
            return Ok(vec![]);
        }
        let p = MediaSearch::parse(
            &pairs(&[
                ("type", "album"),
                ("q", &text),
                ("limit", "20"),
                ("withTotal", "false"),
            ])
            .0,
        )?;
        let vis = visibility(&st.db, &a).await?;
        let page = list::find_all(
            &st.db,
            &p,
            &vis,
            a.kinds(),
            a.user_id(),
            paths_visible(a.perms()),
        )
        .await?;
        Ok::<_, AppError>(page.data)
    };
    let tracks = async {
        if !k.tracks || !library {
            return Ok(json!([]));
        }
        let q = pairs(&[("q", &text), ("limit", "12")]);
        Ok::<_, AppError>(
            crate::music::tracks(State(st.clone()), a.clone(), q)
                .await?
                .0,
        )
    };
    let artists = async {
        if !k.artists || !library {
            return Ok(json!([]));
        }
        let q = pairs(&[("role", "artist"), ("q", &text), ("limit", "12")]);
        Ok::<_, AppError>(
            crate::persons::list(State(st.clone()), a.clone(), q)
                .await?
                .0,
        )
    };
    let remote = async {
        if !external {
            return Catalog::default();
        }
        catalog(&st, &a, &text, k).await
    };
    let (albums, tracks, artists, mut c) = tokio::join!(albums, tracks, artists, remote);
    for bucket in [&mut c.albums, &mut c.artists, &mut c.recordings] {
        bucket.truncate(limit);
    }
    tokio::try_join!(
        mark_existing(&st.db, &a, MediaKind::Album, &mut c.albums),
        mark_artists(&st.db, &mut c.artists),
        mark_recordings(&st.db, &a, &mut c.recordings),
    )?;
    let mut albums = albums?;
    attach_track_counts(&st.db, &mut albums, "id").await?;
    attach_track_counts(&st.db, &mut c.albums, "existingMediaId").await?;
    let mut tracks = tracks?;
    if crate::settings::flag(&st.db, "karaoke.enabled", false).await
        && let Some(rows) = tracks.as_array_mut()
    {
        crate::karaoke::tag_tracks(&st, rows).await?;
    }
    let mut headers = HeaderMap::new();
    if c.degraded {
        headers.insert(DEGRADED_HEADER, HeaderValue::from_static("1"));
    }
    Ok((
        headers,
        keyed(&st, shape([json!(albums), tracks, artists?], c)).await,
    ))
}

fn shape([albums, tracks, artists]: [Value; 3], c: Catalog) -> Value {
    json!({
        "library": {"albums": albums, "tracks": tracks, "artists": artists},
        "catalog": {"albums": c.albums, "artists": c.artists, "recordings": c.recordings},
        "provider": c.provider.map(|p| p.as_str().to_owned()),
        "catalogFailed": c.failed,
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Resolve {
    pub(crate) kind: Kind,
    pub(crate) provider: String,
    pub(crate) external_id: String,
    pub(crate) title: String,
    pub(crate) artist: Option<String>,
    /// The album a recording is wanted on; its hit on that album comes first.
    #[serde(default)]
    pub(crate) album: Option<AlbumRef>,
}

impl Resolve {
    /// A recording hit of `provider`.
    pub(crate) fn recording(provider: &str, id: &str, title: &str, artist: Option<&str>) -> Self {
        Self {
            kind: Kind::Recording,
            provider: provider.to_owned(),
            external_id: id.to_owned(),
            title: title.to_owned(),
            artist: artist.map(str::to_owned),
            album: None,
        }
    }
}

fn named(p: Namespace, id: &str) -> Value {
    json!({"provider": p.as_str(), "externalId": id})
}

/// `POST /api/music/resolve`: the album, artist or recording of a search-only hit in the namespace that serves
/// album pages; 404 when that namespace does not know it.
#[utoipa::path(post, path = "/api/music/resolve", responses((status = 200)))]
pub async fn resolve(
    State(st): State<AppState>,
    a: Authed,
    ValidJson(body): ValidJson<Resolve>,
) -> Result<Json<Value>, AppError> {
    a.require(Action::Read, Subject::Media)?;
    Ok(Json(resolve_hit(&st, &a, &body).await?))
}

/// What `resolve` answers for `body`, for a caller that may read media.
pub(crate) async fn resolve_hit(
    st: &AppState,
    a: &Authed,
    body: &Resolve,
) -> Result<Value, AppError> {
    let known = st.namespaces();
    let source = known
        .parse(&body.provider)
        .ok_or_else(|| AppError::bad_request("provider: unknown"))?;
    let (title, id) = (body.title.trim(), body.external_id.trim());
    if title.is_empty() || id.is_empty() {
        return Err(AppError::bad_request("title and externalId: required"));
    }
    let id = &known
        .normalize(source, id)
        .ok_or_else(|| AppError::bad_request("externalId: invalid"))?;
    let md = &st.metadata;
    let miss = || AppError::not_found("Not found");
    let target = md
        .serving(MediaKind::Album)
        .into_iter()
        .find(|p| md.of(*p).has_work(MediaKind::Album))
        .ok_or_else(miss)?;
    if source == target {
        return Ok(named(source, id));
    }
    let artist = body
        .artist
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let lang = lang(st, a).await?;
    if body.kind == Kind::Album {
        let found = tokio::time::timeout(
            RESOLVE_CUT,
            md.find_by(target, source, id, &lang, Priority::Interactive),
        )
        .await;
        if let Ok(Ok(Some((own, MediaKind::Album)))) = found {
            return Ok(named(target, &own));
        }
    }
    let query = [Some(title), artist]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    let search = Search {
        kind: MediaKind::Album,
        query: if body.kind == Kind::Artist {
            title
        } else {
            &query
        },
        year: None,
        title: (body.kind == Kind::Album).then_some(title),
        author: artist.filter(|_| body.kind == Kind::Album),
        author_id: None,
        isbn: None,
        language: None,
        page: 1,
    };
    let target_kind = match body.kind {
        Kind::Album => None,
        Kind::Artist => Some(Target::Artist),
        Kind::Recording => Some(Target::Recording),
    };
    let walk = Walk::search(target_kind, RESOLVE_CUT, a.lang(), true);
    let hits = walk_with(
        st,
        [target].into_iter(),
        &search,
        Priority::Interactive,
        &walk,
    )
    .await?
    .hits;
    let hit = pick(body.kind, &hits, title, artist, body.album.as_ref()).ok_or_else(miss)?;
    let mut out = named(target, hit["externalId"].as_str().unwrap_or_default());
    if body.kind == Kind::Recording {
        out["album"] = named(
            target,
            hit["album"]["externalId"].as_str().unwrap_or_default(),
        );
        out["album"]["title"] = hit["album"]["title"].clone();
        if !hit["release"].is_null() {
            out["release"] = hit["release"].clone();
        }
    }
    Ok(out)
}
