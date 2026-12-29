import type { PlayerBackend, PlayerBackendEvents } from './player-backend';
import type {
  DesktopAudioTrack,
  DesktopLoadOptions,
  DesktopMuteRange,
  DesktopPlayerState,
  DesktopPositionInfo,
  DesktopQoe,
  DesktopSubtitleStyle,
  DesktopSubtitleTrack,
} from '../../shared/contract';
import { mpvStreamOptions } from './stream-options.ts';
import { muteFilterCommands } from './edl-filter.ts';
import { FirstFrameGate, SEEK_TIMEOUT_MS } from './first-frame-gate.ts';
import { mpvLoadRequest, type MpvLoadRequest } from './load-options.ts';
import { assOverride, mpvSubtitleProps } from './subtitle-style.ts';
import { mapTrackList, parseTracks, type MpvTrack } from './tracks.ts';
import { QoeReader } from './qoe.ts';
import { MpvErrorLog } from './error-log.ts';
import { isPrematureEof } from './eof-guard.ts';
import { TypedEmitter } from './typed-emitter.ts';

/** What the macOS and Linux libmpv addons share: mpv in-process, JSON events out, properties and commands in. */
export interface LibmpvAddon {
  onEvent(cb: (json: string) => void): void;
  /** Returns the id that the `firstFrame` and `error` events of its file carry as `load`. */
  load(o: MpvLoadRequest): number;
  command(args: string[]): void;
  getProperty(name: string): string | null;
  setProperty(name: string, value: string): void;
  stop(): void;
}

/** The window model of a platform: how its addon starts and what ends the session. */
export interface LibmpvPlatform {
  /** Starts the addon, once the event callback is registered. */
  start(): void;
  /** Ends the session. */
  destroy(): void;
  /** An addon event of the platform's own (window focus, full screen, close). */
  onEvent?(raw: { type?: string; active?: boolean }): void;
}

type AddonEvent = {
  type?: string;
  load?: number;
  active?: boolean;
  state?: DesktopPlayerState;
  position?: number;
  duration?: number;
  buffered?: number;
  message?: string;
  tracks?: MpvTrack[];
  level?: string;
  prefix?: string;
  text?: string;
};

/** libmpv inside a native addon, as a `PlayerBackend`; one class for macOS and Linux. */
export class LibmpvAddonPlayer extends TypedEmitter<PlayerBackendEvents> implements PlayerBackend {
  private readonly qoe = new QoeReader();
  private readonly firstFrameGate = new FirstFrameGate();
  private readonly seekGate = new FirstFrameGate();
  private readonly errorLog = new MpvErrorLog();
  /** The addon's id for the current load, 0 once stopped. */
  private currentLoad = 0;
  private sawFirstFrame = false;
  private muteRanges: DesktopMuteRange[] = [];
  private muteFilterCount = 0;
  /** Last position pushed by the addon's event thread, so reads never block the main thread on mpv's core lock. */
  private last: DesktopPositionInfo = { position: 0, duration: 0, buffered: 0 };
  private readonly addon: LibmpvAddon;
  private readonly platform: LibmpvPlatform;

  constructor(addon: LibmpvAddon, platform: LibmpvPlatform) {
    super();
    this.addon = addon;
    this.platform = platform;
  }

  async start(): Promise<this> {
    this.addon.onEvent((json) => this.onAddonEvent(json));
    this.platform.start();
    for (const [name, value] of mpvStreamOptions()) this.addon.setProperty(name, value);
    return this;
  }

  private onAddonEvent(json: string): void {
    let raw: AddonEvent;
    try {
      raw = JSON.parse(json);
    } catch {
      return;
    }
    if (raw.load !== undefined && raw.load !== this.currentLoad) return;
    switch (raw.type) {
      case 'timeUpdate':
        this.last = { position: raw.position ?? 0, duration: raw.duration ?? 0, buffered: raw.buffered ?? 0 };
        this.emit('timeUpdate', this.last);
        break;
      case 'stateChanged':
        if (!raw.state) break;
        if (raw.state === 'ended' && isPrematureEof(this.last.duration, this.last.position)) {
          this.emit('error', this.errorLog.payload('playback stopped before end of stream'));
          break;
        }
        this.emit('stateChanged', { state: raw.state });
        break;
      case 'tracksChanged':
        // The committed list rides on the event: a property read here could see a transient track state.
        this.emit('tracksChanged', mapTrackList(raw.tracks ?? []));
        break;
      case 'firstFrame':
        // Every seek restarts playback: only the first one of a load is the frame.
        this.firstFrameGate.release();
        this.seekGate.release();
        this.errorLog.reset();
        if (!this.sawFirstFrame) {
          this.sawFirstFrame = true;
          this.emit('firstFrame');
        }
        break;
      case 'log':
        this.errorLog.record(raw.level ?? '', raw.prefix, raw.text);
        this.emit('log', `[${raw.level}] ${raw.prefix ? `${raw.prefix}: ` : ''}${raw.text ?? ''}\n`);
        break;
      case 'error':
        this.firstFrameGate.release();
        this.seekGate.release();
        this.emit('error', this.errorLog.payload(raw.message ?? 'error'));
        break;
      default:
        this.platform.onEvent?.(raw);
    }
  }

