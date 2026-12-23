//! Presence (`docs/spec/presence.md`): the host's in-memory mirror of the engine's on-demand sessions.
//! No TTL and no GC, the engine owns expiry; readers filter stale entries ([`ttl_ms`], [`streams`]).
mod feed;
mod plays;
mod session;

pub use feed::spawn;
pub use plays::{Change, Play, PlayEvent};
pub use session::{
    Beat, Facts, LiveSession, REMOTE_TAG, Tags, is_remote, kind_of, parse_source_fps, to_tags,
};

use crate::sync::MutexExt;
use crate::{
    engine::Engine,
    events::{SseEvent, event::Num},
    state::AppState,
};
use fliks_engine_core::api::{SessionKind, SessionSnapshot};
use serde::Serialize;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tokio::sync::broadcast;

/// Epoch milliseconds, the unit of every presence clock.
pub fn now_ms() -> f64 {
    fliks_domain::js::now_ms() as f64
}

/// `liveSessionTtlMs`, read lazily from `STREAM_LIVE_SESSION_TTL_MS` (positive integer, else 30 000).
pub fn ttl_ms() -> f64 {
    f64::from(crate::engine::lifetime(|k| std::env::var(k).ok()).live_session_ttl_ms)
}

/// Keyed by the engine's sid; cheap to clone, every clone shares the map.
#[derive(Clone)]
pub struct Presence {
    sessions: Arc<Mutex<HashMap<String, LiveSession>>>,
    /// Sent under the `sessions` lock, so listeners hear the transitions in order.
    plays: broadcast::Sender<PlayEvent>,
}

impl Default for Presence {
    fn default() -> Self {
        Self {
            sessions: Arc::default(),
            plays: broadcast::Sender::new(256),
        }
    }
}

