//! Reads the records of a book and merges them per level (`book-metadata.md` rules 7-9).
use super::ANCHOR;
use crate::{
    metadata::{MetaError, Metadata, Upstream},
    state::AppState,
};
use fliks_domain::{
    external_id::Namespace,
    media::{family::Family, kind::MediaKind},
    metadata::{
        field::Field,
        language::Resolved,
        limiter::Priority,
        merge::{FieldOrder, Provenance, merge},
    },
};
use serde_json::{Map, Value};

pub type Records = Vec<(Namespace, Map<String, Value>)>;

/// The fields the work merge writes to the work.
pub const WORK_FIELDS: [Field; 9] = [
    Field::Title,
    Field::Subtitle,
    Field::Overview,
    Field::Year,
    Field::PosterUrl,
    Field::Rating,
    Field::Authors,
    Field::Collection,
    Field::ReleaseDates,
];

/// The fields the edition merge writes to the edition.
pub const EDITION_FIELDS: [Field; 9] = [
    Field::Title,
    Field::Language,
    Field::Publisher,
    Field::PageCount,
    Field::Duration,
    Field::Format,
    Field::Narrators,
    Field::Translators,
    Field::ReleaseDates,
];

pub type Merged = (Map<String, Value>, Provenance);

/// The providers that support books and have their key, in the default order.
pub fn providers(m: &Metadata) -> Vec<Namespace> {
    FieldOrder::book(Family::Text, &[])
        .providers()
        .iter()
        .copied()
        .filter(|p| m.available(*p) && m.get(*p).is_some_and(|x| x.supports(MediaKind::Book)))
        .collect()
}

/// The record of every edition ref from every provider that has one; a provider that fails or does not
/// know the ref is skipped.
pub async fn edition_records(
    st: &AppState,
    refs: &[(Namespace, String)],
    lang: &Resolved,
    prio: Priority,
) -> Result<Records, MetaError> {
    Ok(edition_reads(st, refs, lang, prio).await?.0)
}

/// [`edition_records`] with the last outage of a skipped provider.
pub async fn edition_reads(
    st: &AppState,
    refs: &[(Namespace, String)],
    lang: &Resolved,
    prio: Priority,
) -> Result<(Records, Option<Upstream>), MetaError> {
    let (mut out, mut outage) = (vec![], None);
    for p in providers(&st.metadata) {
        for (ns, value) in refs {
            match st.metadata.edition(p, (*ns, value), lang, prio).await {
                Ok(Some(Value::Object(r))) => out.push((p, r)),
                Ok(_) => {}
                Err(MetaError::Upstream(e)) => {
                    tracing::warn!("{p} edition {ns}:{value} skipped: {e}");
                    if e.is_outage() {
                        outage = Some(e);
                    }
                }
                Err(e) => return Err(e),
            }
        }
    }
    Ok((out, outage))
}

/// The work record of every plugin id the media holds (a work no anchor id names); a plugin that
/// fails is skipped, except on an outage or an unserved plugin, which fail the read so the merge leaves
/// the media unstamped.
pub async fn plugin_works(
    st: &AppState,
    media: i32,
    lang: &Resolved,
    prio: Priority,
) -> Result<Records, MetaError> {
    let held = sqlx::query_as::<_, (String, String)>(
        r#"SELECT provider, value FROM media_external_ids WHERE "mediaId" = $1 ORDER BY provider"#,
    )
    .bind(media)
    .fetch_all(&st.db)
    .await?;
    let mut out = vec![];
    for (p, value) in held {
        let Some(ns) = Namespace::parse(&p).filter(|n| n.core().is_none()) else {
            continue;
        };
        if st.metadata.get(ns).is_none() {
            // Not registered (yet, or any more): the book waits instead of being stamped without its work.
            return Err(Upstream::new(None, format!("the provider of {ns} is not served")).into());
        }
        if !st.metadata.serves(ns, MediaKind::Book) {
            continue;
        }
        match st
            .metadata
            .work(ns, MediaKind::Book, &value, lang, prio)
            .await
        {
            Ok(Value::Object(r)) => out.push((ns, r)),
            Ok(_) => {}
            Err(MetaError::Upstream(e)) if !e.is_outage() => {
                tracing::warn!("{ns} work {value} skipped: {e}");
            }
            Err(e) => return Err(e),
        }
    }
    Ok(out)
}

fn only(prov: Provenance, fields: &[Field]) -> Provenance {
    prov.into_iter()
        .filter(|(f, _)| fields.contains(f))
        .collect()
}

/// The work merge (the anchor's work record and the edition records) and, when `edition_locked` is
/// given, the edition merge (the edition records alone), each with the provenance of its own fields.
pub fn levels(
    work: Map<String, Value>,
    editions: &Records,
    order: &FieldOrder,
    work_locked: &[Field],
    edition_locked: Option<&[Field]>,
) -> (Merged, Option<Merged>) {
    let mut all: Records = vec![(ANCHOR, work)];
    all.extend(editions.iter().cloned());
    let (map, prov) = merge(&all, order, work_locked);
    let edition = edition_locked.map(|locked| {
        let (map, prov) = merge(editions, order, locked);
        (map, only(prov, &EDITION_FIELDS))
    });
    ((map, only(prov, &WORK_FIELDS)), edition)
}