  async load(opts: DesktopLoadOptions): Promise<void> {
    this.qoe.reset();
    this.sawFirstFrame = false;
    this.errorLog.reset();
    this.last = { position: 0, duration: 0, buffered: 0 };
    this.seekGate.release();
    // Global property: always written, or the previous file's rectangle would crop the next one.
    this.addon.setProperty('video-crop', opts.videoCrop ?? '');
    this.addon.setProperty('speed', '1');
    this.applyMuteRanges();
    this.currentLoad = this.addon.load(mpvLoadRequest(opts));
    await this.firstFrameGate.wait();
  }

  async play(): Promise<void> {
    this.addon.setProperty('pause', 'no');
  }

  async pause(): Promise<void> {
    this.addon.setProperty('pause', 'yes');
  }

  async seek(position: number): Promise<void> {
    // In place; a far seek in a multi-audio transcode reloads one level up.
    const landed = this.seekGate.wait(SEEK_TIMEOUT_MS);
    this.addon.command(['seek', String(position), 'absolute']);
    await landed;
  }

  async stop(): Promise<void> {
    this.firstFrameGate.release();
    this.seekGate.release();
    this.currentLoad = 0;
    this.last = { position: 0, duration: 0, buffered: 0 };
    const { commands } = muteFilterCommands([], this.muteFilterCount);
    this.muteFilterCount = 0;
    for (const cmd of commands) this.addon.command(cmd);
    this.addon.command(['stop']);
  }

  async setPlaybackRate(rate: number): Promise<void> {
    this.addon.setProperty('speed', String(rate));
  }

  async setVolume(volume: number): Promise<void> {
    this.addon.setProperty('volume', String(volume));
  }

  async setMuted(muted: boolean): Promise<void> {
    this.addon.setProperty('mute', muted ? 'yes' : 'no');
  }

  async setMuteRanges(ranges: DesktopMuteRange[]): Promise<void> {
    this.muteRanges = ranges;
    this.applyMuteRanges();
  }

  private applyMuteRanges(): void {
    const { commands, count } = muteFilterCommands(this.muteRanges, this.muteFilterCount);
    this.muteFilterCount = count;
    for (const cmd of commands) this.addon.command(cmd);
  }

  getQoe(): Promise<DesktopQoe | null> {
    return this.qoe.read((n) => this.addon.getProperty(n));
  }

  async getPosition(): Promise<DesktopPositionInfo> {
    return this.last;
  }

  async getAudioTracks(): Promise<DesktopAudioTrack[]> {
    return parseTracks(this.addon.getProperty('track-list')).audioTracks;
  }

  async selectAudioTrack(id: string): Promise<void> {
    this.addon.setProperty('aid', id);
  }

  async getSubtitleTracks(): Promise<DesktopSubtitleTrack[]> {
    return parseTracks(this.addon.getProperty('track-list')).subtitleTracks;
  }

  async selectSubtitleTrack(id: string | null, keepAssStyle = false): Promise<void> {
    this.addon.setProperty('sub-ass-override', assOverride(keepAssStyle));
    this.addon.setProperty('sid', id ?? 'no');
    this.addon.setProperty('sub-visibility', id == null ? 'no' : 'yes');
  }

  async subAdd(url: string, label: string, language: string): Promise<void> {
    // `cached` reuses a track already loaded for the same URL.
    this.addon.command(['sub-add', url, 'cached', label ?? '', language ?? '']);
  }

  async setSubtitleStyle(style: DesktopSubtitleStyle): Promise<void> {
    for (const [name, value] of mpvSubtitleProps(style)) this.addon.setProperty(name, value);
  }

  async setFillScreen(fill: boolean): Promise<void> {
    this.addon.setProperty('panscan', fill ? '1.0' : '0.0');
  }

  async destroy(): Promise<void> {
    this.muteRanges = [];
    this.firstFrameGate.release();
    this.seekGate.release();
    this.platform.destroy();
  }
}