impl Presence {
    fn map(&self) -> std::sync::MutexGuard<'_, HashMap<String, LiveSession>> {
        self.sessions.lock_clean()
    }

    /// The transitions of rule 29, from now on.
    pub fn plays(&self) -> broadcast::Receiver<PlayEvent> {
        self.plays.subscribe()
    }

    fn tell(&self, events: impl IntoIterator<Item = PlayEvent>) {
        for e in events {
            // An error only says that nobody listens.
            let _ = self.plays.send(e);
        }
    }

    /// playback-info: always overwrites the entry with the same sid.
    pub fn create(&self, s: LiveSession) -> LiveSession {
        self.map().insert(s.session_id.clone(), s.clone());
        s
    }

    /// Presence of a session this process did not open: inserts only when the sid is unknown and
    /// returns the entry now in the registry.
    pub fn restore(&self, s: &SessionSnapshot) -> LiveSession {
        self.map()
            .entry(s.session_id.clone())
            .or_insert_with(|| LiveSession::from_snapshot(s))
            .clone()
    }

    /// Lazy restore for the heartbeat path (rule 18): when the engine did not lose the session and
    /// [`peek`](Self::peek) is `None`, asks the engine for the sid and restores it. `None` = engine 404.
    pub async fn restore_sid(
        &self,
        engine: &Engine,
        sid: &str,
    ) -> Result<Option<LiveSession>, crate::engine::EngineError> {
        Ok(engine.get_session(sid).await?.map(|s| self.restore(&s)))
    }

    /// Applies a client heartbeat; `None` for an unknown sid (the client re-issues playback-info).
    pub fn heartbeat(&self, sid: &str, beat: &Beat) -> Option<LiveSession> {
        let mut map = self.map();
        let s = map.get_mut(sid)?;
        s.apply(beat, now_ms());
        self.tell(s.step());
        Some(s.clone())
    }

    /// The server logged a play of `item`, which `sid` plays (rule 29).
    pub fn completed(&self, sid: &str, item: i32) {
        let mut map = self.map();
        self.tell(map.get_mut(sid).and_then(|s| s.finish(item)));
    }

    /// Drops the entry, returning it so the caller can tell QoE; engine calls stay with the caller.
    pub fn stop(&self, sid: &str) -> Option<LiveSession> {
        let mut map = self.map();
        let mut s = map.remove(sid)?;
        self.tell(s.leave());
        Some(s)
    }

    pub fn peek(&self, sid: &str) -> Option<LiveSession> {
        self.map().get(sid).cloned()
    }

    /// Oldest first, so a linear scan by connection is deterministic.
    pub fn list(&self) -> Vec<LiveSession> {
        let mut all: Vec<_> = self.map().values().cloned().collect();
        all.sort_by(|a, b| {
            (a.started_at, &a.session_id)
                .partial_cmp(&(b.started_at, &b.session_id))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        all
    }

    pub fn size(&self) -> usize {
        self.map().len()
    }

    /// The engine listed `snaps`: unknown ones are restored, entries the list lacks are dropped
    /// unless opened after `listed_at` (those sids come back). Existing entries keep their heartbeat-fed fields.
    fn resync(&self, snaps: &[SessionSnapshot], listed_at: f64) -> Vec<String> {
        let mut map = self.map();
        for s in snaps {
            map.entry(s.session_id.clone())
                .or_insert_with(|| LiveSession::from_snapshot(s));
        }
        let mut dropped = vec![];
        map.retain(|sid, s| {
            let keep = s.started_at >= listed_at || snaps.iter().any(|n| &n.session_id == sid);
            if !keep {
                self.tell(s.leave());
                dropped.push(sid.clone());
            }
            keep
        });
        dropped
    }
}

/// Tells the owner's account and household that `live` stopped (`remote.stopped`, then the target list).
pub fn announce_stopped(st: &AppState, live: &LiveSession) {
    let Some(user) = live.user_id else { return };
    match live.target_id().map(str::to_owned) {
        Some(target_id) => st.hub.emit_to_user(
            user,
            SseEvent::RemoteStopped {
                target_id,
                session_id: live.session_id.clone(),
            },
        ),
        None => {
            tracing::debug!(session = %live.session_id, "stopped with no live target, no stop announced")
        }
    }
    st.hub.emit_to_user(user, SseEvent::RemoteTargetsChanged {});
}

/// A presence session bound to an SSE connection, for `/api/remote/targets` (`remote.md` rule 5).
#[derive(Debug)]
pub struct Live {
    pub connection_id: String,
    /// From the session even when stale.
    pub system_name: Option<String>,
    /// `None` once `now - lastBeat > liveSessionTtlMs`.
    pub now_playing: Option<NowPlaying>,
}

/// The `remote.state` payload read from the session (`remote.md` rule 5), so a picked target shows its card at once.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NowPlaying {
    pub session_id: String,
    pub media_id: Option<i64>,
    pub media_file_id: i64,
    pub episode_id: Option<i64>,
    pub item_id: Option<i64>,
    pub media_title: Option<String>,
    pub media_type: Option<String>,
    pub episode_label: Option<String>,
    pub poster_url: Option<String>,
    pub fanart_url: Option<String>,
    pub position_seconds: Num,
    pub duration_seconds: Option<Num>,
    pub state: crate::events::event::PlayState,
    pub volume: Option<Num>,
    pub muted: Option<bool>,
    pub playback_rate: Num,
    pub stem_mode: Option<crate::events::event::StemMode>,
    pub vocal_level: Option<Num>,
    pub pitch: Option<i64>,
    pub stems_available: Option<bool>,
    pub karaoke_stage: Option<bool>,
    pub karaoke_hold: Option<bool>,
    pub can_shift_key: Option<bool>,
    pub queue: Option<crate::account_session::QueueState>,
    pub supports_volume: Option<bool>,
    pub subtitle_id: Option<String>,
    pub quality: Option<String>,
    pub qualities: Option<Vec<crate::events::event::QualityRung>>,
    pub autoplay_blocked: bool,
    pub has_next: bool,
    pub audio_track_index: Option<i64>,
    pub subtitle_track_index: Option<i64>,
}

/// Sessions with an SSE connection id, oldest first; the swap point for `live_sessions` in remote.
pub async fn live_sessions(st: &AppState) -> Vec<Live> {
    let ring = st.image_keys.ring().await;
    let mut live = live_at(st.presence.list(), now_ms(), ttl_ms());
    for n in live.iter_mut().filter_map(|l| l.now_playing.as_mut()) {
        n.poster_url = ring.wrap_opt(n.poster_url.as_deref());
        n.fanart_url = ring.wrap_opt(n.fanart_url.as_deref());
    }
    live
}

