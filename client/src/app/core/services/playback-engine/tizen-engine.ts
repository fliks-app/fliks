import {
  AbstractPlaybackEngine,
  AudioTrack,
  EngineQoeSample,
  EngineStats,
  PlaybackEngine,
  EngineState,
} from './playback-engine';
import { SubtitleOverlay, type SubtitleHandle } from './subtitle-overlay.util';
import type { TimeRange } from '../../utils/edl-policy';
import { MuteGate } from './mute-gate';
import { isTizenAvplayAvailable, isTizenCropSupported } from './tizen-avplay';
import { LoadTimeoutError } from './playback-error';

/** Samsung Tizen AVPlay backend: a singleton bound to the `<object id="fliks-avplay">` declared at HTML parse time (dynamic creation fails),
 * rendering on a plane behind the WebView; HEVC/AV1/Dolby and ABR are native since Shaka chokes on Tizen 6.5 MSE. */

declare const webapis: {
  avplay: {
    open(url: string): void;
    close(): void;
    prepare(): void;
    prepareAsync(success: () => void, error: (e: unknown) => void): void;
    play(): void;
    pause(): void;
    resume?(): void;
    suspend?(): void;
    restore?(): void;
    stop(): void;
    seekTo(ms: number, success?: () => void, error?: (e: unknown) => void): void;
    getCurrentTime(): number;
    getDuration(): number;
    getState(): 'NONE' | 'IDLE' | 'READY' | 'PLAYING' | 'PAUSED';
    setDisplayRect(x: number, y: number, width: number, height: number): void;
    setDisplayMethod(method: string): void;
    setVideoRoi?(x: number, y: number, width: number, height: number): void;
    setListener(listener: {
      onbufferingstart?: () => void;
      onbufferingprogress?: (percent: number) => void;
      onbufferingcomplete?: () => void;
      oncurrentplaytime?: (currentTimeMs: number) => void;
      onerror?: (err: string) => void;
      onstreamcompleted?: () => void;
      onevent?: (name: string, data: string) => void;
      onsubtitlechange?: (duration: number, text: string, type: number, attributeCount: number, attributes: unknown) => void;
      ondrmevent?: (drmEvent: string, drmData: unknown) => void;
    }): void;
    getTotalTrackInfo(): Array<{ type: 'AUDIO' | 'TEXT' | 'VIDEO'; index: number; extra_info: string }>;
    getCurrentStreamInfo(): Array<{ type: 'AUDIO' | 'TEXT' | 'VIDEO'; index: number; extra_info: string }>;
    setSelectTrack(type: 'AUDIO' | 'TEXT' | 'VIDEO', index: number): void;
    setSpeed(rate: number): void;
    setStreamingProperty(name: string, value: string): void;
    getStreamingProperty?(name: string): string;
    setExternalSubtitlePath(path: string): void;
    setSilentSubtitle(silent: boolean): void;
  };
};

const AVPLAY_OBJECT_ID = 'fliks-avplay';
const TIZEN_MUTE_LEAD_S = 0.1;
const TV_MUTE_FLAG = 'fliks.edlTvMute';

interface TvAudioControl {
  setMute(mute: boolean): void;
  isMute(): boolean;
}

const tvAudio = (): TvAudioControl | null => {
  const a = (globalThis as { tizen?: { tvaudiocontrol?: TvAudioControl } }).tizen?.tvaudiocontrol;
  return a && typeof a.setMute === 'function' && typeof a.isMute === 'function' ? a : null;
};

const storeFlag = (on: boolean): void => {
  try {
    if (on) localStorage.setItem(TV_MUTE_FLAG, '1');
    else localStorage.removeItem(TV_MUTE_FLAG);
  } catch { /* storage unavailable */ }
};

export { isTizenAvplayAvailable, isTizenCropSupported };

/** Flip once CURRENT_BANDWIDTH is confirmed to be bps on a real TV: a wrong unit would flag every stall as network. */
const TIZEN_BANDWIDTH_UNIT_VERIFIED = false;

export class TizenEngine extends AbstractPlaybackEngine implements PlaybackEngine {
  /** Most recently `init()`'d instance. The shared AVPlay surface and
   *  native listener fan out to whoever holds this slot. */
  private static activeEngine: TizenEngine | null = null;
  /** `setListener` is append-only on Tizen 6.5 (about 20 calls exit the WAS process): install once, dispatch via `activeEngine`. */
  private static listenerInstalled = false;

