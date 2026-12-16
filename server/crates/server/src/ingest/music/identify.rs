//! Identification of an album built from files (`docs/spec/music.md`, section Identification): the ids the tags
//! carry first, else a search ranked by the distance of the tags to each release.
use super::{
    stored_tags,
    tags::{AlbumTags, Named, TrackTags},
};
use crate::{
    http::AppError,
    media::external_ids::{self, Link},
    metadata::{
        MetaError, Search,
        music::{
            Asked, Create, Fetched, Source, aliases, classify, fetch, fetch_edition, write_album,
        },
        walk,
    },
    settings,
    state::AppState,
};
use fliks_domain::{
    external_id::{ExternalProvider, Namespace},
    media::kind::MediaKind,
    metadata::{language::Resolved, limiter::Priority},
    music::{
        matcher::{self, Config, Local, LocalTrack, Remote, RemoteTrack, Scored, Verdict},
        path::{AlbumGuess, album_of_path},
        provider::{self, Album, Edition},
    },
};
use serde_json::Value;

const NS: Namespace = Namespace::MUSICBRAINZ;
/// Search hits worth a release lookup, and the releases of a hit worth fetching with their tracks.
const HITS: usize = 3;
const RELEASES: usize = 3;
/// A search hit whose album and artist are further than this from the tags is not looked at.
const HIT_LIMIT: f64 = 0.5;
/// Tracks whose ISRC is looked up: one provider call each.
const ISRC_TRACKS: usize = 4;

/// How far a group an identification starts from can be trusted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Trust {
    /// Named by the tags or by a manual pick: applied whatever the distance.
    Named,
    /// A guess to check against its releases (a release id found by search).
    Guess,
    /// Found by the ISRCs or the barcode: applied only when a release of it scores `Auto`.
    Ids,
}

/// The group most of the resolved tracks name: at least two of them, and more than half.
fn majority(groups: Vec<String>) -> Option<String> {
    let top = common(groups.iter().cloned())?;
    let n = groups.iter().filter(|g| **g == top).count();
    (n >= 2 && n * 2 > groups.len()).then_some(top)
}

/// A release the files may be, as a review offers it.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub group: String,
    pub release: String,
    pub title: String,
    pub artists: Vec<String>,
    pub year: Option<i32>,
    /// 0 to 1.
    pub similarity: f64,
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Applied,
    /// The album was folded into this one, which holds the release.
    Merged(i32),
    Review(Vec<Candidate>),
    Nothing,
}

/// The thresholds and the pressing preferences of the settings `music.match.auto` and `music.match.review`
/// (percent, 90 and 80), `music.pressing.countries` and `music.pressing.media` (JSON arrays).
pub async fn config(st: &AppState) -> Config {
    Config::from_percent(
        settings::number(&st.db, "music.match.auto", 90.0).await,
        settings::number(&st.db, "music.match.review", 80.0).await,
        settings::list(&st.db, "music.pressing.countries").await,
        settings::list(&st.db, "music.pressing.media").await,
    )
}

fn common<T: Clone + Eq + std::hash::Hash>(items: impl Iterator<Item = T>) -> Option<T> {
    super::most_common(items)
}

/// The `Artist/Album (Year)` folder the files sit in, when it follows Fliks naming: it names the album over
/// the tags.
fn folder_of(rels: &[&str]) -> Option<AlbumGuess> {
    let named: Vec<AlbumGuess> = rels
        .iter()
        .map(|r| album_of_path(r))
        .filter(AlbumGuess::follows_naming)
        .collect();
    let top = common(named.iter().filter_map(|g| g.title.clone()));
    named.into_iter().find(|g| g.title == top)
}

