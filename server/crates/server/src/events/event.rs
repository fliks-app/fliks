//! Wire events (`docs/spec/events-hub.md`, Events): the 77 `SseEvent` types, the 12 `DomainEvent`
//! types and the plugin envelope. Field names and omission rules follow `JSON.stringify` of the 4.x objects.
use crate::http::json::present;
use fliks_domain::media::{family::Family, kind::MediaKind};
use serde::{Deserialize, Serialize, Serializer};
use serde_json::Value;

/// A JS number: whole values serialize as integers (`5`, never `5.0`), like `JSON.stringify`.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Num(pub f64);

impl Serialize for Num {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if self.0.fract() == 0.0 && self.0.abs() < 9.0e15 {
            s.serialize_i64(self.0 as i64)
        } else {
            s.serialize_f64(self.0)
        }
    }
}

impl From<i64> for Num {
    fn from(v: i64) -> Self {
        Self(v as f64)
    }
}

impl From<f64> for Num {
    fn from(v: f64) -> Self {
        Self(v)
    }
}

/// `MediaProgressSubject`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Subject {
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media_type: Option<MediaKind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub season_number: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub episode_number: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub episode_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub episode_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quality: Option<String>,
}

/// The failures of an import run: the first `MAX` messages and the total, for the completion event.
#[derive(Debug, Default)]
pub struct ImportErrors {
    pub first: Vec<String>,
    pub total: i64,
}

impl ImportErrors {
    const MAX: usize = 50;

    pub fn push(&mut self, message: String) {
        self.total += 1;
        if self.first.len() < Self::MAX {
            self.first.push(message);
        }
    }
}

/// An external user an import skipped because a Fliks account holds its name: the admin maps it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnmappedUser {
    pub provider: String,
    pub external_id: String,
    pub username: String,
}

/// The first `ImportErrors::MAX` unmapped users of an import run and the total.
#[derive(Debug, Default)]
pub struct ImportUnmapped {
    pub first: Vec<UnmappedUser>,
    pub total: i64,
}

impl ImportUnmapped {
    pub fn push(&mut self, user: UnmappedUser) {
        self.total += 1;
        if self.first.len() < ImportErrors::MAX {
            self.first.push(user);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DownloadState {
    Queued,
    Active,
    Stalled,
    Paused,
    Importing,
    /// A core search or grab of the unit is running; no transfer exists yet.
    Searching,
}

/// One download of a `download.progress` snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Download {
    pub r#ref: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub season_number: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub episode_number: Option<i64>,
    /// The tracks a per-track grab targets; empty for the whole media.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub item_ids: Vec<i64>,
    pub progress: Num,
    pub dlspeed: Num,
    pub eta: Num,
    pub state: DownloadState,
    /// Bytes of the release, null while unknown.
    pub size: Option<i64>,
    /// The queue row behind it, null for a search and for a grab no provider reported yet.
    pub queue_id: Option<i64>,
    /// The book want it serves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub want: Option<DownloadWant>,
}

/// One want of a book; a null language is any.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DownloadWant {
    pub family: String,
    pub language: Option<String>,
}

/// From the stored pair, whose `""` is any language.
impl From<(String, String)> for DownloadWant {
    fn from((family, language): (String, String)) -> Self {
        Self {
            family,
            language: Some(language).filter(|l| !l.is_empty()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlayerAction {
    Pause,
    Play,
    Stop,
    Message,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RemoteAction {
    Load,
    Play,
    Pause,
    Playpause,
    Stop,
    Seek,
    Volume,
    Mute,
    Next,
    Prev,
    Shuffle,
    Repeat,
    Queue,
    Enqueue,
    Audio,
    Subtitle,
    Quality,
    Karaoke,
    Browse,
    Key,
    Text,
}

/// A press of a phone's remote (`remote.md` rule 35c).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoteKey {
    Up,
    Down,
    Left,
    Right,
    Ok,
    Back,
    Home,
    Playpause,
    VolumeUp,
    VolumeDown,
    Mute,
}

/// What a TV's screen is doing (`remote.md` rule 21f).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Screen {
    /// Someone is using it.
    pub active: bool,
    pub field: Option<ScreenField>,
}

/// The text field open on a TV.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScreenField {
    pub id: String,
    pub kind: FieldKind,
    pub secret: bool,
    /// Never set for a secret field.
    pub text: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FieldKind {
    Search,
    Address,
    Name,
    Password,
    Text,
}

/// The stem mix of a `karaoke` command and report (`remote.md` rule 35b).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StemMode {
    Original,
    Guide,
    Instrumental,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Repeat {
    Off,
    All,
    One,
}

/// Where an `enqueue` puts its tracks.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EnqueueAt {
    Next,
    Last,
}

/// The queue of an audio playback and the position in it (`remote.md` rule 35).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Queue {
    pub item_ids: Vec<i64>,
    pub index: i64,
}

/// `Option<Option<T>>` as the wire shows it: absent is `None`, `null` is `Some(None)`.
mod present {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<T: Serialize, S: Serializer>(
        v: &Option<Option<T>>,
        s: S,
    ) -> Result<S::Ok, S::Error> {
        v.as_ref().and_then(Option::as_ref).serialize(s)
    }