  private avObject: HTMLObjectElement | null = null;
  private _lastLoadedUrl: string | null = null;
  private _currentTime = 0;
  private _duration = 0;
  private _buffered = 0;
  private _paused = false;
  private _playbackRate = 1;
  private _volume = 1;
  private _muted = false;
  private _audioTracks: AudioTrack[] = [];
  /** AVPlay exposes no `getCurrentAudioTrack()` — track it ourselves
   *  so the dropdown reflects the active language. */
  private _currentAudioIndex = 0;
  private orientationHandler: (() => void) | null = null;
  private _seekInFlight = false;
  private _pendingSeek: number | null = null;
  /** Callers of a seek held behind another, settled once the queue has drained. */
  private _seekWaiters: (() => void)[] = [];
  /** Between open() and the end of prepareAsync: AVPlay refuses seekTo there (PLAYER_ERROR_SEEK_FAILED). */
  private _preparing = false;
  /** Bumped by load, unload and destroy: a prepare callback of an older number belongs to a load no one waits for. */
  private loadSeq = 0;
  /** The number of the last load() call, to tell a newer load from an unload. */
  private latestLoad = 0;
  /** Settles the load in flight as cancelled; set while one is pending. */
  private settlePending: (() => void) | null = null;
  /** Bumped by a new seek and by whatever ends the stream it runs on: an older seek then settles without effect. */
  private seekSeq = 0;
  /** Settles the seek in flight; set while one is pending. */
  private endSeek: (() => void) | null = null;
  /** A failed seek is retried once through a reload; a second failure there must not reload again. */
  private _reloadingForSeek = false;

  private muteRanges: readonly TimeRange[] = [];
  /** True while the TV mute was engaged by the gate, never when the user already muted. */
  private ownsTvMute = false;
  private readonly muteGate = new MuteGate({
    position: () => {
      this.dropTvMuteIfUserUnmuted();
      return this.currentTime;
    },
    rate: () => this._playbackRate,
    paused: () => this._paused,
    apply: (muted) => this.applyTvMute(muted),
    leadS: TIZEN_MUTE_LEAD_S,
  });
  private readonly onVisibility = () => {
    if (document.visibilityState === 'hidden') {
      this.muteGate.setRanges([]);
      if (this._lastLoadedUrl) this.suspend();
    } else {
      if (this._lastLoadedUrl) this.restore();
      this.muteGate.setRanges(this.muteRanges);
    }
  };
  private readonly releaseOnUnload = () => this.applyTvMute(false);

  /** Time of the last resume from PAUSED: errors within {@link RESUME_ERROR_GRACE_MS} are AVPlay re-priming the decoder and are swallowed;
   * the stall watchdog still recovers a wedged stream. */
  private _lastResumeAt = 0;
  private static readonly RESUME_ERROR_GRACE_MS = 5000;

  /** `setExternalSubtitlePath` only takes local paths, not HTTPS, so VTT is parsed and painted in a DOM overlay. */
  private readonly subtitles = new SubtitleOverlay();

  // ── Lifecycle ───────────────────────────────────────────────────────

  async init(_container: HTMLElement): Promise<void> {
    if (!isTizenAvplayAvailable()) {
      throw new Error('Tizen AVPlay not available (webapis.avplay missing)');
    }
    const obj = document.getElementById(AVPLAY_OBJECT_ID) as HTMLObjectElement | null;
    if (!obj) {
      throw new Error('Tizen AVPlay surface missing — index.html should define <object id="' + AVPLAY_OBJECT_ID + '">');
    }
    obj.style.display = 'block';
    this.avObject = obj;
    TizenEngine.activeEngine = this;
    this.recoverTvMute();
    document.addEventListener('visibilitychange', this.onVisibility);
    window.addEventListener('beforeunload', this.releaseOnUnload);
    this.applyDisplayRect();
    this.orientationHandler = () => this.applyDisplayRect();
    window.addEventListener('resize', this.orientationHandler);
  }

