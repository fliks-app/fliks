//! Host imports (`plugins.md` rules 30-35, 43, 55): bound to the calling instance's plugin.
use super::db::UNAVAILABLE;
use super::logs::Level;
use super::outbound::Gates;
use super::runtime::fliks::plugin::{
    db, health, host, log, notify, ratings, types as t, watched, watchlist,
};
use super::runtime::{Ctx, HostError};
use super::scheduled;
use super::units;
use crate::acquisition::sweep::{Pick, Scope};
use crate::events::SseEvent;
use crate::state::AppState;
use fliks_domain::media::family::Family;
use fliks_domain::media::kind::MediaKind;
use sqlx::PgPool;
use std::sync::Arc;
use std::time::Instant;

/// A failure on the host's side, which the plugin cannot explain; contract answers stay silent.
fn host_fault(code: &str) -> bool {
    matches!(code, "ERR" | "ERR_TIMEOUT" | UNAVAILABLE)
}

pub fn host_err(code: &str, message: impl Into<String>) -> HostError {
    HostError {
        code: code.into(),
        message: message.into(),
    }
}

pub(crate) fn db_err(e: sqlx::Error) -> HostError {
    let unreachable = matches!(
        e,
        sqlx::Error::Io(_) | sqlx::Error::PoolTimedOut | sqlx::Error::PoolClosed
    );
    host_err(
        if unreachable {
            super::db::UNAVAILABLE
        } else {
            "ERR"
        },
        e.to_string(),
    )
}

/// Every installed id, for the ownership rule of `plugin.<id>.*` keys (rule 24).
pub async fn installed_ids(core: &PgPool) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar(r#"SELECT "pluginId"::text FROM plugin_packages"#)
        .fetch_all(core)
        .await
}

/// Caller-owned settings with the prefix stripped; null values are absent.
pub async fn config_for(
    core: &PgPool,
    id: &str,
    defaults: &[(String, String)],
    keys: Option<&[String]>,
) -> sqlx::Result<Vec<(String, String)>> {
    let ids = installed_ids(core).await?;
    let prefix = format!("plugin.{id}.");
    let rows = crate::settings::with_prefix(core, &prefix).await?;
    let mut stored: Vec<(String, String)> = rows
        .into_iter()
        .filter(|(k, _)| {
            fliks_domain::plugins::setting_owner(k, ids.iter().map(String::as_str)) == Some(id)
        })
        .filter_map(|(k, v)| Some((k[prefix.len()..].to_owned(), v?)))
        .collect();
    super::defaults::overlay(&mut stored, defaults);
    stored.retain(|(k, _)| keys.is_none_or(|ks| ks.contains(k)));
    Ok(stored)
}

/// Checks every scope of the method against the scopes granted at registration (rule 30).
fn bound(sh: &super::runtime::Shared, method: &str, need: &[&str]) -> Result<(), HostError> {
    if let Some(missing) = need.iter().find(|s| !sh.scopes.iter().any(|x| x == *s)) {
        return Err(host_err(
            "ERR_DENIED",
            format!(
                "plugin \"{}\" is missing scope \"{missing}\" required for \"{method}\"",
                sh.id
            ),
        ));
    }
    Ok(())
}

fn bound_any(sh: &super::runtime::Shared, method: &str, need: &[&str]) -> Result<(), HostError> {
    if need.iter().any(|s| sh.scopes.iter().any(|x| x == s)) {
        return Ok(());
    }
    Err(host_err(
        "ERR_DENIED",
        format!(
            "plugin \"{}\" needs one of the scopes {need:?} for \"{method}\"",
            sh.id
        ),
    ))
}

impl Ctx {
    fn app(&self) -> Result<AppState, HostError> {
        self.sh
            .env
            .app
            .get()
            .cloned()
            .ok_or_else(|| host_err("ERR", "core services are not attached"))
    }

    /// The outbound limiter, or `ERR_DENIED` for a plugin with no `provider` block.
    fn provider_gate(&self, method: &str) -> Result<Arc<Gates>, HostError> {
        self.sh.gate.clone().ok_or_else(|| {
            host_err(
                "ERR_DENIED",
                format!(
                    "plugin \"{}\" has no provider block, required for \"{method}\"",
                    self.sh.id
                ),
            )
        })
    }

