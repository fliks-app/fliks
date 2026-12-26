//! Plex provider and watch-history import (`docs/spec/media-servers.md` rules 8, 11, 30-34).
use super::{
    db::Server,
    emby::text,
    import::{Caches, Plan, Stats, episode_item, movie_item, user_for, write},
};
use crate::outbound::{ITEM_TIMEOUT, LIST_TIMEOUT, TEST_TIMEOUT, base_url, client, error_text};
use chrono::{DateTime, Utc};
use fliks_domain::external_id::{MAX_NUMERIC_ID, Namespace};
use quick_xml::{Reader, escape::unescape, events::Event};
use serde_json::Value;
use sqlx::PgPool;
use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

const PAGE: usize = 500;
/// The server account id of the owner; every other account carries its plex.tv id.
const OWNER: i64 = 1;
const PLEX_TV: &str = "https://plex.tv";
const JSON: &str = "application/json";
/// Metadata type numbers.
const MOVIE: u8 = 1;
const SHOW: u8 = 2;
const EPISODE: u8 = 4;

pub struct Conn {
    base: String,
    token: Option<String>,
}

/// The members of a metadata item the import reads; `viewOffset` and `duration` are milliseconds.
#[derive(Default)]
pub struct Item {
    pub key: String,
    pub episode: bool,
    pub ids: Vec<(Namespace, String)>,
    pub show: Option<String>,
    pub season: Option<i64>,
    pub number: Option<i64>,
    pub duration: f64,
    pub offset: f64,
    pub views: i64,
    pub viewed_at: Option<i64>,
    pub added_at: Option<i64>,
}

fn int(v: &Value) -> Option<i64> {
    text(v)?.parse().ok()
}

/// The namespace and value of a guid: new-agent `tmdb://1`, legacy `com.plexapp.agents.thetvdb://1/2/3?lang=en`.
/// `plex://`, `local://` and unknown agents carry no usable id.
fn guid_id(guid: &str) -> Option<(Namespace, String)> {
    let (agent, rest) = guid.split_once("://")?;
    let id = rest.split(['?', '/']).next()?;
    let (agent, id) = match agent {
        "com.plexapp.agents.hama" => id.split_once('-')?,
        a => (a, id),
    };
    let ns = match agent {
        "tmdb" | "com.plexapp.agents.themoviedb" => Namespace::TMDB,
        "tvdb" | "com.plexapp.agents.thetvdb" => Namespace::TVDB,
        "imdb" | "com.plexapp.agents.imdb" => Namespace::IMDB,
        _ => return None,
    };
    let digits = if ns == Namespace::IMDB {
        id.strip_prefix("tt")?
    } else {
        id
    };
    let numeric = !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit());
    let fits = ns == Namespace::IMDB || id.parse().is_ok_and(|n| (1..=MAX_NUMERIC_ID).contains(&n));
    (numeric && fits).then(|| (ns, id.to_owned()))
}

impl Item {
    pub fn from_json(v: &Value) -> Self {
        let new = v["Guid"].as_array().into_iter().flatten();
        let mut ids: Vec<_> = new
            .filter_map(|g| g["id"].as_str())
            .chain(v["guid"].as_str())
            .filter_map(guid_id)
            .collect();
        ids.sort_by_key(|(ns, _)| {
            [Namespace::TMDB, Namespace::TVDB]
                .iter()
                .position(|n| n == ns)
                .unwrap_or(2)
        });
        Self {
            key: text(&v["ratingKey"]).unwrap_or_default(),
            episode: v["type"] == "episode",
            ids,
            show: text(&v["grandparentRatingKey"]),
            season: int(&v["parentIndex"]),
            number: int(&v["index"]),
            duration: v["duration"].as_f64().unwrap_or(0.0),
            offset: v["viewOffset"].as_f64().unwrap_or(0.0),
            views: int(&v["viewCount"]).unwrap_or(0),
            viewed_at: int(&v["lastViewedAt"]),
            added_at: int(&v["addedAt"]),
        }
    }
}

fn time(secs: Option<i64>) -> Option<DateTime<Utc>> {
    DateTime::from_timestamp(secs?, 0)
}

/// A current offset is a resume point, a re-watch included; `None` for an item never played.
pub fn plan(item: &Item, now: DateTime<Utc>) -> Option<Plan> {
    if item.views == 0 && item.offset <= 0.0 {
        return None;
    }
    Some(Plan {
        position: (item.offset / 1000.0).floor(),
        duration: (item.duration / 1000.0).floor(),
        completed: item.offset <= 0.0,
        hidden: false,
        date: time(item.viewed_at)
            .or_else(|| time(item.added_at))
            .unwrap_or(now),
    })
}

