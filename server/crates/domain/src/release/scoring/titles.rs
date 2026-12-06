//! Title expectations against release titles (`release-rejection.helper.ts`).
use crate::js::{rx, trim};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use unicode_normalization::UnicodeNormalization;

const STOPWORDS: [&str; 27] = [
    "a", "au", "aux", "de", "des", "du", "la", "le", "les", "l", "un", "une", "et", "ou", "en",
    "d", "s", "the", "an", "of", "and", "or", "in", "on", "at", "to", "for",
];

/// NFD, combining marks U+0300-U+036F dropped, lower-cased.
fn fold_case(s: &str) -> String {
    s.nfd()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .collect::<String>()
        .to_lowercase()
}

fn tokenize(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_ascii_lowercase() && !c.is_ascii_digit())
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Apostrophe removed, then apostrophe as a separator: `X's` and `d'eau` both match.
pub(super) fn title_readings(title: &str) -> [Vec<String>; 2] {
    let folded = fold_case(title);
    let glued: String = folded.chars().filter(|c| !"'‘’ʼ".contains(*c)).collect();
    [tokenize(&glued), tokenize(&folded)]
}

pub(super) fn significant_tokens(tokens: &[String]) -> Vec<String> {
    let kept: Vec<String> = tokens
        .iter()
        .filter(|t| t.len() > 1 && !STOPWORDS.contains(&t.as_str()))
        .cloned()
        .collect();
    if kept.is_empty() {
        tokens.to_vec()
    } else {
        kept
    }
}

