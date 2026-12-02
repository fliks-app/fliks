//! Core-driven acquisition (`plugins.md` section K): the core asks every provider to search, ranks the
//! answers and asks the best one's provider to grab.
use super::journal::{self, Event, Kind, Tally};
use super::queue::Grab;
use super::{self as acquisition, picker};
use crate::ingest::KeyedLocks;
use crate::plugins::imports::host_err;
use crate::plugins::runtime::fliks::plugin::types as t;
use crate::plugins::runtime::{CallError, HostError, State};
use crate::plugins::{HttpRequest, Plugins, Principal, events, units};
use crate::state::AppState;
use crate::sync::MutexExt;
use chrono::{DateTime, Utc};
use fliks_domain::release::parsing::attributes::parse_revision;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Semaphore;

/// Releases tried for one media, best first, before it is given up for this pass.
const TRIES: usize = 3;
const PAGE: u32 = 200;
/// Calls of the sweeps a provider sees at once: the http lane has 4 instances, the rest stays free for users.
const CALLS_PER_PROVIDER: usize = 2;
/// A media whose providers were busy or whose check failed is asked again after this, at most `RETRIES` times.
const RETRY_DELAY: Duration = Duration::from_secs(30);
const RETRIES: u8 = 5;
/// A cooldown further away than this is not waited for: the hourly tick covers the rest.
const MAX_COOLDOWN: chrono::Duration = chrono::Duration::hours(24);

/// The targets of a media a request names (`plugins.md` rule 66).
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Scope {
    /// Every wanted target.
    #[default]
    All,
    Only(Vec<Pick>),
}

/// A unit as the core reads it: a video season and episode, a comic issue's kind and number, or an
/// audio item (a podcast episode), which only a target names.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Unit {
    Video(Option<u32>, Option<u32>),
    Issue(String, String),
    Item(u32),
}

impl Unit {
    /// `unit` read in the grammar of `family`; none is the whole work, and only video and comics have units.
    fn of(family: t::Family, unit: Option<&t::UnitRef>) -> Result<Option<Self>, HostError> {
        let Some(u) = unit else { return Ok(None) };
        Ok(Some(match family {
            t::Family::Video => {
                let (group, number) = units::video(Some(u))?;
                Self::Video(group, number)
            }
            t::Family::Image => {
                let issue = super::comic::expected(u)?;
                Self::Issue(issue.kind, issue.number)
            }
            _ => {
                return Err(host_err(
                    "ERR_VALIDATION",
                    "only a video or comic ask has a unit",
                ));
            }
        }))
    }
}

impl Unit {
    /// The unit of a target: an audio one is its item, the others as `of` reads them.
    fn of_target(tg: &t::Target) -> Result<Option<Self>, HostError> {
        let unit = tg.scope.first();
        if tg.family != t::Family::Audio {
            return Self::of(tg.family, unit.map(|u| &u.ref_));
        }
        match unit {
            None => Ok(None),
            Some(u) => u
                .item_id
                .map(|i| Some(Self::Item(i)))
                .ok_or_else(|| host_err("ERR_VALIDATION", "an audio unit names no item")),
        }
    }
}

/// A request for the targets of one family (none: any) whose unit is the ask's.
#[derive(Clone, Debug, PartialEq)]
pub struct Pick {
    family: Option<t::Family>,
    unit: Option<Unit>,
}

impl Pick {
    /// `read` is the family whose grammar the media's units follow, whatever family the ask names.
    pub fn of(
        read: t::Family,
        family: Option<t::Family>,
        unit: Option<&t::UnitRef>,
    ) -> Result<Self, HostError> {
        Ok(Self {
            family,
            unit: Unit::of(read, unit)?,
        })
    }

    /// No unit names the whole-work target only, never a series' episodes or a comic's issues.
    fn admits(&self, tg: &t::Target) -> bool {
        self.family.is_none_or(|f| f == tg.family)
            && Unit::of_target(tg).is_ok_and(|u| u == self.unit)
    }
}

impl Scope {
    /// The one target `tg` is; a unit the core does not read leaves its whole media.
    fn target(tg: &t::Target) -> Self {
        match Unit::of_target(tg) {
            Ok(unit) => Self::Only(vec![Pick {
                family: Some(tg.family),
                unit,
            }]),
            Err(_) => Self::All,
        }
    }

    fn merge(&mut self, other: Scope) {
        match (&mut *self, other) {
            (Scope::All, _) => {}
            (s, Scope::All) => *s = Scope::All,
            (Scope::Only(a), Scope::Only(b)) => {
                for p in b {
                    if !a.contains(&p) {
                        a.push(p);
                    }
                }
            }
        }
    }

    fn admits(&self, tg: &t::Target) -> bool {
        match self {
            Scope::All => true,
            Scope::Only(picks) => picks.iter().any(|p| p.admits(tg)),
        }
    }
}

/// A media waiting for a request sweep: the retries it has had and what it was asked for.
struct Entry {
    retries: u8,
    scope: Scope,
}

/// Media waiting for a request sweep.
#[derive(Default)]
struct Queue {
    pending: BTreeMap<u32, Entry>,
    running: bool,
}

impl Queue {
    fn add(&mut self, media: u32, retries: u8, scope: Scope) {
        match self.pending.entry(media) {
            std::collections::btree_map::Entry::Vacant(v) => {
                v.insert(Entry { retries, scope });
            }
            std::collections::btree_map::Entry::Occupied(mut o) => {
                let e = o.get_mut();
                e.retries = e.retries.min(retries);
                e.scope.merge(scope);
            }
        }
    }

    fn take(&mut self, n: usize) -> Vec<(u32, Entry)> {
        let ids: Vec<u32> = self.pending.keys().copied().take(n).collect();
        ids.into_iter()
            .filter_map(|m| self.pending.remove(&m).map(|e| (m, e)))
            .collect()
    }
}

/// What keeps concurrent sweeps from piling onto one provider or one media (`plugins.md` rule 66).
#[derive(Default)]
pub struct Sweeps {
    /// Held from a media's in-flight check to its grab.
    pub claims: KeyedLocks<i32>,
    slots: Mutex<HashMap<String, Arc<Semaphore>>>,
    queue: Mutex<Queue>,
    /// The targets of a media asked again at an instant: one timer per media and instant.
    wakes: Mutex<HashMap<(u32, DateTime<Utc>), Scope>>,
}