/// `userID` and `accessToken` (and name) of the `SharedServer` elements of plex.tv's XML.
fn shared_users(xml: &str) -> Result<Vec<(i64, String, String)>, String> {
    let bad = |e: &dyn std::fmt::Display| format!("Response is not XML: {e}");
    let mut reader = Reader::from_str(xml);
    let (mut out, mut container) = (vec![], false);
    loop {
        let e = match reader
            .read_event()
            .map_err(|e| bad(&fliks_domain::xml::reason(e)))?
        {
            Event::Start(e) | Event::Empty(e) => e,
            Event::Eof if container => return Ok(out),
            Event::Eof => return Err("Response is not a MediaContainer".into()),
            _ => continue,
        };
        container |= e.local_name().as_ref() == "MediaContainer";
        if e.local_name().as_ref() != "SharedServer" {
            continue;
        }
        let (mut id, mut name, mut token) = (None, String::new(), None);
        for a in e.attributes() {
            let a = a.map_err(|e| bad(&e))?;
            let value = unescape(&a.value).map_err(|e| bad(&e))?.into_owned();
            match a.key.as_ref() {
                "userID" => id = value.parse().ok(),
                "username" => name = value,
                "accessToken" => token = Some(value),
                _ => {}
            }
        }
        if let (Some(id), Some(token)) = (id, token) {
            out.push((id, name, token));
        }
    }
}

impl Conn {
    pub fn new(url: &str, token: Option<&str>) -> Self {
        Self {
            base: base_url(url, false),
            token: token.map(Into::into),
        }
    }

    async fn send(
        &self,
        url: String,
        accept: &str,
        page: Option<usize>,
        timeout: Duration,
    ) -> Result<String, String> {
        let mut rb = client()
            .get(url)
            .timeout(timeout)
            .header("Accept", accept)
            .header("X-Plex-Client-Identifier", "fliks");
        if let Some(t) = &self.token {
            rb = rb.header("X-Plex-Token", t);
        }
        if let Some(start) = page {
            rb = rb
                .header("X-Plex-Container-Start", start)
                .header("X-Plex-Container-Size", PAGE);
        }
        let res = rb.send().await.map_err(error_text)?;
        if !res.status().is_success() {
            return Err(format!(
                "Request failed with status code {}",
                res.status().as_u16()
            ));
        }
        res.text().await.map_err(error_text)
    }

    /// The `MediaContainer` of a server route.
    async fn get(
        &self,
        path: &str,
        page: Option<usize>,
        timeout: Duration,
    ) -> Result<Value, String> {
        let body = self
            .send(format!("{}{path}", self.base), JSON, page, timeout)
            .await?;
        let mut v: Value =
            serde_json::from_str(&body).map_err(|e| format!("Response is not JSON: {e}"))?;
        match v.get_mut("MediaContainer") {
            Some(c) if c.is_object() => Ok(c.take()),
            _ => Err("Not a Plex server".into()),
        }
    }

    /// Every entry of the paged list `name` at `path`.
    async fn all(&self, path: &str, name: &str) -> Result<Vec<Value>, String> {
        let mut out: Vec<Value> = vec![];
        loop {
            let mut c = self.get(path, Some(out.len()), LIST_TIMEOUT).await?;
            let Value::Array(page) = c[name].take() else {
                return Ok(out);
            };
            let total = int(&c["totalSize"]);
            let last = page.is_empty();
            out.extend(page);
            // No `totalSize` means the server answered the whole list at once.
            if last || total.is_none_or(|t| out.len() as i64 >= t) {
                return Ok(out);
            }
        }
    }

    /// `{ok, message}` of `testConnection`; the library list needs a valid token, `/identity` does not.
    pub async fn test(&self) -> (bool, String) {
        match self.get("/library/sections", None, TEST_TIMEOUT).await {
            Ok(_) => (true, "Connected to Plex".into()),
            Err(e) => (false, e),
        }
    }

    pub async fn refresh_library(&self) -> Result<(), String> {
        let url = format!("{}/library/sections/all/refresh", self.base);
        self.send(url, JSON, None, ITEM_TIMEOUT).await.map(drop)
    }

    /// The items of one type in every library of `section_type` this token sees.
    async fn items(
        &self,
        sections: &[Value],
        section_type: &str,
        kind: u8,
    ) -> Result<Vec<Item>, String> {
        let mut out = vec![];
        for s in sections.iter().filter(|s| s["type"] == section_type) {
            let Some(key) = int(&s["key"]) else { continue };
            let path = format!("/library/sections/{key}/all?type={kind}&includeGuids=1");
            out.extend(
                self.all(&path, "Metadata")
                    .await?
                    .iter()
                    .map(Item::from_json),
            );
        }
        Ok(out)
    }