  async destroy(): Promise<void> {
    this.loadSeq++;
    this.settlePending?.();
    this.dropSeeks();
    this.muteGate.dispose();
    this.applyTvMute(false);
    document.removeEventListener('visibilitychange', this.onVisibility);
    window.removeEventListener('beforeunload', this.releaseOnUnload);
    if (this.orientationHandler) {
      window.removeEventListener('resize', this.orientationHandler);
      this.orientationHandler = null;
    }
    // A stale engine tearing down must not stop the newer engine's playback.
    if (TizenEngine.activeEngine === this) {
      try {
        const s = webapis.avplay.getState();
        if (s !== 'NONE' && s !== 'IDLE') webapis.avplay.stop();
      } catch { /* ok */ }
      if (this.avObject) this.avObject.style.display = 'none';
      TizenEngine.activeEngine = null;
    }
    this.avObject = null;
    this.subtitles.destroy();
    this.clearHandlers();
  }

  /** Ownership guard as in destroy(): a stale load() must not stop the newer engine's playback. */
  private stopIfOwner(): void {
    if (TizenEngine.activeEngine !== this) return;
    try { webapis.avplay.stop(); } catch { /* ok */ }
    document.documentElement.classList.remove('native-player-active');
  }

  private applyDisplayRect() {
    if (!this.avObject) return;
    try {
      webapis.avplay.setDisplayRect(0, 0, 1920, 1080);
      // CROPPED_FULL keeps the aspect ratio and crops the overflowing axis (the
      // object-fit: cover equivalent); FULL_SCREEN would stretch the picture.
      webapis.avplay.setDisplayMethod(this._fillScreen
        ? 'PLAYER_DISPLAY_MODE_CROPPED_FULL'
        : 'PLAYER_DISPLAY_MODE_LETTER_BOX');
    } catch { /* invalid in NONE — re-applied post-prepare */ }
    this.applyCrop();
  }

  private _crop: { x: number; y: number; width: number; height: number } | null = null;
  private _sourceSize = { width: 0, height: 0 };

  /** Kept across load() and re-applied after prepare (the ROI can't be set before); returns whether the crop will be in effect. */
  setCrop(
    rect: { x: number; y: number; width: number; height: number } | null | undefined,
    sourceWidth: number,
    sourceHeight: number,
  ): boolean {
    const valid = !!(rect?.width && rect.height && sourceWidth && sourceHeight);
    this._crop = valid ? rect! : null;
    this._sourceSize = { width: sourceWidth, height: sourceHeight };
    this.applyCrop();
    return valid && isTizenCropSupported();
  }

  private applyCrop(): void {
    if (!isTizenCropSupported()) return;
    const c = this._crop;
    const { width: w, height: h } = this._sourceSize;
    try {
      if (c) webapis.avplay.setVideoRoi!(c.x / w, c.y / h, c.width / w, c.height / h);
      else webapis.avplay.setVideoRoi!(0, 0, 1, 1);
    } catch { /* invalid before prepare — re-applied post-prepare */ }
  }

  private _fillScreen = false;

  /** Crop the video to fill the screen instead of letterboxing it. Stored so
   *  the post-prepare / orientation re-applies keep the mode. */
  setFillScreen(fill: boolean): void {
    this._fillScreen = fill;
    this.applyDisplayRect();
  }

  // ── Loading ─────────────────────────────────────────────────────────

  async load(
    url: string,
    startTime?: number,
    _mimeType?: string,
    _headers?: Record<string, string>,
  ): Promise<void> {
    this.dropSeeks();
    return this.open(url, startTime);
  }

