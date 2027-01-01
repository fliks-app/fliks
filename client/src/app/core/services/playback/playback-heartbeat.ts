import { DestroyRef, Injectable, Injector, inject } from '@angular/core';
import { AutoDownloadService } from '../auto-download.service';
import { NetworkService } from '../network.service';
import { OfflinePlaybackSyncService, refused } from '../offline-playback-sync.service';
import type { QoeSample } from '../playback-engine';
import { QoeReporter } from '../qoe-reporter.service';
import { RemoteService } from '../remote.service';
import { SessionSyncService } from '../session-sync.service';
import type { RemoteQualityRung } from '../sse.service';
import { StreamingApiService, lostCurrentSession } from '../api/streaming-api.service';
import { PlaybackAccess } from './playback-access';
import type { PlaybackSource } from './playback-source';
import type { PlaybackOutput } from './playback-output';
import { PlaybackSession } from './playback-session';

export const HEARTBEAT_MS = 10_000;
const FORCED_SAVE_COALESCE_MS = 300;
const MIN_BEAT_GAP_MS = 2_000;

export type HeartbeatBody = {
  positionSeconds: number;
  durationSeconds: number;
  mediaFileId: number;
  episodeId?: number;
  sessionId?: string;
  state?: 'playing' | 'paused' | 'buffering';
  quality?: string | null;
  volume?: number;
  muted?: boolean;
  lastCmdId?: string;
  lastCmdRefused?: string;
  audioTrackIndex?: number | null;
  episodeLabel?: string | null;
  supportsVolume?: boolean;
  subtitleId?: string | null;
  qualities?: RemoteQualityRung[] | null;
  autoplayBlocked?: boolean;
  hasNext?: boolean;
  castDevice?: string;
  qoe?: QoeSample;
};

/** What the native side repeats while the WebView is suspended; `token` resolves the stream token of the file. */
export interface BackgroundBeat {
  url: string;
  body: HeartbeatBody;
  token: () => Promise<string | null>;
}

/** What a beat reports on, and what only its owner knows how to do. */
export interface HeartbeatSource {
  /** The source its item was opened from, when the players may switch under it. */
  readonly access?: PlaybackSource;
  /** The output whose state the beat carries. */
  output(): PlaybackOutput;
  item(): { mediaId: number; fileId: number; episodeId: number | undefined };
  /** False while the owner has nothing to report (errored, pre-roll, another account's receiver). */
  reportable(): boolean;
  /** Plays a download: no stream token to refresh. */
  offline?(): boolean;
  /** Corrects what the output reads, e.g. the playhead before a load's seek lands. */
  reading?(r: { position: number; duration: number }): { position: number; duration: number };
  extras(sessionId: string | undefined): Pick<HeartbeatBody, 'episodeLabel' | 'castDevice' | 'qoe'>;
  background?(beat: BackgroundBeat): Promise<void> | void;
  /** The backend lost the session this beat carried. */
  onLostSession(position: number): void | Promise<void>;
  /** The beat never landed. */
  onBeatFailed?(): void;
}

/** Who reports: the page while the session plays on this device, the receiver's own source while it plays on Cast. */
export type HeartbeatRank = 'page' | 'receiver';

/** The one beater of the playback state: every registered source shares its cadence, throttle and handling. */
@Injectable({ providedIn: 'root' })
export class PlaybackHeartbeat {
  private readonly streamingApi = inject(StreamingApiService);
  private readonly playbackAccess = inject(PlaybackAccess);
  private get access() {
    return this.playbackAccess.current();
  }
  private readonly network = inject(NetworkService);
  private readonly offlineSync = inject(OfflinePlaybackSyncService);
  // Resolved on use: it pulls in the download stack for one rare answer.
  private readonly injector = inject(Injector);
  private readonly sessionSync = inject(SessionSyncService);
  private readonly remote = inject(RemoteService);
  private readonly qoe = inject(QoeReporter);
  private readonly session = inject(PlaybackSession);
  private readonly _destroyed = inject(DestroyRef).onDestroy(() => this.stop());