    /// Movies and episodes with this token's watch state.
    /// ponytail: reads whole libraries per user; filter server-side if large ones prove too slow.
    async fn videos(&self) -> Result<(Vec<Value>, Vec<Item>), String> {
        let c = self.get("/library/sections", None, LIST_TIMEOUT).await?;
        let sections = c["Directory"].as_array().cloned().unwrap_or_default();
        let mut out = self.items(&sections, "movie", MOVIE).await?;
        out.extend(self.items(&sections, "show", EPISODE).await?);
        Ok((sections, out))
    }

    /// What the server's play history holds for an account: completed plays only, newest first.
    async fn history(
        &self,
        account: i64,
        library: &HashMap<&str, &Item>,
    ) -> Result<Vec<Item>, String> {
        let path = format!("/status/sessions/history/all?accountID={account}&sort=viewedAt%3Adesc");
        let mut seen = HashSet::new();
        Ok(self
            .all(&path, "Metadata")
            .await?
            .iter()
            .filter(|h| h["type"] == "movie" || h["type"] == "episode")
            .filter_map(|h| {
                let key = text(&h["ratingKey"])?;
                if !seen.insert(key.clone()) {
                    return None;
                }
                let known = library.get(key.as_str());
                Some(Item {
                    episode: h["type"] == "episode",
                    ids: known.map(|i| i.ids.clone()).unwrap_or_default(),
                    show: known.and_then(|i| i.show.clone()),
                    season: known.and_then(|i| i.season),
                    number: known.and_then(|i| i.number),
                    duration: known.map_or(0.0, |i| i.duration),
                    views: 1,
                    viewed_at: int(&h["viewedAt"]),
                    key,
                    ..Item::default()
                })
            })
            .collect())
    }
}

