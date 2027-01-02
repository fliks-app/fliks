import { HttpErrorResponse } from '@angular/common/http';
import { Injectable, signal, computed, inject, effect, untracked, OnDestroy } from '@angular/core';
import { Observable, Subject, filter, firstValueFrom, merge } from 'rxjs';
import { TranslateService } from '@ngx-translate/core';
import { translatePlural } from '../pipes/translate-plural.pipe';
import { ToastService } from './toast.service';
import { ServerConfigService } from './server-config.service';
import { AuthService } from './auth.service';
import type { DownloadWant } from './api/acquisition.model';
import { DownloadProgressService } from './download-progress.service';
import { NetworkService } from './network.service';
import { isUnreachable } from '../interceptors/error.interceptor';
import type { PushNotification } from './push.service';
import type { StemMode } from './audio-player/stem-mix';
import { MediaType } from '../enums/media-type.enum';
import { DownloadProgressState } from '../enums/download-progress-state.enum';
import { invalidatePrefix, invalidateResource } from '../interceptors/cache.interceptor';
import { getOrCreateDeviceId } from '../utils/device-info';
import { parseDeviceLabel } from '../utils/format-device-label';
import { DeviceService } from './device.service';
import { AppResumeService } from './app-resume.service';
import { SystemInfoService } from './system-info.service';
import { currentTargetId } from './remote-target-id';
import { holdTabNonce } from './tab-nonce';
import { whenIdle } from '../utils/when-idle';
import type {
  PartyAnchor, PartyItem, PartyMember, PartyMessage, PartyPlayState, PartyProposal, PartySignalKind, PartySwitches, PartyUser,
} from './api/party-api.service';


export interface SseEvent {
  type: string;
  [key: string]: unknown;
}

/** The frame types components subscribe to with `on()`: only those delivered on `events`, never the ones owned by a dedicated Subject. */
export const SSE_STREAM_TYPES = [
  'acquisition.sources', 'activity.changed', 'command.completed', 'command.started', 'device.signed_in', 'import.complete',
  'livetv.recordings.changed', 'livetv.session.ended',
  'media.move.completed', 'metadata.failed', 'metadata.refreshed', 'player.command', 'playlist.changed', 'queue.updated',
  'remote.ack', 'remote.screen', 'remote.targets_changed', 'request.changed', 'rescan.completed', 'seerr.import.completed', 'seerr.import.failed',
  'social.content_recommended', 'social.follow_request', 'social.share_received', 'stalled.removed', 'stream.reload', 'subtitle.downloaded',
  'subtitle.failed', 'subtitle.list_changed', 'subtitle.synced', 'task.changed', 'watch-history.import.completed',
  'watch-history.import.failed',
] as const;
export type SseStreamType = (typeof SSE_STREAM_TYPES)[number];

/** One rung of a target's quality ladder. `lowBandwidth` marks an eco rung, of
 *  which there is one per height, so a list without it shows the label twice. */
export interface RemoteQualityRung {
  id: string;
  label: string;
  lowBandwidth?: boolean;
}

/** Absolute, state-setting playback command aimed at this device. */
export interface RemoteCommand {
  type: 'remote.command';
  cmdId: string;
  expiresAt: number;
  byTargetId: string | null;
  action:
    | 'load' | 'play' | 'pause' | 'playpause' | 'stop'
    | 'seek' | 'volume' | 'mute' | 'next' | 'prev' | 'shuffle' | 'repeat' | 'queue' | 'enqueue'
    | 'audio' | 'subtitle' | 'quality' | 'browse' | 'karaoke';
  mediaId?: number;
  mediaType?: MediaType;
  mediaFileId?: number;
  episodeId?: number;
  itemId?: number;
  positionSeconds?: number;
  level?: number;
  muted?: boolean;
  trackId?: string;
  subtitleId?: string | null;
  qualityId?: string;
  paused?: boolean;
  queue?: WireQueue;
  shuffle?: boolean;
  repeat?: 'off' | 'all' | 'one';
  /** Family of the item to load; absent means video (an older sender). */
  kind?: MediaType;
  /** An `enqueue`: the tracks to add and where. */
  itemIds?: number[];
  where?: 'next' | 'last';
  /** A `karaoke`: the stem mix and key, `level` being the guide vocal level; at least one field. */
  stemMode?: StemMode;
  stage?: boolean;
  pitch?: number;
}