/// What the files of the album say, the folder naming it first.
fn local_of(title: &str, tags: &[TrackTags], folder: Option<&AlbumGuess>) -> Local {
    let album = AlbumTags::of(tags);
    let named = |f: fn(&AlbumGuess) -> Option<String>| folder.and_then(f);
    Local {
        album: named(|g| g.title.clone())
            .or(album.album)
            .unwrap_or_else(|| title.to_owned()),
        artist: named(|g| g.artist.clone()).unwrap_or(album.artist),
        year: album.year,
        original_year: album.original_year.or(folder.and_then(|g| g.year)),
        media: common(
            tags.iter()
                .filter_map(|t| t.media.as_deref().map(|m| provider::medium(m).to_owned())),
        ),
        label: common(tags.iter().filter_map(|t| t.label.clone())),
        catalog: common(tags.iter().filter_map(|t| t.catalog.clone())),
        barcode: common(tags.iter().filter_map(|t| t.barcode.clone())),
        discs: tags.iter().filter_map(|t| t.disc_total.or(t.disc)).max(),
        tracks: tags
            .iter()
            .map(|t| LocalTrack {
                title: t.title.clone().unwrap_or_default(),
                artist: t
                    .artists
                    .iter()
                    .map(|n: &Named| n.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", "),
                disc: Some(t.disc_number()),
                number: t.track,
                duration_ms: t.duration_ms,
                recording: t.recording.clone(),
                isrc: t.isrc.clone(),
            })
            .collect(),
    }
}

fn remote_of(album: &Album, ed: &Edition) -> Remote {
    let artists = if ed.artists.is_empty() {
        &album.artists
    } else {
        &ed.artists
    };
    Remote {
        album: ed.release.title.clone(),
        artist: artists
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>()
            .join(", "),
        year: ed
            .release
            .release_date
            .map(|d| chrono::Datelike::year(&d))
            .or(album.year),
        first_year: album.year,
        country: ed.release.country.clone(),
        media: ed.release.media.map(str::to_owned),
        label: ed.release.label.clone(),
        catalog: ed.release.catalog_number.clone(),
        barcode: ed.release.barcode.clone(),
        discs: ed.release.disc_count,
        tracks: ed
            .tracks
            .iter()
            .map(|t| RemoteTrack {
                title: t.title.clone(),
                artist: t
                    .credits
                    .iter()
                    .filter(|c| c.role == "artist")
                    .map(|c| c.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", "),
                disc: Some(t.disc_number),
                number: t.number,
                duration_ms: t.duration_ms,
                recording: t.recording_id.clone(),
                isrc: t.isrc.clone(),
            })
            .collect(),
    }
}

/// The release the files are best, among the releases of one group: the one the tags name, else the ones the
/// files may be (barcode, room for the files, year, track count, pressing preferences), fetched with their tracks.
async fn best_release(
    st: &AppState,
    f: &Fetched,
    local: &Local,
    wanted: Option<&str>,
    cfg: &Config,
    lang: &Resolved,
    prio: Priority,
) -> Result<Option<(Edition, Scored)>, AppError> {
    let n = i32::try_from(local.tracks.len()).unwrap_or(i32::MAX);
    let rank = |list: &[String], v: Option<&str>| {
        v.and_then(|v| list.iter().position(|p| p.eq_ignore_ascii_case(v)))
            .unwrap_or(list.len())
    };
    let mut releases = f.releases.clone();
    releases.sort_by_key(|r| {
        let barcode = match (&local.barcode, &r.barcode) {
            (Some(a), Some(b)) => !matcher::same_barcode(a, b),
            _ => true,
        };
        let year_gap = match (local.year, r.release_date) {
            (Some(y), Some(d)) => (chrono::Datelike::year(&d) - y).abs(),
            _ => i32::MAX,
        };
        (
            barcode,
            r.track_count.is_some_and(|c| c < n),
            year_gap,
            r.track_count.map_or(i32::MAX, |c| (c - n).abs()),
            rank(&cfg.countries, r.country.as_deref()),
            rank(&cfg.media, r.media),
            r.release_date,
        )
    });
    let mut ids: Vec<String> = wanted.map(str::to_owned).into_iter().collect();
    if ids.is_empty() {
        ids = releases
            .iter()
            .take(RELEASES)
            .map(|r| r.external_id.clone())
            .collect();
    }
    let mut best: Option<(Edition, Scored)> = None;
    for id in ids {
        let ed = match fetch_edition(st, NS, &id, lang, prio).await {
            Ok(e) => e,
            Err(e) if e.is_outage() => return Err(e),
            Err(e) => {
                tracing::warn!("release {id} skipped: {}", e.text());
                continue;
            }
        };
        let scored = matcher::score(local, &remote_of(&f.album, &ed), cfg);
        if best
            .as_ref()
            .is_none_or(|(_, b)| scored.distance < b.distance)
        {
            best = Some((ed, scored));
        }
    }
    Ok(best)
}

