//! Audio files into album candidates (`docs/spec/music.md`, section Grouping). Pure.
use std::collections::{BTreeMap, BTreeSet};

/// A file of the scan, `/`-separated relative to its folder root, with what its tags say of its album.
#[derive(Debug, Clone, Default)]
pub struct Entry {
    pub rel: String,
    pub album: Option<String>,
    /// The album artist tag, else the track artist unless the track is a compilation's: empty when none.
    pub artist: String,
    /// The media that links the file already: a folder whose linked files agree on one is never split.
    pub owner: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Album {
    /// The album folder with its disc folders taken off, `""` for files at the root.
    pub dir: String,
    pub key: Option<String>,
    /// Sorted by natural order of the path.
    pub files: Vec<String>,
    /// No other album holds this folder or one below it: the media is named by its folder.
    pub anchored: bool,
    /// One loose track: an album of its own, named by the track (`music.md`, Grouping).
    pub single: bool,
    /// The one media that links the album's linked files, when they agree.
    pub owner: Option<i32>,
}

/// The folders whose loose tracks are singles whatever sits beside them.
const SINGLE_DIRS: [&str; 2] = ["singles", "eps"];
const SINGLE_KEY: &str = "single|";

/// A folder named `Singles` or `EPs` (any case).
pub fn is_singles_dir(dir: &str) -> bool {
    let name = dir.rsplit('/').next().unwrap_or_default().trim();
    SINGLE_DIRS.iter().any(|d| name.eq_ignore_ascii_case(d))
}

const DISC_WORDS: [&str; 5] = ["cd", "disc", "disk", "disque", "digital media"];

/// A disc folder name read: its number (when it fits 1 to 999) and the title that follows the marker.
struct DiscName {
    number: Option<i32>,
    title: Option<String>,
    /// The album name of a marker-last folder (`Album - Disc 1` is `Album`); none for a bare marker.
    base: Option<String>,
}

fn disc_number(digits: &str) -> Option<i32> {
    digits.parse().ok().filter(|d| (1..=999).contains(d))
}

/// `CD1`, `Disc 2 - Bonus`, `Digital Media 1` (the marker first, the space optional), or the marker last
/// (`Album - Disc 1`, `Album CD2`), any case. `vol`, `part` and `act` are no disc marker.
fn disc_name(seg: &str) -> Option<DiscName> {
    let s = seg.trim();
    let lower = s.to_ascii_lowercase();
    let digits_of = |t: &str| t.bytes().take_while(u8::is_ascii_digit).count();
    for w in DISC_WORDS {
        let Some(rest) = lower.strip_prefix(w) else {
            continue;
        };
        let rest = rest.trim_start();
        let n = digits_of(rest);
        let after = &rest[n..];
        if n > 0 && after.chars().next().is_none_or(|c| !c.is_alphanumeric()) {
            let title = s[s.len() - after.len()..]
                .trim_matches(|c: char| c.is_whitespace() || "-_.:()[]".contains(c));
            return Some(DiscName {
                number: disc_number(&rest[..n]),
                title: Some(title.to_owned()).filter(|t| !t.is_empty()),
                base: None,
            });
        }
    }
    let body = lower.trim_end_matches([')', ']']).trim_end();
    let n = body.bytes().rev().take_while(u8::is_ascii_digit).count();
    let before = body[..body.len() - n].trim_end();
    DISC_WORDS.iter().find_map(|w| {
        let head = before.strip_suffix(w)?;
        (n > 0
            && head
                .chars()
                .next_back()
                .is_some_and(|c| !c.is_alphanumeric())
            && !head.trim().is_empty())
        .then(|| DiscName {
            number: disc_number(&body[body.len() - n..]),
            title: None,
            base: Some(
                s[..head.len()]
                    .trim_end_matches(|c: char| c.is_whitespace() || "-_.:([".contains(c))
                    .to_owned(),
            ),
        })
    })
}

pub fn is_disc_folder(seg: &str) -> bool {
    disc_name(seg).is_some()
}

/// The folder of a file with its bare disc folders (`CD 1`, `Disc 2 - Bonus`) off, and whether it is a
/// name no folder holds: a marker-last folder (`Album - Disc 1`) stands for its base name (`Album`).
fn album_dir_of(rel: &str) -> (String, bool) {
    let mut segs: Vec<String> = rel.split('/').map(str::to_owned).collect();
    segs.pop();
    let mut named = false;
    while let Some(d) = segs.last().and_then(|s| disc_name(s)) {
        match d.base {
            Some(base) => {
                *segs.last_mut().expect("non-empty") = base;
                named = true;
                break;
            }
            None => {
                segs.pop();
            }
        }
    }
    (segs.join("/"), named)
}

/// The folder of a file, the disc folders off.
pub fn album_dir(rel: &str) -> String {
    album_dir_of(rel).0
}

fn innermost_disc(rel: &str) -> Option<DiscName> {
    let mut segs: Vec<&str> = rel.split(['/', '\\']).collect();
    segs.pop();
    disc_name(segs.pop()?)
}

/// The number of the innermost disc folder above a file (`CD 2/01.flac` is 2), when it has one.
pub fn disc_of_folder(rel: &str) -> Option<i32> {
    innermost_disc(rel)?.number
}

/// What follows the marker of the innermost disc folder (`Disc 2 - Bonus` is `Bonus`), when it has one.
pub fn disc_title_of_folder(rel: &str) -> Option<String> {
    innermost_disc(rel)?.title
}

/// Digit runs compare as numbers, so `2` sorts before `10`.
pub fn natural(s: &str) -> Vec<(u64, String)> {
    let mut out = vec![];
    let lower = s.to_lowercase();
    let mut rest = lower.as_str();
    while !rest.is_empty() {
        let digits = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        if digits > 0 {
            out.push((rest[..digits].parse().unwrap_or(u64::MAX), String::new()));
            rest = &rest[digits..];
        } else {
            let text = rest
                .find(|c: char| c.is_ascii_digit())
                .unwrap_or(rest.len());
            out.push((0, rest[..text].to_owned()));
            rest = &rest[text..];
        }
    }
    out
}

/// The title as albums are told apart: a disc suffix (`(Disc 1)`, `[CD2]`, `- Disc 1`) off, normalised.
fn title_key(album: &str) -> String {
    let base = disc_name(album).and_then(|d| d.base);
    super::matcher::normalize(base.as_deref().unwrap_or(album))
}

#[derive(Default)]
struct Folder {
    titles: BTreeSet<String>,
    owners: BTreeSet<i32>,
}

/// Whether the loose tracks of `dir` are singles: a `Singles` or `EPs` folder, or an artist folder (the root,
/// or one level deep) with an album folder among its direct `subdirs`.
fn single_dir<'a>(dir: &str, mut subdirs: impl Iterator<Item = &'a String>) -> bool {
    is_singles_dir(dir) || (!dir.contains('/') && subdirs.any(|d| !is_singles_dir(d)))
}

