//! Content ratings (`metadata.md`, `libraries.md` rule 34): a country's certification as the minimum age in years.

/// A certification as a provider or an NFO gives it; `country` is an ISO 3166 alpha-2 code, empty when unknown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Certification {
    pub country: String,
    pub value: String,
}

/// The entry of `certs` for `region`, else the US one, else the first with a value.
pub fn pick<'a>(certs: &'a [Certification], region: &str) -> Option<&'a Certification> {
    let has = |c: &&Certification| !c.value.trim().is_empty();
    let by = |code: &str| {
        certs
            .iter()
            .filter(has)
            .find(|c| c.country.eq_ignore_ascii_case(code))
    };
    by(region)
        .or_else(|| by("US"))
        .or_else(|| certs.iter().find(has))
}

/// The certifications of a record's `certifications` array; entries that are not `{country, value}` strings are skipped.
pub fn parse(v: &serde_json::Value) -> Vec<Certification> {
    let text =
        |e: &serde_json::Value, k: &str| e.get(k).and_then(|t| t.as_str()).map(str::to_owned);
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| {
            Some(Certification {
                country: text(e, "country").unwrap_or_default(),
                value: text(e, "value")?,
            })
        })
        .collect()
}

/// The stored rating of a record: the picked label (at most 16 characters) and its minimum age.
pub fn resolve(v: &serde_json::Value, region: &str) -> Option<(String, Option<i16>)> {
    let certs = parse(v);
    let c = pick(&certs, region)?;
    let value: String = c.value.trim().chars().take(MAX_LEN).collect();
    let age = age(&c.country, &value);
    Some((value, age))
}

/// Longest stored label.
pub const MAX_LEN: usize = 16;

/// `max_age` at or above this is "no age limit" (an explicit override, unlike `NULL` = inherit).
pub const NO_LIMIT: i16 = 99;

/// Whether `kind`/`age` passes an age limit: only movies and series are rated, an unrated one passes when
/// `unrated`; `max_age` `None` or `NO_LIMIT` limits nothing.
pub fn admits(max_age: Option<i16>, unrated: bool, kind: &str, age: Option<i16>) -> bool {
    match max_age {
        Some(max) if max < NO_LIMIT && matches!(kind, "movie" | "series") => {
            age.map_or(unrated, |a| a <= max)
        }
        _ => true,
    }
}

/// The minimum age of `value` under `country`'s scheme; `None` for an unrated or unknown label.
pub fn age(country: &str, value: &str) -> Option<i16> {
    let up = value.trim().to_uppercase();
    let up = up.strip_prefix("RATED ").unwrap_or(&up).trim();
    let country = country.to_uppercase();
    match (country.as_str(), up) {
        ("US", "PG") => return Some(10),
        (_, "PG") => return Some(8),
        ("CA", "R") => return Some(18),
        ("AU", "M") => return Some(15),
        ("CA" | "IN", "A") | ("IN", "S") => return Some(18),
        ("IN", "UA") => return Some(12),
        ("ES", "A" | "AI") => return Some(0),
        _ => {}
    }
    let known = match up {
        "G" | "U" | "TP" | "TOUS PUBLICS" | "ALL" | "ALL AGES" | "AL" | "APTA" | "L" | "T"
        | "TV-Y" | "TV-G" | "E" | "0" => 0,
        "TV-Y7" | "TV-Y7-FV" => 7,
        "TV-PG" => 10,
        "PG-13" => 13,
        "TV-14" => 14,
        "R" => 17,
        "NC-17" | "X" | "TV-MA" | "R18" => 18,
        "NR" | "UR" | "UNRATED" | "NOT RATED" | "NOT RATED." | "WITHOUT RATING" | "" => {
            return None;
        }
        _ => return digits(up),
    };
    Some(known)
}

/// The one run of at most two digits of a label such as `12A`, `-16`, `FSK 12`, `MA15+`, `VM14`.
fn digits(s: &str) -> Option<i16> {
    let mut runs = s
        .split(|c: char| !c.is_ascii_digit())
        .filter(|r| !r.is_empty());
    let run = runs.next().filter(|r| r.len() <= 2)?;
    runs.next().is_none().then(|| run.parse().ok()).flatten()
}