    fn track<T>(
        &mut self,
        method: &str,
        started: Instant,
        r: Result<T, HostError>,
    ) -> Result<T, HostError> {
        self.sh.stats.record(started, r.is_ok());
        if let Err(e) = &r
            && host_fault(&e.code)
        {
            self.sh.env.logs.push(
                &self.sh.id,
                Level::Warn,
                &format!(
                    "host method \"{method}\" failed after {}ms: {} ({})",
                    started.elapsed().as_millis(),
                    e.message,
                    e.code
                ),
            );
        }
        if r.as_ref().err().is_some_and(|e| e.code == UNAVAILABLE) {
            self.db_unavailable = true;
        }
        r
    }
}

/// Runs a host method with its binding check, deadline and counters: all of the `$scope`s, or with `any =` one of them.
macro_rules! call {
    (@run $self:ident, $method:literal, $check:ident($need:expr), $deadline:expr, $body:expr) => {{
        let started = Instant::now();
        let sh = $self.sh.clone();
        let r = async {
            $check(&sh, $method, $need)?;
            match tokio::time::timeout($deadline, $body).await {
                Ok(r) => r,
                Err(_) => Err(host_err(
                    "ERR_TIMEOUT",
                    format!("host method \"{}\" timed out", $method),
                )),
            }
        }
        .await;
        $self.track($method, started, r)
    }};
    ($self:ident, $method:literal, [$($scope:literal),*], $deadline:expr, $body:expr) => {
        call!(@run $self, $method, bound(&[$($scope),*]), $deadline, $body)
    };
    ($self:ident, $method:literal, scopes = $need:expr, $deadline:expr, $body:expr) => {
        call!(@run $self, $method, bound($need), $deadline, $body)
    };
    ($self:ident, $method:literal, any = $need:expr, $deadline:expr, $body:expr) => {
        call!(@run $self, $method, bound_any($need), $deadline, $body)
    };
}

/// `library.ingest*`: the call as an `Import` task; the deadline only stops waiting, never the import.
macro_rules! ingest {
    ($self:ident, $method:literal, $r:expr, $item:expr, $origin:expr) => {{
        let app = $self.app();
        let id = $self.sh.id.clone();
        let runtime = $self.sh.env.cfg.runtime_dir.clone();
        let (r, item, origin) = ($r, $item, $origin);
        call!($self, $method, ["ingest:write"], INGEST_CALL, async move {
            let app = app?;
            super::ingest::call(&app, &id, &runtime, r, item, origin).await
        })
    }};
}

fn no_origin() -> t::IngestOrigin {
    t::IngestOrigin {
        ref_: None,
        client: None,
        client_item_id: None,
        extra: vec![],
    }
}

const HOST_CALL: std::time::Duration = std::time::Duration::from_secs(8);
const CREATE_CALL: std::time::Duration = std::time::Duration::from_secs(60);
const INGEST_CALL: std::time::Duration = std::time::Duration::from_secs(1800);

impl t::Host for Ctx {}

impl notify::Host for Ctx {
    async fn notify_users(
        &mut self,
        audience: notify::NotifyAudience,
        notification: notify::Notification,
    ) -> Result<(), HostError> {
        let app = self.app();
        let id = self.sh.id.clone();
        call!(self, "notify.users", ["notify:users"], HOST_CALL, async {
            super::notify::send(&app?, &id, audience, notification).await
        })
    }
}

impl health::Host for Ctx {
    async fn issues_set(&mut self, issues: Vec<health::Issue>) -> Result<(), HostError> {
        let app = self.app();
        let id = self.sh.id.clone();
        call!(
            self,
            "health.issuesSet",
            ["events:emit"],
            HOST_CALL,
            async { super::issues::set(&app?, &id, issues) }
        )
    }
}

impl ratings::Host for Ctx {
    async fn ratings_list(
        &mut self,
        user_id: u32,
        after: u64,
        limit: u32,
    ) -> Result<ratings::RatingPage, HostError> {
        let app = self.app();
        let id = self.sh.id.clone();
        call!(self, "ratings.list", ["ratings:read"], HOST_CALL, async {
            super::ratings::list(&app?, &id, user_id, after, limit).await
        })
    }
    async fn rating_set(
        &mut self,
        user_id: u32,
        rating: ratings::Rating,
    ) -> Result<bool, HostError> {
        let app = self.app();
        let id = self.sh.id.clone();
        call!(self, "ratings.set", ["ratings:write"], HOST_CALL, async {
            super::ratings::set(&app?, &id, user_id, rating).await
        })
    }
}