/// The release groups a search offers for the files, closest first.
async fn search_groups(
    st: &AppState,
    local: &Local,
    artist_id: Option<&str>,
    prio: Priority,
) -> Result<Vec<String>, AppError> {
    let query = format!("{} {}", local.artist, local.album)
        .trim()
        .to_owned();
    let search = Search {
        kind: MediaKind::Album,
        query: &query,
        // The tag year is the pressing's: a reissue sits decades after the group's first release.
        year: None,
        title: Some(&local.album),
        author: Some(local.artist.as_str()).filter(|a| !a.is_empty()),
        author_id: artist_id,
        isbn: None,
        language: None,
        page: 1,
    };
    let hits = walk(st, [NS].into_iter(), &search, prio).await?;
    let mut ranked: Vec<(f64, String)> = hits
        .iter()
        .filter_map(|h| {
            let id = h["externalId"].as_str()?.to_owned();
            let artists = h["artists"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            let year = h["year"].as_i64().and_then(|y| i32::try_from(y).ok());
            let d = matcher::album_distance(
                &local.album,
                &local.artist,
                (local.year, local.original_year),
                (h["title"].as_str().unwrap_or_default(), &artists, year),
            );
            (d <= HIT_LIMIT).then_some((d, id))
        })
        .collect();
    ranked.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(ranked.into_iter().take(HITS).map(|(_, id)| id).collect())
}

struct Found {
    fetched: Fetched,
    edition: Edition,
    scored: Scored,
}

impl Found {
    fn describe(&self, how: &str) -> String {
        format!(
            "release group {} release {} \"{}\" ({how}), similarity {:.0}%, worst track {:.2}",
            self.fetched.album.external_id,
            self.edition.release.external_id,
            self.edition.release.title,
            self.scored.similarity() * 100.0,
            self.scored.worst_track,
        )
    }
}

async fn language(st: &AppState, media: i32) -> Result<Resolved, AppError> {
    let library: Option<i32> = sqlx::query_scalar(r#"SELECT "libraryId" FROM media WHERE id = $1"#)
        .bind(media)
        .fetch_optional(&st.db)
        .await?
        .flatten();
    Ok(match library {
        Some(l) => crate::metadata::library_language(st, l).await?,
        None => st.metadata.lang.resolve(None).await?,
    })
}

/// Links `media` to the release and writes it. A release another album already holds (its id or an alias)
/// absorbs this album instead.
async fn link_release(
    st: &AppState,
    media: i32,
    fetched: Fetched,
    edition: Edition,
    lang: &Resolved,
    prio: Priority,
) -> Result<Outcome, AppError> {
    let release = edition.release.external_id.clone();
    if let Some(other) = aliases::album_of(&st.db, &release).await?
        && other != media
    {
        if aliases::absorb_into(st, media, other).await? {
            st.ingest.settle.schedule(st, other).await;
            return Ok(Outcome::Merged(other));
        }
        tracing::warn!("album #{media}: an album of another library holds the release {release}");
        return Ok(Outcome::Nothing);
    }
    let linked = {
        let mut c = st.db.acquire().await?;
        external_ids::link(
            &mut c,
            &st.namespaces(),
            media,
            MediaKind::Album,
            NS,
            &release,
        )
        .await?
    };
    if linked != Link::Linked {
        return Ok(Outcome::Applied);
    }
    let src = Source { fetched, edition };
    write_album(
        st,
        media,
        NS,
        &src,
        &release,
        lang,
        (Create::Unmonitored, prio),
    )
    .await?;
    Ok(Outcome::Applied)
}

/// The release group `source`'s `id` names, by the provider's find-by; an outage is an error.
async fn group_by(
    st: &AppState,
    source: Namespace,
    id: &str,
    lang: &Resolved,
    prio: Priority,
) -> Result<Option<String>, AppError> {
    match st.metadata.find_by(NS, source, id, lang, prio).await {
        Ok(found) => Ok(found
            .filter(|(_, kind)| *kind == MediaKind::Album)
            .map(|(group, _)| group)),
        Err(MetaError::Upstream(u)) if !u.is_outage() => {
            tracing::warn!("{} {id}: no release group: {u}", source.as_str());
            Ok(None)
        }
        Err(e) => Err(crate::metadata::music::meta_fail(NS, e)),
    }
}

/// The group the ids the files carry name: the tags' MusicBrainz ids, then the ISRCs, then the barcode.
async fn file_group(
    st: &AppState,
    tags: &[TrackTags],
    folder: Option<&AlbumGuess>,
    (local, lang, prio): (&Local, &Resolved, Priority),
) -> Result<Option<(String, Trust)>, AppError> {
    if let Some(g) = common(tags.iter().filter_map(|t| t.release_group.clone())) {
        return Ok(Some((g, Trust::Named)));
    }
    if let Some(r) = common(tags.iter().filter_map(|t| t.release.clone())) {
        let search = Search::text(MediaKind::Album, &r, local.year.map(i64::from));
        let hits = walk(st, [NS].into_iter(), &search, prio).await?;
        return Ok(hits.first().and_then(|h| {
            h["externalId"]
                .as_str()
                .map(|g| (g.to_owned(), Trust::Guess))
        }));
    }
    let mut isrcs: Vec<&str> = vec![];
    for i in tags.iter().filter_map(|t| t.isrc.as_deref()) {
        if !isrcs.contains(&i) {
            isrcs.push(i);
        }
    }
    let mut groups = vec![];
    for isrc in isrcs.into_iter().take(ISRC_TRACKS) {
        let source = Namespace::Core(ExternalProvider::Isrc);
        groups.extend(group_by(st, source, isrc, lang, prio).await?);
    }
    if let Some(g) = majority(groups) {
        return Ok(Some((g, Trust::Ids)));
    }
    let Some(code) = common(tags.iter().filter_map(|t| t.barcode.clone())) else {
        return Ok(None);
    };
    let Some(source) = Namespace::parse("barcode") else {
        return Ok(None);
    };
    let Some(g) = group_by(st, source, &code, lang, prio).await? else {
        return Ok(None);
    };
    if let Some(f) = folder {
        let title = match fetch(st, NS, &g, lang, prio).await {
            Ok(f) => f.album.title,
            Err(e) if e.is_outage() => return Err(e),
            Err(_) => return Ok(None),
        };
        let named = f.title.as_deref().unwrap_or_default();
        if matcher::album_distance(named, "", (None, None), (&title, "", None)) > HIT_LIMIT {
            return Ok(None);
        }
    }
    Ok(Some((g, Trust::Ids)))
}

/// Identifies an album that holds no id (`identify_media` of the settle), or reads the files of one again
/// for review. The ids of the tags decide alone; otherwise the best release applies when it passes the
/// automatic threshold.
pub async fn identify_media(st: &AppState, media: i32) -> Result<Outcome, AppError> {
    let held: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM media_external_ids WHERE "mediaId" = $1 AND provider = 'musicbrainz')"#,
    )
    .bind(media)
    .fetch_one(&st.db)
    .await?;
    if held || !st.metadata.available(NS) {
        return Ok(Outcome::Nothing);
    }
    identify(st, media, None, Priority::Background, true).await
}

