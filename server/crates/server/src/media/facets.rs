//! The advanced library filters' vocabulary and `GET /api/media/facets` (`media-query.md` rules 7, 19, 38a).
use crate::{http::kinds::Kinds, libraries::Visibility};
use fliks_domain::{language::parse_language_code, release::parsing::quality::APP_QUALITIES};
use serde::Serialize;
use sqlx::{PgPool, Postgres, QueryBuilder};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// `<MDT>`: the details row of a movie or a series, the only kinds with one.
pub const DETAILS: &str = r#"(SELECT "mediaId", "originalLanguage", "productionCountries", "productionCompanies", keywords FROM movie_details
  UNION ALL SELECT "mediaId", "originalLanguage", "productionCountries", "productionCompanies", keywords FROM series_details)"#;

/// The first video stream of `f`, the one the HDR predicates read.
const VIDEO: &str = r#"f."streamInfo"->'video'->0"#;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HdrFormat {
    Hdr10,
    Hdr10Plus,
    Hlg,
    DolbyVision,
}

impl HdrFormat {
    pub const ALL: [Self; 4] = [Self::Hdr10, Self::Hdr10Plus, Self::Hlg, Self::DolbyVision];
    pub const TOKENS: [&str; 4] = ["hdr10", "hdr10plus", "hlg", "dv"];

    pub fn token(self) -> &'static str {
        Self::TOKENS[self as usize]
    }

    pub fn parse(t: &str) -> Option<Self> {
        Self::TOKENS
            .iter()
            .position(|x| *x == t)
            .map(|i| Self::ALL[i])
    }

    /// Holds for a `media_files f` row whose first video stream is in this format.
    pub fn predicate(self) -> String {
        match self {
            Self::Hdr10 => format!("{VIDEO}->>'hdrFormat' = 'HDR10'"),
            Self::Hdr10Plus => format!("{VIDEO}->>'hdr10Plus' = 'true'"),
            Self::Hlg => format!("{VIDEO}->>'hdrFormat' = 'HLG'"),
            Self::DolbyVision => format!("{VIDEO}->>'dvProfile' IS NOT NULL"),
        }
    }
}

/// The non-zero resolutions of the quality table, ascending.
pub fn resolutions() -> Vec<u32> {
    let set: BTreeSet<u32> = APP_QUALITIES
        .iter()
        .map(|q| q.resolution)
        .filter(|r| *r > 0)
        .collect();
    set.into_iter().collect()
}