    pub fn deserialize<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
        d: D,
    ) -> Result<Option<Option<T>>, D::Error> {
        Option::<T>::deserialize(d).map(Some)
    }
}

/// Why a player is told to reload its stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReloadReason {
    /// The session's init changed: the stream itself is healthy.
    HwFallback,
    /// The machine running the session is gone: the session ends.
    NodeLost,
}

/// 4.x stores and relays any truthy heartbeat `state` verbatim, whatever its JSON type.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlayState {
    Playing,
    Paused,
    Buffering,
    #[serde(untagged)]
    Other(Value),
}

/// One rung of a remote target's quality ladder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QualityRung {
    pub id: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub low_bandwidth: Option<bool>,
}

/// The outcome of a manual grab, echoing the call's `scope`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GrabBest {
    pub scope: Value,
    pub outcome: String,
    /// For `busy`, the instant the providers are ready again when they told it.
    pub detail: String,
}

/// The queue rows of one plugin that changed; `null` rows mean the page reloads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcquisitionQueue {
    pub plugin_id: String,
    pub rows: Option<Vec<Value>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginRef {
    pub plugin_id: String,
}

/// Everything a client can receive on `/api/system/events` except `ping` and `plugin.*` (see `RawEvent`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all_fields = "camelCase")]
// `RemoteState` is the one wide frame: the wire payload, built once per beat and sent whole.
#[allow(clippy::large_enum_variant)]
pub enum SseEvent {
    #[serde(rename = "sse.connected")]
    SseConnected { connection_id: String },
    #[serde(rename = "task.progress")]
    TaskProgress {
        command: String,
        current: Num,
        total: Num,
        message: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subject: Option<Subject>,
    },
    #[serde(rename = "subtitle.synced")]
    SubtitleSynced {
        subtitle_id: i64,
        language: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        media_id: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        automatic: Option<bool>,
    },
    #[serde(rename = "subtitle.sync_failed")]
    SubtitleSyncFailed {
        subtitle_id: i64,
        error: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        media_id: Option<i64>,
    },
    #[serde(rename = "subtitle.sync_cancelled")]
    SubtitleSyncCancelled {
        subtitle_id: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        media_id: Option<i64>,
    },
    #[serde(rename = "subtitle.downloaded")]
    SubtitleDownloaded {
        media_id: i64,
        title: String,
        language: String,
        provider: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subtitle_id: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        automatic: Option<bool>,
    },
    #[serde(rename = "subtitle.failed")]
    SubtitleFailed {
        media_id: i64,
        title: String,
        language: String,
        error: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scope: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        automatic: Option<bool>,
    },
    #[serde(rename = "media.file_changed")]
    MediaFileChanged { media_id: i64, media_file_id: i64 },
    #[serde(rename = "subtitle.list_changed")]
    SubtitleListChanged { media_id: i64 },
    #[serde(rename = "subtitle.translation_progress")]
    SubtitleTranslationProgress {
        subtitle_id: i64,
        media_id: i64,
        progress: Num,
    },
    #[serde(rename = "import.complete")]
    ImportComplete {
        media_id: i64,
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        season_number: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        episode_number: Option<i64>,
    },
    #[serde(rename = "import.failed")]
    ImportFailed {
        media_id: i64,
        title: String,
        error: String,
    },
    #[serde(rename = "download.progress")]
    DownloadProgress {
        media_id: i64,
        media_type: MediaKind,
        downloads: Vec<Download>,
    },
    #[serde(rename = "stalled.removed")]
    StalledRemoved { title: String },
    #[serde(rename = "queue.updated")]
    QueueUpdated {},
    /// The optimizer queue gained, lost or reordered jobs, or was paused or resumed.
    #[serde(rename = "optimize.queue_changed")]
    OptimizeQueueChanged {},
    #[serde(rename = "optimize.job_changed")]
    OptimizeJobChanged { job_id: i64, state: String },
    #[serde(rename = "optimize.job_progress")]
    OptimizeJobProgress {
        job_id: i64,
        progress: Num,
        /// `pauseReason` is set; kept for clients that read the flag.
        paused: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pause_reason: Option<String>,
        /// The device the job runs on when it is not its leased one.
        runs_on: Option<String>,
        /// `upload` while the output goes to the server; `progress` then stays at 1.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stage: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        uploaded: Option<Num>,
    },
    /// A playback node changed state (`library-optimize-workers.md` N11).
    #[serde(rename = "optimize.node_state")]
    OptimizeNodeState {
        token_id: i32,
        state: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// An engine model (`ModelInfo`) started or ended a download, progressed, or was deleted.
    #[serde(rename = "karaoke.model_changed")]
    KaraokeModelChanged { model: Value },
    #[serde(rename = "karaoke.job_changed")]
    KaraokeJobChanged {
        item_id: i64,
        state: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stage: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        progress: Option<Num>,
    },
    /// A sing request's whole row (`docs/spec/karaoke.md` rule 48).
    #[serde(rename = "karaoke.request_changed")]
    KaraokeRequestChanged {
        #[serde(flatten)]
        request: serde_json::Map<String, Value>,
    },
    #[serde(rename = "activity.changed")]
    ActivityChanged {},
    #[serde(rename = "task.changed")]
    TaskChanged {},
    #[serde(rename = "livetv.recordings.changed")]
    LivetvRecordingsChanged {},
    /// Sent to the one user whose live session the server ended.
    #[serde(rename = "livetv.session.ended")]
    LivetvSessionEnded { session_id: String, reason: String },
    #[serde(rename = "acquisition.grab-best")]
    AcquisitionGrabBest { payload: GrabBest },
    #[serde(rename = "acquisition.queue")]
    AcquisitionQueue { payload: AcquisitionQueue },
    #[serde(rename = "acquisition.sources")]
    AcquisitionSources { payload: PluginRef },
    #[serde(rename = "request.changed")]
    RequestChanged {
        request_id: i64,
        status: String,
        kind: String,
    },
    #[serde(rename = "command.started")]
    CommandStarted { name: String },
    #[serde(rename = "command.completed")]
    CommandCompleted { name: String, status: String },
    #[serde(rename = "rescan.started")]
    RescanStarted { media_id: i64, title: String },
    #[serde(rename = "rescan.completed")]
    RescanCompleted {
        media_id: i64,
        title: String,
        added: i64,
        removed: i64,
        updated: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subtitle_removed_missing: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subtitle_removed_duplicates: Option<i64>,
    },
    #[serde(rename = "rescan.failed")]
    RescanFailed {
        media_id: i64,
        title: String,
        error: String,
    },
    #[serde(rename = "orphan_import.completed")]
    OrphanImportCompleted {
        created: i64,
        linked: i64,
        failed: i64,
    },
    #[serde(rename = "media.move.completed")]
    MediaMoveCompleted {
        media_id: i64,
        title: String,
        files: i64,
        leftover: i64,
    },
    #[serde(rename = "media.move.failed")]
    MediaMoveFailed {
        media_id: i64,
        title: String,
        error: String,
    },
    #[serde(rename = "media.files.delete_failed")]
    MediaFilesDeleteFailed { media_id: i64, title: String },
    #[serde(rename = "player.command")]
    PlayerCommand {
        session_id: String,
        media_file_id: i64,
        user_id: i64,
        action: PlayerAction,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<String>,
    },
    #[serde(rename = "markers.season.completed")]
    MarkersSeasonCompleted {
        media_id: i64,
        season_id: i64,
        season_number: i64,
        intros_detected: i64,
    },
    #[serde(rename = "metadata.started")]
    MetadataStarted { media_id: i64, title: String },
    #[serde(rename = "metadata.refreshed")]
    MetadataRefreshed {
        media_id: i64,
        title: String,
        manual: bool,
    },
    #[serde(rename = "metadata.failed")]
    MetadataFailed {
        media_id: i64,
        title: String,
        error: String,
    },
    #[serde(rename = "watch-history.import.started")]
    WatchHistoryImportStarted { server_id: i64, server_name: String },
    #[serde(rename = "watch-history.import.completed")]
    WatchHistoryImportCompleted {
        server_id: i64,
        server_name: String,
        users: i64,
        users_created: i64,
        imported: i64,
        favorites: i64,
        skipped: i64,
        errors: Vec<String>,
        error_count: i64,
        unmapped: Vec<UnmappedUser>,
        unmapped_count: i64,
    },
    #[serde(rename = "watch-history.import.failed")]
    WatchHistoryImportFailed {
        server_id: i64,
        server_name: String,
        error: String,
    },
    #[serde(rename = "seerr.import.started")]
    SeerrImportStarted {},
    #[serde(rename = "seerr.import.completed")]
    SeerrImportCompleted {
        users: i64,
        users_created: i64,
        imported: i64,
        updated: i64,
        skipped: i64,
        errors: Vec<String>,
        error_count: i64,
        unmapped: Vec<UnmappedUser>,
        unmapped_count: i64,
    },
    #[serde(rename = "seerr.import.failed")]
    SeerrImportFailed { error: String },
    #[serde(rename = "pairing.requested")]
    PairingRequested {
        user_id: i64,
        pairing_id: String,
        device_name: String,
        device_id: String,
        legacy_client: bool,
    },
    #[serde(rename = "pairing.cancelled")]
    PairingCancelled { user_id: i64, pairing_id: String },
    /// `username` signed a device in to the account that receives this.
    #[serde(rename = "device.signed_in")]
    DeviceSignedIn {
        user_id: i64,
        username: String,
        device_name: String,
    },
    #[serde(rename = "remote.command")]
    RemoteCommand {
        cmd_id: String,
        expires_at: i64,
        by_target_id: Option<String>,
        action: RemoteAction,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        media_id: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        media_type: Option<MediaKind>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        media_file_id: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        episode_id: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        item_id: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        position_seconds: Option<Num>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        level: Option<Num>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        muted: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        track_id: Option<String>,
        #[serde(
            default,
            deserialize_with = "present",
            skip_serializing_if = "Option::is_none"
        )]
        subtitle_id: Option<Option<String>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        quality_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        paused: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        queue: Option<Queue>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        shuffle: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        repeat: Option<Repeat>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<MediaKind>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        item_ids: Option<Vec<i64>>,
        #[serde(default, rename = "where", skip_serializing_if = "Option::is_none")]
        position: Option<EnqueueAt>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stem_mode: Option<StemMode>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pitch: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stage: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key: Option<RemoteKey>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        field_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        submit: Option<bool>,
    },
    #[serde(rename = "remote.state")]
    RemoteState {
        target_id: String,
        session_id: String,
        media_id: Option<i64>,
        /// Echoes the heartbeat body: absent stays absent, a JSON `null` stays `null`.
        #[serde(default, skip_serializing_if = "Option::is_none", with = "present")]
        media_file_id: Option<Option<i64>>,
        episode_id: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        item_id: Option<i64>,
        media_title: Option<String>,
        /// The kind of the played media: a controller picks the player family from it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        media_type: Option<String>,
        episode_label: Option<String>,
        poster_url: Option<String>,
        fanart_url: Option<String>,
        position_seconds: Num,
        #[serde(default, skip_serializing_if = "Option::is_none", with = "present")]
        duration_seconds: Option<Option<Num>>,
        state: PlayState,
        volume: Option<Num>,
        muted: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        playback_rate: Option<Num>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stem_mode: Option<StemMode>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        vocal_level: Option<Num>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pitch: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stems_available: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        karaoke_stage: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        karaoke_hold: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        can_shift_key: Option<bool>,
        /// Only on a beat that carries one: never the stored list on every beat.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        queue: Option<Box<crate::account_session::QueueState>>,
        supports_volume: Option<bool>,
        subtitle_id: Option<String>,
        quality: Option<String>,
        qualities: Option<Vec<QualityRung>>,
        autoplay_blocked: bool,
        has_next: bool,
        audio_track_index: Option<i64>,
        subtitle_track_index: Option<i64>,
        last_cmd_id: Option<String>,
        /// Why the command named by `last_cmd_id` was not applied; null when it was.
        last_cmd_refused: Option<String>,
    },
    /// A command answered with no session: `refused` is the reason, null when applied.
    #[serde(rename = "remote.ack")]
    RemoteAck {
        target_id: String,
        cmd_id: String,
        refused: Option<String>,
    },
    /// Its owner's connections only: a field's text is not the household's.
    #[serde(rename = "remote.screen")]
    RemoteScreen {
        target_id: String,
        #[serde(flatten)]
        screen: Screen,
    },
    #[serde(rename = "remote.targets_changed")]
    RemoteTargetsChanged {},
    /// `session_id` names the stopped session: a target can hold others (a preload, a download).
    #[serde(rename = "remote.stopped")]
    RemoteStopped {
        target_id: String,
        session_id: String,
    },
    /// Identity and ownership of the account session; observers refetch it (`session.md` rule 15).
    #[serde(rename = "session.changed")]
    SessionChanged {
        epoch: Option<i64>,
        item_id: Option<i64>,
        state: Option<String>,
        owner_target_id: Option<String>,
    },
    /// Its owner's connections only; clients refetch the rows.
    #[serde(rename = "playlist.changed")]
    PlaylistChanged { playlist_id: i32 },
    /// One like of the user was added or removed; the id fields repeat the granularity of the like row.
    #[serde(rename = "likes.changed")]
    LikesChanged {
        media_id: i32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        season_id: Option<i32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        item_id: Option<i32>,
        liked: bool,
    },
    #[serde(rename = "session.superseded")]
    SessionSuperseded {
        session_id: String,
        by_device_name: Option<String>,
        epoch: i64,
    },
    /// The player reloads at its position: the engine changed what the session's playlists point at
    /// (`hw_fallback`), or the node running it is gone (`node_lost`).
    #[serde(rename = "stream.reload")]
    StreamReload {
        session_id: String,
        reason: ReloadReason,
    },
    #[serde(rename = "social.followed")]
    SocialFollowed {
        user_id: i64,
        username: String,
        avatar: Option<String>,
    },
    #[serde(rename = "social.follow_request")]
    SocialFollowRequest {
        user_id: i64,
        username: String,
        avatar: Option<String>,
    },
    #[serde(rename = "social.follow_accepted")]
    SocialFollowAccepted {
        user_id: i64,
        username: String,
        avatar: Option<String>,
    },
    #[serde(rename = "social.content_recommended")]
    SocialContentRecommended {
        user_id: i64,
        username: String,
        avatar: Option<String>,
        media_title: String,
    },
    #[serde(rename = "social.share_received")]
    SocialShareReceived {
        user_id: i64,
        username: String,
        avatar: Option<String>,
        share_id: i64,
        title: String,
    },
    #[serde(rename = "party.state")]
    PartyState {
        party_id: i64,
        rev: i64,
        state: String,
        item: Value,
        anchor: Value,
        when_ms: Option<i64>,
        by: Option<Value>,
        action: Option<String>,
    },
    #[serde(rename = "party.members")]
    PartyMembers {
        party_id: i64,
        rev: i64,
        members: Value,
    },
    #[serde(rename = "party.settings")]
    PartySettings {
        party_id: i64,
        rev: i64,
        name: String,
        policy: String,
        reactions_enabled: bool,
        chat_enabled: bool,
        link_sharing: bool,
        rotation: bool,
        public: bool,
    },
    #[serde(rename = "party.message")]
    PartyMessage { party_id: i64, message: Value },
    #[serde(rename = "party.reaction")]
    PartyReaction {
        party_id: i64,
        user_id: i64,
        username: String,
        emoji: String,
    },
    #[serde(rename = "party.closed")]
    PartyClosed {
        party_id: i64,
        reason: String,
        by: Option<String>,
    },
    #[serde(rename = "party.invited")]
    PartyInvited {
        party_id: i64,
        name: String,
        scheduled_at: Option<String>,
        host: Value,
        item: Value,
    },
    #[serde(rename = "party.starting")]
    PartyStarting { party_id: i64, name: String },
    #[serde(rename = "party.updated")]
    PartyUpdated { party_id: i64 },
    #[serde(rename = "party.signal")]
    PartySignal {
        party_id: i64,
        from: Value,
        kind: String,
        data: Value,
    },
    #[serde(rename = "party.programme")]
    PartyProgramme {
        party_id: i64,
        rev: i64,
        item: Value,
    },
    #[serde(rename = "party.proposals")]
    PartyProposals { party_id: i64, proposals: Value },
    #[serde(rename = "notification")]
    Notification {
        id: String,
        ts: i64,
        ttl: i64,
        cat: String,
        title: String,
        body: String,
        url: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        image: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        actions: Option<Value>,
        badge: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tag: Option<String>,
    },
}