impl watchlist::Host for Ctx {
    async fn watchlist_set(
        &mut self,
        user_id: u32,
        name: String,
        titles: Vec<watchlist::WatchTitle>,
    ) -> Result<Vec<bool>, HostError> {
        let app = self.app();
        let id = self.sh.id.clone();
        call!(
            self,
            "watchlist.set",
            ["watchlist:write"],
            CREATE_CALL,
            async { super::watchlist::set(&app?, &id, user_id, &name, &titles).await }
        )
    }
    async fn watchlist_request(
        &mut self,
        user_id: u32,
        title: watchlist::WatchTitle,
    ) -> Result<watchlist::RequestOutcome, HostError> {
        let app = self.app();
        let id = self.sh.id.clone();
        call!(
            self,
            "watchlist.request",
            ["watchlist:write"],
            CREATE_CALL,
            async { super::watchlist::request(&app?, &id, user_id, title).await }
        )
    }
}

impl watched::Host for Ctx {
    async fn linked_users(&mut self) -> Result<Vec<u32>, HostError> {
        let app = self.app();
        let id = self.sh.id.clone();
        call!(
            self,
            "watched.linkedUsers",
            any = super::links::SCOPES,
            HOST_CALL,
            async {
                super::watched::linked_users(&app?.db, &id)
                    .await
                    .map_err(db_err)
            }
        )
    }
    async fn watched_list(
        &mut self,
        user_id: u32,
        after_id: u64,
        limit: u32,
    ) -> Result<watched::WatchPage, HostError> {
        let app = self.app();
        let id = self.sh.id.clone();
        call!(self, "watched.list", ["watched:read"], HOST_CALL, async {
            super::watched::list(&app?, &id, user_id, after_id, limit).await
        })
    }
    async fn watched_set(
        &mut self,
        user_id: u32,
        play: watched::WatchPlay,
    ) -> Result<bool, HostError> {
        let app = self.app();
        let id = self.sh.id.clone();
        call!(self, "watched.set", ["watched:write"], HOST_CALL, async {
            super::watched::set(&app?, &id, user_id, play).await
        })
    }
}