/// The quality names of those resolutions, as `media_files.quality` stores them.
pub fn qualities_of(resolutions: &[u32]) -> Vec<String> {
    APP_QUALITIES
        .iter()
        .filter(|q| resolutions.contains(&q.resolution))
        .map(|q| q.name.to_owned())
        .collect()
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Facet<T> {
    pub value: T,
    pub count: i64,
}

#[derive(Debug, Serialize)]
pub struct Range {
    pub min: i32,
    pub max: i32,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Facets {
    pub countries: Vec<Facet<String>>,
    pub original_languages: Vec<Facet<String>>,
    pub studios: Vec<Facet<String>>,
    pub keywords: Vec<Facet<String>>,
    pub age_ratings: Vec<Facet<i32>>,
    pub resolutions: Vec<Facet<u32>>,
    pub hdr_formats: Vec<Facet<&'static str>>,
    pub audio_languages: Vec<Facet<String>>,
    pub subtitle_languages: Vec<Facet<String>>,
    pub year: Option<Range>,
    pub runtime: Option<Range>,
}

/// Studios and keywords run into the thousands; the panel offers the most frequent.
const LONG_TAIL: usize = 500;

/// Rule 38a over the media `vis` shows of the caller's kinds.
pub async fn facets(db: &PgPool, vis: &Visibility, kinds: &Kinds) -> Result<Facets, sqlx::Error> {
    let q = Scoped { db, vis, kinds };
    let array = |col: &str| {
        format!(
            "SELECT v, COUNT(DISTINCT s.id) FROM scope s JOIN {DETAILS} d ON d.\"mediaId\" = s.id
             CROSS JOIN LATERAL jsonb_array_elements_text(CASE WHEN jsonb_typeof(d.\"{col}\") = 'array' THEN d.\"{col}\" END) v
             GROUP BY v"
        )
    };
    let hdr = HdrFormat::ALL
        .iter()
        .map(|h| format!("COUNT(DISTINCT s.id) FILTER (WHERE {})", h.predicate()))
        .collect::<Vec<_>>()
        .join(", ");
    // Sequential: a panel open must not hold a third of the pool.
    let countries = q.counts(array("productionCountries")).await?;
    let studios = q.counts(array("productionCompanies")).await?;
    let keywords = q.counts(array("keywords")).await?;
    let languages = q
        .counts(format!(
            "SELECT d.\"originalLanguage\", COUNT(*) FROM scope s JOIN {DETAILS} d ON d.\"mediaId\" = s.id
             WHERE d.\"originalLanguage\" IS NOT NULL GROUP BY 1"
        ))
        .await?;
    let ages = q
        .rows::<(i32, i64)>(
            "SELECT \"ageRating\"::int, COUNT(*) FROM scope WHERE \"ageRating\" IS NOT NULL GROUP BY 1",
        )
        .await?;
    let qualities = q
        .rows::<(i32, String)>(
            "SELECT DISTINCT s.id, f.quality FROM scope s JOIN media_files f ON f.\"mediaId\" = s.id",
        )
        .await?;
    let hdr = q
        .rows::<(i64, i64, i64, i64)>(format!(
            "SELECT {hdr} FROM scope s JOIN media_files f ON f.\"mediaId\" = s.id"
        ))
        .await?;
    let audio = q
        .rows::<(i32, String)>(
            "SELECT DISTINCT s.id, a->>'language' FROM scope s JOIN media_files f ON f.\"mediaId\" = s.id
             CROSS JOIN LATERAL jsonb_array_elements(f.\"streamInfo\"->'audio') a WHERE a->>'language' IS NOT NULL",
        )
        .await?;
    let subtitles = q
        .counts(
            "SELECT s.language, COUNT(DISTINCT s.\"mediaId\") FROM scope m JOIN subtitle_files s ON s.\"mediaId\" = m.id
             WHERE s.status NOT IN ('missing', 'failed') GROUP BY 1",
        )
        .await?;
    let ranges = q
        .rows::<(Option<i32>, Option<i32>, Option<i32>, Option<i32>)>(
            "SELECT MIN(year), MAX(year), MIN(runtime), MAX(runtime) FROM scope",
        )
        .await?;
    let by_quality: HashMap<&str, u32> = APP_QUALITIES
        .iter()
        .map(|q| (q.name, q.resolution))
        .collect();
    let resolutions = fold(qualities.into_iter().filter_map(|(id, q)| {
        by_quality
            .get(q.as_str())
            .filter(|r| **r > 0)
            .map(|r| (id, *r))
    }));
    let audio = fold(
        audio
            .into_iter()
            .filter_map(|(id, l)| parse_language_code(&l).map(|c| (id, c))),
    );
    let hdr = hdr.first().map_or(vec![], |&(a, b, c, d)| {
        let counts = HdrFormat::ALL.iter().zip([a, b, c, d]);
        sorted(counts.filter(|(_, n)| *n > 0).map(|(h, n)| Facet {
            value: h.token(),
            count: n,
        }))
    });
    let range = |min: Option<i32>, max: Option<i32>| {
        Some(Range {
            min: min?,
            max: max?,
        })
    };
    let (year, runtime) = ranges
        .first()
        .map_or((None, None), |&(a, b, c, d)| (range(a, b), range(c, d)));
    Ok(Facets {
        countries: canonical(countries, country_code),
        original_languages: canonical(languages, parse_language_code),
        studios: truncated(studios),
        keywords: truncated(keywords),
        age_ratings: sorted(
            ages.into_iter()
                .map(|(value, count)| Facet { value, count }),
        ),
        resolutions,
        hdr_formats: hdr,
        audio_languages: audio,
        subtitle_languages: canonical(subtitles, parse_language_code),
        year,
        runtime,
    })
}

/// An ISO 3166-1 alpha-2 code, upper-cased.
pub fn country_code(t: &str) -> Option<String> {
    (t.len() == 2 && t.bytes().all(|b| b.is_ascii_alphabetic())).then(|| t.to_ascii_uppercase())
}

/// The stored values a filter matches as they are: a legacy name or a non-canonical tag waits for its refresh.
fn canonical(v: Vec<Facet<String>>, parse: fn(&str) -> Option<String>) -> Vec<Facet<String>> {
    v.into_iter()
        .filter(|f| parse(&f.value).as_deref() == Some(f.value.as_str()))
        .collect()
}

struct Scoped<'a> {
    db: &'a PgPool,
    vis: &'a Visibility,
    kinds: &'a Kinds,
}

impl Scoped<'_> {
    /// `sql` runs after a `scope` CTE holding the visible media of the caller's kinds.
    async fn rows<T>(&self, sql: impl AsRef<str>) -> Result<Vec<T>, sqlx::Error>
    where
        T: for<'r> sqlx::FromRow<'r, sqlx::postgres::PgRow> + Send + Unpin,
    {
        let mut qb = QueryBuilder::<Postgres>::new(
            "WITH scope AS (SELECT m.id, m.year, m.runtime, m.\"ageRating\" FROM media m WHERE ",
        );
        self.vis
            .push_visible(&mut qb, "m.\"libraryId\"", "m.type", "m.\"ageRating\"");
        qb.push(" AND m.type = ANY(")
            .push_bind(self.kinds.names())
            .push(")) ")
            .push(sql.as_ref());
        qb.build_query_as().fetch_all(self.db).await
    }

    async fn counts(&self, sql: impl AsRef<str>) -> Result<Vec<Facet<String>>, sqlx::Error> {
        let rows = self.rows::<(String, i64)>(sql).await?;
        Ok(sorted(
            rows.into_iter()
                .map(|(value, count)| Facet { value, count }),
        ))
    }
}

/// Distinct media per value from `(media id, value)` pairs.
fn fold<T: Ord + Clone>(pairs: impl Iterator<Item = (i32, T)>) -> Vec<Facet<T>> {
    let mut by: BTreeMap<T, HashSet<i32>> = BTreeMap::new();
    for (id, v) in pairs {
        by.entry(v).or_default().insert(id);
    }
    sorted(by.into_iter().map(|(value, ids)| Facet {
        value,
        count: ids.len() as i64,
    }))
}

fn sorted<T: Ord>(it: impl Iterator<Item = Facet<T>>) -> Vec<Facet<T>> {
    let mut v: Vec<_> = it.collect();
    v.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.value.cmp(&b.value)));
    v
}

fn truncated<T>(mut v: Vec<Facet<T>>) -> Vec<Facet<T>> {
    v.truncate(LONG_TAIL);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hdr_tokens_round_trip() {
        for h in HdrFormat::ALL {
            assert_eq!(HdrFormat::parse(h.token()), Some(h));
        }
        assert_eq!(HdrFormat::parse("HDR10"), None);
    }

    #[test]
    fn resolutions_map_to_their_quality_names() {
        assert_eq!(resolutions(), [480, 720, 1080, 2160]);
        let q = qualities_of(&[2160]);
        assert!(q.contains(&"Bluray-2160p".to_owned()) && !q.contains(&"Bluray-1080p".to_owned()));
    }

    #[test]
    fn fold_counts_each_media_once_per_value() {
        let f = fold([(1, "fr"), (1, "fr"), (2, "fr"), (2, "en")].into_iter());
        assert_eq!(
            f,
            [
                Facet {
                    value: "fr",
                    count: 2
                },
                Facet {
                    value: "en",
                    count: 1
                }
            ]
        );
    }
}
