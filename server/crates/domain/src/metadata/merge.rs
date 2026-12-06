//! The per-field merge of provider records (`metadata-orchestrator.md` rules 25-27).
use super::field::{Field, TMDB_COLLECTION_KEYS, blank, normalize_collection};
use crate::plugins::provider::{Class, classify};
use crate::{
    external_id::{ExternalProvider, Namespace},
    media::{family::Family, kind::MediaKind},
};
use serde_json::{Map, Value};

/// The providers each field is read from, first to last: one order per kind, a few fields with their own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldOrder {
    base: Vec<Namespace>,
    fields: Vec<(Field, Vec<Namespace>)>,
}

impl FieldOrder {
    /// `first` (the season's, the media's, the library's preferred provider, most specific first),
    /// then the kind's default order. A book reads like a text edition (`FieldOrder::book`).
    pub fn new(kind: MediaKind, first: &[Namespace]) -> Self {
        match kind {
            MediaKind::Movie => Self::build(first, &[Namespace::TMDB, Namespace::TVDB], &[]),
            MediaKind::Series => Self::build(first, &[Namespace::TVDB, Namespace::TMDB], &[]),
            MediaKind::Book => Self::book(Family::Text, first),
            MediaKind::Comic | MediaKind::Podcast => Self::build(first, &[], &[]),
            MediaKind::Album => Self::build(
                first,
                &[
                    Namespace::MUSICBRAINZ,
                    Namespace::Core(ExternalProvider::FanartTv),
                ],
                &[],
            ),
        }
    }

    /// The book orders of `book-metadata.md` rule 7: identity `openlibrary`, `bnf`; description and cover
    /// `googlebooks`, `openlibrary`; series `openlibrary`, `bnf` (text) or `audible` (audio); narrators
    /// `file`, `audible`. Every field then falls back on the rest of the default order.
    pub fn book(family: Family, first: &[Namespace]) -> Self {
        use ExternalProvider::{Audible, Audnexus, Bnf, File, GoogleBooks, OpenLibrary};
        let [audible, audnexus, bnf, file, googlebooks, openlibrary] =
            [Audible, Audnexus, Bnf, File, GoogleBooks, OpenLibrary].map(Namespace::Core);
        let series: &[Namespace] = match family {
            Family::Audio => &[audible],
            _ => &[openlibrary, bnf],
        };
        let described = [googlebooks, openlibrary];
        Self::build(
            first,
            &[openlibrary, bnf, googlebooks, audible, audnexus],
            &[
                (Field::Overview, &described),
                (Field::PosterUrl, &described),
                (Field::Collection, series),
                (Field::Narrators, &[file, audible]),
            ],
        )
    }

    fn build(first: &[Namespace], base: &[Namespace], own: &[(Field, &[Namespace])]) -> Self {
        let list = |head: &[Namespace]| {
            let mut order: Vec<Namespace> = vec![];
            for p in first.iter().chain(head).chain(base).copied() {
                if !order.contains(&p) {
                    order.push(p);
                }
            }
            order
        };
        Self {
            base: list(&[]),
            fields: own.iter().map(|(f, head)| (*f, list(head))).collect(),
        }
    }

    /// The order of the fields that have none of their own.
    pub fn providers(&self) -> &[Namespace] {
        &self.base
    }

    /// The order of `field`; every key no field owns reads the default one.
    pub fn providers_for(&self, field: Option<Field>) -> &[Namespace] {
        field
            .and_then(|f| self.fields.iter().find(|(o, _)| *o == f))
            .map_or(&self.base, |(_, order)| order)
    }
}

pub type Provenance = Vec<(Field, Namespace)>;

type Record = (Namespace, Map<String, Value>);

/// A third-party provider or the files own no core id or collection (`provider-plugins.md` rule 26).
fn unowned(p: Namespace, key: &str) -> bool {
    (p.core().is_none() || p == Namespace::FILE)
        && (Field::Ids.keys().contains(&key) || TMDB_COLLECTION_KEYS.contains(&key))
}

