// Contract shared between the Electron main process and the preload bridge.
//
// The method surface mirrors the mobile `NativePlayer` Capacitor plugin so the
// Angular-side `DesktopEngine` stays a near-copy of `native-engine.ts`.

export interface DesktopAudioTrack {
  id: string;
  language: string;
  label: string;
  selected: boolean;
}

export interface DesktopSubtitleTrack {
  id: string;
  language: string;
  label: string;
  forced: boolean;
  selected: boolean;
  /** Bitmap codec (PGS / VobSub / DVB): mpv renders it itself, there is no text. */
  image: boolean;
  /** True for a sidecar added with `sub-add`, false for a track of the media. */
  external: boolean;
  /** What a sidecar was loaded from (the `sub-add` URL); null otherwise. */
  source: string | null;
  /** Container stream index of an embedded track (`ff-index`); null when mpv reports none. */
  ffIndex: number | null;
}

export interface DesktopLoadOptions {
  url: string;
  startTime?: number;
  /** Open paused on the first frame instead of autoplaying. */
  startPaused?: boolean;
  headers?: Record<string, string>;
  /** Preferred audio language (mpv `alang`). Applied as a file-local loadfile
   *  option so mpv auto-selects the matching audio rendition on the initial load
   *  AND on every mid-file reconfig — without a client round-trip. Neutralises
   *  the "mpv reverts to the manifest default language on reconfig" churn. */
  audioLanguage?: string;
  /** Black-bar rectangle in mpv `video-crop` syntax (`WxH+x+y`). The VO crops
   *  after decode — free, and unlike a lavfi crop it keeps hwdec. Empty/absent
   *  clears a previous file's crop. */
  videoCrop?: string;
}

/** Content-time span (seconds) the player silences without touching user mute/volume. */
export interface DesktopMuteRange {
  start: number;
  end: number;
}

export interface DesktopSubtitleStyle {
  fontScale: number;
  foregroundColor: string;
  backgroundColor: string;
  edgeType?: string;
  bottomMarginPercent: number;
  /** Inset of top-aligned cues ({\an8}); bottomMarginPercent covers the rest. */
  topMarginPercent?: number;
}

/** What the OS media widgets show for the current playback; `artworkUrl` must be fetchable by the OS. */
export interface DesktopMediaMetadata {
  title: string;
  artist?: string;
  artworkUrl?: string;
}

export type DesktopPlayerState = 'idle' | 'playing' | 'paused' | 'buffering' | 'ended' | 'error';

/** Playback-quality properties read from mpv; null = mpv can't report it right now. */
export interface DesktopQoe {
  droppedFrames: number | null;
  decodedFrames: number | null;
  bandwidthBps: number | null;
  bufferAheadS: number | null;
  variantBitrate: number | null;
  width: number | null;
  height: number | null;
  videoCodec: string | null;
  decoderName: string | null;
  hwDecoder: boolean | null;
}

export interface DesktopPositionInfo {
  position: number;
  duration: number;
  buffered: number;
}

/** Host identity resolved natively in the main process (the browser UA can't
 *  give a real OS version nor the machine name). `systemName` is a human OS
 *  string like "macOS 26" / "Ubuntu 24.04"; `deviceName` is the user-assigned
 *  computer name like "MacBook de Clément". */
export interface DesktopSystemInfo {
  systemName: string;
  deviceName: string;
}

/** Runtime playback capabilities the device profile can't infer from the UA.
 *  True only when Windows mpv's probe confirmed `gpu-next` init; false everywhere else. */
export interface DesktopPlayerCapabilities {
  canReshapeDolbyVision: boolean;
  /** mpv's decoder codec names and lavf demuxer names; absent when mpv could not be asked. */
  decoders?: string[];
  demuxers?: string[];
}

