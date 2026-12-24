//! Show identity, guide matching and the movie or series guess of recordings (`livetv-recordings.md`).
use crate::music::matcher::normalize;
use chrono::{DateTime, Duration, Utc};

const DD: &str = "dd_progid:";

/// How far a programme may slide and still be the one asked for.
const SLIDE: Duration = Duration::hours(3);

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
}
