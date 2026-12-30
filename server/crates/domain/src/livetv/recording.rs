//! Show identity, guide matching and the movie or series guess of recordings (`livetv-recordings.md`).
use crate::music::matcher::normalize;
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};

const DD: &str = "dd_progid:";

/// How far a programme may slide and still be the one asked for.
pub const SLIDE: Duration = Duration::hours(3);

/// The part of a `dd_progid` before the dot, else the normalised title.
pub fn series_key(series_id: Option<&str>, title: &str) -> String {
    series_id
        .and_then(|s| s.strip_prefix(DD))
        .map(|v| v.split('.').next().unwrap_or(v))
        .filter(|v| !v.is_empty())
        .map_or_else(|| normalize(title), str::to_owned)
}

/// Season and episode, else the `dd_progid` episode, else the subtitle; `None` leaves the start time.
pub fn episode_key(
    season: Option<i32>,
    episode: Option<i32>,
    series_id: Option<&str>,
    subtitle: Option<&str>,
) -> Option<String> {
    if let (Some(s), Some(e)) = (season, episode) {
        return Some(format!("s{s}e{e}"));
    }
    let dd = series_id
        .and_then(|s| s.strip_prefix(DD))
        .and_then(|v| v.split_once('.'))
        .map(|(_, ep)| ep)
        .filter(|ep| ep.chars().any(|c| c != '0'));
    if let Some(ep) = dd {
        return Some(format!("dd:{ep}"));
    }
    subtitle
        .map(normalize)
        .filter(|s| !s.is_empty())
        .map(|s| format!("sub:{s}"))
}

/// What a recording and a guide entry are matched on.
#[derive(Debug, Clone, Copy)]
pub struct Entry<'a> {
    pub starts: DateTime<Utc>,
    pub title: &'a str,
    pub series_key: &'a str,
    pub episode_key: Option<&'a str>,
}

/// The guide entry that is now `row`'s programme, never one starting at a `taken` time.
pub fn find(row: Entry, guide: &[Entry], taken: &[DateTime<Utc>]) -> Option<usize> {
    let title = normalize(row.title);
    let open = |e: &&(usize, &Entry)| {
        let (_, p) = **e;
        !taken.contains(&p.starts)
            && match (row.episode_key, p.episode_key) {
                (Some(a), Some(b)) => a == b,
                _ => true,
            }
    };
    let all: Vec<(usize, &Entry)> = guide.iter().enumerate().collect();
    let near = |e: &&(usize, &Entry)| (e.1.starts - row.starts).abs() <= SLIDE;
    let distance = |e: &&(usize, &Entry)| (e.1.starts - row.starts).abs();
    all.iter()
        .filter(open)
        .find(|e| e.1.starts == row.starts && normalize(e.1.title) == title)
        .or_else(|| {
            all.iter()
                .filter(open)
                .filter(near)
                .filter(|e| row.episode_key.is_some() && e.1.episode_key == row.episode_key)
                .filter(|e| e.1.series_key == row.series_key)
                .min_by_key(distance)
        })
        .or_else(|| {
            all.iter()
                .filter(open)
                .filter(near)
                .filter(|e| normalize(e.1.title) == title)
                .min_by_key(distance)
        })
        .map(|e| e.0)
}

/// The default of the movie or series choice.
pub fn is_series(
    numbered: bool,
    has_series_id: bool,
    has_subtitle: bool,
    categories: &[String],
    year: Option<i32>,
    minutes: i64,
) -> bool {
    if numbered || has_series_id || has_subtitle {
        return true;
    }
    let film = categories.iter().any(|c| {
        let c = c.to_lowercase();
        c.contains("film") || c.contains("movie")
    });
    !(film || (year.is_some() && minutes >= 70))
}

/// A library episode a recording may be; `held` when it has a file.
pub struct Known<'a> {
    pub season: i32,
    pub number: i32,
    pub title: Option<&'a str>,
    pub aired: Option<NaiveDate>,
    pub held: bool,
}

/// The first `MMDDnn` number: what a recording with no known episode is given.
const DATED: i32 = 10_100;