  private readonly sources: { source: HeartbeatSource; rank: HeartbeatRank }[] = [];
  private interval: ReturnType<typeof setInterval> | null = null;
  private trailing: ReturnType<typeof setTimeout> | null = null;
  private lastForcedSaveAt = 0;
  /** Wall-clock ms of the last PUT to /state; time-based so a paused player still beats every 10 s, which the
   *  backend's live session needs to stay warm. */
  lastSaveAt = 0;

  private watched: { fileId: number; episodeId: number | undefined; end: number } | undefined;

  /** An item marked watched: its beats report the end, not where the picture was, until playback goes on. */
  holdWatched(fileId: number, episodeId: number | undefined, end: number): void {
    this.watched = { fileId, episodeId, end };
  }

  releaseWatched(): void {
    this.watched = undefined;
  }

  /** The disposer clears only this registration. */
  register(source: HeartbeatSource, rank: HeartbeatRank): () => void {
    const entry = { source, rank };
    this.watched = undefined;
    this.sources.push(entry);
    this.interval ??= setInterval(() => void this.beat(), HEARTBEAT_MS);
    return () => {
      const i = this.sources.indexOf(entry);
      if (i >= 0) this.sources.splice(i, 1);
      if (!this.sources.length) this.stop();
    };
  }

  private stop(): void {
    if (this.interval) clearInterval(this.interval);
    if (this.trailing) clearTimeout(this.trailing);
    this.interval = this.trailing = null;
  }

  private winner(): HeartbeatSource | undefined {
    const rank: HeartbeatRank = this.session.kind() === 'cast' ? 'receiver' : 'page';
    return (this.sources.find((s) => s.rank === rank) ?? this.sources[0])?.source;
  }

  /** Native ticks are not throttled in the background, unlike the interval: they keep the beat going in PiP and
   *  with the screen off. */
  beatIfDue(): void {
    if (Date.now() - this.lastSaveAt >= HEARTBEAT_MS) void this.beat();
  }

  /** The last beat of an item being left, never coalesced. Sent as paused: the server saves a change of state at
   *  once, but a playing position only every 30 s. */
  bank(): Promise<void> {
    this.lastForcedSaveAt = 0;
    return this.beat(true, true);
  }

  private pending: Promise<void> | null = null;

  /** `force` bypasses only the 2 s throttle: after a remote command, its ack arrives in ~1 s, not 10 s. */
  beat(force = false, last = false): Promise<void> {
    // A beat still awaiting its token or PUT is not stacked on: a stalled network would queue one per tick.
    if (!force && this.pending) return this.pending;
    const run = this.send(force, last).finally(() => {
      if (this.pending === run) this.pending = null;
    });
    this.pending = run;
    return run;
  }

