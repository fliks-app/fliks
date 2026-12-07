//! Library file and folder naming (`naming.service.ts`); no IO, the caller joins and confines.
use crate::js::{is_ws, rx, trim};
use crate::media::kind::MediaKind;
use regex::Regex;
use serde::{Deserialize, Deserializer, Serialize};
use unicode_normalization::UnicodeNormalization;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NamingFormats {
    pub movie: String,
    pub movie_folder: String,
    pub series: String,
    pub series_folder: String,
    pub season_folder: String,
    pub book: String,
    pub book_folder: String,
    pub artist_folder: String,
    pub album_folder: String,
    pub track: String,
    pub multi_disc_track: String,
}

/// What a format names: a file, the title's folder, or the folder of one group of items.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    File,
    Folder,
    GroupFolder,
    /// The folder above an album's, named for its artist.
    ArtistFolder,
    /// The file of a track of an album that has several discs.
    MultiDiscFile,
}

impl Scope {
    pub const ALL: [Self; 5] = [
        Self::File,
        Self::Folder,
        Self::GroupFolder,
        Self::ArtistFolder,
        Self::MultiDiscFile,
    ];
}

/// The `app_settings` key of a format; `None` where the kind has no such scope.
pub const fn setting_key(kind: MediaKind, scope: Scope) -> Option<&'static str> {
    match (kind, scope) {
        (MediaKind::Movie, Scope::File) => Some("naming_movie_format"),
        (MediaKind::Movie, Scope::Folder) => Some("naming_movie_folder_format"),
        (MediaKind::Series, Scope::File) => Some("naming_series_format"),
        (MediaKind::Series, Scope::Folder) => Some("naming_series_folder_format"),
        (MediaKind::Series, Scope::GroupFolder) => Some("naming_season_folder_format"),
        (MediaKind::Movie, Scope::GroupFolder) => None,
        (MediaKind::Book, Scope::File) => Some("naming_book_format"),
        (MediaKind::Book, Scope::Folder) => Some("naming_book_folder_format"),
        (MediaKind::Album, Scope::File) => Some("naming_track_format"),
        (MediaKind::Album, Scope::Folder) => Some("naming_album_folder_format"),
        (MediaKind::Album, Scope::ArtistFolder) => Some("naming_artist_folder_format"),
        (MediaKind::Album, Scope::MultiDiscFile) => Some("naming_multi_disc_track_format"),
        _ => None,
    }
}

pub fn default_formats() -> NamingFormats {
    NamingFormats {
        movie: "{Movie Title} ({Release Year}) {Quality Full}".into(),
        movie_folder: "{Movie Title} ({Release Year})".into(),
        series: "{Series Title} - S{season:00}E{episode:00} - {Episode Title} {Quality Full}"
            .into(),
        series_folder: "{Series Title}".into(),
        season_folder: "Season {season:00}".into(),
        book: "{Title} ({Year})".into(),
        book_folder: "{Title}".into(),
        artist_folder: "{Artist Name}".into(),
        album_folder: "{Album Title} ({Release Year})".into(),
        track: "{track:00} - {Track Title}".into(),
        multi_disc_track: "{medium:00}-{track:00} - {Track Title}".into(),
    }
}