/** An audio playback's queue on the wire: item ids in play order and the current index. */
export interface WireQueue {
  itemIds: number[];
  index: number;
}

/** The queue a playing device reports in its heartbeat, with its order and repeat modes. */
export interface ReportedQueue extends WireQueue {
  shuffle: boolean;
  repeat: 'off' | 'all' | 'one';
  /** Seconds the device's crossfade cuts off the playing track. */
  fadeOut?: number;
}

export interface RemoteState {
  type: 'remote.state';
  targetId: string;
  sessionId: string;
  mediaId: number | null;
  mediaFileId: number;
  episodeId?: number | null;
  itemId?: number;
  mediaTitle: string | null;
  /** The kind of the played media, which says the player family; absent from an older server. */
  mediaType?: MediaType | null;
  episodeLabel: string | null;
  posterUrl: string | null;
  /** Absent from an older server. */
  fanartUrl?: string | null;
  positionSeconds: number;
  durationSeconds: number;
  state: 'playing' | 'paused' | 'buffering';
  volume: number | null;
  muted: boolean | null;
  /** Absent from an older server: 1. */
  playbackRate?: number;
  /** The playing device's stem mix and key; absent from a device that cannot apply stems. */
  stemMode?: StemMode;
  vocalLevel?: number;
  pitch?: number;
  stemsAvailable?: boolean;
  karaokeStage?: boolean;
  karaokeHold?: boolean;
  /** False while the device's output cannot change the key (Cast, native). */
  canShiftKey?: boolean;
  /** Only on a beat that carries one: the first beat of a session and each change. */
  queue?: ReportedQueue;
  supportsVolume: boolean;
  subtitleId: string | null;
  quality: string | null;
  qualities: RemoteQualityRung[] | null;
  /** The target has something queued after the current item. */
  hasNext: boolean;
  /** The target's browser refused to start without a gesture on that device. */
  autoplayBlocked: boolean;
  audioTrackIndex: number | null;
  subtitleTrackIndex: number | null;
  lastCmdId: string | null;
  /** Why `lastCmdId` was answered without taking effect; absent from an older server. */
  lastCmdRefused?: string | null;
}

/** Identity and ownership only: observers refetch `GET /api/session`. */
export type SessionEvent =
  | { type: 'session.changed'; epoch: number | null; itemId: number | null; state: string | null; ownerTargetId: string | null }
  | { type: 'session.superseded'; sessionId: string; byDeviceName: string | null; epoch: number };

/** One like of the account changed on any device; the ids repeat the granularity of the like. */
export interface LikesChangedEvent {
  type: 'likes.changed';
  mediaId: number;
  seasonId?: number;
  itemId?: number;
  liked: boolean;
}

export interface PartyStateEvent {
  type: 'party.state';
  partyId: number;
  rev: number;
  state: PartyPlayState;
  item: PartyItem;
  anchor: PartyAnchor;
  /** Server epoch ms at which `playing` applies; null = now. */
  whenMs: number | null;
  by: PartyUser | null;
  action: string | null;
}

export type PartyEvent =
  | PartyStateEvent
  | { type: 'party.programme'; partyId: number; rev: number; item: PartyItem | null }
  | { type: 'party.proposals'; partyId: number; proposals: PartyProposal[] }
  | { type: 'party.members'; partyId: number; rev: number; members: PartyMember[] }
  | ({ type: 'party.settings'; partyId: number; rev: number; name: string } & PartySwitches)
  | { type: 'party.message'; partyId: number; message: PartyMessage }
  | { type: 'party.reaction'; partyId: number; userId: number; username: string; emoji: string }
  | { type: 'party.closed'; partyId: number; reason: 'host_ended' | 'expired' | 'kicked'; by?: string | null }
  | { type: 'party.invited'; partyId: number; name: string; scheduledAt: string | null; host: PartyUser; item: PartyItem | null }
  | { type: 'party.starting'; partyId: number; name: string }
  | { type: 'party.updated'; partyId: number }
  | { type: 'party.signal'; partyId: number; from: PartyUser & { deviceId: string }; kind: PartySignalKind; data: Record<string, unknown> };

/** `sessionStorage` key for the per-tab half of this device's target id. */
const TAB_NONCE_KEY = 'fliks.remote.tabNonce';
/** Silence worth reconnecting on: the server pings every 30s, so this is two
 *  missed keepalives plus slack for a throttled timer. */