/// A third-party provider or the files name no collection id outside the provider's own namespaces.
fn strip_foreign_ids(p: Namespace, rec: &mut Map<String, Value>) {
    if p.core().is_some() && p != Namespace::FILE {
        return;
    }
    let own = match (p, classify(p.as_str())) {
        (Namespace::Plugin(_), Some(Class::Plugin { plugin_id, .. })) => Some(plugin_id),
        _ => None,
    };
    let entries = rec.get_mut("collection").and_then(Value::as_array_mut);
    for e in entries
        .into_iter()
        .flatten()
        .filter_map(Value::as_object_mut)
    {
        let ns = e.get("namespace").and_then(Value::as_str);
        let mine = ns.is_some_and(|n| {
            matches!(classify(n), Some(Class::Plugin { plugin_id, .. }) if Some(plugin_id) == own)
        });
        if !mine {
            e.remove("namespace");
            e.remove("id");
        }
    }
}

/// Merges `records` key by key: the first provider of the field's order with a non-empty value wins,
/// else the first record that has the key supplies it as it is. Locked fields are left out.
pub fn merge(
    records: &[Record],
    order: &FieldOrder,
    locked: &[Field],
) -> (Map<String, Value>, Provenance) {
    let folded: Vec<Record> = records
        .iter()
        .map(|(p, r)| {
            let mut r = r.clone();
            normalize_collection(&mut r);
            strip_foreign_ids(*p, &mut r);
            (*p, r)
        })
        .collect();
    let records = &folded[..];
    let empty = |key: &str, v: &Value| Field::of_key(key).map_or(blank(v), |f| f.is_empty(v));
    let winner = |key: &str| -> Option<(Namespace, &Value)> {
        let ranks = order.providers_for(Field::of_key(key));
        let rank = |p: Namespace| ranks.iter().position(|o| *o == p).unwrap_or(usize::MAX);
        let mut has: Vec<_> = records
            .iter()
            .filter_map(|(p, r)| Some((*p, r.get(key)?)))
            .filter(|(p, _)| !unowned(*p, key))
            .collect();
        has.sort_by_key(|(p, _)| rank(*p));
        has.iter()
            .find(|(_, v)| !empty(key, v))
            .or(has.first())
            .copied()
    };
    let mut out = Map::new();
    for (_, r) in records {
        for key in r.keys() {
            let owner = Field::of_key(key);
            if out.contains_key(key) || owner.is_some_and(|f| locked.contains(&f)) {
                continue;
            }
            if let Some((_, v)) = winner(key) {
                out.insert(key.clone(), v.clone());
            }
        }
    }
    let provenance = Field::ALL
        .into_iter()
        .filter(|f| !locked.contains(f))
        .filter_map(|f| {
            f.keys()
                .iter()
                .filter_map(|k| winner(k).filter(|(_, v)| !empty(k, v)))
                .map(|(p, _)| (f, p))
                .next()
        })
        .collect();
    (out, provenance)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rec(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn one_record_merges_to_itself() {
        let r = rec(
            json!({"title": "A", "overview": "", "year": null, "genres": [], "provider": "tmdb"}),
        );
        let order = FieldOrder::new(MediaKind::Movie, &[]);
        let (m, p) = merge(&[(Namespace::TMDB, r.clone())], &order, &[]);
        assert_eq!(m, r);
        assert_eq!(p, [(Field::Title, Namespace::TMDB)]);
    }

    #[test]
    fn a_third_party_record_gives_no_core_id_or_collection() {
        let third = Namespace::parse("org.merge.t:aid").unwrap();
        let r = rec(
            json!({"title": "A", "tmdbId": 5, "tvdbId": 6, "imdbId": "tt1", "tmdbCollectionId": 9, "tmdbCollectionName": "c"}),
        );
        let (m, _) = merge(
            &[(third, r)],
            &FieldOrder::new(MediaKind::Movie, &[third]),
            &[],
        );
        assert_eq!(m, rec(json!({"title": "A"})));
    }

    #[test]
    fn a_third_party_record_keeps_its_own_collection_entries() {
        let third = Namespace::parse("org.merge.t:aid").unwrap();
        let r = rec(json!({"title": "A", "collection": [{"name": "S"}], "tmdbCollectionId": 9}));
        let (m, p) = merge(
            &[(third, r)],
            &FieldOrder::new(MediaKind::Series, &[third]),
            &[],
        );
        assert_eq!(m, rec(json!({"title": "A", "collection": [{"name": "S"}]})));
        assert!(p.contains(&(Field::Collection, third)));
    }

    #[test]
    fn a_third_party_or_file_collection_entry_keeps_only_its_own_namespace() {
        let third = Namespace::parse("org.merge.t:aid").unwrap();
        let entries = json!({"collection": [
            {"name": "A", "namespace": "org.merge.t:aid", "id": "1"},
            {"name": "B", "namespace": "tmdb", "id": "2"},
            {"name": "C", "namespace": "org.other:aid", "id": "3"}
        ]});
        let (m, _) = merge(
            &[(third, rec(entries.clone()))],
            &FieldOrder::new(MediaKind::Series, &[third]),
            &[],
        );
        assert_eq!(
            m["collection"],
            json!([
                {"name": "A", "namespace": "org.merge.t:aid", "id": "1"},
                {"name": "B"},
                {"name": "C"}
            ])
        );
        let (m, _) = merge(
            &[(Namespace::FILE, rec(entries))],
            &FieldOrder::new(MediaKind::Series, &[]),
            &[],
        );
        assert_eq!(
            m["collection"],
            json!([{"name": "A"}, {"name": "B"}, {"name": "C"}])
        );
    }

    #[test]
    fn the_series_alias_merges_as_the_collection_field() {
        let order = FieldOrder::book(Family::Text, &[]);
        let ol = Namespace::OPENLIBRARY;
        let alias = rec(json!({"title": "A", "series": [{"name": "S"}]}));
        let (m, p) = merge(&[(ol, alias.clone())], &order, &[]);
        assert_eq!(m["collection"], json!([{"name": "S"}]));
        assert!(!m.contains_key("series"));
        assert!(p.contains(&(Field::Collection, ol)));
        let both = rec(json!({"series": [{"name": "old"}], "collection": [{"name": "new"}]}));
        assert_eq!(
            merge(&[(ol, both)], &order, &[]).0["collection"],
            json!([{"name": "new"}]),
            "collection wins over its alias"
        );
        let (m, _) = merge(&[(ol, alias)], &order, &[Field::Collection]);
        assert!(!m.contains_key("series") && !m.contains_key("collection"));
    }

    #[test]
    fn a_file_record_gives_no_core_id_or_collection() {
        let r = rec(json!({"title": "A", "tmdbId": 5, "imdbId": "tt1", "tmdbCollectionId": 9}));
        let (m, _) = merge(
            &[(Namespace::FILE, r)],
            &FieldOrder::new(MediaKind::Movie, &[]),
            &[],
        );
        assert_eq!(m, rec(json!({"title": "A"})));
    }

    #[test]
    fn order_puts_the_preferred_provider_first_without_duplicates() {
        let o = FieldOrder::new(MediaKind::Series, &[Namespace::TMDB, Namespace::TMDB]);
        assert_eq!(o.providers(), [Namespace::TMDB, Namespace::TVDB]);
        assert_eq!(
            FieldOrder::new(MediaKind::Series, &[]).providers(),
            [Namespace::TVDB, Namespace::TMDB]
        );
        assert_eq!(
            FieldOrder::new(MediaKind::Movie, &[]).providers(),
            [Namespace::TMDB, Namespace::TVDB]
        );
    }

    #[test]
    fn book_fields_have_their_own_orders_and_the_family_picks_the_series() {
        use ExternalProvider::{Audible, Audnexus, Bnf, File, GoogleBooks, OpenLibrary};
        let [audible, audnexus, bnf, file, googlebooks, openlibrary] =
            [Audible, Audnexus, Bnf, File, GoogleBooks, OpenLibrary].map(Namespace::Core);
        let o = FieldOrder::book(Family::Text, &[]);
        assert_eq!(
            o.providers(),
            [openlibrary, bnf, googlebooks, audible, audnexus]
        );
        let of = |o: &FieldOrder, f| o.providers_for(Some(f)).to_vec();
        assert_eq!(
            of(&o, Field::Overview),
            [googlebooks, openlibrary, bnf, audible, audnexus]
        );
        assert_eq!(
            of(&o, Field::Collection),
            [openlibrary, bnf, googlebooks, audible, audnexus]
        );
        let audio = FieldOrder::book(Family::Audio, &[]);
        assert_eq!(of(&audio, Field::Collection)[0], audible);
        assert_eq!(of(&audio, Field::Narrators)[..2], [file, audible]);
        assert_eq!(
            FieldOrder::new(MediaKind::Book, &[bnf]),
            FieldOrder::book(Family::Text, &[bnf])
        );
        assert_eq!(
            of(&FieldOrder::book(Family::Text, &[bnf]), Field::Overview)[0],
            bnf
        );
        assert_eq!(o.providers_for(None), o.providers());
    }
}