fn live_at(sessions: Vec<LiveSession>, now: f64, ttl: f64) -> Vec<Live> {
    sessions
        .into_iter()
        .filter_map(|s| {
            let connection_id = s.sse_connection_id.clone()?;
            let fresh = now - s.last_beat <= ttl;
            Some(Live {
                connection_id,
                system_name: s.system_name.clone(),
                now_playing: fresh.then(|| NowPlaying {
                    session_id: s.session_id,
                    media_id: s.media_id.map(i64::from),
                    media_file_id: i64::from(s.media_file_id),
                    episode_id: s.episode_id.map(i64::from),
                    item_id: s.item_id.map(i64::from),
                    media_title: s.media_title,
                    media_type: s.media_type,
                    episode_label: s.episode_label,
                    poster_url: s.poster_url,
                    fanart_url: s.fanart_url,
                    position_seconds: Num(s.position),
                    duration_seconds: s.duration.map(Num),
                    state: s.state,
                    volume: s.volume.map(Num),
                    muted: s.muted,
                    playback_rate: Num(s.playback_rate),
                    stem_mode: s.stem_mode,
                    vocal_level: s.vocal_level.map(Num),
                    pitch: s.pitch.map(i64::from),
                    stems_available: s.stems_available,
                    karaoke_stage: s.karaoke_stage,
                    karaoke_hold: s.karaoke_hold,
                    can_shift_key: s.can_shift_key,
                    queue: s.queue,
                    supports_volume: s.supports_volume,
                    subtitle_id: s.subtitle_id,
                    quality: s.quality,
                    qualities: s.qualities,
                    autoplay_blocked: s.autoplay_blocked,
                    has_next: s.has_next,
                    audio_track_index: s.audio_track_index.map(i64::from),
                    subtitle_track_index: s.subtitle_track_index.map(i64::from),
                }),
            })
        })
        .collect()
}

/// One row of `GET /api/system/streams`: the presence entry joined with the engine's snapshot.
#[derive(Debug)]
pub struct Stream {
    pub live: LiveSession,
    pub engine: Option<SessionSnapshot>,
}

impl Stream {
    pub fn mode(&self) -> SessionKind {
        self.live.kind
    }

    /// `original` for direct play, else the engine's rung, else the session's.
    pub fn quality(&self) -> String {
        if self.live.kind == SessionKind::Directplay {
            return "original".into();
        }
        let eng = self.engine.as_ref().and_then(|e| e.quality.clone());
        eng.or_else(|| self.live.quality.clone())
            .unwrap_or_else(|| "original".into())
    }

    /// `none` for direct play and remux, else the job's actual hardware, else the host's (`host_hw`).
    pub fn hw_accel(&self, host_hw: &str) -> String {
        if self.live.kind != SessionKind::Transcode {
            return "none".into();
        }
        let job = self.engine.as_ref().and_then(|e| e.job.as_ref());
        job.map_or_else(
            || host_hw.to_owned(),
            |j| format!("{:?}", j.actual_hw).to_lowercase(),
        )
    }

    /// Epoch ms: the engine's last beat when known, else the registry's.
    pub fn last_activity_ms(&self) -> f64 {
        self.engine
            .as_ref()
            .map_or(self.live.last_beat, |e| e.last_beat_ms)
    }
}

/// The live rows (rule 12): with the engine's list, entries it lists; without it (not running or
/// the call failed), entries beaten within the TTL.
pub async fn streams(st: &AppState) -> Vec<Stream> {
    let listed = if st.engine.runtime() {
        st.engine
            .list_sessions(&crate::engine::SessionFilter::default())
            .await
            .map_err(|e| tracing::warn!("engine sessions: {e}"))
            .ok()
    } else {
        None
    };
    select(st.presence.list(), listed, now_ms(), ttl_ms())
}

fn select(
    sessions: Vec<LiveSession>,
    listed: Option<Vec<SessionSnapshot>>,
    now: f64,
    ttl: f64,
) -> Vec<Stream> {
    let mut by_sid: Option<HashMap<_, _>> =
        listed.map(|l| l.into_iter().map(|s| (s.session_id.clone(), s)).collect());
    sessions
        .into_iter()
        .filter_map(|live| match by_sid.as_mut() {
            Some(m) => m.remove(&live.session_id).map(|e| (live, Some(e))),
            None => (live.last_beat > now - ttl).then_some((live, None)),
        })
        .map(|(live, engine)| Stream { live, engine })
        .collect()
}

#[cfg(test)]
mod tests;
