import { Injectable, computed, effect, inject, signal, untracked } from '@angular/core';
import { TranslateService } from '@ngx-translate/core';
import { Subject } from 'rxjs';
import { KaraokeApiService } from '../api/karaoke-api.service';
import type { KaraokeItemState, KaraokeJobChanged, KaraokeStatus } from '../api/karaoke.models';
import type { AudioOutput } from '../audio-player/audio-output';
import { AudioPlayerService, WIRE_QUEUE_MAX } from '../audio-player/audio-player.service';
import { RemoteAudioOutput } from '../audio-player/remote-audio-output';
import { AuthService } from '../auth.service';
import { PlaybackAccess } from '../playback/playback-access';
import { SseService } from '../sse.service';
import { readFlag, writeFlag } from '../../utils/local-flag';
import { failureText } from './karaoke-failure';
import { singKind, stemsReady, weightedProgress } from './karaoke-prep';
import { readMix } from './karaoke-mix';
import { KaraokeRelayService } from './karaoke-relay.service';

const LANE_KEY = 'fliks.karaoke.lane';
/** Above the 200 ms steps webOS reports currentTime in, so only a real jump re-anchors the clock. */
const REANCHOR_DRIFT_MS = 250;
/** Share of the gap to the reported position closed per update: drift is absorbed without a visible step. */
const SLEW = 0.1;
const READY_FLASH_MS = 6000;
const UPCOMING = 5;

/** Karaoke of the displayed track: its preparation, the stage and its melody lane. */
@Injectable({ providedIn: 'root' })
export class KaraokeService {
  private readonly api = inject(KaraokeApiService);
  private readonly local = inject(AudioPlayerService);
  private readonly remoteOut = inject(RemoteAudioOutput);
  private readonly auth = inject(AuthService);
  private readonly translate = inject(TranslateService);
  private readonly allows = inject(PlaybackAccess).allows;

  /** The karaoke view of the full player: state of the playback session, so every device showing it agrees. A stem mode lasts as long. */
  readonly stage = computed(() => this.audio.karaokeStage?.() ?? false);
  readonly status = signal<KaraokeStatus | null>(null);
  /** The displayed track's karaoke state; null until known. */
  readonly itemState = signal<KaraokeItemState | null>(null);
  /** A preparation request is in flight. */
  readonly busy = signal(false);
  /** The "ready, sing" bubble, shown for a few seconds once a preparation made the stems. */
  readonly readyFlash = signal(false);
  /** Item ids whose preparation ended: their generated lyrics changed. */
  readonly prepared = new Subject<number>();
  /** The displayed music track, while karaoke is on. */
  readonly itemId = computed(() => (this.allows().library && this.status()?.enabled && this.audio.musicMode() ? this.audio.track()?.itemId : undefined));
  /** Karaoke drives the displayed track: an output that applies stems and the stage, and a server that can prepare it or stems already made. */
  readonly available = computed(
    () => this.itemId() !== undefined && (!this.remoteOut.expanded() || (this.remoteOut.supports('karaoke') && this.remoteOut.stageable())) && (!!this.status()?.ready || stemsReady(this.itemState())),
  );
  /** The Sing button's state; null where karaoke does not apply. */
  /** An open stage always offers its exit, stems or not. */
  readonly singKind = computed(() => (this.stage() || this.available() ? singKind(this.itemState(), this.stage()) : null));
  /** Overall preparation progress 0..100 while running. */
  readonly prepPct = computed(() => weightedProgress(this.itemState()?.stage, this.itemState()?.progress));
  readonly failedReason = computed(() => {
    const e = this.itemState()?.error;
    return e ? failureText(this.translate, e) : '';
  });
  /** The MP3+G graphics of the displayed track: they need karaoke on, not a separation model. */
  readonly cdgFile = computed(() => {
    const s = this.itemState();
    return this.itemId() !== undefined && s?.cdg ? s.fileId : null;
  });
  /** Karaoke is on but this server cannot prepare a track: shown to those who can install a model. */
  readonly needsModel = computed(() => this.itemId() !== undefined && !this.available() && !!this.status() && !this.status()!.ready && this.auth.hasPermission('settings.access'));
  /** Item ids of the next queue entries the server prepares ahead of a stage (karaoke rule 42). */
  readonly upcoming = computed(
    () => {
      if (!this.stage()) return [];
      const q = this.audio.queue();
      const i = this.audio.queueIndex();
      const repeat = this.audio.repeat();
      const seen = new Set([q[i]?.itemId]);
      const ids: number[] = [];
      if (repeat === 'one' || i < 0) return ids;
      // The wire carries a window of a longer queue: the server cannot wrap it.
      const wraps = repeat === 'all' && q.length < WIRE_QUEUE_MAX;
      for (let k = 1; k < q.length && ids.length < UPCOMING; k++) {
        const at = i + k < q.length ? i + k : wraps ? (i + k) % q.length : -1;
        if (at < 0) break;
        const id = q[at].itemId;
        if (!seen.has(id)) ids.push(id);
        seen.add(id);
      }
      return ids;
    },
    { equal: (a, b) => a.join() === b.join() },
  );
  private readonly upcomingStates = signal<ReadonlyMap<number, KaraokeItemState>>(new Map());
  /** Readiness marker per upcoming item id; none where nothing is being prepared. */
  readonly upcomingBadge = computed(() => {
    const out = new Map<number, { kind: 'ready' | 'preparing' | 'queued'; pct: number }>();
    for (const [id, s] of this.upcomingStates()) {
      if (stemsReady(s)) out.set(id, { kind: 'ready', pct: 100 });
      else if (s.state === 'running') out.set(id, { kind: 'preparing', pct: weightedProgress(s.stage, s.progress) });
      else if (s.state === 'queued') out.set(id, { kind: 'queued', pct: 0 });
    }
    return out;
  });
  /** The stage's settings sheet, opened from the player menu. */
  readonly settingsOpen = signal(false);
  /** The pitch lane on the stage. */
  readonly showLane = signal(readFlag(LANE_KEY, true));
  private anchor = { pos: 0, at: 0 };
  private anchoredState: { playing: boolean; rate: number; itemId: number | undefined } | null = null;
  private statusLoad: Promise<void> | null = null;
  private stateRun = 0;
  private jobKey = '';
  private readyTimer: ReturnType<typeof setTimeout> | null = null;
  private readonly upcomingKeys = new Map<number, string>();

