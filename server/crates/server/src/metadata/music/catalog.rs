//! Search-only hits: their library marks by title and artist, and the pick of a hit among a provider's
//! own search results (`docs/spec/metadata.md` rule 52).
use crate::{
    http::{AppError, auth::Caller},
    libraries::visibility,
};
use fliks_domain::media::wants::fold_name;
use serde_json::Value;
use sqlx::PgPool;

/// What a title is compared by: no trailing "(...)" or "[...]" suffix, then letters and digits only.
pub(crate) fn title_key(s: &str) -> String {
    let mut t = s.trim();
    while let Some(head) = [(')', '('), (']', '[')]
        .into_iter()
        .find_map(|(close, open)| t.strip_suffix(close).and_then(|r| r.rsplit_once(open)))
        .map(|(head, _)| head.trim_end())
        .filter(|h| !fold_name(h).is_empty())
    {
        t = head;
    }
    fold_name(t)
}

/// Whether two titles are the same: the exact spelling, or with `exact` off also the same `title_key`.
fn same_title(a: &str, b: &str, exact: bool) -> bool {
    let (x, y) = (fold_name(a), fold_name(b));
    if exact {
        !x.is_empty() && x == y
    } else {
        !title_key(a).is_empty() && title_key(a) == title_key(b)
    }
}

/// Whether `found` is the artist `wanted` names; any artist when none is named.
pub(crate) fn same_artist(wanted: Option<&str>, found: Option<&str>) -> bool {
    wanted.is_none_or(|w| found.is_some_and(|f| fold_name(f) == fold_name(w)))
}

fn first_artist(h: &Value) -> Option<&str> {
    h["artists"].get(0)?.as_str().filter(|a| !a.is_empty())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Kind {
    Album,
    Artist,
    Recording,
}

/// The album a recording is wanted on: its title and primary type.
#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AlbumRef {
    pub(crate) title: String,
    pub(crate) primary_type: Option<String>,
}

fn on_album(h: &Value, album: &AlbumRef) -> bool {
    h["album"]["title"]
        .as_str()
        .is_some_and(|t| same_title(t, &album.title, false))
        && album
            .primary_type
            .as_deref()
            .is_none_or(|p| h["album"]["primaryType"].as_str().is_none_or(|q| q == p))
}

/// The hit of a provider's `hits` that is the album, artist or recording the caller names: the exact title
/// first, then the same title without its suffix; a recording prefers the hit on its album.
pub(crate) fn pick<'a>(
    kind: Kind,
    hits: &'a [Value],
    title: &str,
    artist: Option<&str>,
    album: Option<&AlbumRef>,
) -> Option<&'a Value> {
    let named = |h: &Value, exact: bool| match kind {
        Kind::Artist => h["name"]
            .as_str()
            .is_some_and(|n| !fold_name(n).is_empty() && fold_name(n) == fold_name(title)),
        Kind::Album | Kind::Recording => {
            h["title"]
                .as_str()
                .is_some_and(|t| same_title(t, title, exact))
                && same_artist(artist, first_artist(h))
        }
    };
    let album = album.filter(|_| kind == Kind::Recording);
    let tiers = [(true, true), (false, true), (true, false), (false, false)];
    tiers.into_iter().find_map(|(exact, on)| {
        hits.iter()
            .find(|h| named(h, exact) && (!on || album.is_some_and(|a| on_album(h, a))))
    })
}

/// A hit to mark by artist and title: it must name an artist, or any title would match.
fn markable<'a>(h: &'a Value, id_field: &str) -> Option<(&'a Value, &'a str, String)> {
    let artist = first_artist(h)?;
    (h["resolve"] == true && h[id_field].is_null())
        .then(|| h["title"].as_str())
        .flatten()
        .map(|t| (h, artist, title_key(t)))
        .filter(|(.., k)| !k.is_empty())
}

/// The row to mark a hit by among `rows` of `(title, artist, rank)`: the exact title before the stripped one.
fn best_row<'a, R>(
    rows: &'a [R],
    hit: &Value,
    artist: &str,
    key: &str,
    of: impl Fn(&R) -> (&str, Option<&str>),
    rank: impl Fn(&R) -> (bool, i32),
) -> Option<&'a R> {
    let title = hit["title"].as_str().unwrap_or_default();
    rows.iter()
        .filter(|r| {
            let (t, who) = of(r);
            title_key(t) == key && same_artist(Some(artist), who)
        })
        .min_by_key(|r| (!same_title(of(r).0, title, true), rank(r)))
}

