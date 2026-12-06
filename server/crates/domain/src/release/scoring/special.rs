//! What a release must name to be one special (an episode of season 0), `release.md` rule 40a.
use super::titles::{release_years, significant_tokens, title_readings};
use crate::js::rx;
use crate::release::parsing::season_episode::{ReleaseCoverage, season_special, within};
use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Words that never tell one special of a series from another.
const GENERIC: [&str; 7] = [
    "christmas",
    "xmas",
    "noel",
    "special",
    "specials",
    "episode",
    "part",
];

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Special {
    /// The episode titles: as the library reads it, then in English.
    pub titles: Vec<String>,
    /// The season the special aired in or after, with its last episode number.
    pub season: Option<i64>,
    pub season_last: Option<i64>,
    pub year: Option<i64>,
    /// Aired December 24 to 26.
    pub christmas: bool,
    /// No other special aired after the same season.
    pub alone: bool,
}

/// A season of the series: its number, first air date and last episode number.
pub struct AiredSeason {
    pub number: i64,
    pub first: Option<NaiveDate>,
    pub last: i64,
}

/// A special of the series: its number, titles and air date.
pub struct AiredSpecial {
    pub number: i64,
    pub titles: Vec<String>,
    pub air: Option<NaiveDate>,
}

fn season_of(air: NaiveDate, seasons: &[AiredSeason]) -> Option<&AiredSeason> {
    seasons
        .iter()
        .filter(|s| s.number > 0 && s.first.is_some_and(|f| f <= air))
        .max_by_key(|s| s.number)
}

impl Special {
    /// Special `number` among `specials`, placed against the regular `seasons`.
    pub fn of(number: i64, specials: &[AiredSpecial], seasons: &[AiredSeason]) -> Option<Self> {
        let me = specials.iter().find(|s| s.number == number)?;
        let season = me.air.and_then(|a| season_of(a, seasons));
        let anchor = |s: &AiredSpecial| s.air.and_then(|a| season_of(a, seasons)).map(|s| s.number);
        Some(Self {
            titles: me.titles.clone(),
            season: season.map(|s| s.number),
            season_last: season.map(|s| s.last),
            year: me.air.map(|a| i64::from(a.year())),
            christmas: me
                .air
                .is_some_and(|a| a.month() == 12 && (24..=26).contains(&a.day())),
            alone: season.is_some()
                && specials
                    .iter()
                    .all(|s| s.number == number || anchor(s) != season.map(|s| s.number)),
        })
    }

    /// The words that name it in a release, beyond the series title; `None` for a generic title.
    fn title_words(title: &str, series: &BTreeSet<String>) -> Option<Vec<String>> {
        let words: Vec<String> = significant_tokens(&title_readings(title)[0])
            .into_iter()
            .filter(|w| !series.contains(w))
            .collect();
        words
            .iter()
            .any(|w| !GENERIC.contains(&w.as_str()))
            .then_some(words)
    }