impl SseEvent {
    pub fn acquisition_sources(plugin_id: &str) -> Self {
        Self::AcquisitionSources {
            payload: PluginRef {
                plugin_id: plugin_id.to_owned(),
            },
        }
    }

    /// The types the household fan-out hook widens past their owner (rule 18).
    pub fn is_household_scoped(&self) -> bool {
        matches!(
            self,
            Self::RemoteState { .. }
                | Self::RemoteAck { .. }
                | Self::RemoteTargetsChanged {}
                | Self::RemoteStopped { .. }
        )
    }
}

/// A plugin event outside the closed union: wire `{"type":"plugin.<id>.<type>","payload":...}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawEvent {
    pub r#type: String,
    pub payload: Value,
}

/// A season and an episode number of a series.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EpisodeRef {
    pub season_number: i64,
    pub episode_number: i64,
}

/// An id of a work in an outside system, as the domain events name it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalId {
    pub provider: String,
    pub value: String,
}

/// In-process only: never reaches a browser (rules 37-39).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all_fields = "camelCase")]
pub enum DomainEvent {
    #[serde(rename = "media.imported")]
    MediaImported {
        media_id: i64,
        external_ids: Vec<ExternalId>,
        media_type: MediaKind,
        library_id: Option<i64>,
        added_by_user_id: Option<i64>,
    },
    #[serde(rename = "media.monitored.changed")]
    MediaMonitoredChanged { media_id: i64, monitored: bool },
    #[serde(rename = "media.season.monitored.changed")]
    MediaSeasonMonitoredChanged {
        media_id: i64,
        season_number: i64,
        monitored: bool,
    },
    #[serde(rename = "media.removed")]
    MediaRemoved {
        media_id: i64,
        external_ids: Vec<ExternalId>,
        media_type: MediaKind,
    },
    #[serde(rename = "media.files.imported")]
    MediaFilesImported {
        media_id: i64,
        family: Family,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        season_number: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        episode_number: Option<i64>,
        /// Every episode that is new to the library: a replaced file's episode is an upgrade, not listed.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        episodes: Vec<EpisodeRef>,
        source: ImportSource,
    },
    #[serde(rename = "media.acquisition.requested")]
    MediaAcquisitionRequested { media_ids: Vec<i64>, reason: String },
    #[serde(rename = "acquisition.grabbed")]
    AcquisitionGrabbed {
        media_id: i64,
        family: Family,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        season_number: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        episode_number: Option<i64>,
    },
    #[serde(rename = "acquisition.imported")]
    AcquisitionImported {
        media_id: i64,
        family: Family,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        season_number: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        episode_number: Option<i64>,
    },
    #[serde(rename = "request.created")]
    RequestCreated {
        request_id: i64,
        media_type: MediaKind,
        external_ids: Vec<ExternalId>,
        user_id: Option<i64>,
        kind: String,
        seasons: Option<Vec<i64>>,
    },
    #[serde(rename = "request.approved")]
    RequestApproved {
        request_id: i64,
        media_id: Option<i64>,
        media_type: MediaKind,
        external_ids: Vec<ExternalId>,
        seasons: Option<Vec<i64>>,
        approved_by_user_id: Option<i64>,
    },
    #[serde(rename = "library.scan.completed")]
    LibraryScanCompleted {
        library_id: i64,
        added: i64,
        updated: i64,
    },
    #[serde(rename = "settings.changed")]
    SettingsChanged { key: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImportSource {
    Download,
    Disk,
}

/// What the in-process subscribers see: `{"kind":..,"event":{..}}`.
// Built per emit and moved once into an Arc: boxing `SseEvent` would only add a hop.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "event", rename_all = "lowercase")]
pub enum Bus {
    Sse(SseEvent),
    Raw(RawEvent),
    Domain(DomainEvent),
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// One minimal wire sample per `SseEvent` type. The generated `match` has no wildcard, so a new
    /// variant fails to compile until it is listed here.
    macro_rules! samples {
        ($($variant:ident => $json:expr,)*) => {
            fn samples() -> Vec<Value> {
                vec![$($json),*]
            }

            #[allow(dead_code)]
            fn every_variant_has_a_sample(ev: &SseEvent) {
                match ev {
                    $(SseEvent::$variant { .. } => {})*
                }
            }
        };
    }

    samples! {

            SseConnected => json!({"type":"sse.connected","connectionId":"c"}),
            TaskProgress => json!({"type":"task.progress","command":"c","current":1,"total":2,"message":"m","subject":{"title":"T"}}),
            SubtitleSynced => json!({"type":"subtitle.synced","subtitleId":1,"language":"en"}),
            SubtitleSyncFailed => json!({"type":"subtitle.sync_failed","subtitleId":1,"error":"e","mediaId":2}),
            SubtitleDownloaded => json!({"type":"subtitle.downloaded","mediaId":1,"title":"t","language":"en","provider":"p"}),
            SubtitleFailed => json!({"type":"subtitle.failed","mediaId":1,"title":"t","language":"en","error":"e","scope":"daily"}),
            SubtitleListChanged => json!({"type":"subtitle.list_changed","mediaId":1}),
            SubtitleTranslationProgress => json!({"type":"subtitle.translation_progress","subtitleId":1,"mediaId":2,"progress":50}),
            ImportComplete => json!({"type":"import.complete","mediaId":1,"title":"t","seasonNumber":1}),
            ImportFailed => json!({"type":"import.failed","mediaId":1,"title":"t","error":"e"}),
            DownloadProgress => json!({"type":"download.progress","mediaId":1,"mediaType":"series","downloads":[
                {"ref":"r","episodeNumber":3,"progress":0.5,"dlspeed":10,"eta":60,"state":"active","size":1000,"queueId":7}]}),
            StalledRemoved => json!({"type":"stalled.removed","title":"t"}),
            QueueUpdated => json!({"type":"queue.updated"}),
            ActivityChanged => json!({"type":"activity.changed"}),
            TaskChanged => json!({"type":"task.changed"}),
            LivetvRecordingsChanged => json!({"type":"livetv.recordings.changed"}),
            LivetvSessionEnded => json!({"type":"livetv.session.ended","sessionId":"s","reason":"recording"}),
            CommandStarted => json!({"type":"command.started","name":"n"}),
            CommandCompleted => json!({"type":"command.completed","name":"n","status":"failed"}),
            RescanStarted => json!({"type":"rescan.started","mediaId":1,"title":"t"}),
            RescanCompleted => json!({"type":"rescan.completed","mediaId":1,"title":"t","added":1,"removed":0,"updated":2,"subtitleRemovedMissing":0}),
            RescanFailed => json!({"type":"rescan.failed","mediaId":1,"title":"t","error":"e"}),
            OrphanImportCompleted => json!({"type":"orphan_import.completed","created":1,"linked":2,"failed":1}),
            MediaFilesDeleteFailed => json!({"type":"media.files.delete_failed","mediaId":1,"title":"t"}),
            PlayerCommand => json!({"type":"player.command","sessionId":"s","mediaFileId":1,"userId":2,"action":"message","message":"m"}),
            MarkersSeasonCompleted => json!({"type":"markers.season.completed","mediaId":1,"seasonId":2,"seasonNumber":3,"introsDetected":4}),
            MetadataStarted => json!({"type":"metadata.started","mediaId":1,"title":"t"}),
            MetadataRefreshed => json!({"type":"metadata.refreshed","mediaId":1,"title":"t","manual":true}),
            MetadataFailed => json!({"type":"metadata.failed","mediaId":1,"title":"t","error":"e"}),
            WatchHistoryImportStarted => json!({"type":"watch-history.import.started","serverId":1,"serverName":"s"}),
            WatchHistoryImportCompleted => json!({"type":"watch-history.import.completed","serverId":1,"serverName":"s","users":1,"usersCreated":0,"imported":2,"favorites":1,"skipped":3,"errors":["e"],"errorCount":1,"unmapped":[{"provider":"emby:1","externalId":"x","username":"u"}],"unmappedCount":1}),
            WatchHistoryImportFailed => json!({"type":"watch-history.import.failed","serverId":1,"serverName":"s","error":""}),
            SeerrImportStarted => json!({"type":"seerr.import.started"}),
            SeerrImportCompleted => json!({"type":"seerr.import.completed","users":1,"usersCreated":0,"imported":2,"updated":3,"skipped":4,"errors":[],"errorCount":0,"unmapped":[],"unmappedCount":0}),
            SeerrImportFailed => json!({"type":"seerr.import.failed","error":"e"}),
            PairingRequested => json!({"type":"pairing.requested","userId":1,"pairingId":"p","deviceName":"n","deviceId":"d","legacyClient":false}),
            PairingCancelled => json!({"type":"pairing.cancelled","userId":1,"pairingId":"p"}),
            DeviceSignedIn => json!({"type":"device.signed_in","userId":1,"username":"u","deviceName":"n"}),
            RemoteCommand => json!({"type":"remote.command","cmdId":"c","expiresAt":10,"byTargetId":null,"action":"seek","positionSeconds":12.5,"subtitleId":null,"qualityId":"q","paused":true}),
            RemoteState => json!({"type":"remote.state","targetId":"t","sessionId":"s","mediaId":null,"mediaFileId":1,"episodeId":null,
                "mediaTitle":null,"episodeLabel":null,"posterUrl":null,"fanartUrl":null,"positionSeconds":1,"durationSeconds":2,
                "state":"playing","volume":null,"muted":null,"playbackRate":1.5,"supportsVolume":true,"subtitleId":null,"quality":null,
                "qualities":[{"id":"i","label":"l","lowBandwidth":true}],"autoplayBlocked":false,"hasNext":false,
                "audioTrackIndex":null,"subtitleTrackIndex":null,"lastCmdId":null,"lastCmdRefused":null}),
            RemoteAck => json!({"type":"remote.ack","targetId":"t","cmdId":"c","refused":"no_player"}),
            RemoteScreen => json!({"type":"remote.screen","targetId":"t","active":true,"field":{"id":"f","kind":"search","secret":false,"text":"x"}}),
            LikesChanged => json!({"type":"likes.changed","mediaId":1,"seasonId":2,"itemId":3,"liked":true}),
            RemoteTargetsChanged => json!({"type":"remote.targets_changed"}),
            RemoteStopped => json!({"type":"remote.stopped","targetId":"t","sessionId":"s"}),
            SocialFollowed => json!({"type":"social.followed","userId":1,"username":"u","avatar":null}),
            SocialFollowRequest => json!({"type":"social.follow_request","userId":1,"username":"u","avatar":"a"}),
            SocialFollowAccepted => json!({"type":"social.follow_accepted","userId":1,"username":"u","avatar":null}),
            SocialContentRecommended => json!({"type":"social.content_recommended","userId":1,"username":"u","avatar":null,"mediaTitle":"m"}),
            SocialShareReceived => json!({"type":"social.share_received","userId":1,"username":"u","avatar":null,"shareId":2,"title":"m"}),
            PartyState => json!({"type":"party.state","partyId":1,"rev":2,"state":"playing","item":{"mediaId":1},"anchor":{"position":1.5,"serverTimeMs":3},"whenMs":null,"by":{"userId":1,"username":"u"},"action":"play"}),
            PartyMembers => json!({"type":"party.members","partyId":1,"rev":2,"members":[]}),
            PartySettings => json!({"type":"party.settings","partyId":1,"rev":2,"name":"n","policy":"host_only",
                "reactionsEnabled":true,"chatEnabled":true,"linkSharing":false,"rotation":false,"public":true}),
            PartyMessage => json!({"type":"party.message","partyId":1,"message":{"id":1}}),
            PartyReaction => json!({"type":"party.reaction","partyId":1,"userId":2,"username":"u","emoji":"x"}),
            PartyClosed => json!({"type":"party.closed","partyId":1,"reason":"expired","by":null}),
            PartyInvited => json!({"type":"party.invited","partyId":1,"name":"n","scheduledAt":null,"host":{"userId":1,"username":"u"},"item":{"mediaId":1}}),
            PartyStarting => json!({"type":"party.starting","partyId":1,"name":"n"}),
            PartyUpdated => json!({"type":"party.updated","partyId":1}),
            PartySignal => json!({"type":"party.signal","partyId":1,"from":{"userId":2,"deviceId":"d"},"kind":"offer","data":{"sdp":"x"}}),
            PartyProgramme => json!({"type":"party.programme","partyId":1,"rev":3,"item":{"mediaId":1}}),
            PartyProposals => json!({"type":"party.proposals","partyId":1,"proposals":[{"id":1,"upvoterIds":[2],"downvoterIds":[]}]}),
            Notification => json!({"type":"notification","id":"n","ts":1,"ttl":60,"cat":"requests","title":"t","body":"b","url":"/requests","badge":0}),
            SubtitleSyncCancelled => json!({"type":"subtitle.sync_cancelled","subtitleId":1,"mediaId":2}),
            MediaFileChanged => json!({"type":"media.file_changed","mediaId":1,"mediaFileId":2}),
            OptimizeQueueChanged => json!({"type":"optimize.queue_changed"}),
            OptimizeJobChanged => json!({"type":"optimize.job_changed","jobId":1,"state":"running"}),
            OptimizeJobProgress => json!({"type":"optimize.job_progress","jobId":1,"progress":0.5,"paused":false,"runsOn":"cpu"}),
            OptimizeNodeState => json!({"type":"optimize.node_state","tokenId":1,"state":"down","error":"x"}),
            KaraokeModelChanged => json!({"type":"karaoke.model_changed","model":{"id":"m"}}),
            KaraokeJobChanged => json!({"type":"karaoke.job_changed","itemId":1,"state":"running","stage":"s","progress":0.5}),
            KaraokeRequestChanged => json!({"type":"karaoke.request_changed","id":1,"partyId":null,"itemId":2,"mediaId":3,"title":"t","artist":null,"by":{"userId":4,"username":"u"},"state":"downloading","progress":40,"error":null,"warning":null,"approvalId":null,"source":{"itemId":2},"createdAt":"2026-01-01T00:00:00Z"}),
            MediaMoveCompleted => json!({"type":"media.move.completed","mediaId":1,"title":"t","files":2,"leftover":0}),
            MediaMoveFailed => json!({"type":"media.move.failed","mediaId":1,"title":"t","error":"e"}),
            SessionChanged => json!({"type":"session.changed","epoch":1,"itemId":2,"state":"playing","ownerTargetId":null}),
            PlaylistChanged => json!({"type":"playlist.changed","playlistId":1}),
            SessionSuperseded => json!({"type":"session.superseded","sessionId":"s","byDeviceName":"d","epoch":3}),
            AcquisitionGrabBest => json!({"type":"acquisition.grab-best","payload":{"scope":{"mediaId":1,"family":"video","groupId":null,"itemId":null},"outcome":"grabbed","detail":"d"}}),
            AcquisitionQueue => json!({"type":"acquisition.queue","payload":{"pluginId":"p","rows":[{"id":1}]}}),
            AcquisitionSources => json!({"type":"acquisition.sources","payload":{"pluginId":"p"}}),
            RequestChanged => json!({"type":"request.changed","requestId":1,"status":"approved","kind":"add"}),
            StreamReload => json!({"type":"stream.reload","sessionId":"s","reason":"hw_fallback"}),
    }

    const FIXTURE: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/sse-events.json"
    );

    #[test]
    fn every_type_round_trips_to_the_same_json() {
        for want in samples() {
            let ev: SseEvent = serde_json::from_value(want.clone()).unwrap();
            assert_eq!(serde_json::to_value(&ev).unwrap(), want);
        }
    }

    /// The samples the client's dispatcher spec parses; `BLESS=1` rewrites the file.
    #[test]
    fn the_fixture_holds_the_samples() {
        let lines: Vec<String> = samples().iter().map(Value::to_string).collect();
        let text = format!("[\n  {}\n]\n", lines.join(",\n  "));
        if std::env::var("BLESS").is_ok_and(|v| v == "1") {
            std::fs::write(FIXTURE, &text).unwrap();
        }
        assert_eq!(std::fs::read_to_string(FIXTURE).unwrap(), text);
    }

    #[test]
    fn a_stream_reload_names_why_the_player_reloads() {
        let ev = SseEvent::StreamReload {
            session_id: "s".into(),
            reason: ReloadReason::NodeLost,
        };
        assert_eq!(
            serde_json::to_value(&ev).unwrap(),
            json!({"type":"stream.reload","sessionId":"s","reason":"node_lost"})
        );
    }

    #[test]
    fn numbers_print_like_json_stringify_and_nulls_survive() {
        let ev = SseEvent::TaskProgress {
            command: "c".into(),
            current: 5.0.into(),
            total: 7.5.into(),
            message: String::new(),
            subject: None,
        };
        assert_eq!(
            serde_json::to_string(&ev).unwrap(),
            r#"{"type":"task.progress","command":"c","current":5,"total":7.5,"message":""}"#
        );
        let cmd: SseEvent = serde_json::from_value(
            json!({"type":"remote.command","cmdId":"c","expiresAt":1,"byTargetId":null,"action":"load","subtitleId":null}),
        )
        .unwrap();
        assert!(matches!(
            cmd,
            SseEvent::RemoteCommand {
                subtitle_id: Some(None),
                ..
            }
        ));
    }

    #[test]
    fn the_twelve_domain_events_and_the_bus_envelope_round_trip() {
        let all = [
            json!({"type":"media.imported","mediaId":1,"externalIds":[],"mediaType":"movie","libraryId":null,"addedByUserId":2}),
            json!({"type":"media.monitored.changed","mediaId":1,"monitored":true}),
            json!({"type":"media.season.monitored.changed","mediaId":1,"seasonNumber":2,"monitored":false}),
            json!({"type":"media.removed","mediaId":1,"externalIds":[{"provider":"tmdb","value":"3"},{"provider":"imdb","value":"tt1"}],"mediaType":"series"}),
            json!({"type":"media.files.imported","mediaId":1,"family":"video","episodeNumber":2,"source":"disk"}),
            json!({"type":"media.acquisition.requested","mediaIds":[1,2],"reason":"r"}),
            json!({"type":"acquisition.grabbed","mediaId":1,"family":"video"}),
            json!({"type":"acquisition.imported","mediaId":1,"family":"video","seasonNumber":1,"episodeNumber":2}),
            json!({"type":"request.created","requestId":1,"mediaType":"movie","externalIds":[{"provider":"tmdb","value":"2"}],"userId":null,"kind":"k","seasons":null}),
            json!({"type":"request.approved","requestId":1,"mediaId":null,"mediaType":"movie","externalIds":[{"provider":"tmdb","value":"2"}],"seasons":[1],"approvedByUserId":null}),
            json!({"type":"library.scan.completed","libraryId":1,"added":2,"updated":3}),
            json!({"type":"settings.changed","key":"k"}),
        ];
        for want in all {
            let ev: DomainEvent = serde_json::from_value(want.clone()).unwrap();
            assert_eq!(serde_json::to_value(&ev).unwrap(), want);
            let bus = json!({"kind":"domain","event":want});
            let b: Bus = serde_json::from_value(bus.clone()).unwrap();
            assert_eq!(serde_json::to_value(&b).unwrap(), bus);
        }
        let raw = json!({"kind":"raw","event":{"type":"plugin.a.b","payload":{"x":1}}});
        let b: Bus = serde_json::from_value(raw.clone()).unwrap();
        assert_eq!(serde_json::to_value(&b).unwrap(), raw);
    }
}
