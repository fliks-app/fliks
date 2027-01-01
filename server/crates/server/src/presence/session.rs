//! The `LiveSession` shape, its defaults and the engine-side mappings (`presence.md` rules 2-9).
use super::Play;
use crate::account_session::QueueState;
use crate::events::{
    Identity,
    event::{PlayState, QualityRung, StemMode},
};
use fliks_engine_core::api::{
    AudioPlan, BitrateHint, ClientInfo, Decision, PlayMethod, SessionKind, SessionSnapshot,
    TranscodeReason,
};
use std::collections::BTreeMap;

/// Who watches what on which SSE connection; `started_at`/`last_beat` are epoch ms.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveSession {
    pub session_id: String,
    /// The engine's `ownerId`: every ownership check compares it; empty is unknown, so refused.
    pub owner_key: String,
    /// The account behind `owner_key`; a share guest has none.
    pub user_id: Option<i32>,
    pub username: Option<String>,
    pub media_file_id: u32,
    pub media_title: Option<String>,
    pub media_type: Option<String>,
    pub poster_url: Option<String>,
    pub fanart_url: Option<String>,
    pub profile_hash: Option<String>,
    pub quality: Option<String>,
    pub qualities: Option<Vec<QualityRung>>,
    /// The launcher's account when a remote control started this playback.
    pub attributed_user_id: Option<i32>,
    pub autoplay_blocked: bool,
    pub has_next: bool,
    pub kind: SessionKind,
    pub device_label: Option<String>,
    pub system_name: Option<String>,
    pub app_version: Option<String>,
    pub sse_connection_id: Option<String>,
    /// The device last seen beating this session; outlives the SSE connection it came from.
    pub owner: Option<Identity>,
    pub started_at: f64,
    pub last_beat: f64,
    pub position: f64,
    pub state: PlayState,
    pub episode_label: Option<String>,
    /// The catalog item the heartbeat names; a file spanning several episodes cannot tell.
    pub item_id: Option<i32>,
    /// The item's media and episode, and the length its last beat gave (`presence.md` rules 3, 7).
    pub media_id: Option<i32>,
    pub episode_id: Option<i32>,
    pub duration: Option<f64>,
    /// What the beats said it plays (`presence.md` rule 29).
    pub play: Option<Play>,
    pub supports_volume: Option<bool>,
    pub subtitle_id: Option<String>,
    pub audio_track_index: Option<i32>,
    pub subtitle_track_index: Option<i32>,
    pub volume: Option<f64>,
    pub muted: Option<bool>,
    pub playback_rate: f64,
    pub stem_mode: Option<StemMode>,
    pub vocal_level: Option<f64>,
    pub pitch: Option<i32>,
    pub stems_available: Option<bool>,
    /// A karaoke stage is open over the session (`karaoke.md` rule 42).
    pub karaoke_stage: Option<bool>,
    /// The playing device holds the track until its stems are ready (`karaoke.md` rule 43).
    pub karaoke_hold: Option<bool>,
    pub can_shift_key: Option<bool>,
    /// The audio queue the device last reported (`heartbeat.md` rule 25).
    pub queue: Option<QueueState>,
    pub audio_plan: Option<AudioPlan>,
    pub source_fps: Option<f64>,
    pub bitrate_by_quality: Option<BTreeMap<String, BitrateHint>>,
    pub hdr_ladder: bool,
    pub transcode_reasons: Vec<TranscodeReason>,
    pub client_tonemap: bool,
}

/// What playback-info knows when it opens a session (`presenceInput`, rule 5).
pub struct Facts<'a> {
    pub session_id: &'a str,
    pub owner_key: &'a str,
    pub media_file_id: u32,
    pub profile_hash: Option<&'a str>,
    pub quality: Option<&'a str>,
    pub kind: SessionKind,
    pub decision: &'a Decision,
    pub client: &'a ClientInfo,
    /// The tags sent to the engine at open ([`to_tags`]).
    pub tags: &'a BTreeMap<String, String>,
    pub position_s: f64,
    pub media_id: Option<i32>,
    pub episode_id: Option<i32>,
}

/// `DirectPlay` -> directplay, `DirectStream` -> remux, else transcode.
pub fn kind_of(m: PlayMethod) -> SessionKind {
    match m {
        PlayMethod::DirectPlay => SessionKind::Directplay,
        PlayMethod::DirectStream => SessionKind::Remux,
        PlayMethod::Transcode => SessionKind::Transcode,
    }
}

