//! What the path of an audio file says (`docs/spec/music.md`, section Path). Pure.
use super::group::album_dir;

/// The album an `Artist/Album (Year)/` folder names, each part when the path has it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AlbumGuess {
    pub title: Option<String>,
    pub year: Option<i32>,
    pub artist: Option<String>,
}

impl AlbumGuess {
    /// The folder follows Fliks naming, `Artist/Album (Year)`: it names the album over the tags.
    pub fn follows_naming(&self) -> bool {
        self.year.is_some() && self.artist.is_some()
    }
}

/// The image names an album folder goes by, best first.
pub const ALBUM_SIDECARS: [&str; 4] = ["cover", "folder", "front", "album"];
/// The names taken in the folder above it: `folder.*` there is the artist's photo.
pub const PARENT_SIDECARS: [&str; 2] = ["cover", "front"];

/// The folders (`/`-separated, under the library folder, never the root) to look in for the cover of a
/// file, best first, each with the image names it may go by.
pub fn cover_dirs(rel: &str) -> Vec<(String, &'static [&'static str])> {
    let rel = rel.replace('\\', "/");
    let own = rel.rsplit_once('/').map_or("", |(d, _)| d).to_owned();
    let album = album_dir(&rel);
    let parent = album.rsplit_once('/').map_or("", |(p, _)| p).to_owned();
    let mut out: Vec<(String, &'static [&'static str])> = vec![];
    for (dir, names) in [
        (own, &ALBUM_SIDECARS[..]),
        (album, &ALBUM_SIDECARS[..]),
        (parent, &PARENT_SIDECARS[..]),
    ] {
        if !dir.is_empty() && !out.iter().any(|(d, _)| *d == dir) {
            out.push((dir, names));
        }
    }
    out
}

/// The number and the title of a file stem, with the disc of Fliks's multi-disc naming (`02-05 - Title`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StemParts {
    pub disc: Option<i32>,
    pub track: Option<i32>,
    pub title: String,
}

/// `Album (Year)` as the title and the year; a name with no trailing year is the title whole.
fn title_year(name: &str) -> (String, Option<i32>) {
    let name = name.trim();
    if let Some(open) = name.rfind('(')
        && let Some(inner) = name[open + 1..].strip_suffix(')')
        && inner.len() == 4
        && let Ok(year) = inner.parse::<i32>()
        && crate::media::YEAR_RANGE.contains(&year)
        && !name[..open].trim().is_empty()
    {
        return (name[..open].trim().to_owned(), Some(year));
    }
    (name.to_owned(), None)
}

/// The album folder (disc folders off) names the album and its year, the folder above it the album artist.
pub fn album_of_path(rel: &str) -> AlbumGuess {
    let dir = album_dir(&rel.replace('\\', "/"));
    let mut segs = dir.rsplit('/').filter(|s| !s.is_empty());
    let Some(album) = segs.next() else {
        return AlbumGuess::default();
    };
    let (title, year) = title_year(album);
    AlbumGuess {
        title: Some(title),
        year,
        artist: segs.next().map(|a| a.trim().to_owned()),
    }
}