/// `(season, number)` of a recorded episode (rule D15): the guide's when the series has it or is
/// unmatched, else the one titled like the subtitle, else aired that day, else the next free `MMDDnn`.
pub fn episode_number(
    guide: Option<(i32, i32)>,
    unmatched: bool,
    subtitle: Option<&str>,
    aired: NaiveDate,
    known: &[Known],
) -> (i32, i32) {
    let has = |n: (i32, i32)| known.iter().any(|k| (k.season, k.number) == n);
    if let Some(n) = guide.filter(|n| unmatched || has(*n)) {
        return n;
    }
    let only = |found: Vec<&Known>| match found[..] {
        [k] => Some((k.season, k.number)),
        _ => None,
    };
    let title = subtitle.map(normalize).filter(|t| !t.is_empty());
    let titled = title.and_then(|t| {
        only(
            known
                .iter()
                .filter(|k| k.title.is_some_and(|x| normalize(x) == t))
                .collect(),
        )
    });
    let same_day = || {
        only(
            known
                .iter()
                .filter(|k| k.aired == Some(aired) && k.number < DATED)
                .collect(),
        )
    };
    titled.or_else(same_day).unwrap_or_else(|| {
        let season = aired.year();
        let day = aired.month() as i32 * 10_000 + aired.day() as i32 * 100;
        let taken = |n: i32| {
            known
                .iter()
                .any(|k| k.held && (k.season, k.number) == (season, n))
        };
        let number = (1..=99).map(|i| day + i).find(|n| !taken(*n));
        (season, number.unwrap_or(day + 99))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(h: u32, m: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 3, 2, h, m, 0).unwrap()
    }

    fn entry<'a>(starts: DateTime<Utc>, title: &'a str, episode: Option<&'a str>) -> Entry<'a> {
        Entry {
            starts,
            title,
            series_key: "show",
            episode_key: episode,
        }
    }

    #[test]
    fn a_dd_progid_names_the_show_and_maybe_the_episode() {
        assert_eq!(series_key(Some("dd_progid:EP01.0042"), "A Show"), "EP01");
        assert_eq!(series_key(Some("xmltv_ns:1.2."), "A Show!"), "a show");
        assert_eq!(
            episode_key(None, None, Some("dd_progid:EP01.0042"), None).as_deref(),
            Some("dd:0042")
        );
        for generic in ["dd_progid:SH01", "dd_progid:SH01.0000"] {
            assert_eq!(episode_key(None, None, Some(generic), None), None);
        }
        assert_eq!(
            episode_key(Some(1), Some(2), None, Some("x")).as_deref(),
            Some("s1e2")
        );
    }

    #[test]
    fn hourly_news_keeps_its_hour() {
        let guide = [entry(at(8, 0), "News", None), entry(at(9, 0), "News", None)];
        assert_eq!(find(entry(at(9, 0), "News", None), &guide, &[]), Some(1));
        assert_eq!(
            find(entry(at(9, 0), "News", None), &guide, &[at(9, 0)]),
            Some(0)
        );
    }

    #[test]
    fn a_marathon_that_slips_keeps_the_episode() {
        let guide = [
            entry(at(8, 30), "Show", Some("s1e1")),
            entry(at(9, 0), "Show", Some("s1e2")),
        ];
        assert_eq!(
            find(entry(at(8, 30), "Show", Some("s1e2")), &guide, &[]),
            Some(1)
        );
    }

    #[test]
    fn another_show_with_the_same_episode_is_not_it() {
        let row = entry(at(8, 0), "A", Some("s1e1"));
        let other = Entry {
            series_key: "b",
            ..entry(at(9, 0), "B", Some("s1e1"))
        };
        assert_eq!(find(row, &[other], &[]), None);
    }

    #[test]
    fn moved_within_three_hours_and_removed() {
        let guide = [entry(at(11, 0), "Film", None)];
        assert_eq!(find(entry(at(9, 0), "Film", None), &guide, &[]), Some(0));
        assert_eq!(find(entry(at(7, 0), "Film", None), &guide, &[]), None);
        assert_eq!(find(entry(at(11, 0), "Other", None), &guide, &[]), None);
    }

    #[test]
    fn the_guess_prefers_series() {
        let none: [String; 0] = [];
        let film = ["Movie".to_owned()];
        assert!(is_series(false, false, false, &none, None, 120));
        assert!(!is_series(false, false, false, &film, None, 45));
        assert!(!is_series(false, false, false, &none, Some(2001), 70));
        assert!(is_series(true, false, false, &film, Some(2001), 120));
    }

    #[test]
    fn a_recorded_episode_takes_numbers_title_date_or_a_dated_slot() {
        let day = NaiveDate::from_ymd_opt(2026, 3, 2).unwrap();
        let known = |season, number, title, aired, held| Known {
            season,
            number,
            title,
            aired,
            held,
        };
        let lib = [
            known(2, 4, Some("The Harbour"), None, false),
            known(2, 5, Some("Lights"), Some(day), false),
        ];
        assert_eq!(episode_number(Some((7, 3)), true, None, day, &lib), (7, 3));
        assert_ne!(episode_number(Some((7, 3)), false, None, day, &lib), (7, 3));
        assert_eq!(
            episode_number(None, false, Some("the harbour!"), day, &lib),
            (2, 4)
        );
        assert_eq!(
            episode_number(None, false, Some("Unheard"), day, &lib),
            (2, 5)
        );
        let other = NaiveDate::from_ymd_opt(2026, 11, 9).unwrap();
        assert_eq!(
            episode_number(None, false, None, other, &lib),
            (2026, 110_901)
        );
        // A second airing the same day takes the next slot, an empty one is taken again.
        let dated = [known(2026, 110_901, None, Some(other), true)];
        assert_eq!(
            episode_number(None, false, None, other, &dated),
            (2026, 110_902)
        );
        let empty = [known(2026, 110_901, None, Some(other), false)];
        assert_eq!(
            episode_number(None, false, None, other, &empty),
            (2026, 110_901)
        );
    }
}
