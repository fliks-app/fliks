//! The prefix tsquery of the media search (`applyFullTextSearch`, rule 24).
use crate::js;
use regex::Regex;
use std::sync::LazyLock;

static NON_ALNUM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\p{L}\p{N}]").expect("static"));

/// `word:* & word:*`, or `""` when no word survives (the caller then uses `plainto_tsquery`).
pub fn prefix_tsquery(q: &str) -> String {
    js::trim(q)
        .split(js::is_ws)
        .map(|w| NON_ALNUM.replace_all(w, ""))
        .filter(|w| !w.is_empty())
        .map(|w| format!("{w}:*"))
        .collect::<Vec<_>>()
        .join(" & ")
}

/// Tags and keyboards disagree on which one they type, so a search matches any of them for any other.
pub const APOSTROPHES: [char; 4] = ['\'', '’', '‘', 'ʼ'];

/// Scripts written without spaces between words.
static UNSPACED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[\p{Han}\p{Hiragana}\p{Katakana}\p{Thai}\p{Lao}\p{Khmer}\p{Myanmar}]")
        .expect("static")
});

/// Postgres regexes (for `~*`) of a title being `q`, and of one holding `q` at a word start.
pub fn title_patterns(q: &str) -> (String, String) {
    let class = format!("[{}]", String::from_iter(APOSTROPHES));
    let body = regex::escape(q)
        .replace(APOSTROPHES, "'")
        .replace('\'', &class);
    let start = if UNSPACED.is_match(q) {
        ""
    } else {
        "(^|[^[:alnum:]])"
    };
    (
        format!("^[[:space:]]*{body}[[:space:]]*$"),
        format!("{start}{body}"),
    )
}

/// The `ILIKE` pattern of a text contained anywhere: `%`, `_` and `\` literal, an apostrophe any apostrophe.
pub fn contains_pattern(q: &str) -> String {
    // Apostrophes alone would be bare wildcards: the empty pattern matches no text.
    if !q.is_empty()
        && q.chars()
            .all(|c| APOSTROPHES.contains(&c) || c.is_whitespace())
    {
        return String::new();
    }
    let mut p = String::from("%");
    for c in q.chars() {
        match c {
            c if APOSTROPHES.contains(&c) => p.push('_'),
            '%' | '_' | '\\' => {
                p.push('\\');
                p.push(c);
            }
            _ => p.push(c),
        }
    }
    p.push('%');
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_contains_pattern_escapes_wildcards_and_folds_apostrophes() {
        assert_eq!(contains_pattern(r"a%b_c\d"), r"%a\%b\_c\\d%");
        assert_eq!(contains_pattern("J'ai"), "%J_ai%");
        assert_eq!(contains_pattern("J’ai"), "%J_ai%");
        assert_eq!(contains_pattern("'"), "");
        assert_eq!(contains_pattern(""), "%%");
    }

    #[test]
    fn title_patterns_escape_and_need_a_word_start_only_in_spaced_scripts() {
        assert_eq!(title_patterns("c++ (1)").1, r"(^|[^[:alnum:]])c\+\+ \(1\)");
        assert_eq!(title_patterns("J’ai").1, "(^|[^[:alnum:]])J['’‘ʼ]ai");
        assert_eq!(title_patterns("千尋").1, "千尋");
    }

    #[test]
    fn words_get_a_prefix_star() {
        assert_eq!(prefix_tsquery("  star   wars "), "star:* & wars:*");
        assert_eq!(prefix_tsquery("l'impossible"), "limpossible:*");
        assert_eq!(prefix_tsquery("!!!"), "");
    }
}