impl Sweeps {
    fn slots_of(&self, provider: &str) -> Arc<Semaphore> {
        self.slots
            .lock_clean()
            .entry(provider.to_owned())
            .or_insert_with(|| Arc::new(Semaphore::new(CALLS_PER_PROVIDER)))
            .clone()
    }
}

/// How a grab is asked: by a user (`manual`), superseding the unit's open transfers (`replace`), or on the
/// release a user picked (`pick`: its provider and listing) instead of a search.
#[derive(Debug, Default)]
pub struct Ask {
    pub manual: bool,
    pub replace: bool,
    pub pick: Option<(String, Value)>,
    replacement_media: Option<u32>,
    old_queue_id: Option<i32>,
    authority: Option<crate::http::auth::ApiAuthed>,
}

impl Ask {
    pub async fn authorize_replacement(
        &mut self,
        st: &AppState,
        caller: &crate::http::auth::ApiAuthed,
        media: u32,
        old_queue_id: Option<i32>,
    ) -> Result<(), crate::http::AppError> {
        permitted(&st.db, caller, media).await?;
        self.authority = Some(caller.clone());
        self.replacement_media = Some(media);
        self.old_queue_id = old_queue_id;
        Ok(())
    }

    /// Rechecked at dispatch and after the grab on the caller as it is now: a grant, the account,
    /// the session, the key or the library may be gone since the request.
    async fn check_scope(
        &self,
        db: &sqlx::PgPool,
        media: u32,
    ) -> Result<(), crate::http::AppError> {
        let gone = || crate::http::AppError::forbidden("Forbidden resource");
        let caller = self.authority.as_ref().ok_or_else(gone)?;
        let now = caller.reload(db).await?.ok_or_else(gone)?;
        permitted(db, &now, media).await
    }
}

/// A replace needs both grants and the media's library.
async fn permitted(
    db: &sqlx::PgPool,
    caller: &crate::http::auth::ApiAuthed,
    media: u32,
) -> Result<(), crate::http::AppError> {
    use crate::http::auth::Caller;
    use fliks_domain::acl::{Action, Subject};
    caller.require(Action::Grab, Subject::Media)?;
    caller.require(Action::Manage, Subject::Queue)?;
    let vis = crate::libraries::visibility(db, caller).await?;
    crate::libraries::assert_media_visible(db, media as i32, &vis, caller.kinds()).await
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// Grabbed from this provider.
    Grabbed(String),
    /// The new grab succeeded, but the old transfer was retained for safe manual follow-up.
    Partial {
        provider: String,
        retained: Option<i32>,
        reason: String,
    },
    /// Searched, nothing worth grabbing (or every grab failed).
    NoRelease,
    /// A provider had no room: nothing was grabbed and a retry is due.
    Busy,
    /// Every provider that could answer was cooling: the media is asked again at that instant.
    Cooling(DateTime<Utc>),
    /// The in-flight check failed: nothing was grabbed and a retry is due.
    Error(String),
    /// A provider did not answer its grab in time: it may have added the release, so the target is left alone.
    TimedOut(String),
    /// Nothing asked: no profile, already satisfied, in flight, no provider.
    Skipped(&'static str),
}

/// What a provider offers: its eligible releases, in its own order.
type Offer = (String, Vec<Value>);

/// A release a provider would grab: no rejection, allowed, not blocklisted.
pub(super) fn clean(r: &Value) -> bool {
    r["rejections"].as_array().is_none_or(Vec::is_empty)
        && r["allowed"] != false
        && r["blocklisted"] != true
}

/// The releases a provider would grab.
fn eligible(list: &Value) -> Vec<Value> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter(|r| clean(r))
        .take(TRIES)
        .cloned()
        .collect()
}

/// Every offer's releases by rank then custom-format score; the stable sort keeps the offers' order
/// (provider order) on a tie.
fn merge(offers: Vec<Offer>) -> Vec<(String, Value)> {
    let mut all: Vec<(String, Value)> = offers
        .into_iter()
        .flat_map(|(p, rs)| rs.into_iter().map(move |r| (p.clone(), r)))
        .collect();
    let key = |r: &Value| {
        let revision = r["title"].as_str().map(parse_revision);
        (
            r["rank"].as_i64(),
            r["customFormatScore"].as_i64(),
            revision,
        )
    };
    all.sort_by_key(|(_, r)| std::cmp::Reverse(key(r)));
    all
}

fn level(tg: &t::Target) -> &'static str {
    match tg.scope.first() {
        None => "work",
        Some(u) if u.item_id.is_some() => "item",
        Some(_) => "group",
    }
}

/// A picker route with the target's ids in place of its parameters.
fn path(tpl: &str, tg: &t::Target) -> String {
    let unit = tg.scope.first();
    let id = |v: Option<u32>| v.unwrap_or_default().to_string();
    tpl.replace(":groupId", &id(unit.and_then(|u| u.group_id)))
        .replace(":itemId", &id(unit.and_then(|u| u.item_id)))
        .replace(":id", &tg.media_id.to_string())
}

/// When the target is searched again: the retry delay when busy, the cooldown, else the next sweep.
fn next_search(
    out: &Outcome,
    cooling: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
    interval_minutes: i64,
) -> Option<DateTime<Utc>> {
    let by_interval = now + chrono::Duration::minutes(interval_minutes);
    match out {
        Outcome::Grabbed(_) | Outcome::Partial { .. } => None,
        Outcome::Busy => Some(now + chrono::Duration::from_std(RETRY_DELAY).unwrap_or_default()),
        Outcome::Cooling(at) => Some((*at).min(now + MAX_COOLDOWN)),
        _ => Some(cooling.unwrap_or(by_interval)),
    }
}

/// A cooling provider is waited for.
fn note_failure(tally: &mut Tally, e: &RouteError) {
    if let RouteError::Cooling(at) = e {
        tally.cool(*at);
    }
}

/// Why a route call to a provider failed.
pub enum RouteError {
    Unavailable,
    /// The provider's lane had no room.
    Busy,
    /// The provider did not answer within its deadline.
    TimedOut,
    /// The provider refused the grab: another one of the title is already under way.
    InFlight,
    /// The provider answered 503 with the instant its indexers are ready again.
    Cooling(DateTime<Utc>),
    Failed(String),
}

/// A 503 body `{"error":{"cooldownUntil":"<RFC 3339>"}}`.
fn cooldown_until(body: &[u8]) -> Option<DateTime<Utc>> {
    let v: Value = serde_json::from_slice(body).ok()?;
    DateTime::parse_from_rfc3339(v["error"]["cooldownUntil"].as_str()?)
        .ok()
        .map(|d| d.with_timezone(&Utc))
}