/// `app_settings` rows (`key`, nullable `value`): a stored value, even empty, else the default.
pub fn formats_from_rows(rows: &[(String, Option<String>)]) -> NamingFormats {
    let get = |kind, scope, default: String| {
        let key = setting_key(kind, scope);
        rows.iter()
            .rev()
            .find(|(k, _)| Some(k.as_str()) == key)
            .and_then(|(_, v)| v.clone())
            .unwrap_or(default)
    };
    let d = default_formats();
    NamingFormats {
        movie: get(MediaKind::Movie, Scope::File, d.movie),
        movie_folder: get(MediaKind::Movie, Scope::Folder, d.movie_folder),
        series: get(MediaKind::Series, Scope::File, d.series),
        series_folder: get(MediaKind::Series, Scope::Folder, d.series_folder),
        season_folder: get(MediaKind::Series, Scope::GroupFolder, d.season_folder),
        book: get(MediaKind::Book, Scope::File, d.book),
        book_folder: get(MediaKind::Book, Scope::Folder, d.book_folder),
        artist_folder: get(MediaKind::Album, Scope::ArtistFolder, d.artist_folder),
        album_folder: get(MediaKind::Album, Scope::Folder, d.album_folder),
        track: get(MediaKind::Album, Scope::File, d.track),
        multi_disc_track: get(MediaKind::Album, Scope::MultiDiscFile, d.multi_disc_track),
    }
}

/// `null` and absent both read as the empty string.
fn nullable<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(Option::<String>::deserialize(d)?.unwrap_or_default())
}