/// The releases the files may be, closest first, for a review: nothing is applied.
pub async fn candidates(st: &AppState, media: i32) -> Result<Vec<Candidate>, AppError> {
    match identify(st, media, None, Priority::Interactive, false).await? {
        Outcome::Review(list) => Ok(list),
        _ => Ok(vec![]),
    }
}

/// `group` given: the album is that release, or the group's best release, whatever the distance (a manual pick).
pub async fn identify(
    st: &AppState,
    media: i32,
    group: Option<&str>,
    prio: Priority,
    apply_best: bool,
) -> Result<Outcome, AppError> {
    let title: Option<String> = sqlx::query_scalar("SELECT title FROM media WHERE id = $1")
        .bind(media)
        .fetch_optional(&st.db)
        .await?;
    let Some(title) = title else {
        return Ok(Outcome::Nothing);
    };
    let all = stored_tags(st, media).await?;
    let folder = folder_of(&all.iter().map(|(_, r, _)| r.as_str()).collect::<Vec<_>>());
    let tags: Vec<TrackTags> = all.into_iter().map(|(_, _, t)| t).collect();
    if tags.is_empty() {
        // No file to match: the group's target release, as a new album of the library would be.
        let library: Option<i32> =
            sqlx::query_scalar(r#"SELECT "libraryId" FROM media WHERE id = $1"#)
                .bind(media)
                .fetch_optional(&st.db)
                .await?
                .flatten();
        let (Some(group), Some(library), true) = (group, library, apply_best) else {
            return Ok(Outcome::Nothing);
        };
        let lang = language(st, media).await?;
        let profile = crate::libraries::metadata_profile(&st.db, library).await?;
        let src = classify(st, NS, group, &lang, prio)
            .await?
            .pick(st, NS, &lang, &profile, None, prio)
            .await?;
        return link_release(st, media, src.fetched, src.edition, &lang, prio).await;
    }
    let cfg = config(st).await;
    let local = local_of(&title, &tags, folder.as_ref());
    let lang = language(st, media).await?;
    let release = common(tags.iter().filter_map(|t| t.release.clone()));
    let decided = match group {
        Some(g) => Some((g.to_owned(), Trust::Named)),
        None if apply_best => file_group(st, &tags, folder.as_ref(), (&local, &lang, prio)).await?,
        None => None,
    };
    if let Some((g, trust)) = decided.filter(|_| apply_best) {
        let (fetched, named) = match classify(st, NS, &g, &lang, prio).await? {
            Asked::Group(f) => (*f, None),
            Asked::Release(src) => {
                let release = src.release().to_owned();
                (src.fetched, Some(release))
            }
        };
        let wanted = named.as_deref().or(release
            .as_deref()
            .filter(|r| fetched.releases.iter().any(|x| x.external_id == *r)));
        if wanted.is_some() || trust != Trust::Guess {
            let best = best_release(st, &fetched, &local, wanted, &cfg, &lang, prio).await?;
            match best {
                None if trust != Trust::Ids => return Ok(Outcome::Nothing),
                None => {
                    tracing::info!("album #{media}: no readable release in the group its ids name")
                }
                Some((edition, scored)) => {
                    let found = Found {
                        fetched,
                        edition,
                        scored,
                    };
                    if trust != Trust::Ids || found.scored.verdict(&cfg) == Verdict::Auto {
                        tracing::info!("album #{media}: {}", found.describe("named by its ids"));
                        return link_release(st, media, found.fetched, found.edition, &lang, prio)
                            .await;
                    }
                    tracing::info!(
                        "album #{media}: {}",
                        found.describe("found by its ids, too far")
                    );
                }
            }
        }
    }
    let artist_id = tags
        .iter()
        .find_map(|t| t.album_artists.first().and_then(|n| n.mbid.clone()));
    let mut best: Option<Found> = None;
    let mut review = vec![];
    for g in search_groups(st, &local, artist_id.as_deref(), prio).await? {
        let fetched = match fetch(st, NS, &g, &lang, prio).await {
            Ok(f) => f,
            Err(e) if e.is_outage() => return Err(e),
            Err(e) => {
                tracing::warn!("release group {g} skipped: {}", e.text());
                continue;
            }
        };
        let Some((edition, scored)) =
            best_release(st, &fetched, &local, None, &cfg, &lang, prio).await?
        else {
            continue;
        };
        if scored.verdict(&cfg) != Verdict::Reject {
            review.push(Candidate {
                group: g.clone(),
                release: edition.release.external_id.clone(),
                title: edition.release.title.clone(),
                artists: fetched
                    .album
                    .artists
                    .iter()
                    .map(|c| c.name.clone())
                    .collect(),
                year: fetched.album.year,
                similarity: scored.similarity(),
            });
        }
        if best
            .as_ref()
            .is_none_or(|b| scored.distance < b.scored.distance)
        {
            best = Some(Found {
                fetched,
                edition,
                scored,
            });
        }
    }
    review.sort_by(|a, b| b.similarity.total_cmp(&a.similarity));
    match best {
        Some(b) if apply_best && b.scored.verdict(&cfg) == Verdict::Auto => {
            tracing::info!("album #{media}: applying {}", b.describe("best match"));
            link_release(st, media, b.fetched, b.edition, &lang, prio).await
        }
        best if !review.is_empty() => {
            if let Some(b) = best {
                tracing::info!(
                    "album #{media}: {} candidate(s) for review, best {}",
                    review.len(),
                    b.describe("best match")
                );
            }
            Ok(Outcome::Review(review))
        }
        Some(b) => {
            tracing::info!(
                "album #{media}: no match, closest {}",
                b.describe("below the review threshold")
            );
            Ok(Outcome::Nothing)
        }
        None => {
            tracing::info!("album #{media}: no match, the search found no release group");
            Ok(Outcome::Nothing)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tags(album: &str, artist: &str, n: i32) -> TrackTags {
        TrackTags {
            album: Some(album.into()),
            title: Some(format!("t{n}")),
            track: Some(n),
            artists: vec![Named {
                name: artist.into(),
                mbid: None,
            }],
            year: Some(1999),
            ..Default::default()
        }
    }

    #[test]
    fn the_local_album_is_what_most_files_say() {
        let l = local_of(
            "Folder",
            &[
                tags("Alpha", "Ana", 1),
                tags("Alpha", "Ana", 2),
                tags("Other", "Ana", 3),
            ],
            None,
        );
        assert_eq!(
            (l.album.as_str(), l.artist.as_str(), l.year),
            ("Alpha", "Ana", Some(1999))
        );
        assert_eq!(l.tracks.len(), 3);
        assert_eq!(
            local_of("Folder", &[TrackTags::default()], None).album,
            "Folder"
        );
    }

    #[test]
    fn isrc_groups_need_two_tracks_and_a_strict_majority() {
        let g = |l: &[&str]| majority(l.iter().map(|s| (*s).to_owned()).collect());
        assert_eq!(g(&["a", "a", "b"]).as_deref(), Some("a"));
        assert_eq!(g(&["a"]), None);
        assert_eq!(g(&["a", "b", "c", "d"]), None);
        assert_eq!(g(&["a", "a", "b", "b"]), None);
    }

    #[test]
    fn a_fliks_named_folder_names_the_album_over_the_tags() {
        let folder = folder_of(&["Ana/Gamma (1971)/01.mp3", "Ana/Gamma (1971)/02.mp3"]);
        let l = local_of("x", &[tags("Alpha", "Bo", 1)], folder.as_ref());
        assert_eq!(
            (l.album.as_str(), l.artist.as_str(), l.original_year),
            ("Gamma", "Ana", Some(1971))
        );
        assert!(folder_of(&["Ana/Gamma/01.mp3"]).is_none());
    }

    #[test]
    fn a_release_is_scored_against_the_files() {
        let album = provider::album(
            &json!({"externalId": "5b11f4ce-a62d-471e-81fc-a69a8278c7da", "title": "Alpha",
            "artists": [{"name": "Ana"}]}),
        )
        .unwrap();
        let ed = provider::edition(&json!({"externalId": "b10bbbfc-cf9e-42e0-be17-e2c3e1d2600d", "title": "Alpha",
            "releaseDate": "1999-05-01", "tracks": [{"title": "t1", "number": 1}, {"title": "t2", "number": 2}]}))
        .unwrap();
        let local = local_of(
            "x",
            &[tags("Alpha", "Ana", 1), tags("Alpha", "Ana", 2)],
            None,
        );
        let s = matcher::score(&local, &remote_of(&album, &ed), &Config::default());
        assert_eq!(
            s.verdict(&Config::default()),
            Verdict::Auto,
            "{}",
            s.distance
        );
    }
}