  /** What the full player shows: another device's session in remote view, else the local player. */
  private get audio(): AudioOutput {
    return this.remoteOut.expanded() ? this.remoteOut : this.local;
  }

  constructor() {
    effect(() => {
      this.audio.track()?.itemId;
      if (this.allows().library) untracked(() => void this.loadStatus());
    });
    effect(() => {
      const id = this.itemId();
      untracked(() => {
        this.itemState.set(null);
        this.jobKey = '';
        this.clearFlash();
        if (id !== undefined) void this.loadState(id);
      });
    });
    effect(() => {
      if (this.stage()) untracked(() => this.loadCurrent());
    });
    effect(() => {
      const ids = this.upcoming();
      untracked(() => void this.loadUpcoming(ids));
    });
    inject(SseService).karaokeEvents.subscribe((e) => {
      if (e.type === 'karaoke.request_changed') return;
      const id = this.itemId();
      const j = e as unknown as KaraokeJobChanged;
      if (e.type === 'sse.connected') {
        void this.loadStatus();
        if (id !== undefined) void this.loadState(id);
        void this.loadUpcoming(this.upcoming());
      } else if (e.type === 'karaoke.job_changed') {
        if (j.itemId === id) this.onJob(j);
        this.onUpcomingJob(j);
      }
      this.refreshLocalStems(e.type === 'sse.connected' ? undefined : j);
    });
    effect(() => {
      const state = { playing: this.audio.playing(), rate: this.audio.rate(), itemId: this.audio.track()?.itemId };
      const pos = this.audio.position() * 1000;
      untracked(() => {
        const prev = this.anchoredState;
        const free = prev && prev.playing === state.playing && prev.rate === state.rate && prev.itemId === state.itemId;
        const now = this.mediaMs();
        if (free && state.playing && Math.abs(pos - now) <= REANCHOR_DRIFT_MS) {
          this.anchor = { pos: now + (pos - now) * SLEW, at: performance.now() };
          return;
        }
        this.anchoredState = state;
        this.anchor = { pos, at: performance.now() };
      });
    });
  }

  private loadStatus(): Promise<void> {
    return (this.statusLoad ??= this.api
      .status()
      .then((s) => this.status.set(s), () => undefined)
      .finally(() => (this.statusLoad = null)));
  }

  /** On the stage the request is a preparation: it marks the stems as sung (eviction) and runs a step left to run. */
  private async loadState(id: number): Promise<void> {
    const run = ++this.stateRun;
    try {
      const s = this.stage() ? await this.api.prepare(id, {}, true).catch(() => this.api.itemState(id)) : await this.api.itemState(id);
      if (run === this.stateRun && this.itemId() === id) this.itemState.set(s);
    } catch {
      // No state: the controls stay hidden.
    }
  }

  private loadCurrent(): void {
    const id = this.itemId();
    if (id !== undefined) void this.loadState(id);
  }

  private async loadUpcoming(ids: readonly number[]): Promise<void> {
    for (const id of [...this.upcomingKeys.keys()]) if (!ids.includes(id)) this.upcomingKeys.delete(id);
    this.upcomingStates.update((m) => new Map([...m].filter(([id]) => ids.includes(id))));
    await Promise.all(ids.map((id) => this.refreshUpcoming(id)));
  }

