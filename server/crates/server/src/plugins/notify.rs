//! `notify.users` (`plugins.md` rule 76): a plugin's notification through the push pipeline.
use super::events::{media_row, recipients, viewers};
use super::imports::host_err;
use super::runtime::HostError;
use super::runtime::fliks::plugin::notify as w;
use crate::http::auth::Authed;
use crate::images::paths::canonical;
use crate::libraries::visibility;
use crate::push::{self, ActionSpec, Msg, Notification, media_url, poster};
use crate::state::AppState;
use crate::sync::MutexExt;
use fliks_domain::push::{LOCALES, PLUGIN_PREFIX};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const PER_HOUR: usize = 10;
const WINDOW: Duration = Duration::from_secs(3600);
const DAY: u32 = 86_400;
const MAX_USERS: usize = 500;
const MAX_PARAMS: usize = 16;
const MAX_TEXT: usize = 500;

/// Sends of each plugin in the last hour, one entry per call whatever its audience.
#[derive(Default)]
pub struct Limiter(Mutex<HashMap<String, VecDeque<Instant>>>);

impl Limiter {
    pub fn take(&self, plugin: &str) -> bool {
        let now = Instant::now();
        let mut all = self.0.lock_clean();
        let sent = all.entry(plugin.to_owned()).or_default();
        while sent
            .front()
            .is_some_and(|t| now.duration_since(*t) >= WINDOW)
        {
            sent.pop_front();
        }
        if sent.len() >= PER_HOUR {
            return false;
        }
        sent.push_back(now);
        true
    }

    pub fn forget(&self, plugin: &str) {
        self.0.lock_clean().remove(plugin);
    }
}

fn invalid(m: impl Into<String>) -> HostError {
    host_err("ERR_VALIDATION", m)
}

/// `path` must stay on this server: it joins a foreign base to the same host, whatever the browser
/// makes of backslashes or encoded slashes.
fn local_path(what: &str, path: &str) -> Result<(), HostError> {
    let lower = path.to_lowercase().replace("%2f", "/").replace("%5c", "\\");
    let same_host = reqwest::Url::parse("http://x.invalid")
        .and_then(|base| base.join(path))
        .is_ok_and(|u| u.host_str() == Some("x.invalid"));
    let ok = path.starts_with('/')
        && !lower.starts_with("//")
        && !lower.contains('\\')
        && same_host
        && path.len() <= MAX_TEXT
        && !path.chars().any(char::is_control);
    ok.then_some(()).ok_or_else(|| {
        invalid(format!(
            "notify.users: {what} must be a path of this server"
        ))
    })
}

/// The stored-image path of a plugin's `image` without its key and with its query; `None` when it is
/// not a canonical `/api/images/<kind>/...` path.
fn stored_image(path: &str) -> Option<String> {
    let c = canonical(path)?;
    let (bare, query) = path.split_at(path.find('?').unwrap_or(path.len()));
    let bare = match c.key {
        Some(k) => bare.strip_suffix(k)?.strip_suffix('/')?,
        None => bare,
    };
    Some(format!("{bare}{query}"))
}

/// Splits `to` into the recipients who may see `image` and the others: a `media`, `season` or `episode`
/// image follows the visibility of its media, any other kind is shown to everyone.
async fn split_by_image(st: &AppState, to: Vec<i32>, image: &str) -> (Vec<i32>, Vec<i32>) {
    let Some(c) = canonical(image) else {
        return (to, vec![]);
    };
    let sql = match c.kind {
        "media" => r#"SELECT "libraryId", type, "ageRating" FROM media WHERE id = $1"#,
        "season" => {
            r#"SELECT m."libraryId", m.type, m."ageRating" FROM item_groups g
               JOIN media m ON m.id = g."mediaId" WHERE g.id = $1"#
        }
        "episode" => {
            r#"SELECT m."libraryId", m.type, m."ageRating" FROM items i
               JOIN media m ON m.id = i."mediaId" WHERE i.id = $1"#
        }
        _ => return (to, vec![]),
    };
    let owner: Option<(Option<i32>, String, Option<i16>)> = match c.id.parse::<i32>() {
        Ok(id) => sqlx::query_as(sql)
            .bind(id)
            .fetch_optional(&st.db)
            .await
            .unwrap_or_else(|e| {
                tracing::warn!("notify.users: image owner not read: {e}");
                None
            }),
        Err(_) => None,
    };
    let mut seen = (vec![], vec![]);
    for user in to {
        let allowed = match (&owner, Authed::load(&st.db, user).await) {
            (Some((lib, kind, age)), Ok(Some(a))) => visibility(&st.db, &a)
                .await
                .is_ok_and(|v| v.allows(*lib, kind, *age)),
            _ => false,
        };
        let side = if allowed { &mut seen.0 } else { &mut seen.1 };
        side.push(user);
    }
    seen
}