  private async open(url: string, startTime?: number): Promise<void> {
    const seq = (this.latestLoad = ++this.loadSeq);
    this.settlePending?.();
    this._lastLoadedUrl = url;
    this._preparing = true;
    this.buffering = false;
    this.resetFirstFrame();
    this._currentTime = 0;
    this.holdStart(startTime);
    this._duration = 0;
    // open() restarts AVPlay at 1x; keeping the old value here would make the
    // getter report a speed nothing is playing.
    this._playbackRate = 1;
    this.muteGate.sync(startTime ?? 0);

    const safeUrl = resolveAvtestUrl(url);

    try {
      const s = webapis.avplay.getState();
      if (s !== 'NONE' && s !== 'IDLE') {
        try { webapis.avplay.stop(); } catch { /* ok */ }
      }
    } catch { /* ok */ }
    webapis.avplay.open(safeUrl);

    // Bands below 2 Mbps are useless on a TV and their rung-switching drains the HW decoder; STARTBITRATE pins the opening rung high.
    try {
      webapis.avplay.setStreamingProperty(
        'ADAPTIVE_INFO',
        'BITRATES=2000000~30000000|STARTBITRATE=8000000|SKIPBITRATE=2000000',
      );
    } catch { /* old firmware — default ABR is fine */ }

    // Seeding the position in IDLE avoids the play-from-0-then-seek round-trip that races FFmpeg segment generation and 404s.
    if (startTime !== undefined && startTime > 0) {
      try { webapis.avplay.seekTo(Math.round(startTime * 1000)); } catch { /* ok */ }
    }

    TizenEngine.ensureGlobalListener();

    return new Promise<void>((resolve, reject) => {
      let settled = false;
      // Stops AVPlay for a load that no newer one replaced, unless another engine took the shared surface.
      const release = () => {
        if (this.latestLoad !== seq) return;
        this._preparing = false;
        if (TizenEngine.activeEngine === this || TizenEngine.activeEngine === null) {
          try { webapis.avplay.stop(); } catch { /* ok */ }
        }
      };
      // An unload, destroy or newer load ended this one: it settles without emitting an error.
      const cancelled = () => {
        if (seq === this.loadSeq) return false;
        release();
        reject(new Error('AVPlay load cancelled'));
        return true;
      };
      // AVPlay answers a cancelled load late: it must not be left prepared or playing.
      const lateRelease = () => {
        if (seq !== this.loadSeq) release();
      };
      const timer = setTimeout(() => {
        if (settled) return;
        settled = true;
        if (this.settlePending === cancel) this.settlePending = null;
        if (cancelled()) return;
        this._preparing = false;
        this.stopIfOwner();
        const timeout = new LoadTimeoutError('AVPlay prepareAsync');
        this.emit('error', { code: -1, message: timeout.message, errorKey: 'player.playback_error' });
        reject(timeout);
      }, this.loadTimeoutMs);
      const done = (fn: () => void) => {
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        if (this.settlePending === cancel) this.settlePending = null;
        fn();
      };
      const cancel = () => done(() => void cancelled());
      this.settlePending = cancel;

      try {
        webapis.avplay.prepareAsync(
          () => settled ? lateRelease() : done(() => {
            if (cancelled()) return;
            try {
              this._duration = (webapis.avplay.getDuration() ?? 0) / 1000;
            } catch { this._duration = 0; }
            try { this.applyDisplayRect(); } catch { /* ok */ }
            if (!this._paused) {
              try { webapis.avplay.play(); } catch (e) {
                this.emit('error', { code: -1, message: 'AVPlay play (post-prepare) failed: ' + String(e), errorKey: 'player.playback_error' });
              }
              this.emit('stateChanged', { state: 'playing' });
            } else {
              this.emit('stateChanged', { state: 'paused' });
            }
            // After play(): an AUDIO setSelectTrack made in READY is dropped, so the player's start pick lands here.
            try { this.populateAudioTracks(); } catch { /* tracks not ready */ }
            this.startLanded();
            this.muteGate.sync();
            this._preparing = false;
            resolve();
            const pending = this._pendingSeek;
            this._pendingSeek = null;
            if (pending !== null) void this.seek(pending);
          }),
          (err) => settled ? lateRelease() : done(() => {
            if (cancelled()) return;
            this._preparing = false;
            this.stopIfOwner();
            this.emit('error', { code: -1, message: 'AVPlay prepare failed: ' + String(err), errorKey: 'player.playback_error' });
            reject(new Error('AVPlay prepare failed: ' + String(err)));
          }),
        );
      } catch (e) {
        done(() => {
          if (cancelled()) return;
          this._preparing = false;
          this.stopIfOwner();
          const msg = 'AVPlay prepareAsync threw: ' + (e instanceof Error ? e.message : String(e));
          this.emit('error', { code: -1, message: msg, errorKey: 'player.playback_error' });
          reject(new Error(msg));
        });
      }
    });
  }

  async unload(): Promise<void> {
    this.loadSeq++;
    this.buffering = false;
    this.settlePending?.();
    this.dropSeeks();
    this.holdStart(undefined);
    // A pause belongs to the stream it was asked on: the next load() plays.
    this._paused = false;
    try {
      const s = webapis.avplay.getState();
      if (s !== 'NONE' && s !== 'IDLE') webapis.avplay.stop();
    } catch { /* ok */ }
  }

