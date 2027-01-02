import {
  AbstractPlaybackEngine,
  AudioTrack,
  bufferAheadOf,
  stuckBeforeData,
  EngineQoeSample,
  EngineStats,
  PlaybackEngine,
  SeekRange,
  seekVideo,
} from './playback-engine';
import { SubtitleOverlay, type SubtitleHandle } from './subtitle-overlay.util';
import { WEBOS_CUE_SIZE_BOOST } from '../../utils/subtitle-presets';
import type { TimeRange } from '../../utils/edl-policy';
import { MuteGate } from './mute-gate';
import { LoadTimeoutError } from './playback-error';

/** Open HLS a few rungs up so the picture isn't a soft 256×144 while the
 *  native ABR ramps. ~8 Mbps suits a TV display. */
const WEBOS_START_BITRATE = 8_000_000;

/** Debounce for out-of-buffer seeks: rapid `<video>` reloads crash the webOS pipeline, so this is load-bearing. */
const SEEK_DEBOUNCE_MS = 280;

/** A rejected `load()`, classified as a `media` error so the copy fallback can retry without the copy. */
export class WebOsLoadError extends Error {
  readonly source = 'media' as const;
  constructor(readonly code: number, message: string) {
    super(message);
    this.name = 'WebOsLoadError';
  }
}

/** LG webOS backend driving the shared `<video>`; `mediaOption` gives native resume and a high ABR start.
 *  Out-of-buffer seeks reload at the target, since a native seek sticks on the backend's transient 503. */
export class WebOsEngine extends AbstractPlaybackEngine implements PlaybackEngine {
  private video: HTMLVideoElement | null = null;
  /** Taken at the first sample after a load: the counters only restart once Chromium recreates its player. */
  private frameBaseline: { dropped: number; decoded: number } | null = null;
  private readonly subtitles = new SubtitleOverlay(WEBOS_CUE_SIZE_BOOST);
  private _duration = 0;
  /** Last URL handed to `load()` — the base for reload-on-seek. */
  private loadedUrl = '';
  /** MIME of a raw progressive file, sent to the native pipeline as the `<source>` type. */
  private directMime: string | undefined;
  private boundListeners: Array<[keyof HTMLMediaElementEventMap, EventListener]> = [];
  private audioTrackListeners: Array<[string, EventListener]> = [];
  private frameCbHandle: number | null = null;
  /** Suppress the persistent `error` handler while a (re)load is in flight —
   *  a mediaOption rejection is recovered via the fallback, not surfaced. */
  private loadingPhase = false;
  private loadSeq = 0;

  /** Optimistic position while a seek settles, so the seekbar stays pinned and ±10s steps accumulate. */
  private seekIntent: number | null = null;
  /** Latest out-of-buffer seek target awaiting a (debounced) reload. */
  private pendingReloadTarget: number | null = null;
  /** Single-flight guard: only one reload runs at a time (rapid reloads
   *  crash webOS), the latest pending target wins when it finishes. */
  private reloadInFlight = false;
  /** Callers of a reload-seek, settled once no reload is left to run. */
  private seekWaiters: (() => void)[] = [];
  private seekDebounceTimer: ReturnType<typeof setTimeout> | null = null;

  /** The user's own mute; `video.muted` is this OR the EDL gate. */
  private userMuted = false;
  private gated = false;
  private lastVolumeEvent: { volume: number; muted: boolean } | null = null;
  private muteGate: MuteGate | null = null;
  private muteRanges: readonly TimeRange[] = [];
  /** Settles the load in flight as cancelled, detaching its listeners; set while one is pending. */
  private cancelPending: (() => void) | null = null;

  // ── Lifecycle ───────────────────────────────────────────────────────

  async init(video: HTMLElement): Promise<void> {
    this.video = video as HTMLVideoElement;
    this.video.style.display = '';
    const el = this.video;
    this.userMuted = el.muted;
    this.muteGate = new MuteGate({
      position: () => this.currentTime,
      rate: () => el.playbackRate,
      paused: () => el.paused,
      apply: (gated) => {
        this.gated = gated;
        el.muted = this.userMuted || gated;
      },
    });
    this.muteGate.setRanges(this.muteRanges);
    this.wireListeners();
  }