/// The engine-opaque tags that survive a host restart (rule 6).
#[derive(Default)]
pub struct Tags {
    pub username: Option<String>,
    pub media_title: Option<String>,
    pub media_type: Option<String>,
    pub poster_url: Option<String>,
    pub fanart_url: Option<String>,
    pub sse_connection_id: Option<String>,
    pub attributed_user_id: Option<i32>,
    /// The client address is public (`http::origin::is_remote`): the egress sampler's WAN share.
    pub remote: bool,
}

/// The tag that marks a session whose client is outside the home.
pub const REMOTE_TAG: &str = "remote";

/// Whether an engine snapshot's tags carry the remote marking.
pub fn is_remote(tags: &BTreeMap<String, String>) -> bool {
    tags.get(REMOTE_TAG).is_some_and(|v| v == "1")
}

/// Drops absent and empty values.
pub fn to_tags(t: &Tags) -> BTreeMap<String, String> {
    let attributed = t.attributed_user_id.map(|n| n.to_string());
    [
        ("username", t.username.clone()),
        ("mediaTitle", t.media_title.clone()),
        ("mediaType", t.media_type.clone()),
        ("posterUrl", t.poster_url.clone()),
        ("fanartUrl", t.fanart_url.clone()),
        ("sseConnectionId", t.sse_connection_id.clone()),
        ("attributedUserId", attributed),
        (REMOTE_TAG, t.remote.then(|| "1".to_owned())),
    ]
    .into_iter()
    .filter_map(|(k, v)| v.filter(|v| !v.is_empty()).map(|v| (k.to_owned(), v)))
    .collect()
}

/// A client heartbeat: `Some` overwrites, `Some(None)` clears (a JSON `null`), `None` keeps.
#[derive(Debug, Default, Clone)]
pub struct Beat {
    pub position: Option<f64>,
    pub state: Option<PlayState>,
    pub quality: Option<Option<String>>,
    pub qualities: Option<Option<Vec<QualityRung>>>,
    pub autoplay_blocked: Option<bool>,
    pub has_next: Option<bool>,
    pub episode_label: Option<Option<String>>,
    pub item_id: Option<i32>,
    pub media_id: Option<i32>,
    pub episode_id: Option<Option<i32>>,
    pub duration: Option<Option<f64>>,
    pub supports_volume: Option<Option<bool>>,
    pub subtitle_id: Option<Option<String>>,
    pub audio_track_index: Option<Option<i32>>,
    pub subtitle_track_index: Option<Option<i32>>,
    /// A present value rebinds the session to that SSE connection (a reconnect re-attaches).
    pub sse_connection_id: Option<String>,
    /// A resolved identity replaces the remembered one; `None` keeps it.
    pub owner: Option<Identity>,
    pub volume: Option<Option<f64>>,
    pub muted: Option<Option<bool>>,
    pub playback_rate: Option<f64>,
    pub stem_mode: Option<Option<StemMode>>,
    pub vocal_level: Option<Option<f64>>,
    pub pitch: Option<Option<i32>>,
    pub stems_available: Option<Option<bool>>,
    pub karaoke_stage: Option<Option<bool>>,
    pub karaoke_hold: Option<Option<bool>>,
    pub can_shift_key: Option<Option<bool>>,
    /// A valid beat queue replaces the stored one; `None` keeps it.
    pub queue: Option<QueueState>,
}

impl LiveSession {
    /// The target of the device last seen beating this session.
    pub fn target_id(&self) -> Option<&str> {
        self.owner
            .as_ref()?
            .target_id
            .as_deref()
            .filter(|t| !t.is_empty())
    }