/** main → renderer event envelope, sent on the single IPC.event channel. */
export type DesktopEvent =
  | { type: 'stateChanged'; payload: { state: DesktopPlayerState } }
  | { type: 'timeUpdate'; payload: DesktopPositionInfo }
  | {
      type: 'tracksChanged';
      payload: { audioTracks: DesktopAudioTrack[]; subtitleTracks: DesktopSubtitleTrack[] };
    }
  | { type: 'firstFrame' }
  /** The window entered or left native full screen, however it got there (menu, green button, the page). */
  | { type: 'fullscreenChanged'; payload: { fullscreen: boolean } }
  /** The window was hidden (closed to the tray or the dock) with playback possibly running: the page saves and pauses. */
  | { type: 'windowHidden' }
  /** An OS media control (scrubber) asks the page to seek to `position` seconds. */
  | { type: 'seekRequest'; payload: { position: number } }
  | {
      type: 'error';
      /** `code` follows MediaError semantics where applicable: 2
       *  (MEDIA_ERR_NETWORK) marks a transport-level failure (mpv's own
       *  transport signature — see `MpvPlayer.errorPayload`), so the client
       *  classifies it as network/abort instead of blaming the decode path
       *  (e.g. Dolby Vision). Any other value carries no MediaError meaning. */
      payload: { code: number; message: string; detail?: string };
    };

/** renderer → main invoke channels. */
export const IPC = {
  load: 'player:load',
  play: 'player:play',
  pause: 'player:pause',
  seek: 'player:seek',
  stop: 'player:stop',
  setPlaybackRate: 'player:setPlaybackRate',
  setVolume: 'player:setVolume',
  setMuted: 'player:setMuted',
  setMuteRanges: 'player:setMuteRanges',
  setFullscreen: 'player:setFullscreen',
  isFullscreen: 'player:isFullscreen',
  setMediaSession: 'player:setMediaSession',
  getPosition: 'player:getPosition',
  getQoe: 'player:getQoe',
  getAudioTracks: 'player:getAudioTracks',
  selectAudioTrack: 'player:selectAudioTrack',
  getSubtitleTracks: 'player:getSubtitleTracks',
  selectSubtitleTrack: 'player:selectSubtitleTrack',
  subAdd: 'player:subAdd',
  setSubtitleStyle: 'player:setSubtitleStyle',
  setFillScreen: 'player:setFillScreen',
  setCursorVisible: 'player:setCursorVisible',
  /** Host OS identity (name + version), resolved natively. */
  getSystemInfo: 'system:info',
  /** Opens an ICS in the OS default calendar handler. */
  openCalendarEvent: 'system:openCalendarEvent',
  /** Runtime playback capabilities (e.g. Dolby Vision reshape support). */
  getPlayerCapabilities: 'player:getCapabilities',
  /** The Fliks server the page talks to: its host is the only one whose invalid TLS certificate is accepted. */
  setServerUrl: 'system:setServerUrl',
  /** Loopback listener for the OIDC redirect (see `oidc-loopback.ts`). */
  oidcListen: 'oidc:listen',
  oidcWait: 'oidc:wait',
  oidcCancel: 'oidc:cancel',
  /** main → renderer (one channel, discriminated by DesktopEvent.type). */
  event: 'player:event',
} as const;

// ── Application menu (macOS) ──

/** The menu's strings, in the UI language the page reports. */
export const MENU_LABEL_KEYS = [
  'about',
  'services',
  'hide',
  'hideOthers',
  'showAll',
  'quit',
  'edit',
  'undo',
  'redo',
  'cut',
  'copy',
  'paste',
  'selectAll',
  'view',
  'enterFullScreen',
  'exitFullScreen',
  'window',
  'minimize',
  'zoom',
  'close',
  'bringAllToFront',
  'playback',
  'playPause',
  'stop',
  'skipBack',
  'skipForward',
] as const;

export type DesktopMenuLabels = Record<(typeof MENU_LABEL_KEYS)[number], string>;

export const MENU_IPC = {
  setLabels: 'menu:setLabels',
} as const;

// ── Notifications (mirrors the client's desktop-player.bridge.ts) ──

export interface DesktopNotificationAction {
  id: string;
  title: string;
  kind: 'open' | 'call';
  url?: string;
  token?: string;
}

/** `image`, `url` and action urls are paths on `serverUrl`; `image` is a public route. */
export interface DesktopNotification {
  id: string;
  title: string;
  body: string;
  image?: string;
  tag?: string;
  url: string;
  serverUrl: string;
  user: number;
  actions: DesktopNotificationAction[];
}