macro_rules! data {
    ($(#[$m:meta])* $name:ident { $($(#[$a:meta])* $f:ident: $t:ty),* $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Default, Deserialize)]
        #[serde(rename_all = "camelCase", default)]
        pub struct $name { $($(#[$a])* pub $f: $t),* }
    };
}

data!(MovieFile {
    #[serde(deserialize_with = "nullable")] title: String,
    original_title: Option<String>,
    year: Option<i64>,
    #[serde(deserialize_with = "nullable")] quality: String,
    release_group: Option<String>,
    tmdb_id: Option<i64>,
});
data!(SeriesFile {
    #[serde(deserialize_with = "nullable")] series_title: String,
    season: i64,
    episode: i64,
    episode_title: Option<String>,
    #[serde(deserialize_with = "nullable")] quality: String,
    release_group: Option<String>,
    air_date: Option<String>,
});
data!(MovieFolder {
    #[serde(deserialize_with = "nullable")] title: String,
    original_title: Option<String>,
    year: Option<i64>,
    tmdb_id: Option<i64>,
});
data!(SeriesFolder {
    #[serde(deserialize_with = "nullable")] series_title: String,
    original_title: Option<String>,
    year: Option<i64>,
    tmdb_id: Option<i64>,
});

data!(BookNameTokens {
    #[serde(deserialize_with = "nullable")] title: String,
    author: Option<String>,
    series: Option<String>,
    series_position: Option<f64>,
    year: Option<i64>,
    narrator: Option<String>,
    language: Option<String>,
    format: Option<String>,
});

/// Successive literal replacements in order: a value that carries a later token is expanded by it.
fn fill(format: &str, subs: &[(&str, String)]) -> String {
    let name = subs.iter().fold(format.to_owned(), |name, (token, value)| {
        name.replace(token, value)
    });
    sanitize(&name)
}

/// A year or id as text; `0` and absent are empty.
fn opt_num(n: Option<i64>) -> String {
    n.filter(|n| *n != 0)
        .map_or(String::new(), |n| n.to_string())
}

fn pad2(n: i64) -> String {
    let s = n.to_string();
    if s.len() < 2 { format!("0{s}") } else { s }
}

/// `originalTitle || fallback`.
fn original(o: &Option<String>, fallback: &str) -> String {
    o.clone()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| fallback.to_owned())
}

pub fn apply_movie_format(format: &str, d: &MovieFile) -> String {
    fill(
        format,
        &[
            ("{Movie Title}", d.title.clone()),
            ("{Original Title}", original(&d.original_title, &d.title)),
            ("{Release Year}", opt_num(d.year)),
            ("{Quality Full}", d.quality.clone()),
            ("{Quality Title}", d.quality.clone()),
            (
                "{Release Group}",
                d.release_group.clone().unwrap_or_default(),
            ),
            ("{TMDB Id}", opt_num(d.tmdb_id)),
            ("{MediaInfo AudioCodec}", String::new()),
            ("{MediaInfo VideoCodec}", String::new()),
        ],
    )
}

pub fn apply_series_format(format: &str, d: &SeriesFile) -> String {
    fill(
        format,
        &[
            ("{Series Title}", d.series_title.clone()),
            ("{season:00}", pad2(d.season)),
            ("{episode:00}", pad2(d.episode)),
            (
                "{Episode Title}",
                d.episode_title.clone().unwrap_or_default(),
            ),
            ("{Quality Full}", d.quality.clone()),
            ("{Quality Title}", d.quality.clone()),
            (
                "{Release Group}",
                d.release_group.clone().unwrap_or_default(),
            ),
            ("{Air Date}", d.air_date.clone().unwrap_or_default()),
            ("{MediaInfo AudioCodec}", String::new()),
            ("{MediaInfo VideoCodec}", String::new()),
        ],
    )
}

/// Not validated: the caller passes the result through [`validate_folder_name`] (`.`, `..`, `''` are kept as is).
pub fn apply_movie_folder_format(format: &str, d: &MovieFolder) -> String {
    fill(
        format,
        &[
            ("{Movie Title}", d.title.clone()),
            ("{Original Title}", original(&d.original_title, &d.title)),
            ("{Release Year}", opt_num(d.year)),
            ("{TMDB Id}", opt_num(d.tmdb_id)),
        ],
    )
}

pub fn apply_series_folder_format(format: &str, d: &SeriesFolder) -> String {
    fill(
        format,
        &[
            ("{Series Title}", d.series_title.clone()),
            (
                "{Original Title}",
                original(&d.original_title, &d.series_title),
            ),
            ("{Release Year}", opt_num(d.year)),
            ("{TMDB Id}", opt_num(d.tmdb_id)),
        ],
    )
}

pub fn apply_season_folder_format(format: &str, season: i64) -> String {
    fill(
        format,
        &[
            ("{season:00}", pad2(season)),
            ("{season}", season.to_string()),
        ],
    )
}

/// File and folder formats of a book share one token set; the caller adds the extension.
pub fn apply_book_format(format: &str, d: &BookNameTokens) -> String {
    let text = |o: &Option<String>| o.clone().unwrap_or_default();
    fill(
        format,
        &[
            ("{Author}", text(&d.author)),
            (
                "{SeriesPosition}",
                d.series_position.map_or(String::new(), |p| p.to_string()),
            ),
            ("{Series}", text(&d.series)),
            ("{Title}", d.title.clone()),
            ("{Year}", opt_num(d.year)),
            ("{Narrator}", text(&d.narrator)),
            ("{Language}", text(&d.language)),
            ("{Format}", text(&d.format)),
        ],
    )
}

data!(AlbumNameTokens {
    artist_name: Option<String>,
    artist_sort_name: Option<String>,
    #[serde(deserialize_with = "nullable")] album_title: String,
    release_year: Option<i64>,
    album_type: Option<String>,
    medium_format: Option<String>,
    medium: Option<i64>,
    track: Option<i64>,
    track_title: Option<String>,
    track_artist: Option<String>,
    quality: Option<String>,
    release_group: Option<String>,
});

/// The folders and files of an album share one token set; the caller adds the extension.
pub fn apply_album_format(format: &str, d: &AlbumNameTokens) -> String {
    let text = |o: &Option<String>| o.clone().unwrap_or_default();
    let n = |o: Option<i64>| o.map(pad2).unwrap_or_default();
    let plain = |o: Option<i64>| o.map(|v| v.to_string()).unwrap_or_default();
    fill(
        format,
        &[
            ("{Artist SortName}", text(&d.artist_sort_name)),
            ("{Artist Name}", text(&d.artist_name)),
            ("{Album Title}", d.album_title.clone()),
            ("{Release Year}", opt_num(d.release_year)),
            ("{Album Type}", text(&d.album_type)),
            ("{Medium Format}", text(&d.medium_format)),
            ("{medium:00}", n(d.medium)),
            ("{medium}", plain(d.medium)),
            ("{track:00}", n(d.track)),
            ("{track}", plain(d.track)),
            ("{Track Title}", text(&d.track_title)),
            ("{Track Artist}", text(&d.track_artist)),
            ("{Quality Full}", text(&d.quality)),
            ("{Release Group}", text(&d.release_group)),
        ],
    )
}

/// The artist folder and the album folder of an album from the folder formats.
pub fn album_folder_parts(f: &NamingFormats, t: &AlbumNameTokens) -> (String, String) {
    (
        apply_album_format(&f.artist_folder, t),
        apply_album_format(&f.album_folder, t),
    )
}

/// `artist/album`, the artist's left out when it is empty.
pub fn album_folder_path(artist: &str, album: &str) -> String {
    match artist.is_empty() {
        true => album.to_owned(),
        false => format!("{artist}/{album}"),
    }
}

/// Why a folder name cannot be a single path component under the library root.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderNameError {
    Empty,
    Dot,
    DotDot,
    Separator,
    Nul,
}

/// The one validator of every `folderName` writer: one real component, never the root or its parent.
pub fn validate_folder_name(name: &str) -> Result<&str, FolderNameError> {
    match name {
        "" => Err(FolderNameError::Empty),
        "." => Err(FolderNameError::Dot),
        ".." => Err(FolderNameError::DotDot),
        _ if name.contains(['/', '\\']) => Err(FolderNameError::Separator),
        _ if name.contains('\0') => Err(FolderNameError::Nul),
        _ => Ok(name),
    }
}

/// A book's folder name: `/`-separated components, each one valid for [`validate_folder_name`].
pub fn validate_folder_path(name: &str) -> Result<&str, FolderNameError> {
    if name.contains('\\') {
        return Err(FolderNameError::Separator);
    }
    name.split('/')
        .try_for_each(|c| validate_folder_name(c).map(drop))?;
    Ok(name)
}

/// Drops leftover tokens, `undefined`, path-hostile characters, empty brackets, and dots at the ends
/// (a leading one hides the folder, a trailing one is invalid on Windows).
fn sanitize(name: &str) -> String {
    let s = rx!(r"\{[^}]*\}").replace_all(name, "");
    let s = s.replace("undefined", "");
    let s: String = s
        .chars()
        .filter(|c| !"<>:\"/\\|?*".contains(*c) && *c >= '\u{20}')
        .collect();
    let s = rx!(r"\s{2,}").replace_all(&s, " ");
    let s = rx!(r"\(\s*\)").replace_all(&s, "");
    let s = rx!(r"\[\s*\]").replace_all(&s, "");
    let s = rx!(r"\s{2,}").replace_all(&s, " ");
    s.trim_matches(|c| c == '.' || is_ws(c)).to_owned()
}

/// The `-GROUP` before an optional extension; empty when there is none.
pub fn extract_release_group(source_title: &str) -> String {
    rx!(r"-([A-Za-z0-9]+)(?:\.[A-Za-z0-9]{2,4})?$")
        .captures(source_title)
        .map_or(String::new(), |m| m[1].to_owned())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EpisodeNumbers {
    pub season: i64,
    pub episode: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub episode_end: Option<i64>,
    /// `episode` is the anime absolute number of a `Show - 49` name, `season` a placeholder 1.
    #[serde(skip)]
    pub absolute: bool,
}

fn numbered_special() -> &'static fancy_regex::Regex {
    rx!(fancy i r"(?:^|[^a-zA-Z0-9])(?:specials?|ova|oav|ovd|sp|ncop|nced)[ ._-]*(\d{1,2})(?![0-9])")
}

/// Resolution and video codec tokens, whose digits would read as episode numbers.
fn strip_release_tokens(s: &str) -> std::borrow::Cow<'_, str> {
    rx!(i r"(?:480|540|576|720|1080|1440|2160)[iIpP]|[xXhH][^a-zA-Z0-9]?26[456]").replace_all(s, "")
}

/// A `Specials` / `Season 00` folder, a marker, a `.5` interstitial or `SxxE00` numbering.
pub fn is_special_file(path_or_name: &str) -> bool {
    let s = &*strip_release_tokens(path_or_name);
    let fm = |r: &fancy_regex::Regex| r.is_match(s).unwrap_or(false);
    rx!(i r"(?:^|[\\/])(?:specials?|(?:season|saison)[ ._-]*0+)(?:[\\/])").is_match(s)
        || rx!(i r"(?:^|[^a-zA-Z0-9])(?:specials?|ova|oav|ovd|ncop|nced)(?:[^a-zA-Z0-9]|$)")
            .is_match(s)
        || fm(numbered_special())
        || fm(rx!(fancy r"(?:^|[\\/]| - )\d{1,3}\.5(?![0-9]|\.[0-9])"))
        || fm(rx!(fancy r"(?:[Ss](\d{1,2})[ ._-]*[Ee]|(?<![0-9])(\d{1,2})[xX])0+(?![0-9])"))
}

/// One cascade entry: pattern, season group (`None` = season 1), episode group, range-end group.
struct Pattern {
    re: &'static Regex,
    season: Option<usize>,
    episode: usize,
    end: Option<usize>,
    explicit: bool,
}

/// The cascade index of the anime ` - 49` pattern, an absolute number.
const ABSOLUTE: usize = 10;

fn cascade() -> &'static [Pattern; 12] {
    static P: std::sync::LazyLock<[Pattern; 12]> = std::sync::LazyLock::new(|| {
        let p = |re, season, episode, end, explicit| Pattern {
            re,
            season,
            episode,
            end,
            explicit,
        };
        [
            p(
                rx!(r"[Ss](\d{1,2})[Ee](\d{1,3})(?:[_\-Ee]+(\d{1,3}))*"),
                Some(1),
                2,
                Some(3),
                true,
            ),
            p(
                rx!(r"[Ss](\d{1,2})\s*[Ee](\d{1,3})"),
                Some(1),
                2,
                None,
                true,
            ),
            p(
                rx!(r"[Ss](\d{1,2})\s*[.\- _][Ee](\d{1,3})"),
                Some(1),
                2,
                None,
                true,
            ),
            // Bounded so a resolution (`1920x800`) never reads as S20E800.
            p(
                rx!(r"(?:^|[^0-9])(\d{1,2})[xX](\d{2,3})(?:[^0-9]|$)"),
                Some(1),
                2,
                None,
                true,
            ),
            p(
                rx!(i r"(\d{1,2})(?:st|nd|rd|th)[ ._-]*Season[ ._]*(?:-|#)[ ._]*(\d{1,3})(?:[^0-9]|$)"),
                Some(1),
                2,
                None,
                true,
            ),
            p(
                rx!(i r"(?:^|[^a-zA-Z0-9])(?:Season|Saison|S)[ ._-]*(\d{1,2})[ ._]*(?:-|#)[ ._]*(\d{1,3})(?:[^0-9]|$)"),
                Some(1),
                2,
                None,
                true,
            ),
            p(
                rx!(r"(?:^|[\s.])(\d)(\d{2})(?:[\s.]|$)"),
                Some(1),
                2,
                None,
                false,
            ),
            p(
                rx!(i r"(?:Part|Pt)\s*\.?\s*(\d{1,3})"),
                None,
                1,
                None,
                false,
            ),
            p(
                rx!(i r"(?:Episode|Ep)\s*\.?\s*(\d{1,3})"),
                None,
                1,
                None,
                false,
            ),
            p(rx!(r"#(\d{1,3})(?:[^0-9]|$)"), None, 1, None, false),
            p(
                rx!(r"(?:^|[\s.])- (\d{2,4})(?:[\s.]|$)"),
                None,
                1,
                None,
                false,
            ),
            p(rx!(r"[Ee](\d{2,3})(?:[^a-zA-Z\d]|$)"), None, 1, None, false),
        ]
    });
    &P
}