    /// Defaults of rule 3 for everything the facts do not give.
    pub fn from_facts(f: &Facts, now: f64) -> Self {
        let r = &f.decision.response;
        let tag = |k: &str| f.tags.get(k).cloned();
        Self {
            session_id: f.session_id.to_owned(),
            owner_key: f.owner_key.to_owned(),
            user_id: f.owner_key.parse().ok(),
            username: tag("username"),
            media_file_id: f.media_file_id,
            media_title: tag("mediaTitle"),
            media_type: tag("mediaType"),
            poster_url: tag("posterUrl"),
            fanart_url: tag("fanartUrl"),
            profile_hash: f.profile_hash.map(str::to_owned),
            quality: f.quality.map(str::to_owned),
            qualities: None,
            attributed_user_id: tag("attributedUserId").and_then(|v| v.parse().ok()),
            autoplay_blocked: false,
            has_next: false,
            kind: f.kind,
            device_label: f.client.user_agent.clone(),
            system_name: f.client.system_name.clone(),
            app_version: f.client.app_version.clone(),
            sse_connection_id: tag("sseConnectionId"),
            owner: None,
            started_at: now,
            last_beat: now,
            position: f.position_s,
            state: PlayState::Playing,
            episode_label: None,
            item_id: None,
            media_id: f.media_id,
            episode_id: f.episode_id,
            duration: None,
            play: None,
            supports_volume: Some(true),
            subtitle_id: None,
            audio_track_index: None,
            subtitle_track_index: None,
            volume: None,
            playback_rate: 1.0,
            stem_mode: None,
            vocal_level: None,
            pitch: None,
            stems_available: None,
            karaoke_stage: None,
            karaoke_hold: None,
            can_shift_key: None,
            queue: None,
            muted: None,
            audio_plan: Some(r.audio_plan.clone()),
            source_fps: r.source.frame_rate.as_deref().and_then(parse_source_fps),
            bitrate_by_quality: r.transcode_bitrate_by_quality.clone(),
            hdr_ladder: f.decision.use_hdr_ladder,
            transcode_reasons: r.transcode_reasons.clone(),
            client_tonemap: r.client_tonemap,
        }
    }

    /// `restorePresence`: the engine's clocks and state; the client-reported fields stay defaulted
    /// until the next heartbeat.
    pub fn from_snapshot(s: &SessionSnapshot) -> Self {
        let mut live = Self::from_facts(
            &Facts {
                session_id: &s.session_id,
                owner_key: s.owner_id.as_deref().unwrap_or_default(),
                media_file_id: s.media_file_id,
                profile_hash: s.profile_hash.as_deref(),
                quality: s.quality.as_deref(),
                kind: s.kind,
                decision: &s.decision,
                client: &s.client,
                tags: &s.tags,
                position_s: s.position_s,
                media_id: None,
                episode_id: None,
            },
            s.opened_at_ms,
        );
        live.last_beat = s.last_beat_ms;
        live.state = match s.state.as_str() {
            "paused" => PlayState::Paused,
            "buffering" => PlayState::Buffering,
            _ => PlayState::Playing,
        };
        live
    }

    pub(super) fn apply(&mut self, b: &Beat, now: f64) {
        self.last_beat = now;
        if let Some(v) = b.position {
            self.position = v;
        }
        if let Some(v) = &b.state {
            self.state = v.clone();
        }
        macro_rules! set {
            ($($f:ident),*) => {$(if let Some(v) = &b.$f { self.$f = v.clone(); })*};
        }
        set!(
            quality,
            qualities,
            autoplay_blocked,
            has_next,
            episode_label,
            episode_id,
            duration,
            supports_volume,
            subtitle_id,
            audio_track_index,
            subtitle_track_index,
            volume,
            muted,
            stem_mode,
            vocal_level,
            pitch,
            stems_available,
            karaoke_stage,
            karaoke_hold,
            can_shift_key
        );
        if let Some(r) = b.playback_rate {
            self.playback_rate = r;
        }
        if let Some(m) = b.media_id {
            self.media_id = Some(m);
        }
        if b.item_id.is_some() {
            self.item_id = b.item_id;
        }
        if let Some(c) = b.sse_connection_id.as_ref().filter(|c| !c.is_empty()) {
            self.sse_connection_id = Some(c.clone());
        }
        if b.owner.is_some() {
            self.owner.clone_from(&b.owner);
        }
        if b.queue.is_some() {
            self.queue.clone_from(&b.queue);
        }
    }
}

/// A decimal ("23.976") or a rational ("24000/1001") frame rate; `None` when unknown.
pub fn parse_source_fps(raw: &str) -> Option<f64> {
    if let Some((n, d)) = raw.split_once('/') {
        let (n, d) = (n.trim().parse::<f64>().ok()?, d.trim().parse::<f64>().ok()?);
        return (n > 0.0 && d > 0.0).then(|| n / d);
    }
    raw.trim()
        .parse::<f64>()
        .ok()
        .filter(|v| *v != 0.0 && v.is_finite())
}
