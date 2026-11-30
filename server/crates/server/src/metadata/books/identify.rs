//! Finds the work and edition ids of a set of hints (`docs/spec/book-metadata.md` rule 12).
use super::{
    ANCHOR, MAX_ISBNS,
    link::discovered,
    merge::{self, Records},
    people, text, work_id,
};
use crate::{
    media::external_ids::edition_id,
    metadata::{MetaError, Override, Search, Upstream},
    state::AppState,
};
use fliks_domain::{
    external_id::Namespace,
    media::{family::Family, kind::MediaKind},
    metadata::{
        book_match::{Candidate, Hints, MIN_CONFIDENCE, score},
        language::Resolved,
        limiter::Priority,
    },
};
use serde_json::Value;

pub struct BookHints {
    pub family: Family,
    pub isbns: Vec<String>,
    pub asin: Option<String>,
    pub title: Option<String>,
    pub authors: Vec<String>,
    pub narrators: Vec<String>,
    pub language: Option<String>,
    pub series: Option<(String, Option<String>)>,
    pub year: Option<i32>,
}

#[derive(Clone)]
pub struct BookMatch {
    /// The OpenLibrary work id (`OL...W`).
    pub work: String,
    pub edition: Vec<(Namespace, String)>,
    pub confidence: u8,
}

/// The anchor work the first provider that knows one of the edition ids names; an outage only when none
/// named it and the anchor's own lookup failed with one. `cached` reads through the find-by snapshots.
pub async fn work_of(
    st: &AppState,
    edition: &[(Namespace, String)],
    lang: &Resolved,
    p: Priority,
    cached: bool,
) -> Result<Option<String>, MetaError> {
    let providers = merge::providers(&st.metadata);
    let mut outage = None;
    for (ns, v) in edition {
        for pr in &providers {
            let found = if cached {
                st.metadata.find_by(*pr, *ns, v, lang, p).await
            } else {
                st.metadata
                    .of(*pr)
                    .find_by(*ns, v, lang, p)
                    .await
                    .map_err(MetaError::from)
            };
            match found {
                Ok(Some((id, _))) if work_id(&id).is_some() => return Ok(work_id(&id)),
                Ok(_) => {}
                Err(MetaError::Upstream(e)) => {
                    tracing::warn!("{pr} lookup of {ns}:{v} skipped: {e}");
                    if *pr == ANCHOR && e.is_outage() {
                        outage = Some(e);
                    }
                }
                Err(e) => return Err(e),
            }
        }
    }
    outage.map_or(Ok(None), |e| Err(e.into()))
}

/// An edition id read as the import reads it (`book-metadata.md` rules 20 and 21).
pub struct EditionWork {
    pub records: Records,
    /// The id, then the ids its records carry.
    pub ids: Vec<(Namespace, String)>,
    /// The anchor work their ISBNs (at most [`MAX_ISBNS`]) and ASIN name.
    pub work: Result<Option<String>, MetaError>,
}

/// The records of an edition id, the ids they carry and its anchor work; an outage when no record came.
pub async fn edition_work(
    st: &AppState,
    id: (Namespace, String),
    lang: &Resolved,
    p: Priority,
) -> Result<EditionWork, MetaError> {
    let (records, outage) = merge::edition_reads(st, std::slice::from_ref(&id), lang, p).await?;
    if records.is_empty()
        && let Some(e) = outage
    {
        return Err(e.into());
    }
    let mut ids = vec![id];
    for i in discovered(&st.namespaces(), &records) {
        if !ids.contains(&i) {
            ids.push(i);
        }
    }
    let hinted: Vec<_> = ids
        .iter()
        .filter(|(n, _)| *n == Namespace::ISBN)
        .take(MAX_ISBNS)
        .chain(ids.iter().filter(|(n, _)| *n == Namespace::ASIN))
        .cloned()
        .collect();
    let work = work_of(st, &hinted, lang, p, true).await;
    Ok(EditionWork { records, ids, work })
}

pub async fn identify(
    st: &AppState,
    h: &BookHints,
    p: Priority,
) -> Result<Option<BookMatch>, MetaError> {
    if !st.metadata.available(ANCHOR) {
        return Err(Upstream::outage("the work provider is unavailable").into());
    }
    let lang = st
        .metadata
        .lang
        .resolve(Some(&Override {
            language: h.language.clone(),
            region: None,
        }))
        .await?;
    let mut edition: Vec<(Namespace, String)> = vec![];
    let hinted = h
        .isbns
        .iter()
        .map(|i| (Namespace::ISBN, i.as_str()))
        .chain(h.asin.as_deref().map(|a| (Namespace::ASIN, a)));
    let known = st.namespaces();
    for (ns, v) in hinted {
        if let Some(v) = edition_id(&known, ns, v)
            && !edition.contains(&(ns, v.clone()))
        {
            edition.push((ns, v));
        }
    }
    let found = |work, edition: &[_]| BookMatch {
        work,
        edition: edition.to_vec(),
        confidence: 100,
    };

    if let Some(work) = work_of(st, &edition, &lang, p, false).await? {
        return Ok(Some(found(work, &edition)));
    }

    let mut title = h.title.clone().filter(|t| !t.trim().is_empty());
    let mut authors = h.authors.clone();
    if title.is_none() {
        let records = merge::edition_records(st, &edition, &lang, p).await?;
        if let Some((_, r)) = records.iter().find(|(_, r)| text(r, "title").is_some()) {
            title = text(r, "title");
            if authors.is_empty() {
                authors = people(r, "authors").into_iter().map(|(n, _)| n).collect();
            }
        }
    }
    let Some(title) = title else { return Ok(None) };
    let first_author = authors.first().cloned();
    let query = format!("{title} {}", first_author.as_deref().unwrap_or_default());
    let search = Search {
        kind: MediaKind::Book,
        query: query.trim(),
        year: h.year.map(i64::from),
        title: Some(&title),
        author: first_author.as_deref(),
        author_id: None,
        isbn: None,
        language: h.language.as_deref(),
        page: 1,
    };
    let results = st.metadata.of(ANCHOR).search(&search, &lang, p).await?;
    let hints = Hints {
        title: &title,
        authors: &authors,
        year: h.year,
    };
    let best = results
        .iter()
        .filter_map(|v| {
            let r = v.as_object()?;
            let work = work_id(&text(r, "externalId")?)?;
            let listed: Vec<String> = people(r, "authors").into_iter().map(|(n, _)| n).collect();
            let (title, subtitle) = (text(r, "title")?, text(r, "subtitle"));
            let c = Candidate {
                title: &title,
                subtitle: subtitle.as_deref(),
                authors: &listed,
                year: r.get("year").and_then(Value::as_i64).map(|y| y as i32),
            };
            Some((work, score(&hints, &c)))
        })
        .fold(None::<(String, u8)>, |best, c| match best {
            Some(b) if b.1 >= c.1 => Some(b),
            _ => Some(c),
        });
    Ok(best
        .filter(|(_, s)| *s >= MIN_CONFIDENCE)
        .map(|(work, s)| BookMatch {
            work,
            edition,
            confidence: s.min(100),
        }))
}