/// NFKC, lower-cased, letters and digits only.
fn fold_title(s: &str) -> String {
    let lower = s.nfkc().collect::<String>().to_lowercase();
    rx!(r"[^\p{L}\p{N}]").replace_all(&lower, "").into_owned()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TitleExpectationIndex {
    pub readings: Vec<Vec<String>>,
    pub numbers: BTreeSet<String>,
    pub vacuous: bool,
    pub folded: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WhenUnreadable {
    Match,
    NoMatch,
}

pub fn index_title_expectations(expected: &[String]) -> TitleExpectationIndex {
    let candidates: Vec<&String> = expected.iter().filter(|s| !trim(s).is_empty()).collect();
    if candidates.is_empty() {
        return TitleExpectationIndex {
            readings: vec![],
            numbers: BTreeSet::new(),
            vacuous: true,
            folded: vec![],
        };
    }
    let (mut readings, mut numbers) = (vec![], BTreeSet::new());
    for cand in &candidates {
        for reading in title_readings(cand) {
            numbers.extend(
                reading
                    .iter()
                    .filter(|t| t.bytes().all(|b| b.is_ascii_digit()))
                    .cloned(),
            );
            let tokens = significant_tokens(&reading);
            // Letters outside ASCII split as separators: a CJK title with a year would read as a bare year.
            let lost_letters = tokens.iter().all(|t| t.bytes().all(|b| b.is_ascii_digit()))
                && cand.chars().any(char::is_alphabetic);
            if !tokens.is_empty() && !lost_letters {
                readings.push(tokens);
            }
        }
    }
    TitleExpectationIndex {
        readings,
        numbers,
        vacuous: false,
        folded: candidates
            .iter()
            .map(|c| fold_title(c))
            .filter(|f| !f.is_empty())
            .collect(),
    }
}

/// Whether the folded form of any expected title occurs in the release title (fallback for unreadable titles).
pub(super) fn folded_contains(index: &TitleExpectationIndex, release_title: &str) -> bool {
    let folded = fold_title(release_title);
    index.folded.iter().any(|f| folded.contains(f.as_str()))
}

pub fn release_title_tokens(title: &str) -> BTreeSet<String> {
    title_readings(title).into_iter().flatten().collect()
}

pub fn matches_indexed_expectation(
    tokens: &BTreeSet<String>,
    index: &TitleExpectationIndex,
    when_unreadable: WhenUnreadable,
) -> bool {
    index.vacuous
        || index
            .readings
            .iter()
            .any(|r| r.iter().all(|t| tokens.contains(t)))
        || (index.readings.is_empty() && when_unreadable == WhenUnreadable::Match)
}

/// Significant tokens of both readings of a release name, leading bracket and site tags cut.
pub fn release_lead_tokens(title: &str) -> [Vec<String>; 2] {
    let rest = rx!(r"(?i)^(?:\s*(?:\[[^\]]*\]|\([^)]*\)|\{[^}]*\}|【[^】]*】|(?:www\.)?[a-z0-9-]+\.(?:com|net|org|cc|to|io|me|tv|ws|xyz|info|co)\b)[\s._:-]*)*")
        .replace(title, "");
    title_readings(&rest).map(|r| significant_tokens(&r))
}

/// Whether the release name starts with an expected title, so `Lost on Nova` is not `Nova`.
pub fn leads_with_expectation(lead: &[Vec<String>; 2], index: &TitleExpectationIndex) -> bool {
    index.vacuous
        || index.readings.is_empty()
        || lead
            .iter()
            .any(|l| index.readings.iter().any(|r| l.starts_with(r)))
}

/// Index of the release token after the expected tokens, found in order with gaps allowed.
fn token_after_expectation(release: &[String], expected: &[String]) -> Option<usize> {
    let mut at = 0;
    for token in expected {
        at += release.get(at..)?.iter().position(|t| t == token)? + 1;
    }
    Some(at)
}

fn is_sequel_number(t: &str) -> bool {
    let b = t.as_bytes();
    matches!(t, "ii" | "iii" | "iv" | "vi" | "vii" | "viii" | "ix")
        || (b.len() == 1 && (b'2'..=b'9').contains(&b[0]))
        || (b.len() == 2 && (b'1'..=b'9').contains(&b[0]) && b[1].is_ascii_digit())
}

/// The sequel number a release appends to the expected title (`Nova Skyline 2`), if every reading agrees.
pub fn appended_sequel_number(
    release_title: &str,
    index: &TitleExpectationIndex,
) -> Option<String> {
    if index.vacuous || index.readings.is_empty() {
        return None;
    }
    let mut found: Option<String> = None;
    for release in title_readings(release_title) {
        for expected in &index.readings {
            let Some(at) = token_after_expectation(&release, expected) else {
                continue;
            };
            match release.get(at) {
                Some(next)
                    if is_sequel_number(next)
                        && !expected.contains(next)
                        && !index.numbers.contains(next) =>
                {
                    found.get_or_insert_with(|| next.clone());
                }
                _ => return None,
            }
        }
    }
    found
}

pub fn collection_pack_word(release_title: &str, index: &TitleExpectationIndex) -> Option<String> {
    const WORDS: [&str; 11] = [
        "collection",
        "collections",
        "duology",
        "trilogy",
        "quadrilogy",
        "tetralogy",
        "pentalogy",
        "hexalogy",
        "anthology",
        "saga",
        "filmography",
    ];
    title_readings(release_title)
        .into_iter()
        .flatten()
        .find(|t| WORDS.contains(&t.as_str()) && !index.readings.iter().flatten().any(|e| e == t))
}

/// Years 1900-2099 on an ASCII word boundary; `1080p` and `x264` never read as one.
pub fn release_years(title: &str) -> Vec<u32> {
    rx!(r"\b(?:19|20)\d{2}\b")
        .find_iter(title)
        .map(|m| m.as_str().parse().expect("4 digits"))
        .collect()
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchMedia {
    #[serde(default)]
    pub original_title: Option<String>,
    #[serde(default)]
    pub english_title: Option<String>,
    pub title: String,
    #[serde(default)]
    pub alternative_titles: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchTitles {
    pub search_title: String,
    pub expected_titles: Vec<String>,
}

pub fn resolve_search_titles(media: &SearchMedia, custom_query: Option<&str>) -> SearchTitles {
    let custom = custom_query.map(trim).filter(|c| !c.is_empty());
    if let Some(c) = custom {
        return SearchTitles {
            search_title: c.to_owned(),
            expected_titles: vec![c.to_owned()],
        };
    }
    let mut expected_titles: Vec<String> = media
        .original_title
        .iter()
        .chain([&media.title])
        .chain(media.alternative_titles.iter().flatten())
        .filter(|t| !t.is_empty())
        .cloned()
        .collect();
    if let Some(e) = media.english_title.as_ref().filter(|e| !e.is_empty())
        && !expected_titles.contains(e)
    {
        expected_titles.push(e.clone());
    }
    let readable = |t: &String| {
        !index_title_expectations(std::slice::from_ref(t))
            .readings
            .is_empty()
    };
    let english = media.english_title.as_ref().filter(|t| readable(t));
    let original_unreadable = media
        .original_title
        .as_ref()
        .is_some_and(|t| !t.is_empty() && !readable(t));
    let search_title = english
        .filter(|_| original_unreadable)
        .cloned()
        .or_else(|| expected_titles.iter().find(|t| readable(t)).cloned())
        .unwrap_or_else(|| {
            media
                .original_title
                .clone()
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| media.title.clone())
        });
    SearchTitles {
        search_title,
        expected_titles,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leads(release: &str, expected: &[&str]) -> bool {
        let expected: Vec<String> = expected.iter().map(|s| (*s).to_owned()).collect();
        leads_with_expectation(
            &release_lead_tokens(release),
            &index_title_expectations(&expected),
        )
    }

    #[test]
    fn a_title_inside_a_longer_one_does_not_lead() {
        assert!(!leads("Lost on Nova (2009) [BluRay] [1080p]", &["Nova"]));
        assert!(leads("Nova (2009) 1080p BrRip x264", &["Nova"]));
        assert!(leads("The.Nova.2009.1080p", &["Nova"]));
        assert!(leads("[Group] Nova - 01 [1080p]", &["Nova"]));
        assert!(leads("www.site.cc - Nova 2009 1080p", &["Nova"]));
        assert!(leads("Nova - Autre titre 2009", &["Nova"]));
    }

    #[test]
    fn a_title_of_non_ascii_letters_and_a_year_is_no_reading() {
        let index =
            index_title_expectations(&["2009新星".into(), "Звезда 2112".into(), "1917".into()]);
        assert_eq!(index.readings, vec![vec!["1917".to_owned()]; 2]);
        let tokens = release_title_tokens("Other Film (2009) 1080p");
        assert!(!matches_indexed_expectation(
            &tokens,
            &index,
            WhenUnreadable::Match
        ));
    }

    fn media(original: Option<&str>, english: Option<&str>) -> SearchMedia {
        SearchMedia {
            original_title: original.map(str::to_owned),
            english_title: english.map(str::to_owned),
            title: "Titre local".into(),
            alternative_titles: Some(vec!["Alt".into()]),
        }
    }

    #[test]
    fn a_non_latin_original_is_searched_under_the_english_title() {
        let r = resolve_search_titles(&media(Some("新星"), Some("Sample Nova")), None);
        assert_eq!(r.search_title, "Sample Nova");
        assert_eq!(r.expected_titles.last().unwrap(), "Sample Nova");
    }

    #[test]
    fn a_latin_original_keeps_its_search_title() {
        let r = resolve_search_titles(&media(Some("Nova"), Some("Sample Nova")), None);
        assert_eq!(r.search_title, "Nova");
    }

    #[test]
    fn without_an_english_title_the_first_readable_title_leads() {
        let r = resolve_search_titles(&media(Some("新星"), None), None);
        assert_eq!(r.search_title, "Titre local");
    }

    #[test]
    fn an_english_title_already_expected_is_not_repeated() {
        let r = resolve_search_titles(&media(Some("新星"), Some("Alt")), None);
        assert_eq!(r.expected_titles, ["新星", "Titre local", "Alt"]);
    }
}
