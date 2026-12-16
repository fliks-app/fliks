//! A library's provider order per media kind (`libraries.md` rules 2, 8): kind name -> namespaces, first preferred.
use crate::{http::AppError, state::AppState};
use fliks_domain::media::kind::MediaKind;
use serde_json::{Map, Value};
use std::collections::BTreeMap;

pub type ProviderOrder = BTreeMap<String, Vec<String>>;
/// The column as a query override type.
pub type Stored = sqlx::types::Json<ProviderOrder>;

/// The library's providers for `kind`, most preferred first; empty when it has no preference.
pub fn for_kind(o: &ProviderOrder, kind: MediaKind) -> &[String] {
    o.get(kind.as_str()).map_or(&[], Vec::as_slice)
}

/// A pre-upgrade `preferredProvider` as an order: `first` leads every kind of `kinds`, ahead of what `base` holds.
pub fn with_first<'a>(
    mut base: ProviderOrder,
    first: &str,
    kinds: impl IntoIterator<Item = &'a String>,
) -> ProviderOrder {
    for k in kinds {
        let list = base.entry(k.clone()).or_default();
        list.retain(|p| p != first);
        list.insert(0, first.to_owned());
    }
    base
}

/// A task payload's order: `providerOrder`, else a queued pre-upgrade `provider` taken for every kind.
pub fn from_payload(p: &Value) -> ProviderOrder {
    if let Some(o) = p["providerOrder"].as_object() {
        return o
            .iter()
            .map(|(k, v)| {
                let list = v.as_array().into_iter().flatten();
                let list = list.filter_map(|n| n.as_str().map(str::to_owned));
                (k.clone(), list.collect())
            })
            .collect();
    }
    match p["provider"].as_str().filter(|s| !s.is_empty()) {
        Some(s) => MediaKind::ALL
            .iter()
            .map(|k| (k.as_str().to_owned(), vec![s.to_owned()]))
            .collect(),
        None => ProviderOrder::new(),
    }
}

/// The validated, deduplicated order of a body value; a namespace in `stored` passes as it is (a form sends it back).
pub fn parse(st: &AppState, v: &Value, stored: &ProviderOrder) -> Result<ProviderOrder, AppError> {
    let bad = |m: String| AppError::bad_request(vec![m]);
    let Some(o): Option<&Map<String, Value>> = v.as_object() else {
        return Err(bad("providerOrder must be an object".into()));
    };
    let known = st.namespaces();
    let mut out = ProviderOrder::new();
    for (k, v) in o {
        if MediaKind::parse(k).is_none() {
            return Err(bad(format!("providerOrder: {k} is not a media kind")));
        }
        let Some(list) = v.as_array() else {
            return Err(bad(format!("providerOrder.{k} must be an array")));
        };
        let mut names: Vec<String> = vec![];
        for n in list {
            let n = n
                .as_str()
                .filter(|n| !n.is_empty())
                .ok_or_else(|| bad(format!("providerOrder.{k} must hold provider namespaces")))?;
            let kept = stored.values().any(|l| l.iter().any(|p| p == n));
            if !kept && crate::media::external_ids::preferred(&known, n).is_none() {
                return Err(bad(format!(
                    "providerOrder.{k}: {n} must be a provider namespace"
                )));
            }
            if !names.iter().any(|p| p == n) {
                names.push(n.to_owned());
            }
        }
        if !names.is_empty() {
            out.insert(k.clone(), names);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_queued_payload_with_the_old_provider_is_a_one_entry_list_for_every_kind() {
        let o = from_payload(&json!({"provider": "tvdb"}));
        assert!(MediaKind::ALL.iter().all(|k| for_kind(&o, *k) == ["tvdb"]));
        let o =
            from_payload(&json!({"providerOrder": {"movie": ["tmdb", "tvdb"]}, "provider": "x"}));
        assert_eq!(for_kind(&o, MediaKind::Movie), ["tmdb", "tvdb"]);
        assert!(for_kind(&o, MediaKind::Book).is_empty());
        assert!(from_payload(&json!({"provider": null})).is_empty());
    }

    #[test]
    fn the_legacy_provider_leads_and_is_not_repeated() {
        let base = ProviderOrder::from([("movie".into(), vec!["a".into(), "tvdb".into()])]);
        let kinds = ["movie".to_owned(), "series".to_owned()];
        let o = with_first(base, "tvdb", &kinds);
        assert_eq!(o["movie"], ["tvdb", "a"]);
        assert_eq!(o["series"], ["tvdb"]);
    }
}