/// The artist a loose track's folder names: its folder, or the one above a `Singles` or `EPs` folder.
pub fn single_artist(rel: &str) -> Option<String> {
    let rel = rel.replace('\\', "/");
    let mut segs: Vec<&str> = rel.split('/').collect();
    segs.pop();
    if segs.last().is_some_and(|s| super::group::is_singles_dir(s)) {
        segs.pop();
    }
    segs.last()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

fn number(s: &str) -> Option<i32> {
    (1..=3).contains(&s.len()).then(|| s.parse().ok())?
}

/// `01 - Title`, `1. Title`, `02_Title` and `02-05 - Title` (disc and track): the numbers and the title.
pub fn stem_parts(stem: &str) -> StemParts {
    let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
    let n1 = digits(stem);
    let (mut disc, mut at) = (None, n1);
    if let Some(after) = stem[n1..].strip_prefix('-') {
        let n2 = digits(after);
        if let (Some(d), Some(_)) = (number(&stem[..n1]), number(&after[..n2])) {
            disc = Some(d);
            at = n1 + 1 + n2;
        }
    }
    let first = &stem[..at];
    if disc.is_some() || (1..=3).contains(&n1) {
        let rest = &stem[at..];
        let title = rest.trim_start_matches(|c: char| c.is_whitespace() || "._-)".contains(c));
        if title.len() < rest.len() && !title.is_empty() {
            let track = if disc.is_some() {
                number(&first[n1 + 1..])
            } else {
                number(first)
            };
            return StemParts {
                disc,
                track,
                title: title.trim().to_owned(),
            };
        }
    }
    StemParts {
        title: stem.trim().to_owned(),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_loose_track_is_by_the_artist_its_folder_names() {
        assert_eq!(single_artist("Ana/a.mp3").as_deref(), Some("Ana"));
        assert_eq!(single_artist("Ana/Singles/a.mp3").as_deref(), Some("Ana"));
        assert_eq!(single_artist("Singles/a.mp3"), None);
        assert_eq!(single_artist("a.mp3"), None);
    }

    fn g_naming(rel: &str) -> bool {
        album_of_path(rel).follows_naming()
    }

    #[test]
    fn the_album_folder_gives_title_and_year_and_its_parent_the_artist() {
        let g = album_of_path("Ana Bo/Alpha Beta (1999)/CD 2/01 - One.mp3");
        assert_eq!(
            (g.title.as_deref(), g.year, g.artist.as_deref()),
            (Some("Alpha Beta"), Some(1999), Some("Ana Bo"))
        );
        let g = album_of_path("Alpha/01.mp3");
        assert_eq!(
            (g.title.as_deref(), g.year, g.artist),
            (Some("Alpha"), None, None)
        );
        assert!(g_naming("Ana/Alpha (1999)/1.mp3") && !g_naming("Divers/Alpha/1.mp3"));
        assert_eq!(album_of_path("01.mp3"), AlbumGuess::default());
        assert_eq!(title_year("Vol (2) (x)"), ("Vol (2) (x)".into(), None));
        assert_eq!(title_year("(1999)"), ("(1999)".into(), None));
        assert_eq!(
            title_year("Ouverture (1812)"),
            ("Ouverture (1812)".into(), None)
        );
        assert_eq!(title_year("Late (2101)"), ("Late (2101)".into(), None));
    }

    #[test]
    fn covers_are_looked_for_in_the_album_folder_then_the_artist_folder_by_fewer_names() {
        let dirs = cover_dirs("Ana/Alpha (1999)/CD 1/01.mp3");
        let names: Vec<_> = dirs.iter().map(|(d, n)| (d.as_str(), n.len())).collect();
        assert_eq!(
            names,
            [
                ("Ana/Alpha (1999)/CD 1", 4),
                ("Ana/Alpha (1999)", 4),
                ("Ana", 2)
            ]
        );
        assert_eq!(cover_dirs("Alpha/01.mp3").len(), 1);
        assert!(cover_dirs("01.mp3").is_empty());
    }

    #[test]
    fn a_stem_reads_disc_track_and_title() {
        let p = stem_parts("02-05 - Night Ride");
        assert_eq!(
            (p.disc, p.track, p.title.as_str()),
            (Some(2), Some(5), "Night Ride")
        );
        let p = stem_parts("07 - Night Ride");
        assert_eq!(
            (p.disc, p.track, p.title.as_str()),
            (None, Some(7), "Night Ride")
        );
        let p = stem_parts("07-Night");
        assert_eq!(
            (p.disc, p.track, p.title.as_str()),
            (None, Some(7), "Night")
        );
        let p = stem_parts("12. Coda");
        assert_eq!((p.track, p.title.as_str()), (Some(12), "Coda"));
        assert_eq!(stem_parts("1999").title, "1999");
        assert_eq!(stem_parts("Intro").track, None);
        assert_eq!(stem_parts("01-1999 - X").disc, None);
    }
}