  async destroy(): Promise<void> {
    this.cancelPending?.();
    this.clearSeekDebounce();
    this.seekIntent = null;
    this.pendingReloadTarget = null;
    this.settleSeeks();
    const v = this.video;
    if (v) {
      for (const [event, fn] of this.boundListeners) v.removeEventListener(event, fn);
      const audioList = (v as unknown as { audioTracks?: EventTarget }).audioTracks;
      for (const [event, fn] of this.audioTrackListeners) {
        audioList?.removeEventListener(event, fn);
      }
      if (this.frameCbHandle != null && 'cancelVideoFrameCallback' in v) {
        (v as any).cancelVideoFrameCallback(this.frameCbHandle);
      }
      try {
        v.pause();
        this.clearSources();
        v.load();
      } catch { /* element may already be detached */ }
    }
    this.muteGate?.dispose();
    this.muteGate = null;
    if (v) v.muted = this.userMuted;
    this.boundListeners = [];
    this.audioTrackListeners = [];
    this.frameCbHandle = null;
    this.video = null;
    this.subtitles.destroy();
    this.clearHandlers();
  }

  private wireListeners(): void {
    const v = this.video;
    if (!v) return;
    const add = (event: keyof HTMLMediaElementEventMap, fn: EventListener) => {
      v.addEventListener(event, fn);
      this.boundListeners.push([event, fn]);
    };

    add('loadedmetadata', () => {
      this._duration = isFinite(v.duration) ? v.duration : 0;
    });
    add('durationchange', () => {
      if (isFinite(v.duration) && v.duration > 0) this._duration = v.duration;
    });
    add('playing', () => {
      this.emit('stateChanged', { state: 'playing' });
      this.emitFirstFrameOnce();
    });
    add('play', () => this.emit('stateChanged', { state: 'playing' }));
    add('pause', () => {
      if (!v.ended) this.emit('stateChanged', { state: 'paused' });
    });
    add('waiting', () => this.emit('stateChanged', { state: 'buffering' }));
    // Same as Tizen: a paused seek has no other path to clear `buffering`, and
    // `play()` clears `v.paused` synchronously, so this can't race the intent.
    add('canplay', () => {
      this.emit('stateChanged', { state: v.paused ? 'paused' : 'playing' });
    });
    add('timeupdate', () => {
      // Drop the optimistic seek target once the real clock catches up to it.
      if (this.seekIntent != null && Math.abs(v.currentTime - this.seekIntent) < 1.5) {
        this.seekIntent = null;
      }
      this.subtitles.updateAt(v.currentTime);
      this.emit('timeUpdate', {
        position: this.currentTime, // intent-aware: pins the bar during a seek
        duration: this._duration || v.duration || 0,
        buffered: this.bufferedEnd(),
      });
      if (v.currentTime > 0) this.emitFirstFrameOnce();
    });
    add('ended', () => {
      this.emit('stateChanged', { state: 'ended' });
      this.emit('ended', undefined);
    });
    // A gate-only flip of `video.muted` is not a user change: skip an unchanged payload.
    add('volumechange', () => {
      const last = this.lastVolumeEvent;
      if (last && last.volume === v.volume && last.muted === this.userMuted) return;
      this.emitVolume();
    });
    for (const event of ['seeking', 'seeked', 'play', 'pause', 'ratechange', 'timeupdate', 'loadedmetadata'] as const) {
      add(event, () => this.muteGate?.sync());
    }
    add('error', () => {
      if (this.loadingPhase) return; // recovered via the load() fallback
      this.failPlayback(v.error?.code ?? -1, mediaErrorMessage(v.error));
    });

    // The pipeline fills AudioTrackList after `loadedmetadata` and refills it on every reload-seek, so don't read it once.
    const audioList = (v as unknown as { audioTracks?: EventTarget }).audioTracks;
    if (audioList) {
      const onAudioTracks = () =>
        this.emit('audioTracksChanged', { tracks: this.getAudioTracks() });
      for (const event of ['addtrack', 'removetrack', 'change'] as const) {
        audioList.addEventListener(event, onAudioTracks);
        this.audioTrackListeners.push([event, onAudioTracks]);
      }
    }

    // requestVideoFrameCallback fires once a frame is actually composited —
    // a tighter "first frame" signal than the `playing` DOM event.
    if ('requestVideoFrameCallback' in v) {
      this.frameCbHandle = (v as any).requestVideoFrameCallback(() => {
        this.frameCbHandle = null;
        this.emitFirstFrameOnce();
      });
    }
  }

