//! The Letterboxd account export: a ZIP of CSV files, read by column name (`docs/spec/importers.md` rules 51-52).
use chrono::NaiveDate;
use std::collections::HashSet;

/// Far above a real export; bounds what one upload can make the server hold.
const MAX_ROWS: usize = 100_000;

/// Letterboxd names a film by its title and release year only.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Film {
    pub title: String,
    pub year: Option<i32>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Export {
    /// Oldest first.
    pub plays: Vec<(Film, NaiveDate)>,
    /// 1 to 10: a half star is a point.
    pub ratings: Vec<(Film, i16, NaiveDate)>,
    pub watchlist: Vec<Film>,
}

/// The folder of the archive holding the export: the shallowest one with a `watched.csv`, since the export keeps
/// deleted entries in a folder of its own and a re-zipped one sits in a folder.
pub fn root<'a>(names: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    names
        .filter_map(|n| n.strip_suffix("watched.csv"))
        .filter(|dir| dir.is_empty() || dir.ends_with('/'))
        .min_by_key(|dir| dir.matches('/').count())
}

/// Reads the export from its files; `None` when one lacks a column it needs.
pub fn parse(
    watched: &str,
    diary: Option<&str>,
    ratings: Option<&str>,
    watchlist: Option<&str>,
) -> Option<Export> {
    let mut out = Export::default();
    let mut dated = HashSet::new();
    for [title, year, logged, seen] in rows(diary, ["Name", "Year", "Date", "Watched Date"])? {
        if let Some(day) = date(&seen).or_else(|| date(&logged)) {
            let film = film(title, &year);
            dated.insert(film.clone());
            out.plays.push((film, day));
        }
    }
    // `watched.csv` lists every film seen, with the day it was marked: only good for one the diary does not date.
    for [title, year, marked] in rows(Some(watched), ["Name", "Year", "Date"])? {
        let film = film(title, &year);
        if let Some(day) = date(&marked).filter(|_| !dated.contains(&film)) {
            out.plays.push((film, day));
        }
    }
    out.plays.sort_by_key(|(_, day)| *day);
    for [title, year, day, stars] in rows(ratings, ["Name", "Year", "Date", "Rating"])? {
        let points = stars.trim().parse::<f32>().map_or(0, |s| (s * 2.0) as i16);
        if let Some(day) = date(&day).filter(|_| (1..=10).contains(&points)) {
            out.ratings.push((film(title, &year), points, day));
        }
    }
    for [title, year] in rows(watchlist, ["Name", "Year"])? {
        out.watchlist.push(film(title, &year));
    }
    Some(out)
}

fn film(title: String, year: &str) -> Film {
    Film {
        title,
        year: year.trim().parse().ok(),
    }
}

fn date(s: &str) -> Option<NaiveDate> {
    s.trim().parse().ok()
}

/// The named columns of each row that has a title; no row for a missing file, `None` for a missing column
/// or too many rows.
fn rows<const N: usize>(text: Option<&str>, columns: [&str; N]) -> Option<Vec<[String; N]>> {
    let mut table = csv(text.unwrap_or_default())?.into_iter();
    let Some(head) = table.next() else {
        return Some(vec![]);
    };
    let mut at = [0; N];
    for (slot, name) in at.iter_mut().zip(columns) {
        *slot = head.iter().position(|h| h.trim() == name)?;
    }
    Some(
        table
            .map(|row| at.map(|i| row.get(i).cloned().unwrap_or_default()))
            .filter(|row| !row[0].trim().is_empty())
            .collect(),
    )
}

/// RFC 4180: a quoted field may hold commas, line breaks and doubled quotes. Blank lines are dropped.
fn csv(text: &str) -> Option<Vec<Vec<String>>> {
    let (mut rows, mut row, mut field, mut quoted) = (vec![], vec![], String::new(), false);
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                field.push('"');
            }
            '"' => quoted = !quoted,
            ',' if !quoted => row.push(std::mem::take(&mut field)),
            '\r' if !quoted => {}
            '\n' if !quoted => {
                row.push(std::mem::take(&mut field));
                keep(&mut rows, std::mem::take(&mut row))?;
            }
            c => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        keep(&mut rows, row)?;
    }
    Some(rows)
}