/// An NFO `<mpaa>` text (`Rated PG-13`, `DE:FSK 12`, `16`) as a certification.
pub fn from_mpaa(raw: &str) -> Option<Certification> {
    let raw = raw.trim();
    let (country, value) = match raw.split_once(':') {
        Some((c, v)) if c.len() == 2 && c.bytes().all(|b| b.is_ascii_alphabetic()) => {
            (c.to_uppercase(), v)
        }
        _ => (String::new(), raw),
    };
    let value = value.trim();
    // "Rated X" is the MPAA scheme.
    let (country, value) = match value.strip_prefix("Rated ") {
        Some(v) if country.is_empty() => ("US".to_owned(), v.trim()),
        Some(v) => (country, v.trim()),
        None => (country, value),
    };
    (!value.is_empty()).then(|| Certification {
        country,
        value: value.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(country: &str, value: &str) -> Certification {
        Certification {
            country: country.into(),
            value: value.into(),
        }
    }

    #[test]
    fn ages_by_scheme() {
        for (country, v, want) in [
            ("US", "PG-13", Some(13)),
            ("US", "PG", Some(10)),
            ("GB", "PG", Some(8)),
            ("US", "R", Some(17)),
            ("CA", "R", Some(18)),
            ("US", "NC-17", Some(18)),
            ("US", "TV-MA", Some(18)),
            ("US", "TV-Y7", Some(7)),
            ("FR", "12", Some(12)),
            ("FR", "-16", Some(16)),
            ("FR", "Tous publics", Some(0)),
            ("DE", "FSK 12", Some(12)),
            ("GB", "12A", Some(12)),
            ("AU", "MA15+", Some(15)),
            ("AU", "M", Some(15)),
            ("CA", "A", Some(18)),
            ("IN", "A", Some(18)),
            ("IN", "S", Some(18)),
            ("IN", "UA", Some(12)),
            ("ES", "A", Some(0)),
            ("ES", "Ai", Some(0)),
            ("US", "A", None),
            ("US", "NR", None),
            ("US", "Rated R", Some(17)),
            ("XX", "", None),
            ("XX", "mystery", None),
            ("XX", "12 16", None),
        ] {
            assert_eq!(age(country, v), want, "{country} {v}");
        }
    }

    #[test]
    fn admits_by_kind_age_and_unrated() {
        assert!(admits(None, false, "movie", None));
        assert!(admits(Some(NO_LIMIT), false, "series", None));
        assert!(admits(Some(12), false, "movie", Some(12)));
        assert!(!admits(Some(12), true, "movie", Some(16)));
        assert!(!admits(Some(12), false, "series", None) && admits(Some(12), true, "series", None));
        assert!(admits(Some(0), false, "album", None));
    }

    #[test]
    fn picks_region_then_us_then_any() {
        let certs = [c("DE", "12"), c("US", "PG-13"), c("FR", "")];
        assert_eq!(pick(&certs, "de").unwrap().value, "12");
        assert_eq!(pick(&certs, "FR").unwrap().value, "PG-13");
        assert_eq!(pick(&certs[..1], "FR").unwrap().value, "12");
        assert!(pick(&[], "US").is_none());
    }

    #[test]
    fn resolves_a_record_value() {
        let v = serde_json::json!([{"country": "FR", "value": " 12 "}, {"country": "US", "value": "PG-13"}, 5]);
        assert_eq!(resolve(&v, "US"), Some(("PG-13".into(), Some(13))));
        assert_eq!(resolve(&v, "fr"), Some(("12".into(), Some(12))));
        assert_eq!(resolve(&serde_json::json!([]), "US"), None);
    }

    #[test]
    fn mpaa_text() {
        assert_eq!(from_mpaa("Rated PG-13"), Some(c("US", "PG-13")));
        assert_eq!(from_mpaa("DE:FSK 12"), Some(c("DE", "FSK 12")));
        assert_eq!(from_mpaa("16"), Some(c("", "16")));
        assert_eq!(from_mpaa("  "), None);
    }
}