/// A 409 whose error key ends in `already_in_flight`.
fn is_in_flight(body: &[u8]) -> bool {
    serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|v| {
            v["error"]["key"]
                .as_str()
                .map(|k| k.ends_with(".already_in_flight"))
        })
        .unwrap_or(false)
}

impl RouteError {
    /// A search that may answer later: the lane was full, the provider is not running or did not answer in time.
    fn is_transient(&self) -> bool {
        matches!(self, Self::Busy | Self::Unavailable | Self::TimedOut)
    }
}

impl std::fmt::Display for RouteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable => f.write_str("provider not running"),
            Self::Busy => f.write_str("provider busy"),
            Self::TimedOut => f.write_str("provider timed out"),
            Self::InFlight => f.write_str("a grab is already in flight"),
            Self::Cooling(at) => write!(f, "provider cooling until {at}"),
            Self::Failed(m) => f.write_str(m),
        }
    }
}

impl Plugins {
    pub async fn call_route(
        &self,
        id: &str,
        method: &str,
        path: String,
        query: Vec<(String, String)>,
        body: Value,
    ) -> Result<Value, RouteError> {
        let rt = self
            .rt(id)
            .filter(|r| r.state() == State::Ready)
            .ok_or(RouteError::Unavailable)?;
        let req = HttpRequest {
            method: method.into(),
            path,
            query,
            body: serde_json::to_vec(&body).unwrap_or_default(),
            principal: Principal::System,
        };
        let res = rt.http(req, false).await.map_err(|e| match e {
            CallError::Timeout => RouteError::TimedOut,
            e if e.is_saturated() => RouteError::Busy,
            e => RouteError::Failed(format!("{e:?}")),
        })?;
        if !(200..300).contains(&res.status) {
            if res.status == 409 && is_in_flight(&res.body) {
                return Err(RouteError::InFlight);
            }
            if res.status == 503
                && let Some(at) = cooldown_until(&res.body)
            {
                return Err(RouteError::Cooling(at));
            }
            return Err(RouteError::Failed(format!(
                "status {}: {}",
                res.status,
                String::from_utf8_lossy(&res.body)
            )));
        }
        if res.body.is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_slice(&res.body)
            .map_err(|e| RouteError::Failed(format!("malformed JSON from {id}: {e}")))
    }

    /// A sweep's call to a provider, one of at most `CALLS_PER_PROVIDER` at a time.
    async fn sweep_call(
        &self,
        id: &str,
        method: &str,
        path: String,
        query: Vec<(String, String)>,
        body: Value,
    ) -> Result<Value, RouteError> {
        let _slot = self.sweeps.slots_of(id).acquire_owned().await;
        self.call_route(id, method, path, query, body).await
    }

    /// Searches, ranks across providers and grabs the best release of one target; `manual` when a user asked.
    /// The outcome of a search is journaled on the target's unit.
    pub async fn acquire(&self, tg: &t::Target, manual: bool) -> Outcome {
        self.acquire_with(
            tg,
            &Ask {
                manual,
                ..Ask::default()
            },
        )
        .await
    }

    pub async fn acquire_with(&self, tg: &t::Target, ask: &Ask) -> Outcome {
        if ask.replace {
            let refused = if ask.replacement_media != Some(tg.media_id) {
                Some("not authorized for this media".to_owned())
            } else {
                ask.check_scope(&self.db, tg.media_id)
                    .await
                    .err()
                    .map(|e| e.to_string())
            };
            if let Some(why) = refused {
                tracing::info!(
                    "acquisition: replace of media {} refused: {why}",
                    tg.media_id
                );
                return Outcome::Error("authorization_changed".into());
            }
        }
        let mut tally = Tally::default();
        // Held until the search is journaled, so the unit never shows neither searching nor searched.
        let mut searching = None;
        let out = self
            .search_and_grab(tg, ask, &mut tally, &mut searching)
            .await;
        if tally.searched || matches!(out, Outcome::Partial { .. }) {
            self.remember(tg, &out, &tally).await;
        }
        out
    }

    async fn remember(&self, tg: &t::Target, out: &Outcome, tally: &Tally) {
        let outcome = match out {
            Outcome::Grabbed(_) => "grabbed",
            Outcome::Partial { .. } => "partial",
            Outcome::NoRelease => "none",
            Outcome::Busy | Outcome::Cooling(_) => "busy",
            Outcome::TimedOut(_) => "timed_out",
            Outcome::Skipped(_) | Outcome::Error(_) => return,
        };
        let next_at = next_search(
            out,
            tally.cooling,
            Utc::now(),
            self.sweep_interval_minutes().await,
        );
        let family = fliks_domain::media::family::Family::from(tg.family);
        let unit = tg.scope.first().map_or((None, None), |u| {
            (u.group_id.map(|n| n as i32), u.item_id.map(|n| n as i32))
        });
        let mut data = journal::search_data(outcome, tally, next_at);
        if let Outcome::Partial {
            provider,
            retained,
            reason,
        } = out
        {
            data["replacement"] =
                json!({"provider": provider, "retainedQueueId": retained, "reason": reason});
        }
        let e = Event {
            media: tg.media_id as i32,
            unit,
            family: Some(family.as_str()),
            language: tg.language.as_deref().unwrap_or_default(),
            kind: Kind::Search,
            queue: None,
            data,
        };
        journal::record_search(&self.db, e).await;
        if let Outcome::Cooling(at) = out {
            self.wake_at(tg, *at);
        }
    }

    /// Asks the target `tg` again at `at` (capped), once per media and instant.
    fn wake_at(&self, tg: &t::Target, at: DateTime<Utc>) {
        let Some(app) = self.app() else { return };
        let (media, at) = (tg.media_id, at.min(Utc::now() + MAX_COOLDOWN));
        let scope = Scope::target(tg);
        match self.sweeps.wakes.lock_clean().entry((media, at)) {
            std::collections::hash_map::Entry::Occupied(mut o) => {
                o.get_mut().merge(scope);
                return;
            }
            std::collections::hash_map::Entry::Vacant(v) => v.insert(scope),
        };
        let delay = (at - Utc::now()).to_std().unwrap_or_default();
        let (me, st) = (app.plugins.clone(), app.clone());
        tokio::spawn(async move {
            tokio::time::sleep(delay).await;
            let due = me.sweeps.wakes.lock_clean().remove(&(media, at));
            if let Some(scope) = due {
                me.enqueue(&st, vec![(media, 0, scope)]);
            }
        });
    }

