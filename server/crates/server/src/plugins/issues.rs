//! `health.issues-set` (`plugins.md` rule 88): what each plugin finds broken, read by the health checks.
use super::notify::{MAX_PARAMS, MAX_TEXT, invalid, local_path, table};
use super::runtime::HostError;
use super::runtime::fliks::plugin::health::Issue;
use crate::health::checks::{self, Check};
use crate::state::AppState;
use crate::sync::MutexExt;
use fliks_domain::push::interpolate;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

const MAX_ISSUES: usize = 20;

#[derive(Default)]
pub struct Issues(Mutex<HashMap<String, Vec<Check>>>);

impl Issues {
    /// `None` until the plugin stated its issues since it started: what it stated before still stands.
    pub fn get(&self, plugin: &str) -> Option<Vec<Check>> {
        self.0.lock_clean().get(plugin).cloned()
    }

    pub fn forget(&self, plugin: &str) {
        self.0.lock_clean().remove(plugin);
    }
}

pub fn set(st: &AppState, id: &str, issues: Vec<Issue>) -> Result<(), HostError> {
    let manifest = st
        .plugins
        .registry
        .get(id)
        .ok_or_else(|| {
            super::imports::host_err(
                "ERR_NOT_FOUND",
                format!("plugin \"{id}\" has no active registration"),
            )
        })?
        .manifest;
    let checks = parse(id, &manifest, issues)?;
    st.plugins
        .issues
        .0
        .lock_clean()
        .insert(id.to_owned(), checks);
    Ok(())
}

fn parse(id: &str, manifest: &Value, issues: Vec<Issue>) -> Result<Vec<Check>, HostError> {
    if issues.len() > MAX_ISSUES {
        return Err(invalid(format!("at most {MAX_ISSUES} issues")));
    }
    let name = manifest["name"].as_str().unwrap_or(id);
    let mut keys = HashSet::new();
    let mut out = vec![];
    for i in issues {
        if i.key.is_empty() || i.key.len() > 64 || !keys.insert(i.key.clone()) {
            return Err(invalid("an issue key must be unique and 1-64 bytes"));
        }
        if i.params.len() > MAX_PARAMS
            || i.params
                .iter()
                .any(|(k, v)| k.len() > 64 || v.len() > MAX_TEXT)
        {
            return Err(invalid("too many or too long params"));
        }
        if let Some(l) = &i.link {
            local_path("link", l)?;
        }
        let params: Map<String, Value> = i
            .params
            .into_iter()
            .map(|(k, v)| (k, Value::String(v)))
            .collect();
        let text = interpolate(&table(manifest, &i.text_key)?["en"], &params);
        out.push(checks::plugin_issue(
            id,
            name,
            &i.key,
            &i.text_key,
            text,
            params,
            i.link,
        ));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::health::checks::Level;
    use serde_json::json;

    fn issue(key: &str, text: &str) -> Issue {
        Issue {
            key: key.into(),
            text_key: text.into(),
            params: vec![
                ("name".into(), "qBit".into()),
                ("plugin".into(), "x".into()),
            ],
            link: None,
        }
    }

    #[test]
    fn an_issue_becomes_an_error_check_worded_from_the_manifest() {
        let m = json!({"name": "P", "i18n": {"en": {"a.down": "{{name}} is down"}}});
        let c = parse("p.q", &m, vec![issue("client:1", "a.down")]).unwrap();
        assert_eq!((c[0].level, c[0].code), (Level::Error, "plugin_issue"));
        assert_eq!(c[0].key, "issue:p.q:client:1");
        assert_eq!(c[0].link.as_deref(), Some("/admin/settings/plugins/p.q"));
        assert_eq!(
            c[0].params,
            json!({"name": "qBit", "plugin": "P", "textKey": "a.down", "text": "qBit is down"})
        );
        assert_eq!(checks::text(c[0].code, &c[0].params), "qBit is down");
    }

    #[test]
    fn a_malformed_issue_is_refused() {
        let m = json!({"i18n": {"en": {"a": "A"}}});
        let refused = |i| parse("p", &m, i).is_err();
        assert!(refused(vec![issue("k", "missing")]));
        assert!(refused(vec![issue("", "a")]));
        assert!(refused(vec![issue("k", "a"), issue("k", "a")]));
        assert!(refused(
            (0..21).map(|n| issue(&n.to_string(), "a")).collect()
        ));
        let mut away = issue("k", "a");
        away.link = Some("//evil.example".into());
        assert!(refused(vec![away]));
    }
}