/// Dots and underscores become spaces, except a dot before a four-digit year.
fn normalize_separators(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        rest = &rest[c.len_utf8()..];
        let year_follows = rest.len() >= 4 && rest.as_bytes()[..4].iter().all(u8::is_ascii_digit);
        out.push(if c == '_' || (c == '.' && !year_follows) {
            ' '
        } else {
            c
        });
    }
    out
}

/// Season and episode of a file or release name; a season-only pack and an unnumbered special are `None`.
pub fn parse_episode_numbers(
    source_title: &str,
    file_path: Option<&str>,
) -> Option<EpisodeNumbers> {
    episode_numbers_explicit(source_title, file_path).map(|(n, _)| n)
}

/// [`parse_episode_numbers`], and whether a pattern stating the numbers outright gave them.
pub fn episode_numbers_explicit(
    source_title: &str,
    file_path: Option<&str>,
) -> Option<(EpisodeNumbers, bool)> {
    let source_title = &*strip_release_tokens(source_title);
    if let Ok(Some(m)) = numbered_special().captures(source_title) {
        let episode: i64 = m[1].parse().expect("1-2 digits");
        if episode >= 1 {
            let n = EpisodeNumbers {
                season: 0,
                episode,
                episode_end: None,
                absolute: false,
            };
            return Some((n, false));
        }
    }
    let special = is_special_file(file_path.unwrap_or(source_title));
    let normalized = normalize_separators(source_title);
    for (i, p) in cascade().iter().enumerate() {
        let Some(m) =
            p.re.captures(&normalized)
                .or_else(|| p.re.captures(source_title))
        else {
            continue;
        };
        let episode: i64 = m[p.episode].parse().expect("1-4 digits");
        if p.explicit && episode == 0 {
            return None;
        }
        if episode < 1 {
            continue;
        }
        if special && !p.explicit {
            return None;
        }
        let episode_end = p
            .end
            .and_then(|i| m.get(i))
            .and_then(|g| g.as_str().parse::<i64>().ok())
            .filter(|end| *end > episode);
        let absolute = i == ABSOLUTE;
        let season = match p.season {
            Some(g) => m[g].parse().expect("1-2 digits"),
            None if absolute => 1,
            None => file_path.and_then(folder_season).unwrap_or(1),
        };
        let n = EpisodeNumbers {
            season,
            episode,
            episode_end,
            absolute,
        };
        return Some((n, p.explicit));
    }
    None
}