    /// Asks every route's search for `tg`: the offers by provider, and whether one had no room.
    async fn search(
        &self,
        tg: &t::Target,
        ask: &Ask,
        routes: &[(String, String, Option<String>)],
        tally: &mut Tally,
        searching: &mut Option<events::SearchGuard>,
    ) -> (Vec<Offer>, bool) {
        let Some(app) = self.app() else {
            return (vec![], false);
        };
        let numbers = tg
            .scope
            .first()
            .filter(|_| tg.kind == "series")
            .map_or((None, None), |u| {
                (u.ref_.group.map(i64::from), u.ref_.number.map(|n| n as i64))
            });
        let ids = tg
            .scope
            .first()
            .map_or((None, None), |u| (u.group_id, u.item_id));
        *searching = Some(events::SearchGuard::begin(app, tg.media_id as i32, ids, numbers).await);
        let mut query = vec![(
            "family".to_owned(),
            fliks_domain::media::family::Family::from(tg.family)
                .as_str()
                .to_owned(),
        )];
        query.extend(tg.language.clone().map(|l| ("language".to_owned(), l)));
        if ask.replace {
            query.push(("replace".to_owned(), "1".to_owned()));
        }
        let searched = routes.iter().map(|(id, search, _)| async {
            let r = self
                .sweep_call(id, "GET", search.clone(), query.clone(), Value::Null)
                .await;
            (id.clone(), r)
        });
        tally.searched = true;
        let (mut offers, mut busy) = (vec![], false);
        for (id, r) in futures_util::future::join_all(searched).await {
            match r {
                Ok(list) => {
                    tally.count(&list);
                    offers.push((id, eligible(&list)));
                }
                Err(e) => {
                    busy |= e.is_transient();
                    note_failure(tally, &e);
                    tracing::warn!(
                        "acquisition: search of \"{}\" at \"{id}\" failed: {e}",
                        tg.title
                    );
                }
            }
        }
        (offers, busy)
    }

    async fn search_and_grab(
        &self,
        tg: &t::Target,
        ask: &Ask,
        tally: &mut Tally,
        searching: &mut Option<events::SearchGuard>,
    ) -> Outcome {
        if tg
            .want
            .as_ref()
            .is_none_or(|w| w.decision == t::WantDecision::Skip)
        {
            return Outcome::Skipped("no want");
        }
        // Only video units are whole numbers the host matches: any other kind asks for the whole media.
        let unit = tg
            .scope
            .first()
            .map(|u| &u.ref_)
            .filter(|_| tg.kind == "series");
        let Some(app) = self.app() else {
            return Outcome::Skipped("not ready");
        };
        // The claim spans the in-flight check and the grab, so two sweeps never grab one media twice.
        let _claim = self.sweeps.claims.lock(tg.media_id as i32).await;
        // A replace reads its old transfer before the grab, so the new one is never it.
        let old = if ask.replace {
            match super::queue::replacement_row(&self.db, tg, ask.old_queue_id).await {
                Ok(row) => row,
                Err(e) => {
                    tracing::warn!("acquisition: reading the replaced transfer failed: {e}");
                    return Outcome::Error("old_transfer_unreadable".into());
                }
            }
        } else {
            match events::in_flight(app, "", tg.media_id as i32, unit).await {
                Ok(v) if v.is_empty() => None,
                Ok(_) => return Outcome::Skipped("in flight"),
                Err(e) => {
                    tracing::warn!(
                        "acquisition: in-flight check of \"{}\" failed: {}",
                        tg.title,
                        e.message
                    );
                    return Outcome::Error(e.message);
                }
            }
        };
        let lvl = level(tg);
        let mut routes = vec![];
        for id in self.eligible(&tg.kind) {
            let r = self.registry.release_picker_of(&id);
            let r = r.as_ref().map(|r| &r[tg.kind.as_str()][lvl]);
            if let Some(s) = r.and_then(|r| r["search"].as_str()) {
                let g = r.and_then(|r| r["grab"].as_str());
                routes.push((id, path(s, tg), g.map(|g| path(g, tg))));
            }
        }
        if let Some((id, _)) = &ask.pick {
            routes.retain(|r| &r.0 == id);
        }
        if routes.is_empty() {
            return Outcome::Skipped("no provider");
        }
        let (offers, busy) = match &ask.pick {
            Some((id, release)) => ((vec![(id.clone(), vec![release.clone()])]), false),
            None => self.search(tg, ask, &routes, tally, searching).await,
        };
        let mut busy = busy;
        for (id, release) in merge(offers).into_iter().take(TRIES) {
            let Some(grab) = routes.iter().find(|r| r.0 == id).and_then(|r| r.2.clone()) else {
                continue;
            };
            // The claim wait and the search can outlast the caller's authority.
            if ask.replace
                && let Err(e) = ask.check_scope(&self.db, tg.media_id).await
            {
                tracing::info!(
                    "acquisition: replace of media {} refused before its grab: {e}",
                    tg.media_id
                );
                return Outcome::Error("authorization_changed".into());
            }
            let body = json!({
                "downloadUrl": release["downloadUrl"],
                "sourceTitle": release["title"],
                "sourceId": release["sourceId"],
                "infoUrl": release["infoUrl"],
                "force": release["force"] == true,
                "family": fliks_domain::media::family::Family::from(tg.family).as_str(),
                "language": tg.language,
                "method": if ask.manual { "manual" } else { "auto" },
            });

            // A one-item target (track, issue) or a book want is held for the queue row the grab leads to.
            let held = match tg.scope.as_slice() {
                [u] if tg.kind != "series" => Grab {
                    items: u.item_id.map(|i| i as i32).into_iter().collect(),
                    want: None,
                },
                _ if tg.kind == "book" => Grab {
                    items: vec![],
                    want: Some((
                        fliks_domain::media::family::Family::from(tg.family)
                            .as_str()
                            .to_owned(),
                        tg.language.clone().unwrap_or_default(),
                    )),
                },
                _ => Grab::default(),
            };
            let media = tg.media_id as i32;
            let holds = !held.is_empty();
            if holds {
                self.item_claims.claim(&id, media, held);
            }
            let grabbed = self.sweep_call(&id, "POST", grab, vec![], body).await;
            if holds && !matches!(grabbed, Ok(_) | Err(RouteError::TimedOut)) {
                self.item_claims.unclaim(&id, media);
            }
            match grabbed {
                Ok(_) => {
                    tracing::info!("acquisition: \"{}\" grabbed at \"{id}\"", tg.title);
                    if ask.replace {
                        let reason = if ask.check_scope(&self.db, tg.media_id).await.is_err() {
                            "authorization_changed"
                        } else {
                            match &old {
                                Some(row) => {
                                    match crate::acquisition::queue_routes::replacement_ready(
                                        app, tg, row,
                                    )
                                    .await
                                    {
                                        Ok(()) => "unverified_creation",
                                        Err(e) => {
                                            tracing::warn!(
                                                "acquisition: kept transfer {}: {e}",
                                                row.id
                                            );
                                            "old_transfer_changed"
                                        }
                                    }
                                }
                                None => "no_exact_old_transfer",
                            }
                        };
                        // A grab's success does not say the provider made a distinct transfer (a
                        // queue id is no torrent hash), so removing the old one could drop the new.
                        return Outcome::Partial {
                            provider: id,
                            retained: old.as_ref().map(|row| row.id),
                            reason: reason.into(),
                        };
                    }
                    return Outcome::Grabbed(id);
                }
                Err(RouteError::TimedOut) => {
                    tracing::warn!(
                        "acquisition: grab of \"{}\" at \"{id}\" timed out, left alone",
                        release["title"]
                    );
                    return Outcome::TimedOut(id);
                }
                Err(RouteError::InFlight) => return Outcome::Skipped("in flight"),
                Err(e) => {
                    busy |= matches!(e, RouteError::Busy | RouteError::Unavailable);
                    if let RouteError::Cooling(at) = e {
                        tally.cool(at);
                    }
                    tracing::warn!(
                        "acquisition: grab of \"{}\" at \"{id}\" failed: {e}",
                        release["title"]
                    );
                }
            }
        }
        match (busy, tally.cooling) {
            (true, _) => Outcome::Busy,
            (false, Some(at)) => Outcome::Cooling(at),
            (false, None) => Outcome::NoRelease,
        }
    }