  private static ensureGlobalListener(): void {
    if (TizenEngine.listenerInstalled) return;
    TizenEngine.listenerInstalled = true;
    webapis.avplay.setListener({
      onbufferingstart: () => TizenEngine.activeEngine?.handleBufferingStart(),
      onbufferingcomplete: () => TizenEngine.activeEngine?.handleBufferingComplete(),
      oncurrentplaytime: (ms) => TizenEngine.activeEngine?.handleCurrentPlayTime(ms),
      onerror: (err) => TizenEngine.activeEngine?.handleError(err),
      onstreamcompleted: () => TizenEngine.activeEngine?.handleStreamCompleted(),
      onevent: () => { /* opaque AVPlay events */ },
    });
  }

  private handleBufferingStart(): void {
    this.buffering = true;
    this.emit('stateChanged', { state: 'buffering' });
  }
  private handleBufferingComplete(): void {
    this.buffering = false;
    // AVPlay also fires this while PAUSED; emit anyway or `buffering` stays latched until play.
    this.emit('stateChanged', { state: this._paused ? 'paused' : 'playing' });
  }
  private handleCurrentPlayTime(ms: number): void {
    this._currentTime = this.clock(ms / 1000);
    this._buffered = this._currentTime;
    this.emit('timeUpdate', {
      position: this._currentTime,
      duration: this._duration,
      buffered: this._buffered,
    });
    this.subtitles.updateAt(this._currentTime);
    this.muteGate.sync();
    if (ms > 0) this.emitFirstFrameOnce();
  }
  private handleError(err: unknown): void {
    // Seek failures take `runSeek`'s error path (reload); suppress the duplicate global error during recovery.
    if (this._seekInFlight) return;
    const msg = String(err);
    if (msg.includes('SEEK_FAILED')) return;

    // A transient error right after resume is AVPlay re-priming the decoder, not a lost session; the stall watchdog catches a wedged playhead.
    if (Date.now() - this._lastResumeAt < TizenEngine.RESUME_ERROR_GRACE_MS) {
      return;
    }

    // AVPlay hides the segment HTTP status (410 vs 500): if playback was healthy, try one cheap recovery before surfacing the fatal error.
    if (
      /CONNECTION|HTTP|NETWORK|PLAYER_ERROR_INVALID_URI/i.test(msg) &&
      this.maybeEmitSessionExpired()
    ) {
      return;
    }
    this.emit('error', { code: -1, message: msg, errorKey: 'player.playback_error' });
    this.emit('stateChanged', { state: 'error' });
  }
  private handleStreamCompleted(): void {
    this.emit('stateChanged', { state: 'ended' });
    this.emit('ended', undefined);
  }

  // ── Playback ────────────────────────────────────────────────────────

  async play(): Promise<void> {
    this._paused = false;
    try {
      const s = webapis.avplay.getState();
      if (s === 'PAUSED') {
        // Marks the resume (see handleError); falls back to play() on firmware without resume().
        this._lastResumeAt = Date.now();
        if (typeof webapis.avplay.resume === 'function') webapis.avplay.resume();
        else webapis.avplay.play();
      } else if (s === 'READY') {
        webapis.avplay.play();
      }
      // NONE / IDLE: post-prepare success checks `_paused` and starts
      // playback once AVPlay reaches READY. PLAYING: nothing to do.
    } catch (e) {
      this.emit('error', { code: -1, message: 'AVPlay play failed: ' + String(e), errorKey: 'player.playback_error' });
    }
    this.emit('stateChanged', { state: 'playing' });
    this.muteGate.sync();
  }

  async pause(): Promise<void> {
    this._paused = true;
    try {
      if (webapis.avplay.getState() === 'PLAYING') webapis.avplay.pause();
    } catch (e) {
      this.emit('error', { code: -1, message: 'AVPlay pause failed: ' + String(e), errorKey: 'player.playback_error' });
    }
    this.emit('stateChanged', { state: 'paused' });
    this.muteGate.sync();
  }

  suspend(): void {
    try { webapis.avplay.suspend?.(); } catch { /* ok */ }
  }