const LIVENESS_TIMEOUT_MS = 80_000;
const LIVENESS_CHECK_MS = 5_000;
const DIAL_TIMEOUT_MS = 10_000;
const FIRST_RETRY_MS = 1000;
const MAX_RETRY_MS = 30_000;
/** A silent server with the page on screen: its return must show within seconds. */
const SILENT_RETRY_MS = 5_000;

/** Title plus episode identity as separate fields so a season import can lay them out; `seasonNumber` alone means a whole-season task. */
export interface MediaProgressSubject {
  title: string;
  mediaId?: number;
  mediaType?: MediaType;
  seasonNumber?: number;
  episodeNumber?: number;
  episodeTitle?: string;
  episodeId?: number;
  /** Quality of the file a per-file row works on ("HDTV-1080p"). */
  quality?: string;
}

export interface TaskProgress {
  type: 'task.progress';
  command: string;
  current: number;
  total: number;
  message: string;
  /** Absent for a subject with no media behind it (an orphan-scan path): `message`
   *  alone carries it then. */
  subject?: MediaProgressSubject;
}

/** Flat display label for a task.progress row: the series/movie title plus episode
 *  identity when present, falling back to the plain `message` otherwise. */
export function formatProgressSubject(progress: TaskProgress): string {
  const s = progress.subject;
  if (!s) return progress.message;
  if (s.seasonNumber == null) return s.title;
  const season = `S${String(s.seasonNumber).padStart(2, '0')}`;
  const code = s.episodeNumber != null ? `${season}E${String(s.episodeNumber).padStart(2, '0')}` : season;
  return s.episodeTitle ? `${s.title} · ${code} · ${s.episodeTitle}` : `${s.title} · ${code}`;
}

