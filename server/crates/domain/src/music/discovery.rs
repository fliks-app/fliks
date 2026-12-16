//! Checks on what a provider answers to `topTracks`, `similarArtists` and `trackPopularity`.
use super::matcher::normalize;
use crate::external_id::ExternalProvider;
use serde_json::Value;

const MAX_ENTRIES: usize = 50;
const MAX_TEXT: usize = 500;
const MAX_URL: usize = 2_000;
const DURATION_TOLERANCE_MS: u32 = 3_000;

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopTrack {
    pub title: String,
    pub recording_id: Option<String>,
    pub isrc: Option<String>,
    pub external_id: Option<String>,
    pub duration_ms: Option<u32>,
    pub album_title: Option<String>,
    pub cover_url: Option<String>,
    pub listen_count: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SimilarArtist {
    pub name: String,
    pub mbid: Option<String>,
    pub external_id: Option<String>,
    pub image_url: Option<String>,
    pub score: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OwnedTrack {
    pub id: i64,
    pub title: String,
    pub duration_ms: Option<u32>,
    pub recording_id: Option<String>,
    pub isrc: Option<String>,
}

fn text(v: &Value, key: &str, max: usize) -> Option<String> {
    let s = v.get(key)?.as_str()?.trim();
    (!s.is_empty() && s.chars().count() <= max).then(|| s.to_owned())
}

fn id(v: &Value, key: &str, p: ExternalProvider) -> Option<String> {
    p.normalize(v.get(key)?.as_str()?.trim())
}

/// The first `limit` entries of a provider list; more than [`MAX_ENTRIES`] is a malformed answer.
fn entries(v: &Value, limit: usize) -> Result<&[Value], String> {
    let list = v.as_array().ok_or("malformed: not a list")?;
    if list.len() > MAX_ENTRIES {
        return Err(format!(
            "malformed: {} entries over {MAX_ENTRIES}",
            list.len()
        ));
    }
    Ok(&list[..list.len().min(limit)])
}

pub fn top_tracks(v: &Value, limit: usize) -> Result<Vec<TopTrack>, String> {
    Ok(entries(v, limit)?
        .iter()
        .filter_map(|e| {
            Some(TopTrack {
                title: text(e, "title", MAX_TEXT)?,
                recording_id: id(e, "recordingId", ExternalProvider::MusicBrainz),
                isrc: id(e, "isrc", ExternalProvider::Isrc),
                external_id: text(e, "externalId", MAX_TEXT),
                duration_ms: e
                    .get("durationMs")
                    .and_then(Value::as_u64)
                    .filter(|n| *n > 0)
                    .and_then(|n| u32::try_from(n).ok()),
                album_title: text(e, "albumTitle", MAX_TEXT),
                cover_url: text(e, "coverUrl", MAX_URL),
                listen_count: e.get("listenCount").and_then(Value::as_u64),
            })
        })
        .collect())
}

pub fn similar_artists(v: &Value, limit: usize) -> Result<Vec<SimilarArtist>, String> {
    Ok(entries(v, limit)?
        .iter()
        .filter_map(|e| {
            let a = SimilarArtist {
                name: text(e, "name", MAX_TEXT)?,
                mbid: id(e, "mbid", ExternalProvider::MusicBrainz),
                external_id: text(e, "externalId", MAX_TEXT),
                image_url: text(e, "imageUrl", MAX_URL),
                score: e
                    .get("score")
                    .and_then(Value::as_f64)
                    .filter(|n| n.is_finite()),
            };
            (a.mbid.is_some() || a.external_id.is_some()).then_some(a)
        })
        .collect())
}

pub fn popularity(v: Vec<Option<f32>>, expected: usize) -> Result<Vec<Option<f32>>, String> {
    if v.len() != expected {
        return Err(format!("malformed: {} values for {expected}", v.len()));
    }
    if v.iter()
        .flatten()
        .any(|n| !n.is_finite() || !(0.0..=100.0).contains(n))
    {
        return Err("malformed: popularity out of 0..=100".into());
    }
    Ok(v)
}

/// The id of the first owned track that is the same recording as `top`.
pub fn match_owned(top: &TopTrack, owned: &[OwnedTrack]) -> Option<i64> {
    let by = |f: &dyn Fn(&OwnedTrack) -> bool| owned.iter().find(|o| f(o)).map(|o| o.id);
    if let Some(r) = &top.recording_id
        && let Some(id) = by(&|o| o.recording_id.as_ref() == Some(r))
    {
        return Some(id);
    }
    if let Some(i) = &top.isrc
        && let Some(id) = by(&|o| o.isrc.as_ref() == Some(i))
    {
        return Some(id);
    }
    let title = normalize(&top.title);
    if title.is_empty() {
        return None;
    }
    by(&|o| {
        normalize(&o.title) == title
            && match (top.duration_ms, o.duration_ms) {
                (Some(a), Some(b)) => a.abs_diff(b) <= DURATION_TOLERANCE_MS,
                _ => true,
            }
    })
}

/// The external id of the first album whose title is `title` once folded.
pub fn album_by_title<'a>(
    title: &str,
    albums: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Option<&'a str> {
    let title = normalize(title);
    if title.is_empty() {
        return None;
    }
    albums
        .into_iter()
        .find(|(_, t)| normalize(t) == title)
        .map(|(id, _)| id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const MBID: &str = "5B11F4CE-A62D-471E-81FC-A69A8278C7DA";

    #[test]
    fn top_tracks_are_checked_and_normalised() {
        let v = json!([
            {"title": "  Song ", "recordingId": MBID, "isrc": "us-rc1-76-07839",
             "externalId": "1", "durationMs": 1000, "albumTitle": "A", "coverUrl": "u", "listenCount": 7},
            {"title": "No id"},
            {"title": "   "},
            {"recordingId": MBID},
            {"title": "x".repeat(501)},
            {"title": "Bad ids", "recordingId": "nope", "isrc": "short", "durationMs": 0}
        ]);
        let t = top_tracks(&v, 10).unwrap();
        assert_eq!(t.len(), 3);
        assert_eq!(t[0].title, "Song");
        assert_eq!(
            t[0].recording_id.as_deref(),
            Some(MBID.to_lowercase().as_str())
        );
        assert_eq!(t[0].isrc.as_deref(), Some("USRC17607839"));
        assert_eq!(t[0].duration_ms, Some(1000));
        assert_eq!(t[0].listen_count, Some(7));
        assert_eq!(t[1].title, "No id");
        assert_eq!(
            (
                t[2].recording_id.clone(),
                t[2].isrc.clone(),
                t[2].duration_ms
            ),
            (None, None, None)
        );
    }

    #[test]
    fn a_list_over_fifty_is_malformed_and_one_over_the_limit_is_cut() {
        let many =
            |n: usize| Value::Array((0..n).map(|i| json!({"title": format!("t{i}")})).collect());
        assert!(top_tracks(&json!({"title": "x"}), 5).is_err());
        assert!(top_tracks(&many(51), 100).is_err());
        assert_eq!(top_tracks(&many(6), 5).unwrap().len(), 5);
        assert_eq!(top_tracks(&many(50), 100).unwrap().len(), 50);
    }

    #[test]
    fn a_similar_artist_must_be_openable() {
        let v = json!([
            {"name": "A", "mbid": MBID, "score": 0.5, "imageUrl": "i"},
            {"name": "B", "externalId": "9"},
            {"name": "C"},
            {"name": "D", "mbid": "bad"},
            {"mbid": MBID}
        ]);
        let s = similar_artists(&v, 10).unwrap();
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].mbid.as_deref(), Some(MBID.to_lowercase().as_str()));
        assert_eq!(s[0].score, Some(0.5));
        assert_eq!(s[1].external_id.as_deref(), Some("9"));
        assert!(similar_artists(&json!(1), 10).is_err());
        assert!(similar_artists(&json!([{"name": "A", "externalId": "1"}, {"name": "B", "externalId": "2"}, {"name": "C", "externalId": "3"}]), 2).unwrap().len() == 2);
    }

    #[test]
    fn popularity_keeps_length_and_range() {
        assert_eq!(
            popularity(vec![Some(0.0), None, Some(100.0)], 3)
                .unwrap()
                .len(),
            3
        );
        assert!(popularity(vec![Some(1.0)], 2).is_err());
        assert!(popularity(vec![Some(100.5)], 1).is_err());
        assert!(popularity(vec![Some(-1.0)], 1).is_err());
        assert!(popularity(vec![Some(f32::NAN)], 1).is_err());
    }

    fn owned(id: i64, title: &str, ms: Option<u32>) -> OwnedTrack {
        OwnedTrack {
            id,
            title: title.into(),
            duration_ms: ms,
            recording_id: None,
            isrc: None,
        }
    }

    fn top(title: &str, ms: Option<u32>) -> TopTrack {
        TopTrack {
            title: title.into(),
            recording_id: None,
            isrc: None,
            external_id: None,
            duration_ms: ms,
            album_title: None,
            cover_url: None,
            listen_count: None,
        }
    }

    #[test]
    fn an_owned_track_matches_by_mbid_then_isrc_then_title() {
        let mut a = owned(1, "Other", None);
        a.isrc = Some("USRC17607839".into());
        let mut b = owned(2, "Other", None);
        b.recording_id = Some(MBID.to_lowercase());
        let c = owned(3, "Song", Some(200_000));
        let all = [a, b, c];
        let mut t = top("Song", Some(200_000));
        assert_eq!(match_owned(&t, &all), Some(3));
        t.isrc = Some("USRC17607839".into());
        assert_eq!(match_owned(&t, &all), Some(1));
        t.recording_id = Some(MBID.to_lowercase());
        assert_eq!(match_owned(&t, &all), Some(2));
    }

    #[test]
    fn a_title_match_checks_the_duration_when_both_known() {
        let all = [
            owned(1, "Café", Some(100_000)),
            owned(2, "cafe!", Some(200_000)),
            owned(3, "Cafe", None),
        ];
        assert_eq!(match_owned(&top("CAFE", Some(203_000)), &all), Some(2));
        assert_eq!(match_owned(&top("CAFE", Some(203_001)), &all), Some(3));
        assert_eq!(match_owned(&top("cafe", None), &all), Some(1));
        assert_eq!(match_owned(&top("Nothing", None), &all), None);
        assert_eq!(match_owned(&top("!!", None), &[owned(1, "??", None)]), None);
    }

    #[test]
    fn an_album_is_found_by_its_folded_title() {
        let albums = [("a", "Other"), ("b", "Rock & Roll"), ("c", "rock and roll")];
        assert_eq!(album_by_title("ROCK AND ROLL!", albums), Some("b"));
        assert_eq!(album_by_title("Missing", albums), None);
        assert_eq!(album_by_title("", [("a", "")]), None);
    }
}