export interface DesktopNotificationClick {
  url: string;
  serverUrl: string;
  user: number;
  action?: DesktopNotificationAction;
}

export interface DesktopNotifyPrefs {
  /** OS notifications while the window is not active; on until the user turns it off. */
  notifications: boolean;
  /** Closing the window leaves the app running in the tray. */
  background: boolean;
  startAtLogin: boolean;
  /** macOS only, absent elsewhere: closing the window quits instead of leaving the app in the dock. */
  quitOnClose?: boolean;
}

/** Whether the OS shows Fliks' notifications: `blocked` in its settings, `unavailable` without a notification service. */
export type DesktopNotifyStatus = 'allowed' | 'blocked' | 'unavailable';

/** The shell's own strings (tray menu, badge), translated by the page. */
export interface DesktopNotifyLabels {
  open: string;
  quit: string;
  notifications: string;
}

/** What the shell shows of the downloads, from the page's one summary. */
export interface DesktopDownloads {
  /** Fill of the taskbar or dock bar, 0 to 1; null draws nothing. */
  progress: number | null;
  /** Everything left is paused by the user: only Windows draws that. */
  paused: boolean;
  /** The tray tooltip; empty leaves the app's name. */
  tooltip: string;
  /** The tray's one download entry; absent when nothing can be paused or resumed. */
  toggle?: { label: string; action: 'pause' | 'resume' };
}

export const NOTIFY_IPC = {
  show: 'notify:show',
  setBadge: 'notify:setBadge',
  getPrefs: 'notify:getPrefs',
  setPrefs: 'notify:setPrefs',
  setLabels: 'notify:setLabels',
  windowActive: 'notify:windowActive',
  getStatus: 'notify:getStatus',
  openSettings: 'notify:openSettings',
  setDownloads: 'notify:setDownloads',
  /** main → renderer */
  downloadsToggle: 'notify:downloadsToggle',
  /** main → renderer */
  click: 'notify:click',
  active: 'notify:active',
} as const;

export interface DesktopUpdateInfo {
  version: string;
  releaseName: string | null;
  releaseNotes: string | null;
  releaseDate: string | null;
  releaseUrl: string | null;
}

export type DesktopUpdateStatus =
  | { state: 'idle' }
  | { state: 'checking' }
  | { state: 'available'; info: DesktopUpdateInfo }
  | { state: 'not-available' }
  /** `percent` is null while the update can't be measured (a Velopack delta update). */
  | { state: 'downloading'; percent: number | null }
  | { state: 'downloaded'; info: DesktopUpdateInfo }
  | { state: 'error'; message: string };

/** `canInstall` false (.deb, dev): the UI links to `releasesUrl` instead.
 *  `storeManaged` (Mac App Store): the store updates the app, the UI shows no update. */
export interface DesktopUpdateCapability {
  canInstall: boolean;
  storeManaged: boolean;
  currentVersion: string;
  releasesUrl: string;
}

export const UPDATE_IPC = {
  check: 'update:check',
  install: 'update:install',
  openReleases: 'update:openReleases',
  getCapability: 'update:getCapability',
  /** main → renderer (discriminated by DesktopUpdateStatus.state). */
  status: 'update:status',
} as const;

// ── Downloads (offline) ──
// App-level, independent of the per-session player surface — modelled on the
// updater. Media is fetched to disk and played back offline via mpv (file://).

export interface DesktopDownloadRequest {
  /** Stable id; the client uses the mediaFileId. */
  id: string;
  /** Source URL, including the ?token= stream JWT. A `.m3u8` URL is mirrored to
   *  disk as a local HLS bundle; anything else is fetched as a single file. */
  url: string;
  /** Preferred display filename; the on-disk extension is taken from the response. */
  filename?: string;
  /** For an HLS download, the ladder rung to mirror (variant selection). */
  quality?: string;
}

export interface DesktopDownloadItem {
  id: string;
  filename: string;
  /** Absolute local path of the downloaded file. */
  path: string;
  /** Total bytes (0 until the response headers arrive). */
  size: number;
  received: number;
  complete: boolean;
}