  private failPlayback(code: number, message: string): void {
    // A mid-playback network/unsupported-source error is the signature of a segment 410 (LiveSession gone): the first one goes to `sessionExpired`.
    const networkShaped =
      code === MediaError.MEDIA_ERR_NETWORK || code === MediaError.MEDIA_ERR_SRC_NOT_SUPPORTED;
    if (networkShaped && this.maybeEmitSessionExpired()) return;
    this.emit('error', { source: 'media', code, message, errorKey: mediaErrorKey(code) });
    this.emit('stateChanged', { state: 'error' });
  }

  // ── Loading ─────────────────────────────────────────────────────────

  async load(url: string, startTime?: number, mimeType?: string): Promise<void> {
    if (!this.video) throw new Error('WebOsEngine not initialised');
    this.cancelPending?.();
    this.loadedUrl = url;
    this.directMime = mimeType;
    this.frameBaseline = null;
    this.resetFirstFrame();
    this.clearSeekDebounce();
    this.pendingReloadTarget = null;
    this.settleSeeks();
    const start = startTime && startTime > 0 ? startTime : 0;
    this.seekIntent = start > 0 ? start : null; // pin the bar at the resume point
    await this.loadInternal(url, start);
  }

  /** Attach + play at `start`, trying mediaOption first, then plain `src`. */
  private async loadInternal(url: string, start: number): Promise<void> {
    this._duration = 0;
    const seq = ++this.loadSeq;
    this.loadingPhase = true;
    try {
      try {
        // Preferred path: native resume + start-bitrate via mediaOption.
        await this.attachAndPlay(url, start, true);
      } catch (e) {
        // A refused <source> retries with plain src; a timeout or a cancelled load never does.
        if (e instanceof LoadTimeoutError || (e instanceof Error && e.name === 'WebOsLoadCancelled')) throw e;
        await this.attachAndPlay(url, start, false);
      }
    } finally {
      if (seq === this.loadSeq) this.loadingPhase = false;
    }
  }

  private attachAndPlay(
    url: string,
    startTime: number,
    useMediaOption: boolean,
  ): Promise<void> {
    const v = this.video!;
    this.clearSources();
    return new Promise<void>((resolve, reject) => {
      let settled = false;
      const timer = setTimeout(
        () => finish(() => reject(new LoadTimeoutError('webOS <video>'))),
        this.loadTimeoutMs,
      );
      const finish = (fn: () => void) => {
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        if (this.cancelPending === cancel) this.cancelPending = null;
        v.removeEventListener('loadedmetadata', onMeta);
        v.removeEventListener('error', onErr);
        fn();
      };
      const cancel = () =>
        finish(() => reject(Object.assign(new Error('webOS load cancelled'), { name: 'WebOsLoadCancelled' })));
      this.cancelPending = cancel;
      const onMeta = () => {
        // mediaOption.playTime.start already positioned the stream; only the
        // plain-src fallback needs a manual resume seek.
        if (!useMediaOption && startTime > 0 && isFinite(v.duration)) {
          try { v.currentTime = startTime; } catch { /* applied on retry */ }
        }
        v.play().catch(() => { /* autoplay gate — controls let the user resume */ });
        finish(resolve);
      };
      const onErr = () => finish(() => reject(new WebOsLoadError(v.error?.code ?? -1, mediaErrorMessage(v.error))));
      v.addEventListener('loadedmetadata', onMeta);
      v.addEventListener('error', onErr);

      if (useMediaOption) {
        const source = document.createElement('source');
        source.src = url;
        source.setAttribute('type', webOsSourceType(url, startTime, this.directMime));
        // A skipped <source> errors on itself only: the <video> just waits for another one.
        source.addEventListener('error', onErr);
        v.appendChild(source);
      } else {
        v.src = url;
      }
      v.load();
    });
  }