/// The season a `Season 2` / `Saison 2` / `S2` parent folder names.
fn folder_season(path: &str) -> Option<i64> {
    let parent = path.rsplit(['/', '\\']).nth(1)?;
    let m = rx!(i r"^(?:Season|Saison|Staffel|S)[ ._-]*(\d{1,3})$").captures(parent.trim())?;
    m[1].parse().ok()
}

/// Accents, case and punctuation gone, on both sides of a title comparison.
fn normalize_title(s: &str) -> String {
    let stripped = rx!(r"\p{Diacritic}")
        .replace_all(&s.nfd().collect::<String>(), "")
        .into_owned();
    let lower = stripped.to_lowercase();
    trim(&rx!(r"[^a-z0-9]+").replace_all(&lower, " ")).to_owned()
}

/// Node `path.extname` (POSIX), on bytes: every separator and dot is ASCII.
fn extname(path: &str, sep: impl Fn(u8) -> bool) -> &str {
    let b = path.as_bytes();
    let (mut start_dot, mut start_part, mut end, mut matched_slash, mut pre_dot) =
        (None, 0, None, true, 0i8);
    for i in (0..b.len()).rev() {
        if sep(b[i]) {
            if !matched_slash {
                start_part = i + 1;
                break;
            }
            continue;
        }
        if end.is_none() {
            matched_slash = false;
            end = Some(i + 1);
        }
        if b[i] == b'.' {
            if start_dot.is_none() {
                start_dot = Some(i);
            } else if pre_dot != 1 {
                pre_dot = 1;
            }
        } else if start_dot.is_some() {
            pre_dot = -1;
        }
    }
    match (start_dot, end) {
        (Some(d), Some(e))
            if pre_dot != 0 && !(pre_dot == 1 && d == e - 1 && d == start_part + 1) =>
        {
            &path[d..e]
        }
        _ => "",
    }
}