/** Why a transfer failed, for the user. */
export type DesktopDownloadFailure = 'no_space' | 'refused' | 'file_gone' | 'quota' | 'network' | 'session_lost' | 'unknown';

/** An unfinished copy that plays up to `playableUntilS` seconds from its start. */
export interface DesktopPartialCopy {
  url: string;
  playableUntilS: number;
}

export type DesktopDownloadStatus =
  | { id: string; state: 'progress'; received: number; total: number; playableUntilS?: number }
  | { id: string; state: 'paused' }
  | { id: string; state: 'done'; item: DesktopDownloadItem }
  | { id: string; state: 'error'; message: string; failure?: DesktopDownloadFailure };

export const DOWNLOAD_IPC = {
  start: 'download:start',
  pause: 'download:pause',
  cancel: 'download:cancel',
  remove: 'download:remove',
  list: 'download:list',
  getLocalUrl: 'download:getLocalUrl',
  getPartialCopy: 'download:getPartialCopy',
  saveFile: 'download:saveFile',
  fileUrl: 'download:fileUrl',
  filePlayerUrl: 'download:filePlayerUrl',
  deleteFile: 'download:deleteFile',
  freeSpace: 'download:freeSpace',
  /** main → renderer (discriminated by DesktopDownloadStatus.state). */
  status: 'download:status',
} as const;

/** Exposed on `window.fliksDownloader` by the preload bridge. */
export interface FliksDownloaderApi {
  start(req: DesktopDownloadRequest): Promise<void>;
  /** Stop the transfer but keep what is on disk; resume by calling `start` again. */
  pause(id: string): Promise<void>;
  cancel(id: string): Promise<void>;
  remove(id: string): Promise<void>;
  list(): Promise<DesktopDownloadItem[]>;
  /** file:// URL of a completed download, or null. */
  getLocalUrl(id: string): Promise<string | null>;
  /** The playable part of an unfinished copy, or null. A finished one answers `getLocalUrl`. */
  getPartialCopy(id: string): Promise<DesktopPartialCopy | null>;
  /** Fetch a small sidecar file (e.g. a subtitle) to disk under `key`. */
  saveFile(key: string, url: string): Promise<boolean>;
  /** The URL the page loads a saved sidecar file from, or null. Rejects when the disk cannot tell. */
  fileUrl(key: string): Promise<string | null>;
  /** The file:// URL the player opens a saved sidecar file from, or null. */
  filePlayerUrl(key: string): Promise<string | null>;
  deleteFile(key: string): Promise<void>;
  /** Free and total bytes of the volume holding the downloads. */
  freeSpace(): Promise<{ freeBytes: number; totalBytes: number }>;
  onStatus(handler: (status: DesktopDownloadStatus) => void): () => void;
}

/** Exposed on `window.fliksUpdater` by the preload bridge. */
export interface FliksUpdaterApi {
  getCapability(): Promise<DesktopUpdateCapability>;
  check(): Promise<void>;
  /** Download + install + relaunch. No-op when !canInstall. */
  install(): Promise<void>;
  openReleases(): Promise<void>;
  onStatus(handler: (status: DesktopUpdateStatus) => void): () => void;
}