@Injectable({ providedIn: 'root' })
export class SseService implements OnDestroy {
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);
  private readonly serverConfig = inject(ServerConfigService);
  private readonly auth = inject(AuthService);
  private readonly downloadProgress = inject(DownloadProgressService);
  private readonly device = inject(DeviceService);
  private readonly systemInfo = inject(SystemInfoService);
  private readonly network = inject(NetworkService);
  private readonly appResume = inject(AppResumeService);

  readonly activeProgress = signal<Map<string, TaskProgress>>(new Map());
  /** Live machine-translation progress keyed by the PROCESSING subtitle id
   *  (0–100). Read by the subtitle modal to show a per-row percentage. */
  readonly translationProgress = signal<Record<number, number>>({});
  /** Issued by the backend on SSE connect — bound to live sessions so admin
   *  remote-control reaches only this device/tab. */
  readonly connectionId = signal<string | null>(null);
  /** A confirmed, live SSE stream. */
  readonly connected = computed(() => this.connectionId() !== null);
  /** `deviceId#tabNonce`: stable across this tab's SSE reconnects (unlike `connectionId`) and unique per screen (unlike the device id). */
  readonly targetId = signal<string | null>(null);
  /** Commands are transient intent: a last-value signal would let a state
   *  frame overwrite one before its consumer ran, losing it with no trace. */
  readonly commands = new Subject<RemoteCommand>();
  /** Every frame no dedicated Subject takes, in arrival order: two frames in one task both reach a subscriber. */
  readonly events = new Subject<SseEvent>();
  /** Id of a subtitle whose server-side sync just finished. */
  readonly subtitleSynced = new Subject<number>();
  /** A subtitle sync that the server gave up on. */
  readonly subtitleSyncFailed = new Subject<{ subtitleId: number; error: string }>();
  /** Id of a subtitle whose running or queued sync was cancelled. */
  readonly subtitleSyncCancelled = new Subject<number>();
  /** A target leaving its player; transient, so it never shares a state signal with the frames around it. */
  readonly stopped = new Subject<{ targetId: string; sessionId: string | null }>();
  /** `session.changed` / `session.superseded`, on their own Subject like `commands`. */
  readonly sessionEvents = new Subject<SessionEvent>();
  /** A user notification (`notification`), on its own Subject: `PushService` shows or hides each one. */
  readonly notifications = new Subject<PushNotification>();
  /** `likes.changed`, on its own Subject: each change matters to the view showing that like. */
  readonly likeEvents = new Subject<LikesChangedEvent>();
  /** Watch-party events, routed on their own Subject like `commands`: each one matters, not just the latest. */
  readonly partyEvents = new Subject<PartyEvent>();
  /** Optimizer queue events, on their own Subject: progress ticks every heartbeat and would flood `events`. */
  readonly optimizeEvents = new Subject<SseEvent>();
  /** Karaoke model downloads and track jobs: progress ticks every second and would flood `events`. */
  readonly karaokeEvents = new Subject<SseEvent>();
  /** Pairing requests and cancellations, routed on their own Subject: two in one tick must both reach the approver. */
  readonly pairingEvents = new Subject<SseEvent>();
  /** Outcome of a grab-best the user started: each one matters to the request waiting for it. */
  readonly grabBestEvents = new Subject<SseEvent>();
  /** Queue reports of the providers, on their own Subject: they tick with every poll and would flood `events`. */
  readonly queueEvents = new Subject<SseEvent>();
  /** Every `remote.state` frame: an ack or a queue rides on one frame, which a signal would coalesce with the next. */
  readonly remoteStates = new Subject<RemoteState>();
  /** The latest frame, for a reader that only wants where things stand. */
  readonly remoteState = signal<RemoteState | null>(null);
  private eventSource: EventSource | null = null;
  private deviceIdPromise: Promise<string> | null = null;
  private tabNoncePromise: Promise<string> | null = null;
  /** Bumped by `close()`. `connect()` awaits the device id, so a logout during
   *  that await would otherwise open a stream for the previous session. */
  private generation = 0;
  private retryDelay = FIRST_RETRY_MS;
  /** A stream already opened for this session: its next `sse.connected` is a re-dial. */
  private dialled = false;
  /** Cleared by a re-dial of a healthy stream (resume, language): nothing was missed, so its `sse.connected` refreshes nothing. */
  private refreshOnConnect = true;
  private retryHandle: ReturnType<typeof setTimeout> | null = null;
  private lastMessageAt = 0;
  private livenessHandle: ReturnType<typeof setInterval> | null = null;

  constructor() {
    // Re-dial on a session change; re-opened here since the app's auth effect may run first and this close would abort its dial.
    effect(() => {
      this.auth.sessionEpoch();
      untracked(() => {
        this.close();
        this.remoteState.set(null);
        this.dialled = false;
        this.refreshOnConnect = true;
        if (this.auth.isAuthenticated()) void this.connect();
        // Progress is keyed by media, not account; dropping it also stops the sweep timer of an unwatched session.
        this.downloadProgress.reset();
        this.activeProgress.set(new Map());
      });
    });

    // The server renders each event in the `lang` the stream was dialled with.
    effect(() => {
      this.translate.currentLang();
      untracked(() => {
        if (this.eventSource) {
          this.refreshOnConnect = false;
          this.reconnect();
        }
      });
    });

    effect(() => {
      const connected = this.connected();
      const authenticated = this.auth.isAuthenticated();
      untracked(() => {
        const { server } = this.network;
        if (!authenticated) server.set('idle');
        else if (connected) server.set('live');
        // `answered` outlives a re-dial: only a stream that was up, or a fresh session, is unanswered.
        else if (server() === 'live' || server() === 'idle') server.set('silent');
      });
    });

    // A link change is the moment to dial again, without waiting out the backoff.
    effect(() => {
      if (this.network.linkChanges() === 0) return;
      untracked(() => {
        if (this.auth.isAuthenticated()) this.reconnect();
      });
    });
  }

  /** The frames of these types, in arrival order. */
  on(...types: SseStreamType[]): Observable<SseEvent> {
    return this.events.pipe(filter((e) => (types as string[]).includes(e.type)));
  }

  /** Back from background: the stream died while the app was away, which says
   *  nothing about the server, so the fresh dial gets the full grace period. */
  resume() {
    this.network.restartGrace();
    // Only a stream that was open and heard from lately missed nothing; a dead one refreshes on its re-dial.
    const healthy = this.eventSource?.readyState === EventSource.OPEN && Date.now() - this.lastMessageAt < LIVENESS_TIMEOUT_MS;
    this.refreshOnConnect = !healthy;
    this.reconnect();
  }

  /** A slow answer says nothing about the link: only a failed probe re-dials and rereads. */
  private readonly doubtEffect = effect(() => {
    if (this.network.connectivityDoubt() === 0) return;
    untracked(() => {
      if (this.connected() || this.network.server() === 'answered') void this.probe();
    });
  });

  private probing = false;

  /** Liveness reads neither disk nor database; `fetch` skips the interceptors, which raise the doubt. */
  private async probe(): Promise<void> {
    if (this.probing) return;
    this.probing = true;
    const since = Date.now();
    const generation = this.generation;
    const abort = new AbortController();
    const timer = setTimeout(() => abort.abort(), DIAL_TIMEOUT_MS);
    const dead = await fetch(this.serverConfig.resolveUrl('/api/system/liveness'), { cache: 'no-store', signal: abort.signal })
      .then((r) => r.status === 502 || r.status === 504, () => true);
    clearTimeout(timer);
    this.probing = false;
    // A frame or a newer dial since the probe left knows better.
    if (!dead || generation !== this.generation || this.lastMessageAt > since) return;
    this.refreshOnConnect = true;
    this.reconnect();
  }

  /** Force reconnect (e.g. after app resume from background) */
  reconnect() {
    this.close();
    void this.connect();
  }

  /** Detach: the source and its pending retry would otherwise re-open the stream against the previous session. */
  close() {
    if (this.retryHandle) {
      clearTimeout(this.retryHandle);
      this.retryHandle = null;
    }
    if (this.livenessHandle) {
      clearInterval(this.livenessHandle);
      this.livenessHandle = null;
    }
    this.generation++;
    this.eventSource?.close();
    this.eventSource = null;
    this.connectionId.set(null);
    this.retryDelay = FIRST_RETRY_MS;
  }

  private suspended = false;

  suspend(suspended: boolean): void {
    if (suspended === this.suspended) return;
    this.suspended = suspended;
    if (suspended) this.close();
    else void this.connect();
  }

  async connect() {
    // Signed out, the ticket's 401 would retry until the next sign-in.
    if (this.suspended || this.eventSource || !this.auth.isAuthenticated()) return;

    const generation = this.generation;
    const targetId = await this.resolveTargetId();
    // A logout or account switch during the await must not open a stream or register a target for the ended session.
    if (generation !== this.generation || this.eventSource) return;
    this.targetId.set(targetId);
    currentTargetId.set(targetId);

    // One builder: the web path has no query string, native carries `?token=`, so manual appending yields `?token=...?device=...` on TV and mobile.
    const params = new URLSearchParams();
    params.set('device', targetId);
    params.set('ff', this.device.formFactor());
    params.set('lang', this.translate.currentLang() || 'en');
    const tvPlatform = this.device.tvPlatform();
    if (tvPlatform) params.set('tvPlatform', tvPlatform);
    const deviceName = await this.ownName();
    if (generation !== this.generation || this.eventSource) return;
    if (deviceName) params.set('name', deviceName);

    let base = '/api/system/events';
    if (this.serverConfig.isNative) {
      // The token rides in the URL, so an expired one fails the dial with no
      // 401 to trigger the interceptor's refresh: typical after a long background.
      if (this.auth.refreshToken && this.auth.accessTokenExpired()) {
        await this.auth.refreshAccessToken();
        if (generation !== this.generation || this.eventSource) return;
      }
      base = this.serverConfig.resolveUrl(base);
    }
    // EventSource hides a 401, so the ticket's HTTP call is where an expired session gets refreshed, web cookie included.
    let ticket: string | null;
    try {
      ticket = await this.auth.mintEventTicket();
    } catch (err) {
      if (generation !== this.generation || this.eventSource) return;
      // Any status but a dead link's is the server answering: only the stream is missing.
      this.network.server.set(err instanceof HttpErrorResponse && !isUnreachable(err) ? 'answered' : 'silent');
      this.retryLater();
      return;
    }
    if (generation !== this.generation || this.eventSource) return;
    this.network.server.set('answered');
    // Only a server without the ticket route (404) still takes `?token=`; web falls back to its cookie.
    const token = this.serverConfig.isNative ? this.auth.accessToken : null;
    if (ticket) params.set('ticket', ticket);
    else if (token) params.set('token', token);
    const url = `${base}?${params.toString()}`;

    this.eventSource = new EventSource(url);
    this.lastMessageAt = Date.now();
    // A half-open socket keeps readyState OPEN and raises no error, so silence
    // past a few keepalives is the only symptom there is.
    this.eventSource.addEventListener('ping', () => {
      this.lastMessageAt = Date.now();
    });
    // The error path drops the source without clearing this, so a reconnect
    // would otherwise stack one watchdog per attempt.
    if (this.livenessHandle) clearInterval(this.livenessHandle);
    this.livenessHandle = setInterval(() => {
      // A closed source is the error path's to retry, and a throttled tab has no
      // silence to measure. A dial into a dead link never errors, so it times out too.
      const state = this.eventSource?.readyState;
      if (state !== EventSource.OPEN && state !== EventSource.CONNECTING) return;
      if (document.visibilityState !== 'visible') return;
      const limit = state === EventSource.OPEN ? LIVENESS_TIMEOUT_MS : DIAL_TIMEOUT_MS;
      if (Date.now() - this.lastMessageAt < limit) return;
      // A stalled or unanswered stream missed events, whatever the last resume found.
      this.refreshOnConnect = true;
      this.reconnect();
    }, LIVENESS_CHECK_MS);
    this.eventSource.onmessage = (event) => {
      this.lastMessageAt = Date.now();
      this.ingest(event.data);
    };
    this.eventSource.onopen = () => { this.retryDelay = FIRST_RETRY_MS; };
    this.eventSource.onerror = () => {
      this.eventSource?.close();
      this.eventSource = null;
      this.connectionId.set(null);
      this.retryLater();
    };
  }

  /** Backoff from 1s: the quick first dial tells a dropped stream from a dead server within the grace. */
  private retryLater() {
    // Whatever was missed until it answers is reread on connect, first dial included.
    this.dialled = true;
    this.refreshOnConnect = true;
    const awaited = document.visibilityState === 'visible' && this.network.server() !== 'answered';
    const delay = Math.min(this.retryDelay, awaited ? SILENT_RETRY_MS : MAX_RETRY_MS);
    // Jitter: a restarted server drops every client at the same instant.
    this.retryHandle = setTimeout(() => void this.connect(), delay * (1 - Math.random() / 5));
    this.retryDelay = Math.min(this.retryDelay * 2, MAX_RETRY_MS);
  }

  /** Routes one frame to its Subject or signal; a frame that does not parse is dropped. */
  ingest(raw: string): void {
    try {
      const data = JSON.parse(raw) as SseEvent;
      if (data.type === 'sse.connected') {
        const id = data['connectionId'];
        if (typeof id === 'string' && id) {
          this.connectionId.set(id);
        }
        // Changes missed while disconnected are not replayed: reread the current state, once the page has painted.
        if (this.refreshOnConnect) {
          whenIdle(() => {
            this.downloadProgress.reset();
            void this.downloadProgress.hydrate();
          });
          this.activeProgress.set(new Map());
          // The open page rereads too.
          void invalidateResource('/api/media');
          void invalidateResource('/api/likes');
          if (this.dialled) this.appResume.refresh();
        }
        this.dialled = true;
        this.refreshOnConnect = true;
        this.optimizeEvents.next(data);
        this.karaokeEvents.next(data);
        return;
      }
      if (data.type === 'remote.command') {
        this.commands.next(data as unknown as RemoteCommand);
        return;
      }
      if (data.type === 'remote.stopped') {
        const targetId = String(data['targetId'] ?? '');
        const sessionId = typeof data['sessionId'] === 'string' ? data['sessionId'] : null;
        // A stopped playback's frame must not be replayed when its device is picked again.
        const last = this.remoteState();
        if (last?.targetId === targetId && (!sessionId || last.sessionId === sessionId)) this.remoteState.set(null);
        this.stopped.next({ targetId, sessionId });
        return;
      }
      if (data.type === 'session.changed' || data.type === 'session.superseded') {
        this.sessionEvents.next(data as unknown as SessionEvent);
        return;
      }
      if (data.type === 'likes.changed') {
        void invalidateResource('/api/likes');
        this.likeEvents.next(data as unknown as LikesChangedEvent);
        return;
      }
      if (data.type.startsWith('party.')) {
        this.partyEvents.next(data as unknown as PartyEvent);
        return;
      }
      if (data.type.startsWith('optimize.')) {
        this.optimizeEvents.next(data);
        return;
      }
      if (data.type.startsWith('karaoke.')) {
        this.karaokeEvents.next(data);
        return;
      }
      if (data.type === 'acquisition.grab-best') {
        this.grabBestEvents.next(data);
        return;
      }
      if (data.type === 'acquisition.queue') {
        this.queueEvents.next(data);
        return;
      }
      if (data.type === 'pairing.requested' || data.type === 'pairing.cancelled') {
        this.pairingEvents.next(data);
        return;
      }
      if (data.type === 'remote.state') {
        const state = data as unknown as RemoteState;
        this.remoteState.set(state);
        this.remoteStates.next(state);
        return;
      }
      this.handleEvent(data);
      // High-frequency progress is state, read from its signals and stores.
      if (
        data.type !== 'task.progress' &&
        data.type !== 'download.progress' &&
        data.type !== 'subtitle.translation_progress'
      ) {
        this.events.next(data);
      }
    } catch { /* ignore parse errors */ }
  }

  /** A name its owner chose beats the label derived from the User-Agent, as it does in the picker; both travel verbatim. */
  private async ownName(): Promise<string> {
    await this.systemInfo.ready();
    const chosen = this.systemInfo.deviceName();
    if (chosen) return chosen;
    const label = parseDeviceLabel(navigator.userAgent, this.systemInfo.systemName());
    return label ? firstValueFrom(this.translate.get(label.key, label.params)) : '';
  }

  /** Cached: the device id is a persisted async read. A standalone shell has one webview, so it gets a bare id that survives relaunch,
   * letting the server evict the dead connection (a killed webview sends no FIN); only browsers need the per-tab suffix. */
  private async resolveTargetId(): Promise<string> {
    this.deviceIdPromise ??= getOrCreateDeviceId();
    const deviceId = await this.deviceIdPromise;
    if (this.serverConfig.isNative) return deviceId;
    this.tabNoncePromise ??= this.mintTabNonce();
    return `${deviceId}#${await this.tabNoncePromise}`;
  }

  /** The stored nonce unless another live tab holds it (a duplicated tab copies `sessionStorage`), else a fresh one. */
  private async mintTabNonce(): Promise<string> {
    let nonce: string | null = null;
    try {
      nonce = sessionStorage.getItem(TAB_NONCE_KEY);
    } catch {
      // Blocked storage: a per-load nonce still separates two tabs, it just doesn't survive a reload.
    }
    if (nonce && (await holdTabNonce(nonce))) return nonce;
    nonce = crypto.randomUUID().slice(0, 8);
    await holdTabNonce(nonce);
    try {
      sessionStorage.setItem(TAB_NONCE_KEY, nonce);
    } catch {
      // see above
    }
    return nonce;
  }

  private handleEvent(event: SseEvent) {
    switch (event.type) {
      case 'task.progress': {
        const tp = event as unknown as TaskProgress;
        this.activeProgress.update((m) => {
          const next = new Map(m);
          if (tp.current >= tp.total) {
            next.delete(tp.command);
          } else {
            next.set(tp.command, tp);
          }
          return next;
        });
        break;
      }
      case 'subtitle.sync_failed':
        void invalidatePrefix('/api/media');
        this.subtitleSyncFailed.next({ subtitleId: Number(event['subtitleId']), error: String(event['error'] ?? '') });
        break;
      case 'subtitle.sync_cancelled':
        this.subtitleSyncCancelled.next(Number(event['subtitleId']));
        break;
      case 'subtitle.synced':
      case 'subtitle.downloaded':
      case 'subtitle.failed':
      case 'subtitle.list_changed':
        // These land asynchronously (import, OCR), so no client mutation invalidated the cached subtitle list; drop the media cache.
        void invalidatePrefix('/api/media');
        if (event.type === 'subtitle.synced') this.subtitleSynced.next(Number(event['subtitleId']));
        // Toasts are handled by the media-detail component (only on the right page).
        break;
      case 'subtitle.translation_progress': {
        const id = Number(event['subtitleId']);
        const progress = Number(event['progress']);
        if (Number.isFinite(id)) {
          this.translationProgress.update((m) => ({ ...m, [id]: progress }));
        }
        break;
      }
      case 'download.progress': {
        // An empty `downloads` retires the media, so a missing array must be ignored: only an explicit empty one may erase what is on screen.
        const downloads = event['downloads'];
        if (!Array.isArray(downloads)) break;
        this.downloadProgress.applyProgress({
          mediaId: Number(event['mediaId']),
          mediaType: event['mediaType'] as MediaType,
          downloads: downloads.map(
            (d: Record<string, unknown>) => ({
              ref: String(d['ref'] ?? ''),
              seasonNumber: d['seasonNumber'] as number | undefined,
              episodeNumber: d['episodeNumber'] as number | undefined,
              progress: Number(d['progress']),
              dlspeed: Number(d['dlspeed'] ?? 0),
              eta: Number(d['eta'] ?? 0),
              state: (d['state'] as DownloadProgressState | undefined) ?? 'active',
              size: (d['size'] as number | null | undefined) ?? null,
              queueId: d['queueId'] as number | null | undefined,
              ...(Array.isArray(d['itemIds']) ? { itemIds: d['itemIds'] as number[] } : {}),
              ...(d['want'] ? { want: d['want'] as DownloadWant } : {}),
            }),
          ),
        });
        break;
      }
      case 'import.complete':
        // A file landed with no client mutation behind it, so the cached media
        // body still says the episode has none.
        void invalidateResource('/api/media');
        // An import finishes unattended: no toast, and its progress ends with the next snapshot.
        break;
      case 'import.failed':
        this.toast.error(
          this.translate.instant('sse.import_failed', { title: event['title'] ?? '' }),
        );
        break;
      case 'stalled.removed':
        // Unattended cleanup of a stalled download — no toast.
        break;
      case 'social.followed':
        this.toast.info(
          this.translate.instant('social.toast_new_follower', {
            username: event['username'] ?? '',
          }),
        );
        break;
      case 'notification':
        this.notifications.next(event as unknown as PushNotification);
        break;
      case 'rescan.started':
        // Toast shown from media-detail / episode-detail when POST /rescan returns
        break;
      case 'rescan.completed': {
        const base = this.translate.instant('sse.rescan_completed', {
          title: event['title'] ?? '',
          added: event['added'] ?? 0,
          removed: event['removed'] ?? 0,
          updated: event['updated'] ?? 0,
        });
        const sm = Number(event['subtitleRemovedMissing'] ?? 0);
        const sd = Number(event['subtitleRemovedDuplicates'] ?? 0);
        let msg = base;
        const cleaned = [
          sm && translatePlural(this.translate, 'sse.rescan_subtitles_missing', sm),
          sd && translatePlural(this.translate, 'sse.rescan_subtitles_duplicates', sd),
        ].filter(Boolean);
        if (cleaned.length) msg += ', ' + cleaned.join(', ');
        this.toast.success(msg);
        break;
      }
      case 'orphan_import.completed': {
        const failed = Number(event['failed'] ?? 0);
        if (failed > 0) {
          this.toast.warning(translatePlural(this.translate, 'sse.orphan_import_failed', failed));
        }
        break;
      }
      case 'rescan.failed':
        this.toast.error(
          this.translate.instant('sse.rescan_failed', { title: event['title'] ?? '' }),
        );
        break;
      case 'media.move.completed': {
        const title = event['title'] ?? '';
        const leftover = Number(event['leftover'] ?? 0);
        if (leftover > 0) {
          this.toast.warning(
            translatePlural(this.translate, 'sse.media_move_leftover', leftover, { title }),
          );
        } else {
          this.toast.success(this.translate.instant('sse.media_move_completed', { title }));
        }
        break;
      }
      case 'media.move.failed':
        this.toast.error(
          this.translate.instant('sse.media_move_failed', {
            title: event['title'] ?? '',
            error: event['error'] ?? '',
          }),
        );
        break;
      case 'media.files.delete_failed':
        this.toast.error(
          this.translate.instant('sse.media_files_delete_failed', {
            title: event['title'] ?? '',
          }),
        );
        break;
    }
  }

  /** Keeps only the given ids in the translation-progress map so finished/failed runs leave no orphans after a terminal event. */
  retainTranslationProgress(activeIds: number[]) {
    this.translationProgress.update((m) => {
      const next: Record<number, number> = {};
      for (const id of activeIds) if (id in m) next[id] = m[id];
      return next;
    });
  }

  ngOnDestroy() {
    this.close();
  }
}

/** Request activity: `request.changed`, plus the `requests` notification an older server sends instead (problem pushes ride it too). */
export function requestActivity(sse: Pick<SseService, 'on' | 'notifications'>): Observable<unknown> {
  return merge(sse.on('request.changed'), sse.notifications.pipe(filter((n) => n.cat === 'requests')));
}