  private clearSources(): void {
    const v = this.video;
    if (!v) return;
    while (v.firstChild) v.removeChild(v.firstChild);
    v.removeAttribute('src');
  }

  async unload(): Promise<void> {
    this.cancelPending?.();
    this.clearSeekDebounce();
    this.seekIntent = null;
    this.pendingReloadTarget = null;
    this.settleSeeks();
    const v = this.video;
    if (!v) return;
    try {
      v.pause();
      this.clearSources();
      v.load();
    } catch { /* ok */ }
  }

  // ── Playback ────────────────────────────────────────────────────────

  async play(): Promise<void> {
    try { await this.video?.play(); } catch { /* user gesture may be required */ }
  }
  async pause(): Promise<void> {
    this.video?.pause();
  }

  async seek(position: number): Promise<void> {
    const v = this.video;
    if (!v || !isFinite(position)) return;
    const target = Math.max(0, position);
    // Report the target immediately so the bar pins and a follow-up relative
    // step (±10s) is computed from here, not the stale clock.
    this.seekIntent = target;
    this.muteGate?.sync();

    // Forward in-buffer seeks are native and instant; backward ones stick in `seeking` on webOS (503 on the behind-playhead segment), so they reload.
    const backward = target < v.currentTime - 0.5;
    if (!backward && this.isBuffered(target)) {
      this.pendingReloadTarget = null;
      this.clearSeekDebounce();
      this.settleSeeks();
      // Out of range rejects, which frees the bar like a landing.
      return seekVideo(v, target);
    }

    // Backward or out-of-buffer: reload at the target (the resume path), debounced + single-flight since rapid reloads crash the pipeline.
    this.pendingReloadTarget = target;
    this.clearSeekDebounce();
    this.seekDebounceTimer = setTimeout(() => {
      this.seekDebounceTimer = null;
      this.runReloadIfIdle();
    }, SEEK_DEBOUNCE_MS);
    return new Promise<void>((resolve) => this.seekWaiters.push(resolve));
  }

  private settleSeeks(): void {
    for (const settle of this.seekWaiters.splice(0)) settle();
  }

  private runReloadIfIdle(): void {
    // An in-flight reload will pick up `pendingReloadTarget` when it finishes.
    if (this.reloadInFlight) return;
    const target = this.pendingReloadTarget;
    if (target == null) return;
    this.pendingReloadTarget = null;
    this.reloadInFlight = true;
    const reload = this.loadInternal(setStartAt(this.loadedUrl, target), target);
    const seq = this.loadSeq;
    reload
      .catch((e: Error & { code?: number }) => {
        // A newer load or seek owns the position. Otherwise the clock keeps the target, where the recovery reloads.
        if (seq !== this.loadSeq || this.pendingReloadTarget != null || e.name === 'WebOsLoadCancelled') return;
        this.failPlayback(e.code ?? -1, e.message);
      })
      .finally(() => {
        this.reloadInFlight = false;
        // A newer target arrived mid-reload — honour the latest, once.
        if (this.pendingReloadTarget != null) this.runReloadIfIdle();
        else this.settleSeeks();
      });
  }

  private clearSeekDebounce(): void {
    if (this.seekDebounceTimer != null) {
      clearTimeout(this.seekDebounceTimer);
      this.seekDebounceTimer = null;
    }
  }

  /** Whether `pos` sits in a buffered range with enough margin to play from, so a native seek serves it. */
  private isBuffered(pos: number): boolean {
    const v = this.video;
    if (!v) return false;
    for (let i = 0; i < v.buffered.length; i++) {
      if (pos >= v.buffered.start(i) - 0.1 && pos <= v.buffered.end(i) - 0.5) return true;
    }
    return false;
  }

  // ── State getters ───────────────────────────────────────────────────

