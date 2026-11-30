//! The records a podcast provider returns, checked where the host receives them.
use crate::comics::provider::{https, image, int, prose, text};
use chrono::{DateTime, NaiveDate, Utc};
use serde_json::{Value, json};
use std::collections::HashSet;

const MAX_TITLE: usize = 500;
const MAX_ID: usize = 2048;
const MAX_OVERVIEW: usize = 10_000;

/// A show as a search hit or a work record; the feed URL is the provider's external id.
#[derive(Debug, Clone, PartialEq)]
pub struct Show {
    pub external_id: String,
    pub title: String,
    pub author: Option<String>,
    pub overview: Option<String>,
    pub poster_url: Option<String>,
    pub language: Option<String>,
    pub feed_url: Option<String>,
    pub episode_count: Option<i32>,
}

/// The show a record describes; `Err` when the id or the title is missing or the record is no podcast.
pub fn show(v: &Value) -> Result<Show, &'static str> {
    if !v.is_object() {
        return Err("not an object");
    }
    if v.get("mediaType").is_some_and(|m| m != "podcast") {
        return Err("mediaType is not podcast");
    }
    let feed_url = https(v, "feedUrl");
    Ok(Show {
        external_id: text(v, "externalId", MAX_ID)
            .or_else(|| feed_url.clone())
            .ok_or("externalId is missing")?,
        title: text(v, "title", MAX_TITLE).ok_or("title is missing")?,
        author: text(v, "author", 255),
        overview: prose(v, "description", MAX_OVERVIEW)
            .or_else(|| prose(v, "overview", MAX_OVERVIEW)),
        poster_url: image(v, "artwork").or_else(|| image(v, "posterUrl")),
        language: text(v, "language", 16),
        feed_url,
        episode_count: int(v, "episodeCount", 0, i64::from(i32::MAX)),
    })
}

/// One episode of a show, as `podcast_episodes` keeps it.
#[derive(Debug, Clone, PartialEq)]
pub struct Episode {
    pub guid: String,
    pub title: String,
    pub published_at: DateTime<Utc>,
    pub duration_seconds: Option<i32>,
    pub enclosure_url: Option<String>,
    pub number: Option<i32>,
}

impl Episode {
    /// The normalised record `episode` reads back unchanged.
    pub fn to_value(&self) -> Value {
        json!({"guid": self.guid, "title": self.title, "publishedAt": self.published_at.to_rfc3339(),
               "durationSeconds": self.duration_seconds, "enclosureUrl": self.enclosure_url, "number": self.number})
    }
}

fn published(v: &Value) -> Option<DateTime<Utc>> {
    let s = v.get("publishedAt")?.as_str()?.trim();
    DateTime::parse_from_rfc3339(s)
        .map(|d| d.with_timezone(&Utc))
        .ok()
        .or_else(|| {
            NaiveDate::parse_from_str(s, "%Y-%m-%d")
                .ok()
                .and_then(|d| d.and_hms_opt(0, 0, 0))
                .map(|d| d.and_utc())
        })
}

pub fn episode(v: &Value) -> Result<Episode, &'static str> {
    Ok(Episode {
        guid: text(v, "guid", MAX_ID).ok_or("guid is missing")?,
        title: text(v, "title", MAX_TITLE).ok_or("title is missing")?,
        published_at: published(v).ok_or("publishedAt is not a date")?,
        duration_seconds: int(v, "durationSeconds", 1, 86_400 * 7),
        enclosure_url: https(v, "enclosureUrl"),
        number: int(v, "number", 0, 1_000_000),
    })
}

/// The episodes of an answer that passed the checks, and what was dropped.
#[derive(Debug, Default)]
pub struct Episodes {
    pub kept: Vec<Episode>,
    pub invalid: usize,
    pub first_reason: Option<&'static str>,
    /// Children whose `guid` an earlier one already held.
    pub repeats: usize,
}

pub fn episodes(list: &[Value]) -> Episodes {
    let mut out = Episodes::default();
    let mut seen = HashSet::new();
    for v in list {
        match episode(v) {
            Err(why) => {
                out.invalid += 1;
                out.first_reason.get_or_insert(why);
            }
            Ok(e) if seen.insert(e.guid.clone()) => out.kept.push(e),
            Ok(_) => out.repeats += 1,
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_show_needs_an_id_and_a_title_and_an_episode_a_guid_and_a_date() {
        let s = show(
            &json!({"feedUrl": "https://x.test/f.xml", "title": " A ", "artwork": "http://p"}),
        )
        .unwrap();
        assert_eq!(
            (s.external_id.as_str(), s.title.as_str(), s.poster_url),
            ("https://x.test/f.xml", "A", None)
        );
        assert!(show(&json!({"title": "A"})).is_err());
        let e = |v| episode(&v);
        assert!(e(json!({"guid": "g", "title": "T", "publishedAt": "2026-11-01"})).is_ok());
        assert!(e(json!({"guid": "g", "title": "T"})).is_err());
        let got = episodes(&[
            json!({"guid": "g", "title": "T", "publishedAt": "2026-11-01T10:00:00Z"}),
            json!({"guid": "g", "title": "U", "publishedAt": "2026-11-02"}),
            json!({"title": "bad"}),
        ]);
        assert_eq!((got.kept.len(), got.repeats, got.invalid), (1, 1, 1));
    }

    #[test]
    fn artwork_is_https_or_a_stamped_reference() {
        let art = |a: &str| {
            show(&json!({"feedUrl": "https://x.test/f", "title": "A", "artwork": a}))
                .unwrap()
                .poster_url
        };
        assert_eq!(
            art("plugin://org.example/a").as_deref(),
            Some("plugin://org.example/a")
        );
        assert_eq!(art("https://p.test/a").as_deref(), Some("https://p.test/a"));
        for bad in ["plugin:a", "plugin://org.example/%2Fa", "plugin://Org/a"] {
            assert_eq!(art(bad), None, "{bad}");
        }
        let feed = show(&json!({"feedUrl": "plugin://org.example/f", "title": "A"}));
        assert!(feed.is_err(), "feedUrl is no image key");
    }
}