  restore(): void {
    try {
      webapis.avplay.restore?.();
    } catch (e) {
      this.emit('error', { code: -1, message: 'AVPlay restore failed: ' + String(e), errorKey: 'player.playback_error' });
    }
  }

  async seek(position: number): Promise<void> {
    if (!isFinite(position) || isNaN(position)) return;
    if (this._seekInFlight || this._preparing) {
      this._pendingSeek = position;
      return new Promise<void>((resolve) => this._seekWaiters.push(resolve));
    }
    return this.runSeek(position);
  }

  /** The stream goes: neither the seek in flight nor the queued one may reach the next. */
  private dropSeeks(): void {
    this.seekSeq++;
    this._seekInFlight = false;
    this._pendingSeek = null;
    this.endSeek?.();
    for (const settle of this._seekWaiters.splice(0)) settle();
  }

  private async runSeek(position: number): Promise<void> {
    const seq = ++this.seekSeq;
    this._seekInFlight = true;
    this.holdStart(undefined);
    try {
      await new Promise<void>((resolve, reject) => {
        let settled = false;
        const timer = setTimeout(() => {
          if (settled) return;
          settled = true;
          reject(new Error('seek timeout'));
        }, 35000);
        const done = (fn: () => void) => {
          if (settled) return;
          settled = true;
          clearTimeout(timer);
          fn();
        };
        this.endSeek = () => {
          done(() => {});
          resolve();
        };

        try {
          webapis.avplay.seekTo(
            Math.round(position * 1000),
            () => done(() => {
              this._currentTime = position;
              this.subtitles.updateAt(position);
              this.muteGate.sync(position);
              resolve();
            }),
            async (err) => {
              if (settled) return;
              clearTimeout(timer);
              settled = true;
              if (!this._lastLoadedUrl || this._reloadingForSeek) {
                reject(new Error(`seek failed: ${err}`));
                return;
              }
              // Clear the in-flight flag and drop the queued seek first, so the reload's seek isn't blocked and no stale seek replays.
              this._seekInFlight = false;
              this._pendingSeek = null;
              this._reloadingForSeek = true;
              try {
                await this.open(this._lastLoadedUrl, position);
                resolve();
              } catch (e) {
                reject(e);
              } finally {
                this._reloadingForSeek = false;
              }
            },
          );
        } catch (e) {
          done(() => reject(e));
        }
      });
    } finally {
      if (seq === this.seekSeq) this.settleSeek();
    }
  }

  private settleSeek(): void {
    this._seekInFlight = false;
    this.endSeek = null;
    if (this._pendingSeek !== null) {
      const next = this._pendingSeek;
      this._pendingSeek = null;
      void this.runSeek(next);
    } else {
      for (const settle of this._seekWaiters.splice(0)) settle();
    }
  }

  // ── State getters ───────────────────────────────────────────────────

  get currentTime(): number {
    let real = this._currentTime;
    try { real = webapis.avplay.getCurrentTime() / 1000; } catch { /* no stream */ }
    return this.clock(real);
  }
  get duration(): number { return this._duration; }
  get paused(): boolean { return this._paused; }
  get buffered(): number { return this._buffered; }
  get playbackRate(): number { return this._playbackRate; }
  set playbackRate(rate: number) {
    // setSpeed takes a long (1/2/4/8/16, negatives for reverse); a refusal stays silent and the getter reports the applied rate.
    if (!Number.isInteger(rate)) {
      console.warn('[tizen-engine] setSpeed', rate, 'dropped, not an integer');
      return;
    }
    const state = webapis.avplay.getState();
    if (state !== 'READY' && state !== 'PLAYING' && state !== 'PAUSED') {
      console.warn('[tizen-engine] setSpeed', rate, 'dropped, state=', state);
      return;
    }
    try {
      webapis.avplay.setSpeed(rate);
      this._playbackRate = rate;
      this.muteGate.sync();
    } catch (e) {
      console.warn('[tizen-engine] AVPlay setSpeed rejected', rate, 'x:', e);
    }
  }
  get volume(): number { return this._volume; }
  readonly supportsVolume = false;
  override get bufferAheadS(): null {
    return null;
  }
  /** AVPlay measures no read-ahead but says when it buffers. */
  private buffering = false;
  override get waitingForData(): boolean {
    return this.buffering || this._preparing || this._seekInFlight;
  }
  readonly seeksToKeyframe = true;