impl host::Host for Ctx {
    async fn media_acquisition_context(
        &mut self,
        media_id: u32,
        family: Option<t::Family>,
        language: Option<String>,
        group_id: Option<u32>,
        item_id: Option<u32>,
    ) -> Result<Option<t::Target>, HostError> {
        let app = self.app();
        call!(
            self,
            "media.acquisitionContext",
            ["media:read"],
            HOST_CALL,
            async {
                let app = app?;
                let family = family.map(Family::from);
                crate::acquisition::context(&app, media_id, family, language, group_id, item_id)
                    .await
            }
        )
    }
    async fn acquisition_candidates(
        &mut self,
        q: t::CandidatesQuery,
    ) -> Result<t::CandidatesPage, HostError> {
        let app = self.app();
        call!(
            self,
            "acquisition.candidates",
            ["acquisition:candidates", "media:read"],
            HOST_CALL,
            async {
                let app = app?;
                let on = (q.available_on.len() == 10)
                    .then(|| chrono::NaiveDate::parse_from_str(&q.available_on, "%Y-%m-%d").ok())
                    .flatten()
                    .ok_or_else(|| host_err("ERR_VALIDATION", "availableOn must be YYYY-MM-DD"))?;
                crate::acquisition::candidates(&app.db, q, on)
                    .await
                    .map_err(db_err)
            }
        )
    }
    async fn releases_match(
        &mut self,
        titles: Vec<t::ReleaseTitle>,
        min_age_minutes: Option<u32>,
    ) -> Result<Vec<t::ReleaseMatch>, HostError> {
        let app = self.app();
        call!(
            self,
            "releases.match",
            ["acquisition:candidates", "media:read"],
            HOST_CALL,
            async {
                let app = app?;
                crate::acquisition::matches(&app, titles, min_age_minutes)
                    .await
                    .map_err(db_err)
            }
        )
    }
    async fn releases_score(
        &mut self,
        media_id: u32,
        family: Option<t::Family>,
        language: Option<String>,
        unit: Option<t::UnitRef>,
        releases: Vec<t::CandidateRelease>,
    ) -> Result<Vec<t::ScoredRelease>, HostError> {
        let app = self.app();
        call!(
            self,
            "releases.score",
            ["releases:score"],
            HOST_CALL,
            async {
                let app = app?;
                let family = family.map(Family::from);
                crate::acquisition::score_any(&app, media_id, family, language, unit, releases)
                    .await
            }
        )
    }
    async fn media_resolve(
        &mut self,
        q: t::ResolveQuery,
    ) -> Result<Vec<(String, t::ResolvedMedia)>, HostError> {
        let core = self.sh.env.core.clone();
        call!(self, "media.resolve", ["media:read"], HOST_CALL, async {
            let total = q.media_ids.len() + q.group_ids.len() + q.item_ids.len();
            if total > 100 {
                return Err(host_err(
                    "ERR_VALIDATION",
                    format!("media.resolve: {total} ids exceeds the 100 limit"),
                ));
            }
            resolve(&core, &q).await.map_err(db_err)
        })
    }
    async fn media_exists(&mut self, media_ids: Vec<u32>) -> Result<Vec<u32>, HostError> {
        let core = self.sh.env.core.clone();
        call!(self, "media.exists", ["media:read"], HOST_CALL, async {
            let ids: Vec<i32> = media_ids.iter().map(|i| *i as i32).collect();
            let found: Vec<i32> =
                sqlx::query_scalar("SELECT id FROM media WHERE id = ANY($1) ORDER BY id")
                    .bind(&ids)
                    .fetch_all(&core)
                    .await
                    .map_err(db_err)?;
            Ok(found.into_iter().map(|i| i as u32).collect())
        })
    }
    async fn media_resolve_or_create(
        &mut self,
        kind: t::Kind,
        external_ids: Vec<t::ExternalId>,
        library_id: Option<u32>,
        folder_id: Option<u32>,
    ) -> Result<u32, HostError> {
        let app = self.app();
        let plugin_id = self.sh.id.to_string();
        call!(
            self,
            "media.resolveOrCreate",
            ["media:create", "media:read"],
            CREATE_CALL,
            async {
                let app = app?;
                // Spawned so a deadline stops the wait, not the import and its request hooks.
                tokio::spawn(async move {
                    crate::acquisition::resolve_or_create(
                        &app,
                        &plugin_id,
                        &kind,
                        &external_ids,
                        library_id,
                        folder_id,
                    )
                    .await
                })
                .await
                .map_err(|e| host_err("ERR", e.to_string()))?
            }
        )
    }
    async fn music_want_recording(
        &mut self,
        recording: t::RecordingRef,
        library_id: Option<u32>,
    ) -> Result<t::WantedTrack, HostError> {
        let app = self.app();
        call!(
            self,
            "music.wantRecording",
            ["media:create", "media:read"],
            CREATE_CALL,
            async {
                let app = app?;
                tokio::spawn(async move {
                    crate::acquisition::want_recording(&app, recording, library_id).await
                })
                .await
                .map_err(|e| host_err("ERR", e.to_string()))?
            }
        )
    }
    async fn music_find_recording(
        &mut self,
        recording: t::RecordingRef,
    ) -> Result<Option<t::WantedTrack>, HostError> {
        let app = self.app();
        call!(
            self,
            "music.findRecording",
            ["media:read"],
            HOST_CALL,
            async {
                let app = app?;
                crate::acquisition::find_recording(&app, recording).await
            }
        )
    }
    async fn playlist_sync(
        &mut self,
        user_id: u32,
        name: String,
        item_ids: Vec<u32>,
    ) -> Result<u32, HostError> {
        let app = self.app();
        let plugin_id = self.sh.id.to_string();
        call!(
            self,
            "playlist.sync",
            ["playlists:write"],
            HOST_CALL,
            async {
                let app = app?;
                crate::acquisition::playlist_sync(&app, &plugin_id, user_id, &name, &item_ids).await
            }
        )
    }
    async fn library_ingest(&mut self, r: t::IngestRequest) -> Result<t::IngestResult, HostError> {
        ingest!(self, "library.ingest", r, None, no_origin())
    }
    async fn library_ingest_episode(
        &mut self,
        r: t::IngestRequest,
        item_id: u32,
    ) -> Result<t::IngestResult, HostError> {
        ingest!(
            self,
            "library.ingest-episode",
            r,
            Some(item_id),
            no_origin()
        )
    }
    async fn library_ingest_from(
        &mut self,
        r: t::IngestRequest,
        origin: t::IngestOrigin,
    ) -> Result<t::IngestResult, HostError> {
        ingest!(self, "library.ingest", r, None, origin)
    }
    async fn library_ingest_episode_from(
        &mut self,
        r: t::IngestRequest,
        item_id: u32,
        origin: t::IngestOrigin,
    ) -> Result<t::IngestResult, HostError> {
        ingest!(self, "library.ingest-episode", r, Some(item_id), origin)
    }
    async fn events_publish(&mut self, events: Vec<t::AcquisitionEvent>) -> Result<(), HostError> {
        let app = self.app();
        let id = self.sh.id.clone();
        call!(self, "events.publish", ["events:emit"], HOST_CALL, async {
            let app = app?;
            super::events::publish(&app, &id, events).await
        })
    }
    async fn notifications_dispatch_grab_started(
        &mut self,
        payload: String,
    ) -> Result<(), HostError> {
        let app = self.app();
        call!(
            self,
            "notifications.dispatch",
            ["events:emit"],
            HOST_CALL,
            async {
                let app = app?;
                let serde_json::Value::Object(map) = serde_json::from_str(&payload)
                    .map_err(|e| host_err("ERR_VALIDATION", format!("payload is not JSON: {e}")))?
                else {
                    return Err(host_err("ERR_VALIDATION", "payload must be an object"));
                };
                crate::notifications::dispatch(&app.db, "grab.started", map);
                Ok(())
            }
        )
    }
    async fn counts_set(&mut self, key: String, value: u64) -> Result<(), HostError> {
        let app = self.app();
        let id = self.sh.id.clone();
        call!(self, "counts.set", ["events:emit"], HOST_CALL, async {
            let app = app?;
            app.plugins
                .counts
                .set(&id, &key, value)
                .map_err(|m| host_err("ERR_VALIDATION", m))
        })
    }
    async fn events_emit_own(
        &mut self,
        kind: String,
        payload: String,
        audience: t::Audience,
    ) -> Result<(), HostError> {
        let app = self.app();
        let id = self.sh.id.clone();
        call!(self, "events.emitOwn", ["events:emit"], HOST_CALL, async {
            let app = app?;
            let payload = serde_json::from_str(&payload)
                .map_err(|e| host_err("ERR_VALIDATION", format!("payload is not JSON: {e}")))?;
            super::events::emit_own(&app, &id, &kind, payload, audience).await;
            Ok(())
        })
    }
    async fn acquisition_sources_set(&mut self, sources: Vec<t::Source>) -> Result<(), HostError> {
        let app = self.app();
        let id = self.sh.id.clone();
        call!(
            self,
            "acquisition.sourcesSet",
            ["acquisition:candidates"],
            HOST_CALL,
            async {
                let app = app?;
                let list = sources
                    .into_iter()
                    .map(|s| crate::acquisition::picker::Source {
                        id: s.id,
                        name: s.name,
                        kinds: s.kinds,
                    })
                    .collect();
                if app.plugins.pickers.set_sources(&id, list)? {
                    app.hub.emit(SseEvent::acquisition_sources(&id));
                }
                Ok(())
            }
        )
    }

