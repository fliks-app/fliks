//! Audio files into album candidates (`docs/spec/music.md`, section Grouping). Pure.
use std::collections::{BTreeMap, BTreeSet};

/// A file of the scan, `/`-separated relative to its folder root, with the album its tags name.
#[derive(Debug, Clone)]
pub struct Entry {
    pub rel: String,
    /// The release id, else the normalised album and album artist tag: albums of one folder are told apart by it.
    pub key: Option<String>,
    /// The disc the tags (else the disc folder) name.
    pub disc: Option<i32>,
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
fn natural(s: &str) -> Vec<(u64, String)> {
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

/// A key made of an album title (`album|artist`), not of a release id.
fn is_title_key(key: &str) -> bool {
    key.contains('|')
}

/// A folder holds one album unless its tags name several; then, as at the root, one album per key.
/// Sibling folders whose tags name the same release, or the same title and artist on distinct discs,
/// are one album whatever their names.
pub fn group(entries: &[Entry]) -> Vec<Album> {
    let mut info: BTreeMap<String, (BTreeSet<&str>, BTreeSet<i32>)> = BTreeMap::new();
    for e in entries {
        let i = info.entry(album_dir(&e.rel)).or_default();
        i.0.extend(e.key.as_deref());
        i.1.extend(e.disc);
    }
    let split = |dir: &str| dir.is_empty() || info[dir].0.len() > 1;
    let mut by: BTreeMap<(String, Option<String>), Vec<String>> = BTreeMap::new();
    for e in entries {
        let dir = album_dir(&e.rel);
        let key = if split(&dir) { e.key.clone() } else { None };
        by.entry((dir, key)).or_default().push(e.rel.clone());
    }
    let dirs: BTreeSet<String> = by.keys().map(|(d, _)| d.clone()).collect();
    let named: BTreeSet<String> = entries
        .iter()
        .map(|e| album_dir_of(&e.rel))
        .filter(|(_, n)| *n)
        .map(|(d, _)| d)
        .collect();
    let mut out: Vec<Album> = by
        .into_iter()
        .map(|((dir, key), mut files)| {
            files.sort_by_key(|f| natural(f));
            // `0` follows `/`: the range holds exactly the folders below `dir`.
            let anchored = !split(&dir)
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
            }
        })
        .collect();
    let mut siblings: BTreeMap<(&str, &str), Vec<usize>> = BTreeMap::new();
    for (i, a) in out.iter().enumerate() {
        if let Some((keys, _)) = info.get(&a.dir).filter(|_| !split(&a.dir))
            && let Some(k) = keys.iter().next()
        {
            let parent = a.dir.rsplit_once('/').map_or("", |(p, _)| p);
            siblings.entry((parent, k)).or_default().push(i);
        }
    }
    let mut gone = vec![];
    let mut merged: Vec<(usize, Vec<usize>, String)> = vec![];
    for ((_, key), idx) in siblings {
        let discs: Vec<&BTreeSet<i32>> = idx.iter().map(|&i| &info[&out[i].dir].1).collect();
        let total: usize = discs.iter().map(|d| d.len()).sum();
        let distinct = discs.iter().all(|d| !d.is_empty())
            && total
                == discs
                    .iter()
                    .flat_map(|d| d.iter())
                    .collect::<BTreeSet<_>>()
                    .len();
        if idx.len() > 1 && (!is_title_key(key) || distinct) {
            merged.push((idx[0], idx[1..].to_vec(), key.to_owned()));
        }
    }
    for (first, rest, key) in merged {
        let mut files = std::mem::take(&mut out[first].files);
        for i in rest {
            files.append(&mut out[i].files);
            gone.push(i);
        }
        files.sort_by_key(|f| natural(f));
        let a = &mut out[first];
        (a.files, a.key, a.anchored) = (files, Some(key), false);
    }
    let mut i = 0;
    out.retain(|_| {
        i += 1;
        !gone.contains(&(i - 1))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(rel: &str, key: Option<&str>) -> Entry {
        Entry {
            rel: rel.into(),
            key: key.map(str::to_owned),
            disc: None,
        }
    }

    fn ed(rel: &str, key: &str, disc: i32) -> Entry {
        Entry {
            disc: Some(disc),
            ..e(rel, Some(key))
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
    fn sibling_folders_of_one_release_or_of_distinct_discs_merge() {
        let a = group(&[
            e("Ana/Alpha (A)/1.mp3", Some("r1")),
            e("Ana/Alpha (B)/1.mp3", Some("r1")),
            ed("Ana/Beta one/1.mp3", "beta|ana", 1),
            ed("Ana/Beta two/1.mp3", "beta|ana", 2),
            ed("Ana/Gamma one/1.mp3", "gamma|ana", 1),
            ed("Ana/Gamma two/1.mp3", "gamma|ana", 1),
            e("Ana/Delta one/1.mp3", Some("delta|ana")),
            e("Ana/Delta two/1.mp3", Some("delta|ana")),
        ]);
        let mut names: Vec<_> = a
            .iter()
            .map(|x| (x.dir.as_str(), x.files.len(), x.anchored))
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                ("Ana/Alpha (A)", 2, false),
                ("Ana/Beta one", 2, false),
                ("Ana/Delta one", 1, true),
                ("Ana/Delta two", 1, true),
                ("Ana/Gamma one", 1, true),
                ("Ana/Gamma two", 1, true),
            ]
        );
    }

    #[test]
    fn files_are_in_natural_order() {
        let a = group(&[e("A/10.mp3", None), e("A/2.mp3", None), e("A/1.mp3", None)]);
        assert_eq!(a[0].files, ["A/1.mp3", "A/2.mp3", "A/10.mp3"]);
    }
}