/** The surface exposed on `window.fliksDesktop` by the preload bridge. */
export interface FliksDesktopApi {
  runtime: 'electron';
  /** Resolves once the file has opened, so a following `subAdd` finds it. */
  load(opts: DesktopLoadOptions): Promise<void>;
  play(): Promise<void>;
  pause(): Promise<void>;
  seek(position: number): Promise<void>;
  stop(): Promise<void>;
  setPlaybackRate(rate: number): Promise<void>;
  /** 0..100 (mpv volume scale). */
  setVolume(volume: number): Promise<void>;
  setMuted(muted: boolean): Promise<void>;
  /** Replace the silenced content-time ranges ([] clears). Survives reloads. */
  setMuteRanges(ranges: DesktopMuteRange[]): Promise<void>;
  setFullscreen(enabled: boolean): Promise<void>;
  isFullscreen(): Promise<boolean>;
  /** Describes the playback to the OS media widgets; null withdraws it. */
  setMediaSession(meta: DesktopMediaMetadata | null): Promise<void>;
  getPosition(): Promise<DesktopPositionInfo>;
  getQoe(): Promise<DesktopQoe | null>;
  getAudioTracks(): Promise<DesktopAudioTrack[]>;
  selectAudioTrack(id: string): Promise<void>;
  getSubtitleTracks(): Promise<DesktopSubtitleTrack[]>;
  selectSubtitleTrack(id: string | null, keepAssStyle?: boolean): Promise<void>;
  /** Load a sidecar subtitle file (mpv `sub-add`). Idempotent per URL: mpv
   *  reuses an already-loaded track for the same URL instead of duplicating. */
  subAdd(url: string, label: string, language: string): Promise<void>;
  setSubtitleStyle(style: DesktopSubtitleStyle): Promise<void>;
  /** Crop the video to fill the window (mpv `panscan`) instead of letterboxing. */
  setFillScreen(fill: boolean): Promise<void>;
  /** Show or hide the pointer over the native window, which the page's CSS
   *  cursor cannot reach where the visible surface is not the page. */
  setCursorVisible(visible: boolean): Promise<void>;
  /** Native host OS identity (e.g. { systemName: "macOS 26" }). */
  getSystemInfo(): Promise<DesktopSystemInfo>;
  openCalendarEvent(ics: string, fileName: string): Promise<void>;
  getPlayerCapabilities(): Promise<DesktopPlayerCapabilities>;
  setServerUrl(url: string): Promise<void>;
  /** Opens a loopback listener for the OIDC redirect; `pages` is what the browser tab shows: `done` after a callback with a code, `failed` after one with an error. */
  oidcListen(pages: { done: { title: string; message: string }; failed: { title: string; message: string } }): Promise<{ id: number; port: number }>;
  /** The redirect's query string (`code` and `state`, or `error`) once it carries `state`; other states are refused. Null on timeout or when listener `id` was cancelled or replaced. */
  oidcWait(id: number, state: string): Promise<string | null>;
  /** Closes listener `id`. */
  oidcCancel(id: number): Promise<void>;
  on(handler: (event: DesktopEvent) => void): () => void;
  notify(n: DesktopNotification): Promise<void>;
  onNotificationClick(handler: (e: DesktopNotificationClick) => void): () => void;
  setBadge(count: number): Promise<void>;
  getNotifyPrefs(): Promise<DesktopNotifyPrefs>;
  /** Resolves with what took effect: `background` stays off where there is no tray to come back from. */
  setNotifyPrefs(patch: Partial<DesktopNotifyPrefs>): Promise<DesktopNotifyPrefs>;
  setNotifyLabels(labels: DesktopNotifyLabels): Promise<void>;
  setDownloads(downloads: DesktopDownloads): Promise<void>;
  onDownloadsToggle(handler: (action: 'pause' | 'resume') => void): () => void;
  setMenuLabels(labels: DesktopMenuLabels): Promise<void>;
  /** Read again on each call: the user may have changed it in the OS meanwhile. */
  getNotifyStatus(): Promise<DesktopNotifyStatus>;
  /** The OS page where notifications are given back. */
  openNotifySettings(): Promise<void>;
  /** Whether the window is visible and focused. */
  windowActive(): Promise<boolean>;
  onWindowActive(handler: (active: boolean) => void): () => void;
}

// ── Chromecast ──
// App-level like downloads. The method surface mirrors the mobile `NativeCast`
// Capacitor plugin so the Angular `CastService` treats this bridge as one more
// native sender; the preload re-emits the events under the same window event
// names the plugin uses.

export interface DesktopCastDevice {
  id: string;
  name: string;
  modelName?: string;
  /** True for the device this sender is casting to, so the picker offers to leave it. */
  connected?: boolean;
}

/** Cast wire format for subtitle styling — built client-side from the user's
 *  presets and forwarded to the receiver verbatim. */
export interface DesktopCastTextTrackStyle {
  fontGenericFamily: string;
  fontScale: number;
  foregroundColor: string;
  backgroundColor: string;
  edgeType: string;
  edgeColor: string;
  customData: { bottomMargin: number };
}