    /// Whether `release` (its coverage already in aired numbers) is special `number`.
    pub fn names(
        &self,
        number: i64,
        release: &str,
        cov: &ReleaseCoverage,
        series_titles: &[String],
    ) -> bool {
        if cov.seasons.is_some_and(|s| s.from == 0 && s.to == 0)
            && cov.episodes.is_some_and(|e| within(&e, number))
        {
            return true;
        }
        let season = cov
            .seasons
            .map(|s| s.from)
            .or_else(|| season_special(release));
        let other_season = season.is_some_and(|s| s != 0 && Some(s) != self.season);
        let series: BTreeSet<String> = series_titles
            .iter()
            .flat_map(|t| title_readings(t).into_iter().flatten())
            .collect();
        let tokens: BTreeSet<String> = title_readings(release).into_iter().flatten().collect();
        let by_title = self
            .titles
            .iter()
            .filter_map(|t| Self::title_words(t, &series))
            .any(|words| words.iter().all(|w| tokens.contains(w)));
        if by_title {
            return !other_season;
        }
        let placed = match (season, cov.episodes) {
            (Some(s), None) => Some(s) == self.season,
            // An episode past the season's last is the special aired after it.
            (Some(s), Some(e)) => {
                Some(s) == self.season && self.season_last.is_some_and(|l| e.from > l)
            }
            (None, _) => self
                .year
                .is_some_and(|y| release_years(release).contains(&(y as u32))),
        };
        let christmas = rx!(i r"\b(?:Christmas|Xmas|No[eëEË]l)\b").is_match(release);
        let special = christmas || rx!(i r"\bSp[eéEÉ]cials?\b").is_match(release);
        placed && ((christmas && self.christmas) || (special && self.alone))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::release::parsing::season_episode::release_coverage;

    fn d(s: &str) -> Option<NaiveDate> {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()
    }

    fn seasons() -> Vec<AiredSeason> {
        vec![
            AiredSeason {
                number: 1,
                first: d("2020-09-01"),
                last: 8,
            },
            AiredSeason {
                number: 2,
                first: d("2021-09-01"),
                last: 8,
            },
            AiredSeason {
                number: 3,
                first: d("2022-01-15"),
                last: 6,
            },
        ]
    }

    fn specials() -> Vec<AiredSpecial> {
        let sp = |number, titles: &[&str], air| AiredSpecial {
            number,
            titles: titles.iter().map(|t| t.to_string()).collect(),
            air: d(air),
        };
        vec![
            sp(1, &["Les Coulisses", "Behind the Scenes"], "2020-12-20"),
            sp(2, &["Le Grand Bal", "A Winter Ball"], "2020-12-25"),
            sp(3, &["Christmas at Sample Manor"], "2021-12-25"),
            sp(4, &["Sample Manor Live"], "2022-03-01"),
        ]
    }

    fn names(n: i64, release: &str) -> bool {
        let sp = Special::of(n, &specials(), &seasons()).unwrap();
        sp.names(
            n,
            release,
            &release_coverage(release),
            &["Sample Manor".into()],
        )
    }

    #[test]
    fn places_a_special_after_its_season() {
        let sp = Special::of(2, &specials(), &seasons()).unwrap();
        assert_eq!(
            (sp.season, sp.season_last, sp.year),
            (Some(1), Some(8), Some(2020))
        );
        assert!(sp.christmas && !sp.alone);
        let three = Special::of(3, &specials(), &seasons()).unwrap();
        assert!(three.christmas && three.alone);
        assert!(Special::of(4, &specials(), &seasons()).unwrap().alone);
    }

    #[test]
    fn a_title_in_either_language_names_it() {
        assert!(names(2, "Sample.Manor.A.Winter.Ball.1080p.WEB-DL-GRP"));
        assert!(names(2, "Sample Manor Le Grand Bal FRENCH 720p"));
        assert!(!names(2, "Sample.Manor.S02.A.Winter.Ball.720p"));
        assert!(!names(1, "Sample.Manor.A.Winter.Ball.1080p"));
    }

    #[test]
    fn a_season_or_year_with_christmas_names_the_christmas_special() {
        assert!(names(
            2,
            "Sample.Manor.S01.Christmas.Special.720p.HDTV.x264-GRP"
        ));
        assert!(names(2, "Sample Manor S01E09 Christmas Special 720p"));
        assert!(names(
            2,
            "Sample.Manor.2020.Christmas.Special.HDTV.x264-GRP"
        ));
        assert!(!names(2, "Sample.Manor.S02.Christmas.Special.720p"));
        assert!(!names(2, "Sample.Manor.2021.Christmas.Special.720p"));
        assert!(!names(2, "Sample Manor S01E08 Christmas 720p"));
        assert!(!names(1, "Sample.Manor.S01.Christmas.Special.720p"));
        assert!(!names(2, "Sample.Manor.Christmas.Specials.720p"));
    }

    #[test]
    fn a_title_made_of_the_series_and_generic_words_names_nothing_alone() {
        assert!(!names(3, "Sample.Manor.S01.Christmas.Special.720p"));
        assert!(names(3, "Sample.Manor.S02.Christmas.Special.720p"));
    }

    #[test]
    fn the_only_special_of_a_season_is_named_by_season_and_special() {
        assert!(names(4, "Sample.Manor.S03.Special.720p"));
        assert!(!names(4, "Sample.Manor.S03.720p"));
        assert!(!names(4, "Sample.Manor.S02.Special.720p"));
    }

    #[test]
    fn an_aired_season_zero_number_names_it() {
        assert!(names(4, "Sample.Manor.S00E04.720p"));
        assert!(!names(4, "Sample.Manor.S00E03.720p"));
    }

    #[test]
    fn reads_the_season_of_a_season_special_name() {
        assert_eq!(season_special("Show S05 Christmas Special 720p"), Some(5));
        assert_eq!(season_special("Show.Season.4.Special.720p"), Some(4));
        assert_eq!(
            season_special("Show Season 4 Complete (inc. Christmas Special)"),
            None
        );
        assert_eq!(
            release_coverage("Show S05 Christmas Special 720p").seasons,
            None
        );
        assert!(release_coverage("Show S05 1080p").seasons.is_some());
    }
}
