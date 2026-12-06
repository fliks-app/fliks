//! Season and episode of a release title (`season-episode.parser.ts`); patterns are ASCII-only like JS without `u`.
use crate::js::rx;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedSeasonEpisode {
    pub season: Option<i64>,
    pub episode: Option<i64>,
    pub is_full_season: bool,
    pub season_end: Option<i64>,
    pub episode_end: Option<i64>,
    pub is_complete_series: bool,
    /// The anime absolute number of a name stating no season (`Show - 49`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub absolute: Option<i64>,
}

/// Inclusive range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub from: i64,
    pub to: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseCoverage {
    pub seasons: Option<Span>,
    pub episodes: Option<Span>,
    pub complete_series: bool,
}

pub fn within(range: &Span, n: i64) -> bool {
    n >= range.from && n <= range.to
}

fn num(s: &str) -> i64 {
    s.parse().expect("1-3 ASCII digits")
}

fn digit_runs(s: &str) -> Vec<i64> {
    s.split(|c: char| !c.is_ascii_digit())
        .filter(|r| !r.is_empty())
        .map(num)
        .collect()
}

fn up_to(from: i64, to: Option<i64>) -> Option<i64> {
    to.filter(|t| *t > from)
}

fn complete_series(title: &str) -> bool {
    rx!(i r"\b(?:Complete[\s._-]*Series|Int[eEéÉ]grale)\b").is_match(title)
}

pub fn parse_season_episode(title: &str) -> ParsedSeasonEpisode {
    let result = |season, episode, is_full_season, season_end, episode_end| ParsedSeasonEpisode {
        season,
        episode,
        is_full_season,
        season_end,
        episode_end,
        is_complete_series: season.is_none() && complete_series(title),
        absolute: None,
    };
    let pack = |m: Option<regex::Captures>| {
        let m = m?;
        let from = num(&m[1]);
        let to = up_to(from, m.get(2).or(m.get(3)).map(|g| num(g.as_str())))?;
        Some(result(Some(from), None, true, Some(to), None))
    };

    if let Some(m) =
        rx!(i r"\bS(\d{1,2})E(\d{1,3})(?:((?:-?E\d{1,3})+)|-(\d{1,3}))?\b").captures(title)
    {
        let episode = num(&m[2]);
        let last = m
            .get(3)
            .and_then(|g| digit_runs(g.as_str()).pop())
            .or_else(|| m.get(4).map(|g| num(g.as_str())));
        return result(
            Some(num(&m[1])),
            Some(episode),
            false,
            None,
            up_to(episode, last),
        );
    }
    if let Ok(Some(m)) =
        rx!(fancy i r"(?<![a-zA-Z\d])(\d{1,2})x(?!26[45]\b)(\d{1,3})(?:-(\d{1,3}))?\b")
            .captures(title)
    {
        let episode = num(&m[2]);
        let end = m.get(3).map(|g| num(g.as_str()));
        return result(
            Some(num(&m[1])),
            Some(episode),
            false,
            None,
            up_to(episode, end),
        );
    }
    let range = pack(
        rx!(i r"\bS(\d{1,2})(?:-(\d{1,2})|[\s._]*(?:-|to|a|[àÀ])[\s._]*S(\d{1,2}))\b")
            .captures(title),
    )
    .or_else(|| {
        pack(
            rx!(i r"\b(?:Seasons?|Saisons?)[\s._-]?(\d{1,2})(?:-(\d{1,2})|[\s._]+(?:to|a|[àÀ])[\s._]+S?(\d{1,2}))\b")
                .captures(title),
        )
    });
    if let Some(range) = range {
        return range;
    }
    if let Some(m) = rx!(i r"\bS(\d{1,2})((?:[\s._+&,-]+S\d{1,2})+)\b").captures(title) {
        let nums: Vec<i64> = std::iter::once(num(&m[1]))
            .chain(digit_runs(&m[2]))
            .collect();
        if nums.windows(2).all(|w| w[1] == w[0] + 1) {
            return result(Some(nums[0]), None, true, nums.last().copied(), None);
        }
    }
    if let Ok(Some(m)) = rx!(fancy i
        r"\b(?:(?:S|Seasons?[\s._]?|Saisons?[\s._]?)(\d{1,2})|(\d{1,2})(?:st|nd|rd|th)[\s._-]*Season)(?:[\s._]+-[\s._]+|[\s._]*#)(\d{1,3})(?![.,]\d)(?:-(\d{1,3}))?\b")
    .captures(title)
    {
        let season = num(m.get(1).or(m.get(2)).expect("one season group").as_str());
        let episode = num(&m[3]);
        let end = m.get(4).map(|g| num(g.as_str()));
        return result(Some(season), Some(episode), false, None, up_to(episode, end));
    }
    if let Ok(Some(m)) = rx!(fancy i r"\bS(\d{1,2})(?!E\d)\b").captures(title) {
        return result(Some(num(&m[1])), None, true, None, None);
    }
    if let Some(m) = rx!(i r"\b(?:(?:Seasons?|Saisons?)[\s._-]?(\d{1,2})|(\d{1,2})(?:st|nd|rd|th)[\s._-]*Season)\b").captures(title) {
        let n = m.get(1).or(m.get(2)).expect("one season group");
        return result(Some(num(n.as_str())), None, true, None, None);
    }
    ParsedSeasonEpisode {
        absolute: absolute_number(title),
        ..result(None, None, false, None, None)
    }
}