/// The texts of `key` by base language: the plain tag (`fr`) before a regional one (`fr-CA`, then `fr-FR`);
/// English is required, it is the fallback of every other language.
fn table(manifest: &Value, key: &str) -> Result<BTreeMap<String, String>, HostError> {
    let mut found: Vec<(bool, &str, &'static str, &str)> = vec![];
    for (tag, dict) in manifest["i18n"].as_object().into_iter().flatten() {
        let base = tag
            .split(['-', '_'])
            .next()
            .unwrap_or_default()
            .to_lowercase();
        if let (Some(lang), Some(text)) =
            (LOCALES.into_iter().find(|l| *l == base), dict[key].as_str())
        {
            found.push((tag.contains(['-', '_']), tag, lang, text));
        }
    }
    found.sort();
    let mut by_locale = BTreeMap::new();
    for (_, _, lang, text) in found {
        by_locale
            .entry(lang.to_owned())
            .or_insert_with(|| text.to_owned());
    }
    if !by_locale.contains_key("en") {
        return Err(invalid(format!(
            "notify.users: \"{key}\" needs an English entry in the manifest i18n"
        )));
    }
    Ok(by_locale)
}

pub async fn send(
    st: &AppState,
    id: &str,
    audience: w::NotifyAudience,
    n: w::Notification,
) -> Result<(), HostError> {
    if n.params.len() > MAX_PARAMS
        || n.params
            .iter()
            .any(|(k, v)| k.len() > 64 || v.len() > MAX_TEXT)
    {
        return Err(invalid("notify.users: too many or too long params"));
    }
    if let w::NotifyAudience::Users(u) = &audience
        && u.len() > MAX_USERS
    {
        return Err(invalid(format!("notify.users: at most {MAX_USERS} users")));
    }
    let manifest = st
        .plugins
        .registry
        .get(id)
        .ok_or_else(|| {
            host_err(
                "ERR_NOT_FOUND",
                format!("plugin \"{id}\" has no active registration"),
            )
        })?
        .manifest;
    let (title, body) = (
        table(&manifest, &n.title_key)?,
        table(&manifest, &n.body_key)?,
    );
    for (what, v) in [("url", &n.url), ("image", &n.image)] {
        if let Some(v) = v {
            local_path(what, v)?;
        }
    }
    let mut image = match n.image.as_deref() {
        Some(i) => Some(stored_image(i).ok_or_else(|| {
            invalid("notify.users: image must be a stored image path of this server")
        })?),
        None => None,
    };
    let mut url = n.url;
    if let Some(m) = n.media_id {
        let (_, kind) = media_row(st, m as i32)
            .await
            .ok_or_else(|| host_err("ERR_NOT_FOUND", format!("media {m} not found")))?;
        url.get_or_insert_with(|| media_url(m as i32, kind));
        image.get_or_insert_with(|| poster(m as i32));
    }
    let to = match audience {
        w::NotifyAudience::Users(u) => u.into_iter().map(|u| u as i32).collect(),
        w::NotifyAudience::Recipients(m) => recipients(st, Some(m as i32)).await,
        w::NotifyAudience::Viewers(m) => viewers(st, Some(m as i32)).await,
    };
    let category = format!("{PLUGIN_PREFIX}{id}");
    let to = push::eligible(st, &to, &category)
        .await
        .map_err(|e| host_err("ERR", e.to_string()))?;
    if to.is_empty() {
        return Ok(());
    }
    if !st.plugins.notify.take(id) {
        return Err(host_err(
            "ERR_RATE_LIMITED",
            "notify.users: 10 notifications per hour",
        ));
    }
    let params: Map<String, Value> = n
        .params
        .into_iter()
        .map(|(k, v)| (k, Value::String(v)))
        .collect();
    let url = url.unwrap_or_else(|| "/".into());
    let (shown, hidden) = match image.as_deref() {
        Some(i) => split_by_image(st, to, i).await,
        None => (vec![], to),
    };
    for (to, image) in [(shown, image), (hidden, None)] {
        if to.is_empty() {
            continue;
        }
        push::notify(
            st,
            to,
            Notification {
                category: category.clone(),
                title: Msg::Table {
                    by_locale: title.clone(),
                    params: params.clone(),
                },
                body: Msg::Table {
                    by_locale: body.clone(),
                    params: params.clone(),
                },
                actions: vec![ActionSpec::Open {
                    id: "open",
                    url: url.clone(),
                }],
                url: url.clone(),
                image,
                ttl: DAY,
                urgent: false,
                tag: None,
                always: false,
            },
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use sqlx::PgPool;

    #[sqlx::test(migrations = false)]
    async fn a_season_or_episode_image_follows_its_media(pool: PgPool) {
        crate::db::migrate(&pool).await.unwrap();
        sqlx::raw_sql(
            r#"INSERT INTO users (id, username, "isAdmin", enabled) VALUES (900, 'in', false, true), (901, 'out', false, true);
               INSERT INTO libraries (id, name, "mediaTypes") VALUES (900, 'l', '["series"]');
               INSERT INTO library_user_access ("userId", "libraryId") VALUES (900, 900);
               INSERT INTO media (id, title, type, "libraryId", "folderName") VALUES (900, 'Show', 'series', 900, 'Show');
               INSERT INTO editions (id, "mediaId", family) VALUES (900, 900, 'video');
               INSERT INTO item_groups (id, "mediaId", number) VALUES (900, 900, 1);
               INSERT INTO items (id, "mediaId", "editionId", "groupId", number) VALUES (900, 900, 900, 900, 1);"#,
        )
        .execute(&pool)
        .await
        .unwrap();
        let cfg = crate::config::Config::from_lookup(|_| None);
        let st = AppState::new(pool, cfg, "0123456789abcdef0123456789abcdef");
        for kind in ["season", "episode"] {
            let image = format!("/api/images/{kind}/900");
            let got = split_by_image(&st, vec![900, 901], &image).await;
            assert_eq!(got, (vec![900], vec![901]), "{kind}");
        }
    }

    #[test]
    fn ten_an_hour_per_plugin() {
        let l = Limiter::default();
        assert!((0..10).all(|_| l.take("a")));
        assert!(!l.take("a"));
        assert!(l.take("b"));
    }

    #[test]
    fn texts_come_from_the_manifest_by_base_language() {
        let m = json!({"i18n": {
            "en": {"a.t": "Hi"}, "fr-FR": {"a.t": "Salut FR"}, "fr-CA": {"a.t": "Salut CA"}, "xx": {"a.t": "?"}}});
        let t = table(&m, "a.t").unwrap();
        assert_eq!(t.get("fr").map(String::as_str), Some("Salut CA"));
        assert_eq!(t.len(), 2);
        let m = json!({"i18n": {"fr-FR": {"a.t": "Salut"}, "fr": {"a.t": "Plain"}, "en": {"a.t": "Hi"}}});
        assert_eq!(table(&m, "a.t").unwrap()["fr"], "Plain");
        assert!(table(&m, "a.missing").is_err());
        assert!(table(&json!({"i18n": {"fr": {"a.t": "Salut"}}}), "a.t").is_err());
    }

    #[test]
    fn urls_stay_on_the_server() {
        assert!(local_path("url", "/series/3").is_ok());
        for bad in [
            "//evil.example",
            "/\\evil.example/x",
            "/%2f%2fevil.example",
            "/%5Cevil.example",
            "https://evil.example",
            "series",
            "/a\nb",
        ] {
            assert!(local_path("url", bad).is_err(), "{bad}");
        }
    }
}