fn keep(rows: &mut Vec<Vec<String>>, row: Vec<String>) -> Option<()> {
    if row.len() > 1 || !row[0].is_empty() {
        rows.push(row);
    }
    // The header is a row too.
    (rows.len() <= MAX_ROWS + 1).then_some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const WATCHED: &str = "\u{feff}Date,Name,Year,Letterboxd URI\r\n\
        2024-05-01,\"Alpha, the \"\"First\"\"\",2001,https://x/a\r\n2024-05-02,Beta,2002,https://x/b\r\n";

    fn f(title: &str, year: i32) -> Film {
        Film {
            title: title.into(),
            year: Some(year),
        }
    }

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    #[test]
    fn the_diary_dates_its_films_and_the_watched_list_the_others() {
        let diary = "Date,Name,Year,Letterboxd URI,Rating,Rewatch,Tags,Watched Date\n\
            2024-03-09,Beta,2002,u,4,Yes,\"a,\nb\",2024-03-08\n2020-01-02,Beta,2002,u,,,,\n";
        let ratings = "Date,Name,Year,Letterboxd URI,Rating\n2024-03-09,Beta,2002,u,3.5\n\
            2024-03-09,Gamma,2003,u,0.5\n2024-03-09,Delta,2004,u,\n";
        let watchlist =
            "Date,Name,Year,Letterboxd URI\n2024-01-01,Gamma,2003,u\n2024-01-01,Epsilon,,u\n";
        let e = parse(WATCHED, Some(diary), Some(ratings), Some(watchlist)).unwrap();
        assert_eq!(
            e.plays,
            [
                (f("Beta", 2002), d("2020-01-02")),
                (f("Beta", 2002), d("2024-03-08")),
                (f("Alpha, the \"First\"", 2001), d("2024-05-01")),
            ]
        );
        assert_eq!(
            e.ratings,
            [
                (f("Beta", 2002), 7, d("2024-03-09")),
                (f("Gamma", 2003), 1, d("2024-03-09"))
            ]
        );
        assert_eq!(e.watchlist[1].year, None);
        assert_eq!(e.watchlist.len(), 2);
    }

    #[test]
    fn missing_files_are_empty_and_a_missing_column_is_refused() {
        assert_eq!(parse(WATCHED, None, None, None).unwrap().plays.len(), 2);
        assert_eq!(parse("Title,Year\nAlpha,2001\n", None, None, None), None);
        assert_eq!(parse(WATCHED, None, Some("Name,Year\nA,1\n"), None), None);
    }

    #[test]
    fn blank_lines_are_skipped_and_too_many_rows_refused() {
        let file = |row: &str, n| format!("Date,Name,Year\n{}", row.repeat(n));
        let parsed = |text: String| parse(&text, None, None, None);
        assert_eq!(parsed(file("\n", MAX_ROWS * 2)), Some(Export::default()));
        assert!(parsed(file("2024-01-01,A,1\n", MAX_ROWS)).is_some());
        assert_eq!(parsed(file("2024-01-01,A,1\n", MAX_ROWS + 1)), None);
    }

    #[test]
    fn the_root_is_the_shallowest_folder_with_a_watched_list() {
        let root = |names: &[&'static str]| root(names.iter().copied());
        assert_eq!(root(&["deleted/watched.csv", "watched.csv"]), Some(""));
        assert_eq!(
            root(&[
                "out/deleted/watched.csv",
                "__MACOSX/out/._watched.csv",
                "out/watched.csv"
            ]),
            Some("out/")
        );
        assert_eq!(root(&["notes.txt", "unwatched.csv"]), None);
    }
}
