//! What a provider's series listing may answer (`docs/spec/provider-plugins.md`, `book-metadata.md`).
use crate::external_id::{Namespace, Namespaces};
use serde_json::Value;
use std::collections::HashSet;

/// Most volumes one listing keeps.
pub const MAX_VOLUMES: usize = 2000;

/// One volume of a series: its work id in the registry namespace and its position label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Volume {
    pub external_id: String,
    pub position: String,
}

/// The volumes of a listing that pass, and how many elements were dropped.
#[derive(Debug, Default)]
pub struct Volumes {
    pub kept: Vec<Volume>,
    pub dropped: usize,
}

/// A label naming several volumes (`1-3`, `2 – 4`, `1, 2, 5`, `1,2`, `1+9`, `1 & 2`) is an omnibus, not a volume
/// to want; `3`, `10.5`, `10,5` (a comma before a lone 5 is a half volume) and `33A` are one volume.
fn is_range(p: &str) -> bool {
    let digit_first = |s: &str| s.trim().starts_with(|c: char| c.is_ascii_digit());
    let decimal_comma = p.split_once(',').is_some_and(|(a, b)| {
        !a.is_empty() && !b.is_empty() && a.chars().all(|c| c.is_ascii_digit()) && b == "5"
    });
    (p.contains(',') && !decimal_comma)
        || p.contains(['+', '&'])
        || p.split_once(['-', '\u{2013}', '\u{2014}'])
            .is_some_and(|(a, b)| digit_first(a) && digit_first(b))
}

/// The label of a `position` (a string or a number), `None` when empty, over 32 characters or several volumes.
fn position(v: &Value) -> Option<String> {
    let p = match v {
        Value::String(s) => s.trim().to_owned(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    (!p.is_empty() && p.chars().count() <= 32 && !is_range(&p) && !p.chars().any(char::is_control))
        .then_some(p)
}

/// The elements of a `list` answer of `ns` that pass: `externalId` valid in `ns`, a `position` label, no
/// repeated id; the first `MAX_VOLUMES` are kept.
pub fn volumes(list: &[Value], known: &Namespaces, ns: Namespace) -> Volumes {
    let mut out = Volumes::default();
    let mut seen = HashSet::new();
    for v in list {
        let id = v
            .get("externalId")
            .and_then(Value::as_str)
            .and_then(|e| known.normalize(ns, e));
        let at = v.get("position").and_then(position);
        match (id, at) {
            (Some(id), Some(position))
                if out.kept.len() < MAX_VOLUMES && seen.insert(id.clone()) =>
            {
                out.kept.push(Volume {
                    external_id: id,
                    position,
                });
            }
            _ => out.dropped += 1,
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_label_naming_several_volumes_is_dropped() {
        for many in [
            "1-3",
            "2 \u{2013} 4",
            "1, 2, 5, 9",
            "1+9",
            "1 & 2",
            "1,2,3",
            "1,2",
        ] {
            assert!(is_range(many), "{many}");
        }
        for one in ["3", "10.5", "10,5", "33A", "Omega", "0"] {
            assert!(!is_range(one), "{one}");
        }
    }

    #[test]
    fn a_listing_keeps_valid_volumes_and_drops_ranges_repeats_and_bad_ids() {
        let known = Namespaces::default();
        let ns = Namespace::OPENLIBRARY;
        let got = volumes(
            &[
                json!({"externalId": "OL1W", "position": 1}),
                json!({"externalId": "OL2W", "position": "2.5"}),
                json!({"externalId": "OL3W", "position": "1-3"}),
                json!({"externalId": "OL1W", "position": "4"}),
                json!({"externalId": "nope", "position": "5"}),
                json!({"externalId": "OL6W"}),
            ],
            &known,
            ns,
        );
        let ids: Vec<_> = got
            .kept
            .iter()
            .map(|v| (v.external_id.as_str(), v.position.as_str()))
            .collect();
        assert_eq!(ids, [("OL1W", "1"), ("OL2W", "2.5")]);
        assert_eq!(got.dropped, 4);
    }

    #[test]
    fn a_listing_is_capped() {
        let known = Namespaces::default();
        let list: Vec<Value> = (1..=MAX_VOLUMES + 5)
            .map(|n| json!({"externalId": format!("OL{n}W"), "position": n}))
            .collect();
        assert_eq!(
            volumes(&list, &known, Namespace::OPENLIBRARY).kept.len(),
            MAX_VOLUMES
        );
    }
}