/// Whether the untagged file at `rel` is a single, `subdirs` being the folders directly under its own: the
/// rule of `group`, for a caller that cannot hold every file of the library.
pub fn is_single(rel: &str, tagged: bool, subdirs: &[String]) -> bool {
    !tagged && single_dir(&album_dir(rel), subdirs.iter())
}

/// One album per folder, disc folders merged; split by title unless its linked files all belong to one
/// media (the root: title and artist). A linked file carries the title of its media as `album`, so a new
/// track of that title joins it.
pub fn group(entries: &[Entry]) -> Vec<Album> {
    let title = |e: &Entry| e.album.as_deref().map(title_key).filter(|t| !t.is_empty());
    let mut info: BTreeMap<String, Folder> = BTreeMap::new();
    for e in entries {
        let f = info.entry(album_dir(&e.rel)).or_default();
        f.titles.extend(title(e));
        f.owners.extend(e.owner);
    }
    let mut children: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for dir in info.keys().filter(|d| !d.is_empty()) {
        let mut parent = String::new();
        for part in dir.split('/') {
            let child = if parent.is_empty() {
                part.to_owned()
            } else {
                format!("{parent}/{part}")
            };
            children.entry(parent).or_default().insert(child.clone());
            parent = child;
        }
    }
    // A folder of singles never holds one album: its tracks are told apart by title whoever owns them.
    let split = |dir: &str| {
        dir.is_empty()
            || (info[dir].titles.len() > 1
                && (info[dir].owners.len() != 1
                    || single_dir(dir, children.get(dir).into_iter().flatten())))
    };
    let key_of = |dir: &str, e: &Entry| match (split(dir), title(e)) {
        (true, Some(t)) if dir.is_empty() => {
            Some(format!("{t}|{}", super::matcher::normalize(&e.artist)))
        }
        (true, t) => t,
        _ => None,
    };
    // At the root a linked track has no artist: its title names the album a new track joins.
    let joined: BTreeMap<(String, String), Option<String>> = entries
        .iter()
        .filter(|e| e.owner.is_some())
        .filter_map(|e| {
            Some((
                (album_dir(&e.rel), title(e)?),
                key_of(&album_dir(&e.rel), e),
            ))
        })
        .collect();
    let owner_of: BTreeMap<&str, Option<i32>> =
        entries.iter().map(|e| (e.rel.as_str(), e.owner)).collect();
    let mut by: BTreeMap<(String, Option<String>), Vec<String>> = BTreeMap::new();
    for e in entries {
        let dir = album_dir(&e.rel);
        let single =
            title(e).is_none() && single_dir(&dir, children.get(&dir).into_iter().flatten());
        let key = match joined.get(&(dir.clone(), title(e).unwrap_or_default())) {
            _ if single => Some(format!("{SINGLE_KEY}{}", e.rel)),
            Some(k) if e.owner.is_none() && title(e).is_some() => k.clone(),
            _ => key_of(&dir, e),
        };
        by.entry((dir, key)).or_default().push(e.rel.clone());
    }
    let dirs: BTreeSet<String> = by.keys().map(|(d, _)| d.clone()).collect();
    let named: BTreeSet<String> = entries
        .iter()
        .map(|e| album_dir_of(&e.rel))
        .filter(|(_, n)| *n)
        .map(|(d, _)| d)
        .collect();
    by.into_iter()
        .map(|((dir, key), mut files)| {
            files.sort_by_key(|f| natural(f));
            let single = key.as_deref().is_some_and(|k| k.starts_with(SINGLE_KEY));
            let owners: BTreeSet<i32> = files.iter().filter_map(|f| owner_of[f.as_str()]).collect();
            // `0` follows `/`: the range holds exactly the folders below `dir`.
            let anchored = !single
                && !split(&dir)
                && !named.contains(&dir)
                && dirs
                    .range(format!("{dir}/")..format!("{dir}0"))
                    .next()
                    .is_none();
            Album {
                dir,
                key,
                files,
                anchored,
                single,
                owner: (owners.len() == 1)
                    .then(|| owners.into_iter().next())
                    .flatten(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(rel: &str, album: Option<&str>) -> Entry {
        Entry {
            rel: rel.into(),
            album: album.map(str::to_owned),
            ..Default::default()
        }
    }

    fn by(rel: &str, album: &str, artist: &str) -> Entry {
        Entry {
            artist: artist.into(),
            ..e(rel, Some(album))
        }
    }

    #[test]
    fn disc_folders_belong_to_their_album() {
        let a = group(&[
            e("Ana/Alpha/CD 1/01.flac", None),
            e("Ana/Alpha/CD 2/01.flac", None),
            e("Ana/Alpha/cover.jpg", None),
            e("Ana/Beta/01.flac", None),
        ]);
        assert_eq!(a.len(), 2);
        assert_eq!(a[0].dir, "Ana/Alpha");
        assert_eq!(a[0].files.len(), 3);
        assert!(a.iter().all(|x| x.anchored));
        assert_eq!(album_dir("x/Disque 3/a.mp3"), "x");
        assert_eq!(album_dir("x/CDs/a.mp3"), "x/CDs");
        assert_eq!(disc_of_folder("x/Disque 3/a.mp3"), Some(3));
        assert_eq!(disc_of_folder("x/CD2\\a.mp3"), Some(2));
        assert_eq!(disc_of_folder("x/CDs/a.mp3"), None);
        assert_eq!(disc_of_folder("a.mp3"), None);
    }

    #[test]
    fn the_root_is_split_by_tags_and_a_nested_album_unanchors_its_parent() {
        let a = group(&[
            e("a.mp3", Some("alpha")),
            e("b.mp3", Some("beta")),
            e("c.mp3", Some("alpha")),
            e("Ana/loose.mp3", None),
            e("Ana/Alpha/01.mp3", None),
        ]);
        assert_eq!(a.len(), 4);
        let root: Vec<_> = a.iter().filter(|x| x.dir.is_empty()).collect();
        assert_eq!(root.len(), 2);
        assert!(root.iter().all(|x| !x.anchored));
        let ana = a.iter().find(|x| x.dir == "Ana").unwrap();
        assert!(ana.single);
        let alpha = a.iter().find(|x| x.dir == "Ana/Alpha").unwrap();
        assert!(!ana.anchored && alpha.anchored);
    }

    #[test]
    fn a_folder_naming_several_albums_splits_and_keeps_its_untagged_files_together() {
        let a = group(&[
            e("Ana/a.mp3", Some("alpha")),
            e("Ana/b.mp3", Some("beta")),
            e("Ana/c.mp3", Some("alpha")),
            e("Ana/d.mp3", None),
            e("Ana/e.mp3", None),
            e("Bo/a.mp3", Some("alpha")),
            e("Bo/b.mp3", Some("alpha")),
            e("Bo/c.mp3", None),
            e("Cy/a.mp3", None),
        ]);
        let ana: Vec<_> = a.iter().filter(|x| x.dir == "Ana").collect();
        assert_eq!(ana.len(), 3);
        assert!(ana.iter().all(|x| !x.anchored));
        let keys: Vec<_> = ana.iter().map(|x| x.key.as_deref()).collect();
        assert_eq!(keys, [None, Some("alpha"), Some("beta")]);
        assert_eq!(ana[0].files, ["Ana/d.mp3", "Ana/e.mp3"]);
        assert_eq!(ana[1].files, ["Ana/a.mp3", "Ana/c.mp3"]);
        let bo: Vec<_> = a.iter().filter(|x| x.dir == "Bo").collect();
        assert_eq!(
            (bo.len(), bo[0].key.clone(), bo[0].anchored),
            (1, None, true)
        );
        assert_eq!(a.iter().filter(|x| x.dir == "Cy").count(), 1);
    }

    #[test]
    fn disc_folders_of_one_album_stay_one_album_whatever_the_disc_tags() {
        let a = group(&[
            e("Ana/Alpha/CD 1/01.mp3", Some("alpha")),
            e("Ana/Alpha/CD 2/01.mp3", Some("alpha")),
        ]);
        assert_eq!((a.len(), a[0].files.len(), a[0].anchored), (1, 2, true));
    }

    #[test]
    fn disc_markers_end_or_start_the_folder_name_but_vol_part_act_are_none() {
        for n in [
            "CD1",
            "Disc 2",
            "Disk 1",
            "Disque 1",
            "Disc 2 - Bonus",
            "Digital Media 1",
            "Album - Disc 1",
            "Album CD2",
            "Album (Disc 2)",
            "Album [CD 1]",
        ] {
            assert!(is_disc_folder(n), "{n}");
        }
        for n in [
            "CDs", "Vol 2", "Part 2", "Act 1", "Abcd2", "Disc", "Album 2",
        ] {
            assert!(!is_disc_folder(n), "{n}");
        }
        assert_eq!(album_dir("Ana/Album - Disc 1/a.mp3"), "Ana/Album");
        assert_eq!(album_dir("Ana/Album/Disc 2 - Bonus/a.mp3"), "Ana/Album");
        assert_eq!(disc_of_folder("x/Album CD2/a.mp3"), Some(2));
        assert_eq!(disc_of_folder("x/Digital Media 03/a.mp3"), Some(3));
        assert_eq!(
            disc_title_of_folder("x/Disc 2 - Bonus/a.mp3").as_deref(),
            Some("Bonus")
        );
        assert_eq!(disc_title_of_folder("x/Disc 2/a.mp3"), None);
        assert_eq!(disc_title_of_folder("x/Album CD2/a.mp3"), None);
    }

    #[test]
    fn disc_suffixes_of_the_tags_never_split_a_folder() {
        let a = group(&[
            e("Ana/Alpha/1.mp3", Some("Alpha (Disc 1)")),
            e("Ana/Alpha/2.mp3", Some("Alpha [CD2]")),
            e("Ana/Alpha/3.mp3", Some("Alpha - Disc 3")),
            e("Ana/Alpha/4.mp3", Some("Alpha")),
        ]);
        assert_eq!((a.len(), a[0].key.clone(), a[0].anchored), (1, None, true));
    }

    #[test]
    fn partial_album_artists_never_split_a_folder() {
        let a = group(&[
            by("Ana/Alpha/1.mp3", "Alpha", "Ana"),
            e("Ana/Alpha/2.mp3", Some("Alpha")),
            by("Ana/Alpha/3.mp3", "Alpha", "Ana Bo"),
        ]);
        assert_eq!(a.len(), 1);
    }

    #[test]
    fn a_folder_with_a_linked_file_is_never_split() {
        let linked = Entry {
            owner: Some(1),
            ..e("Ana/Alpha/1.mp3", None)
        };
        let a = group(&[
            linked,
            e("Ana/Alpha/2.mp3", Some("Beta")),
            e("Ana/Alpha/3.mp3", Some("Gamma")),
        ]);
        assert_eq!((a.len(), a[0].anchored), (1, true));
    }

    #[test]
    fn a_new_loose_track_of_an_artist_folder_is_not_joined_to_the_one_single_it_holds() {
        let owned = Entry {
            owner: Some(7),
            ..e("Ana/Song A.mp3", Some("Song A"))
        };
        let got = group(&[
            owned,
            e("Ana/Song B.mp3", Some("Song B")),
            e("Ana/Alpha/1.mp3", Some("Alpha")),
        ]);
        let a = got.iter().find(|a| a.dir == "Ana").map(|a| a.owner);
        let in_ana: Vec<_> = got.iter().filter(|a| a.dir == "Ana").collect();
        assert_eq!(in_ana.len(), 2, "one album per title");
        assert_eq!(a, Some(Some(7)));
        assert!(
            in_ana
                .iter()
                .any(|a| a.owner.is_none() && a.files == ["Ana/Song B.mp3"])
        );
    }

    #[test]
    fn a_folder_linked_to_one_album_joins_new_tracks_and_to_two_splits_by_owner() {
        let owned = |rel: &str, title: &str, owner: i32| Entry {
            owner: Some(owner),
            ..e(rel, Some(title))
        };
        let one = group(&[
            owned("Ana/Alpha/1.mp3", "Alpha", 7),
            e("Ana/Alpha/2.mp3", Some("Beta")),
        ]);
        assert_eq!((one.len(), one[0].owner), (1, Some(7)));
        let two = group(&[
            owned("Ana/1.mp3", "Alpha", 7),
            owned("Ana/2.mp3", "Beta", 8),
            e("Ana/3.mp3", Some("Beta")),
            e("Ana/4.mp3", Some("Gamma")),
        ]);
        let got: Vec<_> = two
            .iter()
            .map(|a| (a.key.clone().unwrap(), a.owner, a.files.len()))
            .collect();
        assert_eq!(
            got,
            [
                ("alpha".into(), Some(7), 1),
                ("beta".into(), Some(8), 2),
                ("gamma".into(), None, 1)
            ]
        );
        let root = group(&[
            owned("1.mp3", "Alpha", 7),
            Entry {
                artist: "Ana".into(),
                ..e("2.mp3", Some("Alpha"))
            },
        ]);
        assert_eq!((root.len(), root[0].owner), (1, Some(7)));
    }

    #[test]
    fn the_root_tells_greatest_hits_of_two_artists_apart_but_not_a_compilation() {
        let a = group(&[
            by("a.mp3", "Greatest Hits", "Ana"),
            by("b.mp3", "Greatest Hits", "Bo"),
            by("c.mp3", "Greatest Hits", "Ana"),
        ]);
        assert_eq!(a.len(), 2);
        let a = group(&[by("a.mp3", "Hits", ""), by("b.mp3", "Hits", "")]);
        assert_eq!(a.len(), 1);
    }

    #[test]
    fn marker_last_disc_folders_stand_for_their_base_name() {
        let a = group(&[
            e("Ana/A - Disc 1/1.mp3", None),
            e("Ana/A - Disc 2/1.mp3", None),
            e("Ana/B - Disc 1/1.mp3", None),
        ]);
        let got: Vec<_> = a
            .iter()
            .map(|x| (x.dir.as_str(), x.files.len(), x.anchored))
            .collect();
        assert_eq!(got, [("Ana/A", 2, false), ("Ana/B", 1, false)]);
        let a = group(&[e("Ana/A CD1/1.mp3", None), e("Ana/A CD2/1.mp3", None)]);
        assert_eq!(
            (a.len(), a[0].dir.as_str(), a[0].files.len()),
            (1, "Ana/A", 2)
        );
    }

    #[test]
    fn plain_album_folders_never_merge_whatever_their_tags() {
        let rel = |p: &str| Entry {
            artist: "Ana".into(),
            ..e(p, Some("Alpha"))
        };
        let a = group(&[
            rel("Ana/Alpha/CD1/01.flac"),
            rel("Ana/Alpha/CD2/01.flac"),
            rel("Ana/Beta/01.mp3"),
        ]);
        let got: Vec<_> = a.iter().map(|x| (x.dir.as_str(), x.files.len())).collect();
        assert_eq!(got, [("Ana/Alpha", 2), ("Ana/Beta", 1)]);
    }

    #[test]
    fn loose_tracks_beside_album_folders_and_in_singles_folders_are_one_single_each() {
        let a = group(&[
            e("Ana/one.mp3", None),
            e("Ana/two.mp3", None),
            e("Ana/Alpha/01.mp3", None),
            e("Bo/Singles/x.mp3", None),
            e("Bo/Singles/y.mp3", None),
            e("Bo/EPs/z.mp3", Some("zed")),
            e("Cy/1.mp3", None),
            e("Cy/2.mp3", None),
        ]);
        let singles: Vec<_> = a.iter().filter(|x| x.single).collect();
        assert_eq!(singles.len(), 4);
        assert!(singles.iter().all(|x| x.files.len() == 1 && !x.anchored));
        let cy = a.iter().find(|x| x.dir == "Cy").unwrap();
        assert_eq!((cy.files.len(), cy.single, cy.anchored), (2, false, true));
        let tagged = a.iter().find(|x| x.dir == "Bo/EPs").unwrap();
        assert!(!tagged.single);
        assert!(is_singles_dir("Bo/SINGLES") && !is_singles_dir("Bo/Singles Collection"));
    }

    fn linked(rel: &str) -> Entry {
        Entry {
            owner: Some(1),
            ..e(rel, None)
        }
    }

    #[test]
    fn singles_stay_singles_when_a_sibling_is_already_linked() {
        let a = group(&[
            linked("Bo/Singles/x.mp3"),
            e("Bo/Singles/y.mp3", None),
            e("Bo/Singles/z.mp3", None),
            linked("Ana/one.mp3"),
            e("Ana/two.mp3", None),
            e("Ana/Alpha/01.mp3", None),
        ]);
        let singles: Vec<_> = a.iter().filter(|x| x.single).collect();
        assert_eq!(singles.len(), 5);
        assert!(singles.iter().all(|x| x.files.len() == 1));
    }

    #[test]
    fn an_album_with_a_bonus_folder_is_not_an_artist_folder() {
        let a = group(&[
            e("Ana/Alpha/01.mp3", None),
            e("Ana/Alpha/02.mp3", None),
            e("Ana/Alpha/Bonus/03.mp3", None),
        ]);
        assert!(a.iter().all(|x| !x.single));
        let sub = ["Ana/Alpha".to_owned()];
        assert!(!is_single(
            "Ana/Alpha/01.mp3",
            false,
            &["Ana/Alpha/Bonus".into()]
        ));
        assert!(is_single("Ana/one.mp3", false, &sub));
        assert!(!is_single("Ana/one.mp3", true, &sub));
        assert!(is_single("Bo/Singles/x.mp3", false, &[]));
        assert!(!is_single("Ana/one.mp3", false, &["Ana/Singles".into()]));
    }

    #[test]
    fn files_are_in_natural_order() {
        let a = group(&[e("A/10.mp3", None), e("A/2.mp3", None), e("A/1.mp3", None)]);
        assert_eq!(a[0].files, ["A/1.mp3", "A/2.mp3", "A/10.mp3"]);
    }
}