  set volume(v: number) {
    this._volume = v;
    /* AVPlay uses system volume; no per-stream knob. */
    this.emit('volumechange', { volume: this._volume, muted: this._muted });
  }
  get muted(): boolean { return this._muted; }
  set muted(m: boolean) {
    this._muted = m;
    /* No web-level mute API on AVPlay; rely on TV remote / system. */
    this.emit('volumechange', { volume: this._volume, muted: this._muted });
  }

  setMuteRanges(ranges: readonly TimeRange[]): void {
    this.muteRanges = ranges;
    if (document.visibilityState !== 'hidden') this.muteGate.setRanges(ranges);
  }

  /** Mutes the TV only when the user had not; releases only what this gate muted. */
  private applyTvMute(muted: boolean): void {
    const audio = tvAudio();
    if (!audio) return;
    try {
      if (muted) {
        if (this.ownsTvMute || audio.isMute()) return;
        audio.setMute(true);
        this.ownsTvMute = true;
        storeFlag(true);
      } else if (this.ownsTvMute) {
        this.ownsTvMute = false;
        storeFlag(false);
        if (audio.isMute()) audio.setMute(false);
      }
    } catch (e) {
      console.warn('[tizen-engine] tvaudiocontrol failed', e);
    }
  }

  /** The user pressed the remote mute during a gated range: that state is theirs, not ours to release. */
  private dropTvMuteIfUserUnmuted(): void {
    if (!this.ownsTvMute) return;
    try {
      if (tvAudio()?.isMute() === false) {
        this.ownsTvMute = false;
        storeFlag(false);
      }
    } catch { /* ok */ }
  }

  /** A previous session that died while gated left the TV muted. */
  private recoverTvMute(): void {
    let flagged = false;
    try { flagged = localStorage.getItem(TV_MUTE_FLAG) === '1'; } catch { /* storage unavailable */ }
    if (!flagged) return;
    storeFlag(false);
    try {
      const audio = tvAudio();
      if (audio?.isMute()) audio.setMute(false);
    } catch { /* ok */ }
  }

  // ── Audio tracks ────────────────────────────────────────────────────

  private populateAudioTracks() {
    try {
      const all = webapis.avplay.getTotalTrackInfo() ?? [];
      const audioTracks = all.filter((t) => t.type === 'AUDIO');
      this._currentAudioIndex = this.playingAudioIndex() ?? audioTracks[0]?.index ?? 0;
      this._audioTracks = audioTracks.map((t) => {
        const meta = parseAvplayExtraInfo(t.extra_info);
        return {
          id: 'avplay-audio-' + t.index,
          language: meta.language ?? 'und',
          label: meta.label ?? meta.language ?? '',
        } as AudioTrack;
      });
      if (this._audioTracks.length > 0) this.emitAudioTracks();
    } catch { /* getTotalTrackInfo throws pre-READY — retried via audioTracksChanged later */ }
  }

  /** The audio stream AVPlay is actually decoding (manifest default or container default). */
  private playingAudioIndex(): number | undefined {
    try {
      return webapis.avplay.getCurrentStreamInfo()?.find((t) => t.type === 'AUDIO')?.index;
    } catch {
      return undefined;
    }
  }

  /** Emit with `selected` flag so the picker highlights the active language. */
  private emitAudioTracks(): void {
    const tracks = this._audioTracks.map((t) => {
      const idx = Number(t.id.replace('avplay-audio-', ''));
      return { ...t, selected: idx === this._currentAudioIndex } as AudioTrack & {
        selected: boolean;
      };
    });
    this.emit('audioTracksChanged', { tracks });
  }

  getAudioTracks(): AudioTrack[] {
    return [...this._audioTracks];
  }

  async selectAudioTrack(id: string): Promise<void> {
    const m = /^avplay-audio-(\d+)$/.exec(id);
    if (!m) return;
    const index = Number(m[1]);
    try {
      // `setSelectTrack` takes AUDIO only in READY or PLAYING (from PAUSED the stream runs while getState() says PAUSED):
      // switch from the documented state, then restore pause.
      const wasPaused = webapis.avplay.getState() === 'PAUSED';
      if (wasPaused) webapis.avplay.play();
      webapis.avplay.setSelectTrack('AUDIO', index);
      if (wasPaused) webapis.avplay.pause();
      this._currentAudioIndex = index;
      this.emitAudioTracks();
    } catch (e) {
      this.emit('error', { code: -1, message: 'AVPlay setSelectTrack audio failed: ' + String(e), errorKey: 'player.playback_error' });
    }
  }