    /// One pass over the wanted targets `media` names, each within its scope (every target when `None`): the
    /// number grabbed, and the media to ask again, with their scope, because a provider was busy or a check failed.
    async fn pass(
        &self,
        st: &AppState,
        media: Option<Vec<(u32, Scope)>>,
    ) -> (usize, BTreeMap<u32, Scope>) {
        let today = chrono::Local::now().date_naive();
        let (mut grabbed, mut checked, mut cursor) = (0, 0, None);
        let mut again = BTreeMap::new();
        let ids = media
            .as_ref()
            .map(|m| m.iter().map(|(id, _)| *id).collect::<Vec<_>>());
        let scopes: HashMap<u32, Scope> = media.into_iter().flatten().collect();
        loop {
            let q = t::CandidatesQuery {
                kind: None,
                family: None,
                media_ids: ids.clone(),
                available_on: today.to_string(),
                limit: PAGE,
                cursor: cursor.take(),
            };
            let page = match acquisition::candidates(&st.db, q, today).await {
                Ok(p) => p,
                Err(e) => {
                    tracing::warn!("acquisition sweep: candidates failed: {e}");
                    return (grabbed, again);
                }
            };
            for tg in &page.items {
                if st.jobs.is_restoring() {
                    return (grabbed, again);
                }
                let scope = scopes.get(&tg.media_id).cloned().unwrap_or_default();
                if !scope.admits(tg) {
                    continue;
                }
                checked += 1;
                match self.acquire(tg, false).await {
                    Outcome::Grabbed(_) => grabbed += 1,
                    Outcome::Busy | Outcome::Error(_) => {
                        again.insert(tg.media_id, scope);
                    }
                    _ => {}
                }
            }
            match page.cursor {
                Some(c) => cursor = Some(c),
                None => break,
            }
        }
        tracing::info!("acquisition sweep: {checked} candidate(s) checked, {grabbed} grabbed");
        (grabbed, again)
    }

    /// A pass over the targets of `media` (all when `None`); what it could not settle is asked again later.
    pub async fn sweep(self: &Arc<Self>, st: &AppState, media: Option<Vec<u32>>) -> usize {
        let media = media.map(|m| m.into_iter().map(|id| (id, Scope::All)).collect());
        let (grabbed, again) = self.pass(st, media).await;
        self.retry_later(st, again.into_iter().map(|(m, s)| (m, 0, s)));
        grabbed
    }

    /// Asks again after `RETRY_DELAY` for the media that have retries left.
    fn retry_later(self: &Arc<Self>, st: &AppState, media: impl Iterator<Item = (u32, u8, Scope)>) {
        let due: Vec<(u32, u8, Scope)> = media
            .filter(|(_, n, _)| *n < RETRIES)
            .map(|(m, n, s)| (m, n + 1, s))
            .collect();
        if due.is_empty() {
            return;
        }
        let (me, st) = (self.clone(), st.clone());
        tokio::spawn(async move {
            tokio::time::sleep(RETRY_DELAY).await;
            me.enqueue(&st, due);
        });
    }

    /// A request for every target of `media`: queued with the others, swept in batches by one worker.
    pub fn request_sweep(self: &Arc<Self>, st: &AppState, media: Vec<u32>) {
        self.request_scoped(st, media.into_iter().map(|m| (m, Scope::All)).collect());
    }

    /// A request for the targets each media names, queued like `request_sweep`.
    pub fn request_scoped(self: &Arc<Self>, st: &AppState, asks: Vec<(u32, Scope)>) {
        self.enqueue(st, asks.into_iter().map(|(m, s)| (m, 0, s)).collect());
    }

    fn enqueue(self: &Arc<Self>, st: &AppState, items: Vec<(u32, u8, Scope)>) {
        let start = {
            let mut q = self.sweeps.queue.lock_clean();
            for (m, n, s) in items {
                q.add(m, n, s);
            }
            !q.pending.is_empty() && !std::mem::replace(&mut q.running, true)
        };
        if start {
            let (me, st) = (self.clone(), st.clone());
            tokio::spawn(async move { me.drain(st).await });
        }
    }

    /// The one worker of the request queue: batches until it is empty.
    async fn drain(self: Arc<Self>, st: AppState) {
        loop {
            let batch = {
                let mut q = self.sweeps.queue.lock_clean();
                if st.jobs.is_restoring() {
                    q.pending.clear();
                }
                let batch = q.take(PAGE as usize);
                if batch.is_empty() {
                    q.running = false;
                    return;
                }
                batch
            };
            let tried: HashMap<u32, u8> = batch.iter().map(|(m, e)| (*m, e.retries)).collect();
            let asks = batch.into_iter().map(|(m, e)| (m, e.scope)).collect();
            let (_, again) = self.pass(&st, Some(asks)).await;
            self.retry_later(
                &st,
                again
                    .into_iter()
                    .map(|(m, s)| (m, tried.get(&m).copied().unwrap_or(0), s)),
            );
        }
    }