    async fn acquisition_in_flight(
        &mut self,
        media_id: u32,
        unit: Option<t::UnitRef>,
    ) -> Result<Vec<String>, HostError> {
        let id = self.sh.id.clone();
        let app = self.app();
        call!(
            self,
            "acquisition.inFlight",
            ["acquisition:candidates"],
            HOST_CALL,
            async {
                let app = app?;
                let mut ids =
                    super::events::in_flight(&app, &id, media_id as i32, unit.as_ref()).await?;
                // A core sweep is grabbing it: its grab shows only once the plugin publishes `Grabbed`.
                if app.plugins.sweeps.claims.held(&(media_id as i32)) {
                    ids.push("core".to_owned());
                }
                Ok(ids)
            }
        )
    }

    async fn acquisition_request(&mut self, asks: Vec<t::AcquisitionAsk>) -> Result<(), HostError> {
        let app = self.app();
        call!(
            self,
            "acquisition.request",
            ["acquisition:candidates"],
            HOST_CALL,
            async {
                let app = app?;
                if asks.is_empty() || asks.len() > 200 {
                    return Err(host_err(
                        "ERR_VALIDATION",
                        "asks must hold 1 to 200 entries",
                    ));
                }
                let ids: Vec<i32> = asks.iter().map(|a| a.media_id as i32).collect();
                let kinds: std::collections::HashMap<i32, String> =
                    sqlx::query_as(r#"SELECT id, type FROM media WHERE id = ANY($1)"#)
                        .bind(&ids)
                        .fetch_all(&app.db)
                        .await
                        .map_err(db_err)?
                        .into_iter()
                        .collect();
                let mut picks: std::collections::BTreeMap<u32, Vec<Pick>> = Default::default();
                for a in &asks {
                    // An unknown media has no target to ask for.
                    let Some(kind) = kinds
                        .get(&(a.media_id as i32))
                        .and_then(|k| MediaKind::parse(k))
                    else {
                        continue;
                    };
                    let pick = Pick::of(kind.families()[0].into(), a.family, a.unit.as_ref())?;
                    let p = picks.entry(a.media_id).or_default();
                    if !p.contains(&pick) {
                        p.push(pick);
                    }
                }
                let scoped = picks
                    .into_iter()
                    .map(|(m, p)| (m, Scope::Only(p)))
                    .collect();
                app.plugins.request_scoped(&app, scoped);
                Ok(())
            }
        )
    }

    async fn queue_set(&mut self, entries: Vec<t::QueueEntry>) -> Result<(), HostError> {
        let app = self.app();
        let id = self.sh.id.clone();
        call!(
            self,
            "queue.set",
            ["acquisition:candidates"],
            HOST_CALL,
            async {
                let app = app?;
                crate::acquisition::queue::set(&app, &id, entries).await
            }
        )
    }

    async fn deadline_remaining_ms(&mut self) -> u64 {
        self.deadline
            .saturating_duration_since(Instant::now())
            .as_millis() as u64
    }

    async fn schedule_call(
        &mut self,
        key: String,
        delay_ms: u64,
        payload: String,
    ) -> Result<(), HostError> {
        let env = self.sh.env.clone();
        let id = self.sh.id.clone();
        call!(self, "schedule-call", [], HOST_CALL, async {
            scheduled::schedule(&env.core, &id, &key, delay_ms, &payload)
                .await
                .map_err(|(c, m)| host_err(c, m))?;
            env.wake.notify_one();
            Ok(())
        })
    }
    async fn cancel_call(&mut self, key: String) -> Result<bool, HostError> {
        let core = self.sh.env.core.clone();
        let id = self.sh.id.clone();
        call!(self, "cancel-call", [], HOST_CALL, async {
            scheduled::cancel(&core, &id, &key).await.map_err(db_err)
        })
    }

    async fn provider_set_limits(
        &mut self,
        rate_per_sec: f64,
        burst: u32,
        daily_quota: Option<u32>,
    ) -> Result<(), HostError> {
        let gate = self.provider_gate("provider.setLimits");
        call!(self, "provider.setLimits", scopes = &[], HOST_CALL, async {
            let gate = gate?;
            let rate_ok = rate_per_sec > 0.0 && rate_per_sec <= 1000.0;
            if !rate_ok || !(1..=1000).contains(&burst) || daily_quota == Some(0) {
                return Err(host_err(
                    "ERR_VALIDATION",
                    "limits need ratePerSec in (0, 1000], burst 1 to 1000 and dailyQuota of at least 1",
                ));
            }
            if daily_quota.is_some() && gate.has_paths() {
                return Err(host_err(
                    "ERR_VALIDATION",
                    "dailyQuota and limits.paths are exclusive",
                ));
            }
            gate.set_limits(rate_per_sec, burst, daily_quota);
            Ok(())
        })
    }
    async fn provider_quota_spent(&mut self) -> Result<(), HostError> {
        let gate = self.provider_gate("provider.quotaSpent");
        let host = self.last_gate();
        call!(
            self,
            "provider.quotaSpent",
            scopes = &[],
            HOST_CALL,
            async {
                gate?;
                if let Some(h) = host {
                    h.quota_spent();
                }
                Ok(())
            }
        )
    }

    async fn config_get(
        &mut self,
        keys: Option<Vec<String>>,
    ) -> Result<Vec<(String, String)>, HostError> {
        let core = self.sh.env.core.clone();
        let id = self.sh.id.clone();
        let defaults = self.sh.defaults.clone();
        let need: &[&str] = if self.sh.provider {
            &[]
        } else {
            &["config:rw"]
        };
        call!(self, "config.get", scopes = need, HOST_CALL, async {
            config_for(&core, &id, &defaults, keys.as_deref())
                .await
                .map_err(db_err)
        })
    }
    async fn config_set(&mut self, key: String, value: Option<String>) -> Result<(), HostError> {
        let app = self.app();
        let id = self.sh.id.clone();
        call!(self, "config.set", ["config:rw"], HOST_CALL, async {
            config_bounds(&key, value.as_deref())?;
            let app = app?;
            let full = format!("plugin.{id}.{key}");
            let ids = installed_ids(&app.db).await.map_err(db_err)?;
            if fliks_domain::plugins::setting_owner(&full, ids.iter().map(String::as_str))
                != Some(&*id)
            {
                return Err(host_err(
                    "ERR_DENIED",
                    format!("\"{key}\" belongs to another plugin"),
                ));
            }
            crate::settings::write(&app, &[(full, value)], Some(&id))
                .await
                .map_err(db_err)
        })
    }
}

/// Rule 34 bounds of `config.set`.
fn config_bounds(key: &str, value: Option<&str>) -> Result<(), HostError> {
    if !(1..=256).contains(&key.chars().count()) {
        return Err(host_err("ERR_VALIDATION", "key must be 1-256 chars"));
    }
    if value.is_some_and(|v| v.len() > 64 * 1024) {
        return Err(host_err("ERR_VALIDATION", "value over 64 KiB"));
    }
    Ok(())
}

async fn resolve(
    core: &PgPool,
    q: &t::ResolveQuery,
) -> sqlx::Result<Vec<(String, t::ResolvedMedia)>> {
    let kind = |k: &str| -> sqlx::Result<String> { Ok(crate::db::kind(k)?.as_str().to_owned()) };
    let ids = |v: &[u32]| v.iter().map(|i| *i as i32).collect::<Vec<i32>>();
    let mut out = vec![];
    let rows: Vec<(i32, String, String, Option<i32>)> = sqlx::query_as(
        r#"SELECT id, title, type, "libraryId" FROM media WHERE id = ANY($1) ORDER BY id"#,
    )
    .bind(ids(&q.media_ids))
    .fetch_all(core)
    .await?;
    for (id, title, k, lib) in rows {
        out.push((
            format!("media:{id}"),
            t::ResolvedMedia {
                title,
                kind: kind(&k)?,
                library_id: lib.unwrap_or(0) as u32,
                unit: None,
                unit_title: None,
            },
        ));
    }
    let rows: Vec<(i32, i32, String, String, Option<i32>)> = sqlx::query_as(
        r#"SELECT g.id, g."number", m.title, m.type, m."libraryId"
             FROM item_groups g JOIN media m ON m.id = g."mediaId" WHERE g.id = ANY($1) ORDER BY g.id"#,
    )
    .bind(ids(&q.group_ids))
    .fetch_all(core)
    .await?;
    for (id, n, title, k, lib) in rows {
        out.push((
            format!("group:{id}"),
            t::ResolvedMedia {
                title,
                kind: kind(&k)?,
                library_id: lib.unwrap_or(0) as u32,
                unit: units::unit_ref(Some(n), None),
                unit_title: None,
            },
        ));
    }
    type Row = (
        i32,
        Option<i32>,
        Option<i32>,
        Option<String>,
        String,
        String,
        Option<i32>,
    );
    let rows: Vec<Row> = sqlx::query_as(
        r#"SELECT i.id, g."number", i."number", i.title, m.title, m.type, m."libraryId"
             FROM items i JOIN media m ON m.id = i."mediaId"
             LEFT JOIN item_groups g ON g.id = i."groupId"
            WHERE i.id = ANY($1) ORDER BY i.id"#,
    )
    .bind(ids(&q.item_ids))
    .fetch_all(core)
    .await?;
    for (id, g, n, item_title, title, k, lib) in rows {
        out.push((
            format!("item:{id}"),
            t::ResolvedMedia {
                title,
                kind: kind(&k)?,
                library_id: lib.unwrap_or(0) as u32,
                unit: units::unit_ref(g, n),
                unit_title: item_title,
            },
        ));
    }
    Ok(out)
}

fn no_db() -> db::DbError {
    db::DbError {
        code: "ERR_DENIED".into(),
        message: "plugin has no database schema".into(),
    }
}

impl Ctx {
    fn db_seen(&mut self, r: &Result<impl Sized, db::DbError>) {
        if r.as_ref().err().is_some_and(|e| e.code == UNAVAILABLE) {
            self.db_unavailable = true;
        }
    }
}

impl db::Host for Ctx {
    async fn query(
        &mut self,
        sql: String,
        params: Vec<db::Param>,
    ) -> Result<db::RowSet, db::DbError> {
        let r = match &self.sh.db {
            Some(d) => d.query(&sql, &params).await,
            None => Err(no_db()),
        };
        self.db_seen(&r);
        r
    }
    async fn execute(&mut self, sql: String, params: Vec<db::Param>) -> Result<u64, db::DbError> {
        let r = match &self.sh.db {
            Some(d) => d.execute(&sql, &params).await,
            None => Err(no_db()),
        };
        self.db_seen(&r);
        r
    }
    async fn migrate(
        &mut self,
        migrations: Vec<db::Migration>,
    ) -> Result<Vec<String>, db::DbError> {
        let list: Vec<(String, String)> = migrations.into_iter().map(|m| (m.name, m.up)).collect();
        let r = match &self.sh.db {
            Some(d) => d.migrate(&list).await,
            None => Err(no_db()),
        };
        self.db_seen(&r);
        r
    }
}

impl log::Host for Ctx {
    async fn log(&mut self, level: log::Level, message: String) {
        let level = match level {
            log::Level::Debug => Level::Debug,
            log::Level::Info => Level::Info,
            log::Level::Warn => Level::Warn,
            log::Level::Error => Level::Error,
        };
        self.sh.env.logs.push(&self.sh.id, level, &message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fliks_domain::media::kind::MediaKind;

    #[sqlx::test(migrations = false)]
    async fn resolve_names_groups_and_items_with_their_units(db: PgPool) {
        crate::db::migrate(&db).await.unwrap();
        sqlx::raw_sql(
            r#"INSERT INTO libraries (id, name) VALUES (1, 'L');
INSERT INTO library_folders ("libraryId", path) VALUES (1, '/m');
               INSERT INTO media (id, title, type, "libraryId") VALUES (1, 'Film', 'movie', 1), (2, 'Show', 'series', 1)"#,
        )
        .execute(&db)
        .await
        .unwrap();
        let mut c = db.acquire().await.unwrap();
        for (id, kind) in [(1, MediaKind::Movie), (2, MediaKind::Series)] {
            crate::media::items::create_shell(&mut c, id, kind, Default::default())
                .await
                .unwrap();
        }
        drop(c);
        let movie_item = crate::media::items::sole_item(&db, 1)
            .await
            .unwrap()
            .unwrap();
        let edition = crate::media::items::video_edition(&db, 2).await.unwrap();
        let group: i32 = sqlx::query_scalar(
            r#"INSERT INTO item_groups ("mediaId", "number") VALUES (2, 3) RETURNING id"#,
        )
        .fetch_one(&db)
        .await
        .unwrap();
        let item: i32 = sqlx::query_scalar(
            r#"INSERT INTO items ("mediaId", "editionId", "groupId", "number", title)
               VALUES (2, $1, $2, 4, 'Pilot') RETURNING id"#,
        )
        .bind(edition)
        .bind(group)
        .fetch_one(&db)
        .await
        .unwrap();
        let q = t::ResolveQuery {
            media_ids: vec![],
            group_ids: vec![group as u32],
            item_ids: vec![movie_item as u32, item as u32],
        };
        let got = resolve(&db, &q).await.unwrap();
        let shape = |k: &str| {
            let r = &got.iter().find(|(key, _)| key == k).unwrap().1;
            (
                r.title.clone(),
                r.unit.as_ref().map(|u| (u.group, u.number)),
                r.unit_title.clone(),
            )
        };
        assert_eq!(
            shape(&format!("group:{group}")),
            ("Show".into(), Some((Some(3), None)), None)
        );
        assert_eq!(
            shape(&format!("item:{movie_item}")),
            ("Film".into(), None, None)
        );
        assert_eq!(
            shape(&format!("item:{item}")),
            (
                "Show".into(),
                Some((Some(3), Some(4.0))),
                Some("Pilot".into())
            )
        );
    }

    #[test]
    fn config_set_bounds() {
        let code = |k: &str, v: Option<&str>| config_bounds(k, v).err().map(|e| e.code);
        assert_eq!(code("a", Some("x")), None);
        assert_eq!(code(&"é".repeat(256), None), None);
        assert_eq!(
            code(&"a".repeat(257), None).as_deref(),
            Some("ERR_VALIDATION")
        );
        assert_eq!(code("", None).as_deref(), Some("ERR_VALIDATION"));
        let big = "x".repeat(64 * 1024 + 1);
        assert_eq!(code("a", Some(&big)).as_deref(), Some("ERR_VALIDATION"));
        assert_eq!(code("a", Some(&big[1..])), None);
    }
}