/// `path.basename(p, path.extname(p))`; `\` also separates on Windows.
fn stem(filename: &str, win32: bool) -> &str {
    let sep = |c: u8| c == b'/' || (win32 && c == b'\\');
    let ext = extname(filename, sep);
    let trimmed = filename.trim_end_matches(|c: char| c.is_ascii() && sep(c as u8));
    let seg = trimmed
        .rsplit(|c: char| c.is_ascii() && sep(c as u8))
        .next()
        .unwrap_or("");
    if seg.len() > ext.len() {
        seg.strip_suffix(ext).unwrap_or(seg)
    } else {
        seg
    }
}

pub trait HasTitle {
    fn title(&self) -> Option<&str>;
}

/// Index of the special whose title the filename contains: earliest position, then longest title.
pub fn match_special_by_title<T: HasTitle>(filename: &str, specials: &[T]) -> Option<usize> {
    let haystack = normalize_title(stem(filename, cfg!(windows)));
    let mut best: Option<(usize, usize, usize)> = None;
    for (i, s) in specials.iter().enumerate() {
        let needle = normalize_title(s.title().unwrap_or(""));
        // A short title would match half the release names on disk.
        if needle.len() < 4 {
            continue;
        }
        let Some(pos) = haystack.find(&needle) else {
            continue;
        };
        if best.is_none_or(|(bp, bl, _)| pos < bp || (pos == bp && needle.len() > bl)) {
            best = Some((pos, needle.len(), i));
        }
    }
    best.map(|(_, _, i)| i)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn win32_stem_splits_on_backslash() {
        assert_eq!(stem("dir\\a.mkv", true), "a");
        assert_eq!(stem("dir\\a.mkv", false), "dir\\a");
        assert_eq!(stem("a.mkv/", false), "a");
        assert_eq!(stem(".mkv", false), ".mkv");
        assert_eq!(stem("a.", false), "a");
        assert_eq!(stem("..", false), "..");
    }
}

#[cfg(test)]
mod album_tests {
    use super::*;

    #[test]
    fn the_default_formats_name_an_album_and_its_tracks() {
        let d = default_formats();
        let t = AlbumNameTokens {
            artist_name: Some("Cora Vell".into()),
            album_title: "Salt Meadows".into(),
            release_year: Some(2019),
            medium: Some(2),
            track: Some(5),
            track_title: Some("Low Tide: Part 1".into()),
            ..Default::default()
        };
        assert_eq!(apply_album_format(&d.artist_folder, &t), "Cora Vell");
        assert_eq!(
            apply_album_format(&d.album_folder, &t),
            "Salt Meadows (2019)"
        );
        assert_eq!(apply_album_format(&d.track, &t), "05 - Low Tide Part 1");
        assert_eq!(
            apply_album_format(&d.multi_disc_track, &t),
            "02-05 - Low Tide Part 1"
        );
    }

    #[test]
    fn a_missing_year_leaves_no_empty_brackets() {
        let t = AlbumNameTokens {
            album_title: "Salt Meadows".into(),
            ..Default::default()
        };
        assert_eq!(
            apply_album_format(&default_formats().album_folder, &t),
            "Salt Meadows"
        );
    }
}