  get currentTime(): number {
    if (this.seekIntent != null) return this.seekIntent;
    return this.video?.currentTime ?? 0;
  }
  get duration(): number { return this._duration || this.video?.duration || 0; }
  get paused(): boolean { return this.video?.paused ?? true; }
  override get waitingForData(): boolean {
    // Its own load or seek is data asked for and not yet played.
    if (this.loadingPhase || this.reloadInFlight || this.seekIntent != null) return true;
    return super.waitingForData && !(this.video && stuckBeforeData(this.video));
  }

  override get bufferAheadS(): number | null {
    // Some webOS builds report no range at all: they cannot tell.
    if (!this.video?.buffered.length) return null;
    return bufferAheadOf(this.video) ?? 0;
  }
  override get seekRange(): SeekRange {
    const seekable = this.video?.seekable;
    if (!seekable || seekable.length === 0) return { start: 0, end: this.currentTime };
    return { start: seekable.start(0), end: seekable.end(seekable.length - 1) };
  }

  get buffered(): number { return this.bufferedEnd(); }
  get playbackRate(): number { return this.video?.playbackRate ?? 1; }
  set playbackRate(rate: number) { if (this.video) this.video.playbackRate = rate; }
  get volume(): number { return this.video?.volume ?? 1; }
  readonly supportsVolume = true;
  readonly seeksToKeyframe = true;

  set volume(v: number) { if (this.video) this.video.volume = v; }
  get muted(): boolean { return this.userMuted; }
  set muted(m: boolean) {
    this.userMuted = m;
    if (!this.video) return;
    const before = this.video.muted;
    this.video.muted = m || this.gated;
    if (this.video.muted === before) this.emitVolume();
  }

  setMuteRanges(ranges: readonly TimeRange[]): void {
    this.muteRanges = ranges;
    this.muteGate?.setRanges(ranges);
  }

  private emitVolume(): void {
    this.lastVolumeEvent = { volume: this.video?.volume ?? 1, muted: this.userMuted };
    this.emit('volumechange', this.lastVolumeEvent);
  }

  private bufferedEnd(): number {
    const v = this.video;
    if (!v || v.buffered.length === 0) return 0;
    try { return v.buffered.end(v.buffered.length - 1); } catch { return 0; }
  }

  // ── Audio tracks (native AudioTrackList) ────────────────────────────

  getAudioTracks(): AudioTrack[] {
    const list = this.audioTrackList();
    if (!list) return [];
    const tracks: AudioTrack[] = [];
    const ranks = new Map<string, number>();
    for (let i = 0; i < list.length; i++) {
      const t = list[i];
      const language = t.language || 'und';
      const rank = ranks.get(language) ?? 0;
      ranks.set(language, rank + 1);
      // Language and rank within it, never position or `t.id` (the demuxer stream id): webOS lists the DEFAULT
      // rendition first, so only these name the same track across reloads.
      tracks.push({
        id: `audio-${language}-${rank}`,
        language,
        label: t.label || t.language || '',
        selected: !!t.enabled,
      });
    }
    return tracks;
  }

  /** The player reloads instead (`switchesAudioInPlace: false`): toggling `enabled` only mutes. */
  async selectAudioTrack(_id: string): Promise<void> {
    throw new Error('webOS switches audio by reload, never in place');
  }

  private audioTrackList(): (AudioTrack & { enabled: boolean; id: string })[] | null {
    const v = this.video as unknown as { audioTracks?: any };
    const list = v?.audioTracks;
    return list && typeof list.length === 'number' && list.length > 0 ? list : null;
  }

  // ── Subtitles (shared DOM overlay) ──────────────────────────────────

  addTextTrack(url: string): Promise<SubtitleHandle> {
    return this.subtitles.load(url);
  }
  selectTextTrack(track: unknown): void {
    this.subtitles.select(track);
  }
  setTextVisibility(visible: boolean): void {
    this.subtitles.setVisible(visible);
  }
  setSubtitleStyle(style: {
    size?: string;
    color?: string;
    shadow?: string;
    background?: string;
    bottomMargin?: number;
    topMargin?: number;
  }): void {
    this.subtitles.setStyle(style);
  }

  // ── Stats ───────────────────────────────────────────────────────────

