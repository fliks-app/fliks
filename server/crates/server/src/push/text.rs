//! Notification and mail text: the `push` and `mail` branches of the client's
//! `i18n/<lang>.json`, English constants as fallback.
use crate::sync::MutexExt;
use fliks_domain::push::{LOCALES, english, interpolate, locale};
use serde_json::{Map, Value};
use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// A piece of text: a core key rendered from the client files, or a table of the plugin that sends it.
#[derive(Debug, Clone)]
pub enum Msg {
    Core {
        path: String,
        params: Map<String, Value>,
    },
    Table {
        by_locale: BTreeMap<String, String>,
        params: Map<String, Value>,
    },
}

impl Msg {
    pub fn core(path: impl Into<String>, params: &Map<String, Value>) -> Self {
        Self::Core {
            path: format!("push.{}", path.into()),
            params: params.clone(),
        }
    }

    /// A text of the `mail` branch.
    pub fn mail(path: &str, params: &Map<String, Value>) -> Self {
        Self::Core {
            path: format!("mail.{path}"),
            params: params.clone(),
        }
    }
}

enum Loaded {
    Read(Arc<Value>),
    /// A failed read is retried after `RETRY`, not kept forever.
    Failed(Instant),
}

const RETRY: Duration = Duration::from_secs(60);

pub struct Texts {
    dir: Option<PathBuf>,
    cache: Mutex<HashMap<&'static str, Loaded>>,
}

impl Texts {
    pub fn new(static_dir: Option<&std::path::Path>) -> Self {
        Self {
            dir: static_dir.map(|d| d.join("i18n")),
            cache: Mutex::default(),
        }
    }

    fn due(&self, lang: &'static str) -> bool {
        match self.cache.lock_clean().get(lang) {
            Some(Loaded::Read(_)) => false,
            Some(Loaded::Failed(at)) => at.elapsed() >= RETRY,
            None => true,
        }
    }

    /// Reads the language files not loaded yet, off the lock; `render` then only looks them up.
    pub async fn warm(&self) {
        let Some(dir) = &self.dir else { return };
        for lang in LOCALES {
            if !self.due(lang) {
                continue;
            }
            let read = tokio::fs::read(dir.join(format!("{lang}.json")))
                .await
                .ok()
                .and_then(|b| serde_json::from_slice::<Value>(&b).ok());
            let loaded = read.map_or_else(
                || Loaded::Failed(Instant::now()),
                |v| Loaded::Read(Arc::new(v)),
            );
            self.cache.lock_clean().insert(lang, loaded);
        }
    }

    fn file(&self, lang: &'static str) -> Option<Arc<Value>> {
        match self.cache.lock_clean().get(lang) {
            Some(Loaded::Read(v)) => Some(v.clone()),
            _ => None,
        }
    }

    fn lookup(&self, lang: &'static str, path: &str) -> Option<String> {
        let file = self.file(lang)?;
        let mut at = &*file;
        for part in path.split('.') {
            at = at.get(part)?;
        }
        at.as_str().map(str::to_owned)
    }

    pub fn render(&self, msg: &Msg, tag: &str) -> String {
        let lang = locale(tag);
        match msg {
            Msg::Core { path, params } => {
                let template = self
                    .lookup(lang, path)
                    .or_else(|| self.lookup("en", path))
                    .or_else(|| english(path).map(str::to_owned))
                    .unwrap_or_default();
                interpolate(&template, params)
            }
            Msg::Table { by_locale, params } => {
                let template = by_locale
                    .get(lang)
                    .or_else(|| by_locale.get("en"))
                    .cloned()
                    .unwrap_or_default();
                interpolate(&template, params)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn params() -> Map<String, Value> {
        json!({"title": "A"}).as_object().cloned().unwrap()
    }

    #[tokio::test]
    async fn reads_the_client_file_then_english_then_the_constant() {
        let dir =
            std::env::temp_dir().join(format!("fliks-push-text-{}", crate::config::random_hex(4)));
        std::fs::create_dir_all(dir.join("i18n")).unwrap();
        std::fs::write(
            dir.join("i18n/fr.json"),
            json!({"push": {"request_approved": {"title": "Demande acceptee", "body": "{{title}} accepte"}}}).to_string(),
        )
        .unwrap();
        let t = Texts::new(Some(&dir));
        t.warm().await;
        let title = Msg::core("request_approved.title", &params());
        let body = Msg::core("request_approved.body", &params());
        assert_eq!(t.render(&title, "fr-CA"), "Demande acceptee");
        assert_eq!(t.render(&body, "fr"), "A accepte");
        // no german file: the English constant
        assert_eq!(t.render(&body, "de"), "A was approved");
        assert_eq!(Texts::new(None).render(&title, "fr"), "Request approved");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_plugin_table_falls_back_to_english() {
        let by = BTreeMap::from([
            ("en".to_owned(), "Hi {{title}}".to_owned()),
            ("fr".to_owned(), "Salut {{title}}".to_owned()),
        ]);
        let m = Msg::Table {
            by_locale: by,
            params: params(),
        };
        let t = Texts::new(None);
        assert_eq!(t.render(&m, "fr"), "Salut A");
        assert_eq!(t.render(&m, "it"), "Hi A");
    }
}