async fn machine_id(conn: &Conn) -> Result<String, String> {
    let identity = conn.get("/identity", None, ITEM_TIMEOUT).await?;
    identity["machineIdentifier"]
        .as_str()
        .filter(|m| !m.is_empty() && m.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
        .map(Into::into)
        .ok_or_else(|| "no machineIdentifier".into())
}

/// Each shared user's own server token; plex.tv is the only source of them.
async fn shared(
    conn: &Conn,
    plex_tv: &str,
    machine: &str,
) -> Result<Vec<(i64, String, String)>, String> {
    let url = format!(
        "{}/api/servers/{machine}/shared_servers",
        plex_tv.trim_end_matches('/')
    );
    shared_users(
        &conn
            .send(url, "application/xml", None, ITEM_TIMEOUT)
            .await?,
    )
}

/// Imports the owner's and every account's history; an account or library listing failure is the error.
/// An account without a token of its own gets its watched items from the play history.
pub async fn import_server(
    db: &PgPool,
    server: &Server,
    plex_tv: Option<&str>,
) -> Result<Stats, String> {
    let conn = Conn::new(&server.url, server.api_key.as_deref());
    let listed = conn
        .get("/accounts", None, ITEM_TIMEOUT)
        .await
        .map_err(|e| format!("listUsers failed: {e}"))?;
    let mut accounts: Vec<(i64, String)> = listed["Account"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| {
            Some((
                int(&a["id"])?,
                a["name"].as_str().unwrap_or_default().into(),
            ))
        })
        .filter(|(id, _)| *id > 0)
        .collect();
    let machine = machine_id(&conn)
        .await
        .map_err(|e| format!("listUsers failed: {e}"))?;
    let mut stats = Stats::default();
    let tokens = shared(&conn, plex_tv.unwrap_or(PLEX_TV), &machine)
        .await
        .unwrap_or_else(|e| {
            tracing::warn!("watch-history import: plex.tv users: {e}");
            stats
                .errors
                .push(format!("Other users' resume points skipped, plex.tv: {e}"));
            vec![]
        });
    for (id, name, _) in &tokens {
        if !accounts.iter().any(|(a, _)| a == id) {
            accounts.push((*id, name.clone()));
        }
    }
    let (sections, library) = conn
        .videos()
        .await
        .map_err(|e| format!("listItems failed: {e}"))?;
    let shows: HashMap<String, Vec<(Namespace, String)>> = conn
        .items(&sections, "show", SHOW)
        .await
        .map_err(|e| format!("listItems failed: {e}"))?
        .into_iter()
        .map(|s| (s.key, s.ids))
        .collect();
    let by_key: HashMap<&str, &Item> = library.iter().map(|i| (i.key.as_str(), i)).collect();
    let mut caches = Caches::default();
    for (account, name) in &accounts {
        // The owner is id 1 on every server: its mapping must not follow the row to another one.
        let external = if *account == OWNER {
            format!("{machine}:{account}")
        } else {
            account.to_string()
        };
        let Some(user) = user_for(db, server, &external, name, &mut stats).await else {
            continue;
        };
        let own;
        let items = if *account == OWNER {
            Ok(&library)
        } else if let Some((_, _, token)) = tokens.iter().find(|(id, ..)| id == account) {
            own = Conn::new(&server.url, Some(token))
                .videos()
                .await
                .map(|v| v.1);
            own.as_ref()
        } else {
            own = conn.history(*account, &by_key).await;
            own.as_ref()
        };
        let items = match items {
            Ok(items) => items,
            Err(e) => {
                tracing::warn!("watch-history import: user \"{name}\": {e}");
                stats.errors.push(format!("user \"{name}\": {e}"));
                continue;
            }
        };
        for item in items {
            let Some(p) = plan(item, Utc::now()) else {
                continue;
            };
            match apply(db, user, item, &p, &shows, &mut caches).await {
                Ok(true) => stats.imported += 1,
                Ok(false) => stats.skipped += 1,
                Err(e) => {
                    tracing::warn!(error = %e, "watch-history import: item \"{}\"", item.key);
                    stats.errors.push(format!("item {}: {e}", item.key));
                }
            }
        }
    }
    Ok(stats)
}

/// `true` when a row was written, `false` for an unmatched item or one Fliks played more recently.
async fn apply(
    db: &PgPool,
    user: i32,
    item: &Item,
    p: &Plan,
    shows: &HashMap<String, Vec<(Namespace, String)>>,
    caches: &mut Caches,
) -> sqlx::Result<bool> {
    let found = if item.episode {
        let ids = item.show.as_ref().and_then(|s| shows.get(s));
        match (ids, item.season, item.number) {
            (Some(ids), Some(season), Some(number)) => {
                episode_item(db, caches, ids, season, number).await?
            }
            _ => None,
        }
    } else {
        movie_item(db, caches, &item.ids).await?
    };
    match found {
        Some(found) => write(db, user, found, p).await,
        None => Ok(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn guids_new_and_legacy() {
        let id = |g| guid_id(g);
        let is = |ns, v: &str| Some((ns, v.to_owned()));
        assert_eq!(id("tmdb://603"), is(Namespace::TMDB, "603"));
        assert_eq!(id("imdb://tt0133093"), is(Namespace::IMDB, "tt0133093"));
        assert_eq!(
            id("com.plexapp.agents.themoviedb://603?lang=en"),
            is(Namespace::TMDB, "603")
        );
        assert_eq!(
            id("com.plexapp.agents.thetvdb://121361/1/2?lang=en"),
            is(Namespace::TVDB, "121361")
        );
        assert_eq!(
            id("com.plexapp.agents.hama://tvdb-79824/1/2?lang=en"),
            is(Namespace::TVDB, "79824")
        );
        for none in [
            "plex://movie/5d7768",
            "local://12",
            "com.plexapp.agents.none://abc",
            "com.plexapp.agents.hama://anidb-22/1/2",
            "tmdb://abc",
            "tmdb://0",
            "imdb://123",
        ] {
            assert_eq!(id(none), None, "{none}");
        }
    }

    #[test]
    fn an_offset_is_a_resume_point() {
        let now = DateTime::from_timestamp(9, 0).unwrap();
        let p = |v| plan(&Item::from_json(&v), now);
        assert!(p(json!({})).is_none());
        let seen = p(json!({"viewCount": 2, "duration": 5_400_500, "lastViewedAt": 7})).unwrap();
        assert!(seen.completed);
        assert_eq!(
            (seen.position, seen.duration, seen.date.timestamp()),
            (0.0, 5400.0, 7)
        );
        let rewatch = p(json!({"viewCount": 1, "viewOffset": 61_999, "addedAt": 3})).unwrap();
        assert!(!rewatch.completed && !rewatch.hidden);
        assert_eq!((rewatch.position, rewatch.date.timestamp()), (61.0, 3));
    }

    #[test]
    fn shared_servers_xml() {
        let xml = r#"<?xml version="1.0"?><MediaContainer>
            <SharedServer id="1" userID="42" username="a &amp; b" accessToken="t"><Section key="1"/></SharedServer>
            <SharedServer id="2" userID="43" username="no-token"/></MediaContainer>"#;
        assert_eq!(
            shared_users(xml).unwrap(),
            vec![(42, "a & b".to_owned(), "t".to_owned())]
        );
        assert!(shared_users(r#"{"errors":[]}"#).is_err());
    }
}