/// Sets `existingMediaId` of the search-only album hits the library holds under the same title and first artist.
pub(crate) async fn mark_albums_by_title(
    db: &PgPool,
    a: &impl Caller,
    hits: &mut [Value],
) -> Result<(), AppError> {
    let want: Vec<(usize, String)> = hits
        .iter()
        .enumerate()
        .filter_map(|(i, h)| Some((i, markable(h, "existingMediaId")?.2)))
        .collect();
    if want.is_empty() {
        return Ok(());
    }
    let keys: Vec<&str> = want.iter().map(|(_, k)| k.as_str()).collect();
    let vis = visibility(db, a).await?;
    let rows: Vec<(i32, String, Option<String>)> = sqlx::query_as(
        r#"SELECT m.id, m.title,
                  (SELECT p.name FROM media_credits c JOIN persons p ON p.id = c."personId"
                    WHERE c."mediaId" = m.id AND c.role = 'artist' AND c."editionId" IS NULL
                    ORDER BY c.position LIMIT 1)
           FROM media m
           WHERE m.type = 'album' AND media_visible(m."libraryId", m.type, m."ageRating", $1, $3, $4)
             AND title_squash(m.title) = ANY($2)"#,
    )
    .bind(&vis.libs)
    .bind(&keys)
    .bind(vis.max_age)
    .bind(vis.unrated)
    .fetch_all(db)
    .await?;
    for (i, key) in want {
        let Some(artist) = first_artist(&hits[i]).map(str::to_owned) else {
            continue;
        };
        let found = best_row(
            &rows,
            &hits[i],
            &artist,
            &key,
            |r| (r.1.as_str(), r.2.as_deref()),
            |r| (false, r.0),
        );
        if let Some(r) = found {
            hits[i]["existingMediaId"] = r.0.into();
        }
    }
    Ok(())
}

/// Sets `personId` of the search-only artist hits that name an artist of the library.
pub(crate) async fn mark_artists_by_name(db: &PgPool, hits: &mut [Value]) -> Result<(), AppError> {
    let unmatched = |h: &Value| h["resolve"] == true && h["personId"].is_null();
    let keys: Vec<String> = hits
        .iter()
        .filter(|h| unmatched(h))
        .filter_map(|h| Some(fold_name(h["name"].as_str()?)))
        .filter(|k| !k.is_empty())
        .collect();
    if keys.is_empty() {
        return Ok(());
    }
    let held: Vec<(i32, String)> = sqlx::query_as(
        r#"SELECT min(p.id), name_squash(p.name) FROM persons p
           WHERE name_squash(p.name) = ANY($1)
             AND EXISTS (SELECT 1 FROM media_credits c JOIN media m ON m.id = c."mediaId" AND m.type = 'album'
                          WHERE c."personId" = p.id)
           GROUP BY name_squash(p.name)"#,
    )
    .bind(&keys)
    .fetch_all(db)
    .await?;
    for h in hits.iter_mut().filter(|h| unmatched(h)) {
        let key = h["name"].as_str().map(fold_name);
        if let Some((id, _)) = held.iter().find(|(_, k)| Some(k) == key.as_ref()) {
            h["personId"] = (*id).into();
        }
    }
    Ok(())
}