  private async send(force: boolean, last: boolean): Promise<void> {
    const source = this.winner();
    if (!source) return;
    if (force) {
      const now = Date.now();
      if (now - this.lastForcedSaveAt < FORCED_SAVE_COALESCE_MS) {
        // Coalesce, never drop: a start fires first frame, transport flip and track auto-selection within
        // milliseconds, and dropping the later ones reported the state from before playback began.
        if (this.trailing) clearTimeout(this.trailing);
        this.trailing = setTimeout(() => {
          this.trailing = null;
          void this.beat(true);
        }, FORCED_SAVE_COALESCE_MS);
        return;
      }
      this.lastForcedSaveAt = now;
    }
    const out = source.output();
    // Another device's output beats for itself.
    if (!out.reportsHere() || !source.reportable()) return;

    const { mediaId, fileId, episodeId } = source.item();
    const read = { position: out.position(), duration: out.duration() };
    const readAt = this.offlineSync.now();
    if (this.watched && (this.watched.fileId !== fileId || this.watched.episodeId !== episodeId)) this.watched = undefined;
    const end = this.watched?.end;
    const { position, duration } = end ? { position: end, duration: end } : (source.reading?.(read) ?? read);
    // Beat even at position 0 (the backend refreshes the live session off this PUT); bail only on a non-finite reading.
    if (!Number.isFinite(position)) return;

    const now = Date.now();
    if (!force && now - this.lastSaveAt < MIN_BEAT_GAP_MS) return;
    this.lastSaveAt = now;
    const offline = !!source.offline?.();
    // Held across the awaits: a beat is written for the source it was read from.
    const access = source.access ?? this.access;
    // Cache hit until 30 min remain; later URLs (sprites, subtitles, reloads) then carry a fresh token.
    if (!offline) void access.ensureStreamToken(fileId);

    const sessionId = out.sessionId();
    const payload: HeartbeatBody = {
      positionSeconds: position,
      durationSeconds: duration || 0,
      mediaFileId: fileId,
      episodeId,
      ...source.extras(sessionId),
    };
    if (sessionId) {
      payload.sessionId = sessionId;
      payload.state = last ? 'paused' : out.buffering() ? 'buffering' : out.uiPaused() ? 'paused' : 'playing';
      payload.volume = out.volume();
      payload.muted = out.muted();
      const lastCmdId = this.remote.lastAppliedCmdId();
      if (lastCmdId) payload.lastCmdId = lastCmdId;
      const lastCmdRefused = this.remote.lastCmdRefused();
      if (lastCmdId && lastCmdRefused) payload.lastCmdRefused = lastCmdRefused;
      payload.quality = out.activeQualityId() ?? null;
      // A controller cannot rebuild the rungs: they follow the output's own decision.
      payload.qualities = out.availableQualities().map((q) => ({ id: q.id, label: q.label, lowBandwidth: q.lowBandwidth }));
      payload.audioTrackIndex = out.audioStreamIndex();
      payload.supportsVolume = out.canSetVolume();
      payload.subtitleId = out.activeSubtitleId();
      payload.autoplayBlocked = out.autoplayBlocked();
      payload.hasNext = out.canPlayNext();
    }

    const owner = access.allows().history ? this.offlineSync.owner() : null;
    const beat = access.backgroundBeat(mediaId, fileId, { ...payload, qoe: undefined });
    const mirrored = beat && source.background?.(beat);
    if (mirrored instanceof Promise) await mirrored;

    // The offline queue persists position only; heartbeat fields are pointless once the backend session expired.
    const offlinePayload = { mediaId, mediaFileId: fileId, episodeId, positionSeconds: position, durationSeconds: duration || 0, updatedAt: readAt };
    // Null: this source keeps no history on the device.
    if (owner !== null) {
      if (this.network.isOnline() && this.offlineSync.owesWatched(mediaId, episodeId)) await this.offlineSync.flush();
      // Another account by now: kept for this one, not sent as the next.
      if (this.offlineSync.owner() !== owner) return void this.offlineSync.queue(offlinePayload, owner);
      if (!this.network.isOnline() || this.offlineSync.owesWatched(mediaId, episodeId)) {
        this.offlineSync.queue(offlinePayload, owner);
        source.onBeatFailed?.();
        return;
      }
    }
    try {
      const response = await access.writePosition(mediaId, payload);
      if (sessionId) void this.qoe.flush(sessionId);
      // The backend lost our session (restart, long idle): the owner reloads with a fresh one before the buffer drains.
      if (lostCurrentSession(response, sessionId, source.output().sessionId())) void source.onLostSession(position);
      if (response?.superseded && sessionId) void this.sessionSync.handleSuperseded(sessionId);
      // Auto-delete-after-watched: the moment the server marks this item completed, drop its auto-managed download.
      if (access.allows().downloads && response?.state?.completed) void this.injector.get(AutoDownloadService).onItemCompleted(fileId);
      // Keep the device's own resume point current on the happy path: /state is uncacheable, so an offline replay has only this.
      this.offlineSync.record(offlinePayload, owner);
    } catch (e) {
      if (refused(e)) return;
      this.offlineSync.queue(offlinePayload, owner);
      // The session's fate is unknown: re-run the resume path once online rather than wait for a 410 on the next segment.
      source.onBeatFailed?.();
    }
  }
}