  // ── Subtitles (DOM-rendered overlay) ────────────────────────────────

  addTextTrack(url: string): Promise<SubtitleHandle> {
    return this.subtitles.load(url);
  }

  selectTextTrack(track: unknown): void {
    this.subtitles.select(track);
  }

  setTextVisibility(visible: boolean): void {
    this.subtitles.setVisible(visible);
  }

  /** Same preset enums Shaka consumes from `player-settings.service`. */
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

  getStats(): EngineStats {
    return { droppedFrames: 0 };
  }

  override async getQoeSample(): Promise<EngineQoeSample | null> {
    let bandwidth: number | null = null;
    if (TIZEN_BANDWIDTH_UNIT_VERIFIED) {
      try {
        const n = Number(webapis.avplay.getStreamingProperty?.('CURRENT_BANDWIDTH'));
        if (Number.isFinite(n) && n > 0) bandwidth = n;
      } catch { /* state-dependent */ }
    }
    let info: { fourCC?: unknown; Width?: unknown; Height?: unknown; Bit_rate?: unknown } = {};
    try {
      const video = webapis.avplay.getCurrentStreamInfo().find((s) => s.type === 'VIDEO');
      if (video) info = JSON.parse(video.extra_info) ?? {};
    } catch { /* state-dependent or malformed */ }
    const num = (v: unknown): number | null => {
      const n = Number(v);
      return Number.isFinite(n) && n > 0 ? n : null;
    };
    return {
      engine: 'avplay',
      cmcd: false,
      droppedFrames: null,
      decodedFrames: null,
      bandwidthBps: bandwidth,
      bufferAheadS: null,
      variantBitrate: num(info.Bit_rate),
      width: num(info.Width),
      height: num(info.Height),
      videoCodec: typeof info.fourCC === 'string' && info.fourCC ? info.fourCC : null,
      decoderName: null,
      hwDecoder: null,
    };
  }
}

/** `localStorage['fliks.avtest']` picks an alternate AVPlay test URL ('1'/'master', 'fmp4ref', 'variant', 'encoded'); else passes through. */
function resolveAvtestUrl(url: string): string {
  const flag =
    typeof localStorage !== 'undefined' ? localStorage.getItem('fliks.avtest') : null;
  if (flag === '1') {
    return 'https://devstreaming-cdn.apple.com/videos/streaming/examples/bipbop_4x3/bipbop_4x3_variant.m3u8';
  }
  if (flag === 'master') {
    return 'https://devstreaming-cdn.apple.com/videos/streaming/examples/bipbop_4x3/bipbop_4x3.m3u8';
  }
  if (flag === 'fmp4ref') {
    return 'https://d2zihajmogu5jn.cloudfront.net/fmp4-muxed-no-playlist-codecs/index.m3u8';
  }
  if (flag === 'variant') {
    return url.replace(/\/master\.m3u8(\?|$)/, '/1080p/index.m3u8$1');
  }
  if (flag === 'encoded') {
    return url.replace(
      /([?&]token=)([^&#]+)/,
      (_m, prefix, tok) => prefix + tok.replace(/\./g, '%2E'),
    );
  }
  return url;
}

interface AvplayTrackMeta {
  language?: string;
  label?: string;
}

/** `extra_info` shape is firmware-dependent: stringified JSON on 2020+ Q-series, a ":"/"|"-separated string on older builds. */
function parseAvplayExtraInfo(raw: string): AvplayTrackMeta {
  if (!raw) return {};
  try {
    const j = JSON.parse(raw) as Record<string, unknown>;
    return {
      language: typeof j['language'] === 'string' ? (j['language'] as string) : undefined,
      label:
        typeof j['label'] === 'string'
          ? (j['label'] as string)
          : typeof j['language'] === 'string'
            ? (j['language'] as string)
            : undefined,
    };
  } catch {
    const parts = raw.split(/[:|]/);
    return {
      language: parts.find((p) => /^[a-z]{2,3}$/i.test(p)),
      label: raw,
    };
  }
}