/// The library track of each search-only recording hit with the same title and first artist, in the shape of
/// `mark_recordings`' own rows, keyed by the hit's id. A readable track with a file wins over one without.
pub(crate) async fn tracks_by_title(
    db: &PgPool,
    a: &impl Caller,
    hits: &[Value],
) -> Result<Vec<(i32, i32, String, bool, bool, bool)>, AppError> {
    let want: Vec<_> = hits.iter().filter_map(|h| markable(h, "trackId")).collect();
    if want.is_empty() {
        return Ok(vec![]);
    }
    let keys: Vec<&str> = want.iter().map(|(.., k)| k.as_str()).collect();
    let vis = visibility(db, a).await?;
    type Row = (i32, i32, String, Option<String>, bool, bool, bool);
    let rows: Vec<Row> = sqlx::query_as(
        r#"SELECT i.id, i."mediaId", i.title,
                  (SELECT p.name FROM item_credits c JOIN persons p ON p.id = c."personId"
                    WHERE c."itemId" = i.id AND c.role = 'artist' ORDER BY c.position LIMIT 1),
                  track_file(i.id) IS NOT NULL, i.monitored AND m.monitored,
                  EXISTS (SELECT 1 FROM acquisition_queue q WHERE q."mediaId" = i."mediaId"
                          AND q."finishedAt" IS NULL AND q.state = ANY($3)
                          AND (q."itemIds" IS NULL OR i.id = ANY(q."itemIds")))
           FROM items i JOIN editions e ON e.id = i."editionId"
           JOIN media m ON m.id = i."mediaId" AND m.type = 'album'
           WHERE i.title IS NOT NULL AND media_visible(m."libraryId", m.type, m."ageRating", $2, $4, $5)
             AND title_squash(i.title) = ANY($1)"#,
    )
    .bind(&keys)
    .bind(&vis.libs)
    .bind(crate::acquisition::queue::IN_FLIGHT.map(String::from).to_vec())
    .bind(vis.max_age)
    .bind(vis.unrated)
    .fetch_all(db)
    .await?;
    let mut out = vec![];
    for (h, artist, key) in want {
        let best = best_row(
            &rows,
            h,
            artist,
            &key,
            |r| (r.2.as_str(), r.3.as_deref()),
            |r| (!r.4, r.0),
        );
        if let (Some(r), Some(id)) = (best, h["externalId"].as_str()) {
            out.push((r.0, r.1, id.to_owned(), r.4, r.5, r.6));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_title_loses_its_case_accents_spaces_and_trailing_suffix() {
        assert_eq!(title_key("  Sample  Álbum (Remastered) "), "samplealbum");
        assert_eq!(title_key("Sample Album [Deluxe Edition]"), "samplealbum");
        assert_eq!(title_key("Sample (Part 1) Album"), "samplepart1album");
        assert_eq!(title_key("(Sample)"), "sample");
    }

    #[test]
    fn an_artist_is_matched_only_when_one_is_named() {
        assert!(same_artist(None, None));
        assert!(same_artist(Some("Sample Artist"), Some("sample  ARTIST")));
        assert!(!same_artist(Some("Sample Artist"), Some("Other Artist")));
        assert!(!same_artist(Some("Sample Artist"), None));
    }

    #[test]
    fn the_pick_keeps_the_first_hit_of_the_same_title_and_artist() {
        let hits = vec![
            json!({"externalId": "1", "title": "Sample Album Live", "artists": ["Sample Artist"]}),
            json!({"externalId": "2", "title": "Sample Album", "artists": ["Other Artist"]}),
            json!({"externalId": "3", "title": "Sample Album (Remastered)", "artists": ["Sample Artist"]}),
            json!({"externalId": "4", "title": "Sample Album", "artists": ["Sample Artist"]}),
        ];
        let id = |k, t, a| pick(k, &hits, t, a, None).map(|h| h["externalId"].as_str().unwrap());
        assert_eq!(
            id(Kind::Album, "Sample Album", Some("Sample Artist")),
            Some("4")
        );
        assert_eq!(
            id(Kind::Album, "Sample Album [Deluxe]", Some("Sample Artist")),
            Some("3")
        );
        assert_eq!(
            id(Kind::Recording, "Sample Album", Some("Other Artist")),
            Some("2")
        );
        assert_eq!(id(Kind::Album, "Sample Album", Some("Nobody")), None);
        assert_eq!(id(Kind::Album, "Sample Album", None), Some("2"));
        let artists = vec![json!({"externalId": "9", "name": "Sample Artist"})];
        assert!(pick(Kind::Artist, &artists, "sample artist", None, None).is_some());
        assert!(pick(Kind::Artist, &artists, "Sample", None, None).is_none());
    }

    #[test]
    fn a_recording_prefers_the_hit_on_its_album() {
        let hit = |id, album| {
            json!({"externalId": id, "title": "One", "artists": ["Sample Artist"],
                   "album": {"title": album, "primaryType": "album"}})
        };
        let hits = vec![hit("1", "Compilation"), hit("2", "Sample Album (Deluxe)")];
        let on = AlbumRef {
            title: "Sample Album".into(),
            primary_type: Some("album".into()),
        };
        let id = |a| pick(Kind::Recording, &hits, "One", Some("Sample Artist"), a);
        assert_eq!(id(Some(&on)).unwrap()["externalId"], "2");
        assert_eq!(id(None).unwrap()["externalId"], "1");
        let other = AlbumRef {
            title: "Missing".into(),
            primary_type: None,
        };
        assert_eq!(id(Some(&other)).unwrap()["externalId"], "1");
    }
}