/// `[Grp] Show - 49 (1080p)`: a dash then a number, not a year, a decimal or a batch range.
pub fn absolute_number(title: &str) -> Option<i64> {
    absolute_marker(title).map(|(_, n)| n)
}

/// The byte offset of the dash of an absolute number, and the number; only after a leading
/// `[Group]` tag, the mark of an anime release.
pub fn absolute_marker(title: &str) -> Option<(usize, i64)> {
    if !rx!(r"^\s*\[[^\]]+\]").is_match(title) {
        return None;
    }
    let m = rx!(fancy r"(?<![a-zA-Z0-9])-[\s_]+(\d{1,4})(?:v\d{1,2})?(?![a-zA-Z0-9.,])(?![\s_]*[~-][\s_]*\d)")
        .captures(title)
        .ok()??;
    let n = num(&m[1]);
    (n >= 1 && !(1900..2100).contains(&n)).then(|| (m.get(0).expect("whole match").start(), n))
}

/// The season of a `S05 Christmas Special` name: one special, not the season's pack.
pub fn season_special(title: &str) -> Option<i64> {
    rx!(i r"\b(?:S|Seasons?[\s._-]?|Saisons?[\s._-]?)(\d{1,2})[\s._-]+(?:(?:Christmas|Xmas|No[eëEË]l)[\s._-]+)?Sp[eéEÉ]cials?\b")
        .captures(title)
        .map(|m| num(&m[1]))
}

/// A release title's numbers: a `S05 Christmas Special` names one special, not season 5.
pub fn parse_release_season_episode(title: &str) -> ParsedSeasonEpisode {
    let p = parse_season_episode(title);
    if p.episode.is_none() && season_special(title).is_some() {
        return ParsedSeasonEpisode {
            season: None,
            is_full_season: false,
            season_end: None,
            ..p
        };
    }
    p
}

pub fn coverage_of(p: &ParsedSeasonEpisode) -> ReleaseCoverage {
    ReleaseCoverage {
        seasons: p.season.map(|s| Span {
            from: s,
            to: p.season_end.unwrap_or(s),
        }),
        episodes: p.episode.map(|e| Span {
            from: e,
            to: p.episode_end.unwrap_or(e),
        }),
        complete_series: p.is_complete_series,
    }
}

pub fn release_coverage(title: &str) -> ReleaseCoverage {
    coverage_of(&parse_release_season_episode(title))
}