export interface DesktopCastLoadOptions {
  url: string;
  contentType: string;
  title: string;
  subtitle: string;
  posterUrl: string;
  currentTime: number;
  autoplay: boolean;
  subtitles: { url: string; language: string; label: string }[];
  activeSubtitleTrackId: number;
  /** Forwarded to the Fliks receiver; must stay free of secrets — the CAF debug
   *  overlay logs it in plain text. */
  customData?: Record<string, unknown>;
  castTextTrackStyle?: DesktopCastTextTrackStyle;
}

export interface DesktopCastMediaUpdate {
  currentTime?: number;
  duration?: number;
  isPaused?: boolean;
  buffering?: boolean;
  ended?: boolean;
  /** The media was replaced by another sender's LOAD. */
  interrupted?: boolean;
  /** The Fliks ids of the media the receiver plays; `{}` for media from another app. */
  customData?: Record<string, unknown>;
}

/** The receiver device's own output level, sent apart from the media state. */
export interface DesktopCastDeviceUpdate {
  volume?: number;
  muted?: boolean;
}

/** main → renderer, sent on the single CAST_IPC.event channel. `name` and
 *  `detail` are the window CustomEvent the mobile NativeCast plugin emits, so
 *  the client re-dispatches them verbatim and shares one listener set.
 *  `castError` carries the playhead a recovery reload resumes from. */
export interface DesktopCastEvent {
  name:
    | 'castAvailabilityChanged'
    | 'castDevicesChanged'
    | 'castStateChanged'
    | 'castPickerDismissed'
    | 'castMediaUpdate'
    | 'castDeviceUpdate'
    | 'castError'
    | 'castReceiverMessage';
  detail: DesktopCastMediaUpdate & DesktopCastDeviceUpdate & {
    namespace?: string;
    message?: string;
    available?: boolean;
    connected?: boolean;
    position?: number;
  };
}

export const CAST_IPC = {
  initialize: 'cast:initialize',
  isConnected: 'cast:isConnected',
  setResumeState: 'cast:setResumeState',
  requestSession: 'cast:requestSession',
  getDevices: 'cast:getDevices',
  selectDevice: 'cast:selectDevice',
  load: 'cast:load',
  play: 'cast:play',
  pause: 'cast:pause',
  seek: 'cast:seek',
  stop: 'cast:stop',
  disconnect: 'cast:disconnect',
  setVolume: 'cast:setVolume',
  setMuted: 'cast:setMuted',
  sendMessage: 'cast:sendMessage',
  setActiveSubtitle: 'cast:setActiveSubtitle',
  setActiveAudioLanguage: 'cast:setActiveAudioLanguage',
  setTextTrackStyle: 'cast:setTextTrackStyle',
  /** main → renderer (discriminated by DesktopCastEvent.type). */
  event: 'cast:event',
} as const;

/** Exposed on `window.fliksCast` by the preload bridge. */
export interface FliksCastApi {
  initialize(opts: { appId: string }): Promise<{ available: boolean; connected?: boolean; resume?: unknown; device?: { volume?: number; muted?: boolean } }>;
  isConnected(): Promise<{ connected: boolean }>;
  setResumeState(opts: { state: unknown }): Promise<void>;
  requestSession(): Promise<void>;
  getCastDevices(): Promise<{ devices: DesktopCastDevice[] }>;
  selectCastDevice(opts: { id: string }): Promise<void>;
  loadMedia(opts: DesktopCastLoadOptions): Promise<void>;
  play(): Promise<void>;
  pause(): Promise<void>;
  seek(opts: { time: number }): Promise<void>;
  stop(): Promise<void>;
  disconnect(): Promise<void>;
  setActiveSubtitle(opts: { trackId: number }): Promise<void>;
  setActiveAudioLanguage(opts: { language: string; name: string }): Promise<{ success: boolean }>;
  setTextTrackStyle(opts: { castTextTrackStyle: DesktopCastTextTrackStyle }): Promise<void>;
  setVolume(opts: { level: number }): Promise<void>;
  setMuted(opts: { muted: boolean }): Promise<void>;
  sendMessage(opts: { namespace: string; message: string }): Promise<void>;
  on(handler: (event: DesktopCastEvent) => void): () => void;
}