    /// The `acquisition.sweepInterval` setting, in minutes.
    pub async fn sweep_interval_minutes(&self) -> i64 {
        crate::settings::text(&self.db, picker::INTERVAL_KEY)
            .await
            .ok()
            .flatten()
            .and_then(|v| v.trim().parse().ok())
            .filter(|m| *m >= 1)
            .unwrap_or(picker::DEFAULT_INTERVAL_MINUTES)
    }
}

/// Queues a pass over every target as the `AcquisitionSweep` task; false when one is already active.
pub async fn sweep_all(st: &AppState) -> bool {
    match crate::tasks::scheduled_tick(st, "AcquisitionSweep").await {
        Ok(queued) => queued.outcome == crate::tasks::Outcome::Created,
        Err(e) => {
            tracing::error!("AcquisitionSweep: {e}");
            false
        }
    }
}

/// The hourly tick: the sweep runs once its interval has passed since the last one.
pub fn spawn_tick(st: &AppState) {
    let last = std::sync::Arc::new(std::sync::atomic::AtomicI64::new(0));
    let st = st.clone();
    crate::jobs::spawn_cron(
        "0 * * * *",
        crate::jobs::server_tz(),
        chrono::Utc::now,
        move || {
            let (st, last) = (st.clone(), last.clone());
            tokio::spawn(async move {
                let now = chrono::Utc::now().timestamp_millis();
                // A minute of slack: the previous tick fired a few ms after its own hour mark.
                let due = st.plugins.sweep_interval_minutes().await * 60_000 - 60_000;
                if now - last.load(std::sync::atomic::Ordering::Relaxed) < due {
                    return;
                }
                if crate::jobs::tick(&st, "AcquisitionSweep").await {
                    last.store(now, std::sync::atomic::Ordering::Relaxed);
                }
            });
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busy_announces_the_retry_delay_and_cooling_is_not_a_failure() {
        let now = Utc::now();
        let at = now + chrono::Duration::minutes(10);
        assert_eq!(
            next_search(&Outcome::Busy, Some(at), now, 360),
            Some(now + chrono::Duration::seconds(30))
        );
        assert_eq!(
            next_search(&Outcome::Cooling(at), Some(at), now, 360),
            Some(at)
        );
        let mut t = Tally::default();
        note_failure(&mut t, &RouteError::Cooling(at));
        assert_eq!(t.cooling, Some(at));
        note_failure(&mut t, &RouteError::Busy);
        assert_eq!(t.cooling, Some(at));
    }

    fn unit_ref(group: Option<u32>, number: Option<f64>, label: Option<&str>) -> t::UnitRef {
        t::UnitRef {
            group,
            number,
            end_number: None,
            label: label.map(str::to_owned),
            absolute: None,
        }
    }

    fn target(family: t::Family, unit: Option<t::UnitRef>) -> t::Target {
        t::Target {
            media_id: 7,
            kind: "series".into(),
            family,
            language: None,
            title: "t".into(),
            original_title: None,
            alternative_titles: vec![],
            creators: vec![],
            year: None,
            runtime_minutes: None,
            external_ids: vec![],
            edition_ids: vec![],
            library_id: 1,
            want: None,
            expected_titles: vec![],
            search_title: "t".into(),
            scope: unit
                .map(|ref_| t::Unit {
                    ref_,
                    group_id: None,
                    item_id: None,
                    title: None,
                    air_date: None,
                    unit_count: None,
                    isrc: None,
                    duration_ms: None,
                })
                .into_iter()
                .collect(),
            search_units: vec![],
        }
    }

    #[test]
    fn a_scope_admits_the_targets_its_asks_name() {
        use t::Family::{Audio, Image, Text, Video};
        let ep = |g, n| target(Video, Some(unit_ref(Some(g), Some(n), None)));
        let only = |read, f, u: Option<t::UnitRef>| {
            Scope::Only(vec![Pick::of(read, f, u.as_ref()).unwrap()])
        };
        // The family the ask names does not change how its unit reads.
        let two = only(Video, None, Some(unit_ref(Some(1), Some(2.0), None)));
        let u = unit_ref(Some(1), Some(2.0), None);
        let image = Pick::of(Video, Some(Image), Some(&u)).unwrap();
        assert_eq!(image.unit, Some(Unit::Video(Some(1), Some(2))));
        assert!(two.admits(&ep(1, 2.0)));
        assert!(!two.admits(&ep(1, 3.0)) && !two.admits(&ep(2, 2.0)));
        // A season ask is the season's own target, not its episodes.
        let season = only(Video, None, Some(unit_ref(Some(1), None, None)));
        assert!(!season.admits(&ep(1, 2.0)));
        assert!(season.admits(&target(Video, Some(unit_ref(Some(1), None, None)))));
        // No unit is the whole work: a movie or a book, never a series' episodes or seasons.
        let whole = only(Video, None, None);
        assert!(whole.admits(&target(Video, None)));
        assert!(!whole.admits(&ep(1, 2.0)) && !season.admits(&target(Video, None)));
        assert!(only(Text, Some(Text), None).admits(&target(Text, None)));
        assert!(!only(Text, Some(Audio), None).admits(&target(Text, None)));
        // A comic issue reads as `comic::expected` does: the kind word and the number.
        let issue = |l: &str| target(Image, Some(unit_ref(None, Some(1.0), Some(l))));
        let annual = only(
            Image,
            None,
            Some(unit_ref(None, Some(1.0), Some(" ANNUAL 1"))),
        );
        assert!(annual.admits(&issue("annual 1")) && !annual.admits(&issue("1")));
        assert!(!only(Image, None, None).admits(&issue("1")));
        assert!(Scope::All.admits(&ep(9, 9.0)));
    }

    #[test]
    fn an_ask_unit_is_read_by_the_media_grammar() {
        let ask = |read, u| Pick::of(read, None, Some(&u)).map(|_| ());
        // Fractional, NaN or absolute video numbers, a comic label that is not its number.
        for (read, u) in [
            (t::Family::Video, unit_ref(Some(1), Some(1.5), None)),
            (t::Family::Video, unit_ref(Some(1), Some(f64::NAN), None)),
            (t::Family::Image, unit_ref(None, Some(f64::NAN), None)),
            (t::Family::Image, unit_ref(None, Some(2.0), Some("3"))),
            (t::Family::Text, unit_ref(None, Some(1.0), None)),
        ] {
            assert_eq!(ask(read, u).unwrap_err().code, "ERR_VALIDATION");
        }
        // Equal asks are one pick, so a repeated ask never grows the queue entry.
        let a = Pick::of(
            t::Family::Video,
            None,
            Some(&unit_ref(Some(1), Some(2.0), None)),
        );
        let mut s = Scope::Only(vec![a.clone().unwrap()]);
        s.merge(Scope::Only(vec![a.unwrap()]));
        assert!(matches!(s, Scope::Only(p) if p.len() == 1));
    }

    #[test]
    fn the_queue_unions_scopes_and_keeps_the_fewest_retries() {
        let pick = |n| {
            Pick::of(
                t::Family::Video,
                None,
                Some(&unit_ref(Some(1), Some(n), None)),
            )
            .unwrap()
        };
        let (a, b) = (pick(1.0), pick(2.0));
        let mut q = Queue::default();
        q.add(7, 3, Scope::Only(vec![a.clone()]));
        q.add(7, 1, Scope::Only(vec![a.clone(), b.clone()]));
        q.add(8, 0, Scope::All);
        q.add(8, 2, Scope::Only(vec![a.clone()]));
        let mut got = q.take(10);
        got.sort_by_key(|(m, _)| *m);
        assert_eq!(got[0].1.retries, 1);
        assert_eq!(got[0].1.scope, Scope::Only(vec![a, b]));
        assert_eq!((got[1].1.retries, &got[1].1.scope), (0, &Scope::All));
        assert!(q.pending.is_empty());
    }

    fn rel(title: &str, rank: i64, cf: i64) -> Value {
        json!({"title": title, "rank": rank, "customFormatScore": cf, "allowed": true, "rejections": []})
    }

    #[test]
    fn a_provider_offers_only_what_it_would_grab() {
        let list = json!([
            rel("a", 5, 0),
            {"title": "rejected", "rank": 9, "allowed": true, "rejections": [{"code": "x"}]},
            {"title": "blocked", "rank": 9, "allowed": true, "blocklisted": true, "rejections": []},
            {"title": "refused", "rank": 9, "allowed": false, "rejections": []},
            rel("b", 4, 0),
        ]);
        let titles: Vec<_> = eligible(&list)
            .iter()
            .map(|r| r["title"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(titles, ["a", "b"]);
        assert!(eligible(&json!(null)).is_empty());
    }

    #[test]
    fn a_repack_wins_a_tie_on_rank_and_score() {
        let offers = vec![(
            "a".to_owned(),
            vec![
                rel("Show.S01E01.1080p.WEB-DL-GRP", 5, 0),
                rel("Show.S01E01.REPACK.1080p.WEB-DL-GRP", 5, 0),
            ],
        )];
        assert_eq!(
            merge(offers)[0].1["title"],
            "Show.S01E01.REPACK.1080p.WEB-DL-GRP"
        );
    }

    #[test]
    fn transient_route_errors_read_as_busy() {
        assert!(
            [
                RouteError::Busy,
                RouteError::Unavailable,
                RouteError::TimedOut
            ]
            .iter()
            .all(RouteError::is_transient)
        );
        assert!(!RouteError::Failed("x".into()).is_transient());
        assert!(!RouteError::InFlight.is_transient());
    }

    #[test]
    fn a_503_names_its_cooldown_instant() {
        let b = br#"{"error":{"key":"x.cooling","cooldownUntil":"2026-01-01T10:30:00+02:00"}}"#;
        assert_eq!(
            cooldown_until(b).map(|d| d.to_rfc3339()),
            Some("2026-01-01T08:30:00+00:00".to_owned())
        );
        assert!(cooldown_until(br#"{"error":{"key":"x.busy"}}"#).is_none());
        assert!(cooldown_until(br#"{"error":{"cooldownUntil":"soon"}}"#).is_none());
        assert!(cooldown_until(b"nope").is_none());
        assert!(!RouteError::Cooling(Utc::now()).is_transient());
    }

    #[test]
    fn a_409_in_flight_key_is_recognised() {
        let b = br#"{"error":{"key":"download.grab.errors.already_in_flight"}}"#;
        assert!(is_in_flight(b));
        assert!(!is_in_flight(
            br#"{"error":{"key":"download.grab.errors.release_expired"}}"#
        ));
        assert!(!is_in_flight(b"nope"));
    }

    #[test]
    fn the_best_score_wins_across_providers_and_a_tie_goes_to_the_first() {
        let order = |offers| {
            merge(offers)
                .into_iter()
                .map(|(p, r)| format!("{p}:{}", r["title"].as_str().unwrap()))
                .collect::<Vec<_>>()
        };
        let a = ("a".to_owned(), vec![rel("a1", 3, 0), rel("a2", 2, 0)]);
        let b = ("b".to_owned(), vec![rel("b1", 4, 0), rel("b2", 3, 10)]);
        assert_eq!(
            order(vec![a.clone(), b.clone()]),
            ["b:b1", "b:b2", "a:a1", "a:a2"]
        );
        let tie = ("b".to_owned(), vec![rel("b1", 3, 0)]);
        assert_eq!(
            order(vec![a.clone(), tie.clone()])[0],
            "a:a1",
            "tie: provider order"
        );
        assert_eq!(order(vec![tie, a])[0], "b:b1");
    }

    #[test]
    fn a_route_template_takes_the_targets_ids() {
        let unit = |group, item| t::Unit {
            ref_: t::UnitRef {
                group: None,
                number: None,
                end_number: None,
                label: None,
                absolute: None,
            },
            group_id: group,
            item_id: item,
            title: None,
            air_date: None,
            unit_count: None,
            isrc: None,
            duration_ms: None,
        };
        let mut tg = t::Target {
            media_id: 7,
            kind: "series".into(),
            family: t::Family::Video,
            language: None,
            title: "t".into(),
            original_title: None,
            alternative_titles: vec![],
            creators: vec![],
            year: None,
            runtime_minutes: None,
            external_ids: vec![],
            edition_ids: vec![],
            library_id: 1,
            want: None,
            expected_titles: vec![],
            search_title: "t".into(),
            scope: vec![],
            search_units: vec![],
        };
        assert_eq!(path("/:id/releases", &tg), "/7/releases");
        assert_eq!(level(&tg), "work");
        tg.scope = vec![unit(Some(3), None)];
        assert_eq!(path("/:id/groups/:groupId/grab", &tg), "/7/groups/3/grab");
        assert_eq!(level(&tg), "group");
        tg.scope = vec![unit(Some(3), Some(9))];
        assert_eq!(path("/:id/items/:itemId/grab", &tg), "/7/items/9/grab");
        assert_eq!(level(&tg), "item");
    }

    #[test]
    fn requests_coalesce_and_drain_in_batches() {
        let mut q = Queue::default();
        for m in [3, 1, 2, 1] {
            q.add(m, 0, Scope::All);
        }
        q.add(2, 4, Scope::All);
        assert_eq!(q.pending.len(), 3, "a media asked twice waits once");
        let take = |q: &mut Queue| -> Vec<(u32, u8)> {
            q.take(2).into_iter().map(|(m, e)| (m, e.retries)).collect()
        };
        assert_eq!(take(&mut q), [(1, 0), (2, 0)], "the fewest retries win");
        assert_eq!(take(&mut q), [(3, 0)]);
        assert!(take(&mut q).is_empty());
    }

    #[tokio::test]
    async fn a_provider_sees_a_bounded_number_of_sweep_calls() {
        let s = Sweeps::default();
        let slots = s.slots_of("a");
        assert!(Arc::ptr_eq(&slots, &s.slots_of("a")));
        let held: Vec<_> = (0..CALLS_PER_PROVIDER)
            .map(|_| slots.clone().try_acquire_owned().unwrap())
            .collect();
        assert!(
            slots.clone().try_acquire_owned().is_err(),
            "the next call waits"
        );
        assert!(s.slots_of("b").try_acquire_owned().is_ok(), "per provider");
        drop(held);
    }

    #[tokio::test]
    async fn two_sweeps_never_hold_one_media_at_once() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let s = Arc::new(Sweeps::default());
        let inside: Arc<[AtomicUsize; 2]> = Arc::default();
        let peak: Arc<[AtomicUsize; 2]> = Arc::default();
        let runs: Vec<_> = (0..8)
            .map(|i| {
                let (s, inside, peak) = (s.clone(), inside.clone(), peak.clone());
                tokio::spawn(async move {
                    let m = i % 2;
                    let _claim = s.claims.lock(m as i32).await;
                    let now = inside[m].fetch_add(1, Ordering::SeqCst) + 1;
                    peak[m].fetch_max(now, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(5)).await;
                    inside[m].fetch_sub(1, Ordering::SeqCst);
                })
            })
            .collect();
        for r in runs {
            r.await.unwrap();
        }
        assert_eq!(peak.each_ref().map(|p| p.load(Ordering::SeqCst)), [1, 1]);
    }

    #[test]
    fn only_a_full_lane_is_saturated() {
        use crate::plugins::runtime::{QUEUE_FULL, QUEUE_WAIT};
        let un = |m: &str| CallError::Unavailable(m.into());
        for full in [CallError::Busy, un(QUEUE_FULL), un(QUEUE_WAIT)] {
            assert!(full.is_saturated(), "{full:?}");
        }
        for other in [
            CallError::Timeout,
            un("stopped"),
            CallError::Guest("x".into()),
        ] {
            assert!(!other.is_saturated(), "{other:?}");
        }
    }

    #[sqlx::test(migrations = false)]
    async fn a_full_pass_is_queued_once_while_it_is_active(pool: sqlx::PgPool) {
        crate::db::migrate(&pool).await.unwrap();
        let st = crate::metadata::books::tests::state(&pool, vec![]);
        assert!(sweep_all(&st).await);
        assert!(!sweep_all(&st).await);
    }

    #[sqlx::test(migrations = false)]
    async fn a_replace_takes_only_the_open_row_of_exactly_its_unit(pool: sqlx::PgPool) {
        use crate::acquisition::queue::replacement_row;
        crate::db::migrate(&pool).await.unwrap();
        sqlx::raw_sql(
            r#"INSERT INTO media (id, title, type) VALUES (7, 'Show', 'series'), (8, 'Other', 'series'), (9, 'Book', 'book');
               INSERT INTO acquisition_queue (id, "pluginId", "ref", "mediaId", season, episode, family, language,
                 "sourceId", "sourceName", title, quality, method, state) VALUES
                 (1, 'p', 'exact', 7, 1, 2, NULL, NULL, 's', 'S', 't', 'q', 'manual', 'active'),
                 (2, 'p', 'pack', 7, 1, NULL, NULL, NULL, 's', 'S', 't', 'q', 'manual', 'active'),
                 (3, 'p', 'sibling', 7, 1, 3, NULL, NULL, 's', 'S', 't', 'q', 'manual', 'active'),
                 (4, 'p', 'importing', 7, 1, 2, NULL, NULL, 's', 'S', 't', 'q', 'manual', 'importing'),
                 (5, 'p', 'elsewhere', 8, 1, 2, NULL, NULL, 's', 'S', 't', 'q', 'manual', 'active'),
                 (6, 'p', 'ebook-fr', 9, NULL, NULL, 'text', 'fr', 's', 'S', 't', 'q', 'manual', 'queued'),
                 (7, 'p', 'audiobook-fr', 9, NULL, NULL, 'audio', 'fr', 's', 'S', 't', 'q', 'manual', 'queued'),
                 (8, 'p', 'ebook-en', 9, NULL, NULL, 'text', 'en', 's', 'S', 't', 'q', 'manual', 'queued')"#,
        )
        .execute(&pool)
        .await
        .unwrap();
        let picked = async |tg: &t::Target, id: i32| {
            replacement_row(&pool, tg, Some(id))
                .await
                .unwrap()
                .map(|r| r.id)
        };
        let episode = target(t::Family::Video, Some(unit_ref(Some(1), Some(2.0), None)));
        assert_eq!(picked(&episode, 1).await, Some(1));
        for other in [2, 3, 4, 5] {
            assert_eq!(picked(&episode, other).await, None, "row {other}");
        }
        assert_eq!(replacement_row(&pool, &episode, None).await.unwrap(), None);
        let season = target(t::Family::Video, Some(unit_ref(Some(1), None, None)));
        assert_eq!(picked(&season, 2).await, Some(2));
        assert_eq!(picked(&season, 1).await, None);
        let mut book = target(t::Family::Text, None);
        (book.media_id, book.kind, book.language) = (9, "book".into(), Some("fr".into()));
        assert_eq!(picked(&book, 6).await, Some(6));
        assert_eq!(picked(&book, 7).await, None);
        assert_eq!(picked(&book, 8).await, None);
    }
}