  /** Chromium recreates its media player on load(), so counters can restart at 0 under a stale baseline. */
  private frameCounts(): { dropped: number; decoded: number } {
    const v = this.video as (HTMLVideoElement & {
      webkitDroppedFrameCount?: number;
      webkitDecodedFrameCount?: number;
    }) | null;
    if (!v) return { dropped: 0, decoded: 0 };
    const q = typeof v.getVideoPlaybackQuality === 'function' ? v.getVideoPlaybackQuality() : null;
    return {
      dropped: q?.droppedVideoFrames ?? v.webkitDroppedFrameCount ?? 0,
      decoded: q?.totalVideoFrames ?? v.webkitDecodedFrameCount ?? 0,
    };
  }

  override async getQoeSample(): Promise<EngineQoeSample | null> {
    const v = this.video;
    if (!v) return null;
    let counts: { dropped: number; decoded: number } | null = null;
    try { counts = this.frameCounts(); } catch { /* unsupported */ }
    if (counts && (!this.frameBaseline || counts.decoded < this.frameBaseline.decoded)) {
      this.frameBaseline = this.frameBaseline ? { dropped: 0, decoded: 0 } : counts;
    }
    const base = this.frameBaseline ?? { dropped: 0, decoded: 0 };
    return {
      engine: 'webos',
      cmcd: false,
      droppedFrames: counts && Math.max(0, counts.dropped - base.dropped),
      decodedFrames: counts && Math.max(0, counts.decoded - base.decoded),
      bandwidthBps: null,
      bufferAheadS: bufferAheadOf(v),
      variantBitrate: null,
      width: v.videoWidth || null,
      height: v.videoHeight || null,
      videoCodec: null,
      decoderName: null,
      hwDecoder: null,
    };
  }

  getStats(): EngineStats {
    const v = this.video;
    const q = v && 'getVideoPlaybackQuality' in v ? v.getVideoPlaybackQuality() : null;
    return {
      droppedFrames: q?.droppedVideoFrames ?? 0,
      activeVariant: v
        ? { width: v.videoWidth || undefined, height: v.videoHeight || undefined }
        : undefined,
    };
  }
}

/** Replace (or append) the `startAt` query param so the backend pre-spawns
 *  ffmpeg at the seek target — paired with mediaOption `playTime.start`. */
function setStartAt(url: string, position: number): string {
  const p = Math.max(0, Math.floor(position));
  if (/[?&]startAt=/.test(url)) return url.replace(/([?&]startAt=)[^&]*/, `$1${p}`);
  return url + (url.includes('?') ? '&' : '?') + 'startAt=' + p;
}

/** Build the `<source>` `type` with webOS's `mediaOption` JSON (native resume, high HLS start rung); unknown keys are ignored. */
export function webOsSourceType(url: string, startTime: number, directMime = 'video/mp4'): string {
  const isHls = /\.m3u8(\?|$)/i.test(url);
  const option: Record<string, unknown> = {};
  if (startTime > 0) {
    option['transmission'] = { playTime: { start: Math.round(startTime * 1000) } };
  }
  if (isHls) {
    option['adaptiveStreaming'] = { bps: { start: WEBOS_START_BITRATE }, seamlessPlay: true };
  }
  const mediaOption = { mediaTransportType: isHls ? 'HLS' : 'URI', option };
  const mime = isHls ? 'application/vnd.apple.mpegurl' : directMime;
  return `${mime};mediaOption=${encodeURI(JSON.stringify(mediaOption))}`;
}

function mediaErrorMessage(err: MediaError | null): string {
  if (!err) return 'webOS playback error';
  const names: Record<number, string> = {
    1: 'MEDIA_ERR_ABORTED',
    2: 'MEDIA_ERR_NETWORK',
    3: 'MEDIA_ERR_DECODE',
    4: 'MEDIA_ERR_SRC_NOT_SUPPORTED',
  };
  return err.message || names[err.code] || 'webOS playback error (' + err.code + ')';
}

/** Map a numeric MediaError code to a translated i18n key for the overlay. */
function mediaErrorKey(code: number): string {
  const keys: Record<number, string> = {
    1: 'player.error_aborted',
    2: 'player.error_network',
    3: 'player.error_decode',
    4: 'player.error_unsupported',
  };
  return keys[code] ?? 'player.playback_error';
}