  private async refreshUpcoming(id: number): Promise<void> {
    try {
      const s = await this.api.itemState(id);
      if (this.upcoming().includes(id)) this.upcomingStates.update((m) => new Map(m).set(id, s));
    } catch {
      // No state: no marker.
    }
  }

  private onUpcomingJob(j: KaraokeJobChanged): void {
    if (!this.upcoming().includes(j.itemId)) return;
    const key = `${j.state}:${j.stage ?? ''}`;
    const changed = this.upcomingKeys.get(j.itemId) !== key;
    this.upcomingKeys.set(j.itemId, key);
    this.upcomingStates.update((m) => {
      const s = m.get(j.itemId);
      return s ? new Map(m).set(j.itemId, { ...s, state: j.state, stage: j.stage, progress: j.progress }) : m;
    });
    if (changed) void this.refreshUpcoming(j.itemId);
  }

  private onJob(j: KaraokeJobChanged): void {
    const key = `${j.state}:${j.stage ?? ''}`;
    if (key === this.jobKey) return void this.itemState.update((s) => s && { ...s, progress: j.progress });
    this.jobKey = key;
    const had = stemsReady(this.itemState());
    this.itemState.update((s) => s && { ...s, state: j.state, stage: j.stage, progress: j.progress });
    const id = j.itemId;
    const run = ++this.stateRun;
    void this.api.itemState(id).then(
      (s) => {
        if (run !== this.stateRun || this.itemId() !== id) return;
        this.itemState.set(s);
        if (!had && stemsReady(s)) this.flash();
        if (j.state === 'ready' || j.state === 'failed') this.prepared.next(id);
      },
      () => undefined,
    );
  }

  /** Re-reads the local track's state at each job step but the separation's progress, or after an event gap: stems and the hold follow. */
  private refreshLocalStems(j?: KaraokeJobChanged): void {
    const id = this.local.musicMode() && !this.local.stemsAvailable() ? this.local.track()?.itemId : undefined;
    if (id === undefined) return;
    if (!j || (j.itemId === id && (j.state !== 'running' || j.stage !== 'separate'))) void this.local.refreshStems();
  }

  /** The Sing button: prepare or retry, else enter or leave the stage. */
  sing(): void {
    switch (this.singKind()) {
      case 'prepare':
      case 'retry':
        void this.prepare({});
        break;
      case 'enter':
        this.enter();
        break;
      case 'exit':
        this.leave();
    }
  }

  /** Opens the stage on the displayed session and applies this browser's mix preset to it. */
  enter(): void {
    this.clearFlash();
    const out = this.audio;
    const mix = readMix();
    out.setKaraokeStage?.(true);
    out.setStemMode?.(mix?.mode ?? 'instrumental');
    if (mix?.mode === 'guide') out.setVocalLevel?.(mix.guide);
  }

  /** The player ends the stage's mix with it. */
  private leave(): void {
    this.audio.setKaraokeStage?.(false);
  }

  /** Prepares the displayed track; `force` redoes steps of a prepared one. */
  async prepare(body: { align?: boolean; melody?: boolean; force?: boolean }): Promise<void> {
    const id = this.itemId();
    if (id === undefined) return;
    this.busy.set(true);
    try {
      const s = await this.api.prepare(id, body);
      if (this.itemId() !== id) return;
      const had = stemsReady(this.itemState());
      this.itemState.set(s);
      if (!had && stemsReady(s)) this.flash();
    } catch {
      // The interceptor toasts the reason.
    } finally {
      this.busy.set(false);
    }
  }

  /** Cancels the displayed track's preparation and drops its stems and generated lyrics (`media.edit`). */
  async remove(): Promise<void> {
    const id = this.itemId();
    if (id === undefined) return;
    this.busy.set(true);
    try {
      await this.api.remove(id);
      this.leave();
      if (this.local.track()?.itemId === id) void this.local.refreshStems();
      if (this.itemId() === id) await this.loadState(id);
      this.prepared.next(id);
    } catch {
      // The interceptor toasts the reason.
    } finally {
      this.busy.set(false);
    }
  }

  private flash(): void {
    if (this.stage()) return;
    this.clearFlash();
    this.readyFlash.set(true);
    this.readyTimer = setTimeout(() => this.readyFlash.set(false), READY_FLASH_MS);
  }

  private clearFlash(): void {
    if (this.readyTimer) clearTimeout(this.readyTimer);
    this.readyTimer = null;
    this.readyFlash.set(false);
  }

  /** Media time in ms, interpolated between the player's position updates. */
  mediaMs(): number {
    return this.anchor.pos + (this.audio.playing() ? (performance.now() - this.anchor.at) * this.audio.rate() : 0);
  }

  toggleLane(): void {
    this.showLane.set(!this.showLane());
    writeFlag(LANE_KEY, this.showLane());
  }
}
