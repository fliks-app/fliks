import { DestroyRef, Injectable, Injector, computed, effect, inject, signal, untracked } from '@angular/core';
import { PlaybackAccess } from '../playback/playback-access';
import { audiobookFinished, resumeAt } from '../../utils/player.utils';
import { AuthService } from '../auth.service';
import { ServerConfigService } from '../server-config.service';
import { BrowserDeviceProfileService, type DeviceProfile } from '../browser-device-profile.service';
import { MediaService } from '../api/media.service';
import { StreamingApiService, lostCurrentSession, type PlaybackInfoResponse } from '../api/streaming-api.service';
import { PlaybackList } from '../playback-queue.service';
import { DownloadCacheService } from '../download-cache.service';
import { NetworkService } from '../network.service';
import { OfflineBookStoreService } from '../offline-book-store.service';
import { OfflinePlaybackSyncService } from '../offline-playback-sync.service';
import { asBookMedia } from '../api/book-media';
import { asPodcastMedia, episodeRequest } from '../../../features/media-detail/podcast/podcast-media';
import { mediaKeyAction } from '../../../features/player/player-keymap';
import {
  NATIVE_AUDIO,
  type NativeAudioCommand,
  type NativeAudioPosition,
  type NativeAudioQueue,
  type NativeAudioState,
  type NativeAudioTrack,
  type NativeAudioTrackRequest,
} from '../../plugins/audio-player.plugin';
import { SessionSyncService, type AccountSession } from '../session-sync.service';
import { RemoteService } from '../remote.service';
import { MusicApiService, alignTrackRows } from '../api/music-api.service';
import type { RemoteCommand, WireQueue } from '../sse.service';
import { KaraokeApiService } from '../api/karaoke-api.service';
import type { KaraokeItemState } from '../api/karaoke.models';
import { TvService } from '../tv.service';
import { stemsReady } from '../karaoke/karaoke-prep';
import { StemMix, mixGains, type StemMode, GUIDE_VOCAL_LEVEL } from './stem-mix';
import { FullPlayerState } from '../playback/full-player-state';
import { PlaybackSession, type PartyQuery, type PlaybackCommand } from '../playback/playback-session';
import { PlayerStateService } from '../player-state.service';
import type { LocalPlayer, MusicHandoff, MusicSnapshot } from '../playback/playback-output';
import { MusicCastOutput, type MusicAdoption } from './music-cast-output';
import { MusicQueue, type MusicTrackRequest, type Repeat } from './music-queue';
import { CROSSFADE_MAX_S, PRELOAD_MARGIN_S, fadeDue, fadeFactors, fadeLength, fadePassed } from './crossfade';
import { PREAMP_STEPS, REPLAY_GAINS, replayGainFactor, type ReplayGainMode } from './replay-gain';
import { ImageUrls } from '../../pipes/resolve-url.pipe';
import {
  chapterAt,
  chaptersFromParts,
  locate,
  nextChapterStart,
  previousChapterStart,
  type TimelineChapter,
} from './audio-timeline';

/** What the queue plays: one item of an audio edition, shown as a book. */
export interface AudioRequest {
  mediaId: number;
  itemId: number;
  title: string;
  artist?: string;
  coverUrl?: string | null;
  album?: string;
}

export interface AudioBookmark {
  position: number;
  createdAt: number;
}

/** Sleep timer: a wall-clock deadline, or the end of the chapter playing when it was set. */
export type SleepTimer = { kind: 'duration'; endsAt: number; minutes: number } | { kind: 'chapter'; end: number };

export const SPEEDS = [0.5, 0.75, 1, 1.25, 1.5, 1.75, 2, 2.5, 3];
export const SKIP_STEPS = [10, 15, 30, 45, 60];

interface PlayPart {
  url: string;
  offset: number;
  duration: number;
}

interface Prefs {
  rate: number;
  skipBack: number;
  skipForward: number;
  replayGain: ReplayGainMode;
  preamp: number;
  crossfade: number;
}

type BeatBody = Parameters<StreamingApiService['updatePlaybackState']>[1];

const BEAT_MS = 15_000;
const STARTING_MAX_MS = 5000;
const PRELOAD_S = CROSSFADE_MAX_S + PRELOAD_MARGIN_S;
const RESTART_S = 3;
const FADE_TICK_MS = 50;
/** A native position this far from where the beats' clock expects is a seek made on the device itself. */
const SEEK_JUMP_S = 3;
const NATIVE_POSITION_GAP_MS = 2000;
/** Ids a wire queue carries at most (the server and `/api/tracks?ids` cap). */
export const WIRE_QUEUE_MAX = 500;
const POSITION_STATE_MS = 1000;
const PREFS_KEY = 'fliks.audio.prefs';
const BOOKMARKS_KEY = 'fliks.audio.bookmarks';

/** The one audio player of the app: an `<audio>` pair driven as a single timeline across the parts of an item, outliving every route. */
@Injectable({ providedIn: 'root' })
export class AudioPlayerService implements LocalPlayer<MusicHandoff> {
  private readonly streaming = inject(StreamingApiService);
  private readonly deviceProfile = inject(BrowserDeviceProfileService);
  private readonly mediaService = inject(MediaService);
  /** The volumes of a book series: the audio player's own list, out of reach of the video rules. */
  readonly bookQueue = new PlaybackList();
  private readonly serverConfig = inject(ServerConfigService);
  private readonly images = inject(ImageUrls);
  private readonly downloads = inject(DownloadCacheService);
  private readonly store = inject(OfflineBookStoreService);
  private readonly network = inject(NetworkService);
  private readonly sync = inject(OfflinePlaybackSyncService);
  private readonly injector = inject(Injector);
  private readonly nativeEngine = inject(NATIVE_AUDIO);
  /** The app shell's player, for a source that may use it; else the web audio elements. */
  private get nativeAudio() {
    return this.access.nativeAudio ? this.nativeEngine : null;
  }
  private readonly auth = inject(AuthService);
  private readonly playbackAccess = inject(PlaybackAccess);
  private get access() {
    return this.playbackAccess.current();
  }
  private readonly sessionSync = inject(SessionSyncService);
  private readonly remote = inject(RemoteService);
  private readonly session = inject(PlaybackSession);
  private readonly music = inject(MusicApiService);
  private readonly fullPlayer = inject(FullPlayerState);
  private readonly castOut = inject(MusicCastOutput);
  private readonly tv = inject(TvService);
  /** webOS plays one media element at a time: a second one that loads or plays takes the pipeline from the first. */
  private readonly singlePipeline = this.tv.isWebOs();

  private readonly _track = signal<AudioRequest | null>(null);
  private readonly _playing = signal(false);
  private readonly _loading = signal(false);
  /** Autoplay asked, playback not reported yet: the gap after `_loading` ends where the player is neither loading nor playing. */
  private readonly _starting = signal(false);
  private startingTimer: ReturnType<typeof setTimeout> | undefined;
  private readonly _position = signal(0);
  private readonly _duration = signal(0);
  private readonly _chapters = signal<TimelineChapter[]>([]);
  private readonly _sleep = signal<SleepTimer | null>(null);
  private readonly _sleepLeft = signal(0);
  private readonly _prefs = signal<Prefs>(this.readPrefs());
  private readonly _bookmarks = signal<AudioBookmark[]>([]);
  private readonly _musicMode = signal(false);
  private readonly _queue = signal<readonly MusicTrackRequest[]>([]);
  private readonly _queueIndex = signal(-1);
  private readonly _shuffle = signal(false);
  private readonly _repeat = signal<Repeat>('off');
  private readonly _ended = signal(false);
  private readonly _buffering = signal(false);
  private readonly _stemMode = signal<StemMode>('original');
  private readonly _vocalLevel = signal(0);
  private readonly _pitch = signal(0);
  private readonly _stemsAvailable = signal(false);
  /** The mix of the karaoke stage open over the session, null off stage; a track's reset to `original` never touches it. */
  private readonly _stageMix = signal<{ mode: StemMode; level: number } | null>(null);
  /** The item held at its start until its stems are made (karaoke rule 43). */
  private readonly _karaokeHold = signal<number | null>(null);
  /** The item held last: a track is held once. */
  private holdSkip: number | undefined;
  /** The item we sent a play for to the native player or the receiver, until it reports playing. */
  private autoplayPending: number | null = null;
  /** The item the native player or the receiver last reported as its current one. */
  private outputItem: number | null = null;
  /** What the native player or the receiver last reported; a repeat of it says nothing new. */
  private outputPlaying: boolean | null = null;

  readonly track = this._track.asReadonly();
  readonly playing = this._playing.asReadonly();
  readonly uiPlaying = computed(() => this._playing() || this._starting());
  /** A skip moves the queue first; the loaded track follows once its player reports it. */
  readonly uiTrack = computed(() => {
    const t = this._track();
    const q = this._musicMode() ? this._queue()[this._queueIndex()] : undefined;
    return q && t && q.itemId !== t.itemId ? this.audioOf(q) : t;
  });
  readonly loading = this._loading.asReadonly();
  /** Seconds on the item timeline. */
  readonly position = this._position.asReadonly();
  readonly duration = this._duration.asReadonly();
  readonly chapters = this._chapters.asReadonly();
  readonly sleep = this._sleep.asReadonly();
  /** Seconds left on a duration timer. */
  readonly sleepLeft = this._sleepLeft.asReadonly();
  readonly bookmarks = this._bookmarks.asReadonly();
  readonly expanded = computed(() => this.fullPlayer.open() === 'audio' && !this.fullPlayer.remote());
  /** True while a track queue plays instead of an audiobook. */
  readonly musicMode = this._musicMode.asReadonly();
  readonly queue = this._queue.asReadonly();
  readonly queueIndex = this._queueIndex.asReadonly();
  readonly shuffle = this._shuffle.asReadonly();
  readonly repeat = this._repeat.asReadonly();
  /** A party's track played to its end: the queue does not advance, the server picks what follows. */
  readonly ended = this._ended.asReadonly();
  readonly buffering = this._buffering.asReadonly();
  readonly stemMode = this._stemMode.asReadonly();
  /** Vocal stem gain, 0 to 1, applied whenever the mode is not `original`. */
  readonly vocalLevel = this._vocalLevel.asReadonly();
  /** Key change in semitones of the playing track; the engine transcodes it, so the stems are dropped while it is not 0. */
  readonly pitch = this._pitch.asReadonly();
  /** True when the playing music track has its stems ready and this player can mix them. */
  readonly stemsAvailable = this._stemsAvailable.asReadonly();
  readonly karaokeStage = computed(() => this._stageMix() !== null);
  readonly karaokeHold = computed(() => this._karaokeHold() !== null);
  /** The engine transcodes a key change: a cast receiver and a native player play the file as it is. */
  readonly canShiftKey = computed(() => this._musicMode() && !this.nativeAudio && !this.castOut.active());
  readonly replayGain = computed(() => this._prefs().replayGain);
  readonly preamp = computed(() => this._prefs().preamp);
  readonly crossfade = computed(() => this._prefs().crossfade);
  /** The crossfade the outputs apply: none on stage, where each song starts on its own from 0 (karaoke rule 43). */
  private readonly fadeS = computed(() => (this._stageMix() ? 0 : this.crossfade()));
  /** Seconds the crossfade into the next track cuts off the playing one; 0 when it plays to its end. */
  readonly fadeOut = computed(() => {
    if (this._repeat() === 'one' || this._stemMode() !== 'original' || this.rate() !== 1 || this.routed({ type: 'drives' })) return 0;
    if (this.castOut.active() || (!this.nativeAudio && !this.preloads())) return 0;
    const next = this.neighbour(1);
    const n = next ? fadeLength(this.fadeS(), this._duration(), next.durationSeconds ?? 0) : 0;
    return fadePassed(n, this._duration(), this._position()) ? 0 : n;
  });
  /** A native player fades on its own; the page's elements need DirectPlay and a second pipeline to preload. */
  readonly canCrossfade = computed(() => !!this.nativeAudio || (!this.singlePipeline && this.deviceProfile.engineTraits().supportsDirectPlay !== false));
  /** The page's own elements hand over to a preloaded second one only between DirectPlay tracks at their pitch. */
  private readonly preloads = computed(() => !this.singlePipeline && this._info()?.playMethod === 'DirectPlay' && this._pitch() === 0);
  readonly active = computed(() => this._track() !== null);
  readonly rate = computed(() => this._prefs().rate);
  readonly skipBack = computed(() => this._prefs().skipBack);
  readonly skipForward = computed(() => this._prefs().skipForward);
  readonly chapterIndex = computed(() => chapterAt(this._chapters(), this._position()));

  private els: HTMLAudioElement[] = [];
  private current = 0;
  private parts: PlayPart[] = [];
  private partIndex = 0;
  private preloaded = -1;
  private readonly _info = signal<PlaybackInfoResponse | null>(null);
  private get info(): PlaybackInfoResponse | null {
    return this._info();
  }
  private set info(v: PlaybackInfoResponse | null) {
    this._info.set(v);
  }
  private sessionId: string | undefined;
  private hls: { destroy(): Promise<void> } | null = null;
  private destroying: Promise<unknown> = Promise.resolve();
  /** The element or Shaka gave up on the source: play reopens it. */
  private broken = false;
  private startAbort: AbortController | null = null;
  private beatTimer: ReturnType<typeof setInterval> | undefined;
  /** Sessions of earlier items, stopped once the next one's beat is taken. */
  private retiring: string[] = [];
  private sleepTimer: ReturnType<typeof setInterval> | undefined;
  private lastPositionState = 0;
  private generation = 0;
  /** A cast device plays the queue. */
  readonly isCasting = this.castOut.active;
  private readonly mq = new MusicQueue();
  private pre: { req: MusicTrackRequest; info: PlaybackInfoResponse; url: string; parts: PlayPart[] } | null = null;
  private preTried: MusicTrackRequest | null = null;
  private audioCtx: AudioContext | null = null;
  private readonly gainNodes = new Map<HTMLAudioElement, GainNode>();
  private stems: StemMix | null = null;
  private stemsRun = 0;
  /** Voice-chat ducking factor, never persisted. */
  private duck = 1;
  /** The old track still sounding while the incoming one fades in; `p` is the incoming element's progress through `n`. */
  private fade: { old: HTMLAudioElement; oldReq: MusicTrackRequest | null; n: number; p: number; timer: ReturnType<typeof setInterval> } | null = null;
  /** The level the video player keeps too: one volume for the user, saved across sessions. */
  private readonly level = inject(PlayerStateService).volume;
  readonly volume = this.level.asReadonly();
  private readonly _muted = signal(false);
  readonly muted = this._muted.asReadonly();
  private settleBeat: ReturnType<typeof setTimeout> | undefined;
  /** True while the native player holds the playing track; it resolves the streams of a music queue itself. */
  private nativeOn = false;
  private nativeReady = false;
  private nativeEnded = false;
  private nativeRate = 1;
  private nativeIndex = -1;
  private positionAt = 0;

  /** Key of what a beat publishes besides the position; null while nothing is loaded to report. */
  private readonly published = computed(() => {
    const track = this._track();
    const info = this._info();
    if (!track || !info) return null;
    if (this.queueAhead()) return null;
    const queue = this._musicMode() ? [this._queue().map((t) => t.itemId), this._queueIndex(), this._shuffle(), this._repeat(), this.neighbour(1) !== null, this.fadeOut()] : null;
    // The vocal level is left out: a dragged slider reports once it settles.
    const mix = this._musicMode() ? [this._stemMode(), this._pitch(), this._stemsAvailable(), this.karaokeStage(), this.karaokeHold()] : null;
    return JSON.stringify([track.itemId, info.mediaFileId, this._playing(), this.effectiveRate(), queue, mix]);
  });

  constructor() {
    if (typeof window === 'undefined') return;
    const onPageHide = (e: PageTransitionEvent) => this.beatOnExit(e.persisted);
    const onVisibility = () => this.onTvHidden();
    const onKeyDown = (e: KeyboardEvent) => this.onMediaKey(e);
    window.addEventListener('pagehide', onPageHide);
    if (this.tv.isTizen() || this.tv.isWebOs()) document.addEventListener('visibilitychange', onVisibility);
    window.addEventListener('keydown', onKeyDown);
    inject(DestroyRef).onDestroy(() => {
      window.removeEventListener('pagehide', onPageHide);
      document.removeEventListener('visibilitychange', onVisibility);
      window.removeEventListener('keydown', onKeyDown);
      for (const t of [this.startingTimer, this.settleBeat]) clearTimeout(t);
      for (const t of [this.beatTimer, this.sleepTimer, this.fade?.timer]) clearInterval(t);
    });
    this.castOut.attach({
      current: () => (this._track() ? this.mq.current : null),
      karaoke: () => ({ mode: this._stemMode(), level: this._vocalLevel() }),
      playhead: () => ({ position: this._position(), playing: this._playing() }),
      position: (t) => {
        this._position.set(t);
        this.preloadNear(t);
      },
      playState: (playing) => this.onOutputPlayState(playing),
      buffering: (on) => this._buffering.set(on),
      ended: () => void this.onMusicEnded(),
      advanced: (req, info) => this.onCastAdvanced(req, info),
      reloaded: (info) => {
        if (this.sessionId) void this.streaming.stopSession(this.sessionId).catch(() => undefined);
        this.info = info;
        this.sessionId = info.sessionId;
      },
      stemsFailed: () => this.onStemsFailed(),
      startOnCast: async (s) => void (await this.startMusic(s.track, !s.paused, s.position, true, s.karaoke)),
      queue: () => (this._musicMode() ? { itemIds: this._queue().map((t) => t.itemId), index: this._queueIndex(), shuffle: this._shuffle(), repeat: this._repeat() } : null),
      adopt: (a) => this.adoptCast(a),
      adopted: () => void this.refreshStems(),
      lost: () => {
        this.castOut.release();
        void this.close();
      },
    });
    this.playbackAccess.beforeSwitch(() => (this._track() ? this.close() : undefined));
    // Wired whatever the source: its events only matter while it plays.
    if (this.nativeEngine) {
      void this.attachNative().catch(() => undefined);
      // Controls outside the app go to the party while one drives the audio.
      let sent = false;
      effect(() => {
        const routed = this.routed({ type: 'drives' });
        if (routed !== sent) void this.nativeEngine!.setRouted({ routed: (sent = routed) });
      });
    }
    this.remote.registerLoader('audio', async (cmd) => void (await this.loadFromRemote(cmd)));
    this.remote.validated.subscribe((cmd) => void this.applyRemote(cmd));
    this.sessionSync.registerResumer('audio', (s, positionSeconds) => this.resumeSession(s, positionSeconds));
    this.sessionSync.registerPlayer({
      sessionId: () => this.sessionId,
      active: () => this._track() !== null && (this._playing() || this._loading() || this._starting()),
      yield: () => this.yieldToTakeover(),
      itemId: () => (this.routed({ type: 'drives' }) ? null : (this._track()?.itemId ?? null)),
      report: () => this.beat(),
    });
    // One player at a time: opening the video page closes the music, and music closes the video left on a receiver.
    effect(() => {
      if (this._track() !== null && this.session.offPage()) untracked(() => this.session.stop());
    });
    // Everything observers show but the position: a change beats once, whichever path made it.
    effect(() => {
      if (this.published() !== null) untracked(() => this.beat());
    });
    effect(() => {
      const keep = (this._stageMix()?.mode ?? 'original') !== 'original';
      if (!keep) untracked(() => this.releaseHold(false));
    });
    let signedIn = !!this.auth.user();
    effect(() => {
      const now = !!this.auth.user();
      if (signedIn && !now) untracked(() => this.dropForSession());
      signedIn = now;
    });
  }

  /** Another device took the account session: the player closes with its position saved. */
  private async yieldToTakeover(): Promise<void> {
    if (!this._track()) return;
    this.fullPlayer.handTo('audio', true);
    // A receiver this device cast to is left too, unless another sender already plays there.
    if (this.castOut.active()) this.castOut.yield();
    await this.close();
  }

  /** The account left: its queue goes without a progress beat, which would reach the next account. */
  private dropForSession(): void {
    this.info = null;
    void this.close();
  }

  /** Starts the item, or resumes it when it is the one loaded; false when nothing was loaded (party, overtaken, failed). */
  async play(req: AudioRequest, opts: { startAt?: number; paused?: boolean; keepOnFailure?: boolean } = {}): Promise<boolean> {
    if (this.blockedByParty()) return false;
    if (this._track()?.itemId === req.itemId && this.info) {
      if (this.nativeOn ? !this._playing() : this.el()?.paused) this.toggle();
      return true;
    }
    const generation = ++this.generation;
    this.endStage();
    await this.teardown(true);
    if (generation !== this.generation) return false;
    this.leaveMusic();
    this._track.set(req);
    this._loading.set(true);
    this._position.set(opts.startAt ?? 0);
    this._duration.set(0);
    this._chapters.set([]);
    this._bookmarks.set(this.readBookmarks(req.itemId));
    this.bookQueue.syncTo(req.mediaId);
    try {
      const local = await this.localParts(req.itemId);
      let opened: PlaybackInfoResponse | null = null;
      if (!local || this.network.isOnline()) {
        // Replayed first: the server's playedAt guard orders it against progress from another device.
        if (this.network.isOnline()) await this.sync.flush();
        opened = await this.openInfo(req.itemId)
          .catch((e) => {
            if (!local) throw e;
            return null;
          });
      }
      if (generation !== this.generation) return false;
      // A downloaded item plays from the device, with the server's session and resume point when it answers; a position still queued after the replay is the newest.
      const queued = this.sync.queuedPositionFor(req.mediaId, undefined, req.itemId);
      const kept = local ? this.sync.resumePositionFor(req.mediaId, undefined, req.itemId) : null;
      let resume = 0;
      if (local && kept) {
        const duration = local.book.durationSeconds ?? kept.durationSeconds;
        resume = resumeAt(kept.positionSeconds, duration, kept.completed || audiobookFinished(kept.positionSeconds, duration, local.book.chapters));
      }
      const info = local
        ? ({
            startAtSeconds: resume,
            ...opened,
            mediaFileId: opened?.mediaFileId ?? local.mediaFileId,
            playMethod: 'DirectPlay',
            durationSeconds: local.book.durationSeconds,
            chapters: local.book.chapters,
          } as PlaybackInfoResponse)
        : opened!;
      if (queued) info.startAtSeconds = queued.positionSeconds;
      const startAt = opts.startAt ?? this.access.startAt(req.mediaId, req.itemId);
      if (startAt !== undefined) info.startAtSeconds = startAt;
      const start = info.startAtSeconds ?? 0;
      // Ahead of the info: from then on a beat publishes the position.
      this._position.set(start);
      this.info = info;
      this.sessionId = info.sessionId;
      this.parts = local ? local.parts : this.partsOf(info);
      this._duration.set(info.durationSeconds ?? this.parts.reduce((s, p) => s + p.duration, 0));
      this._chapters.set(this.chaptersOf(info));
      this.setupMediaSession(req);
      await this.load(start, opts.paused !== true);
      return true;
    } catch {
      if (generation === this.generation) {
        if (opts.keepOnFailure) this.markBroken();
        else await this.close();
      }
      return false;
    } finally {
      if (generation === this.generation) {
        this.markStarting(opts.paused !== true && !this.broken);
        this._loading.set(false);
      }
    }
  }

  private markStarting(autoplay: boolean): void {
    clearTimeout(this.startingTimer);
    const on = autoplay && this._track() !== null && !this._playing() && this._karaokeHold() === null;
    this._starting.set(on);
    // A blocked autoplay never reports a play state.
    if (on) this.startingTimer = setTimeout(() => this._starting.set(false), STARTING_MAX_MS);
  }

  /** Plays a track queue from `startIndex`, always from 0:00. */
  async playTracks(tracks: readonly MusicTrackRequest[], startIndex = 0, opts?: { shuffle?: boolean }): Promise<void> {
    if (!tracks.length || this.blockedByParty()) return;
    const target = this.remote.playTarget('album');
    if (target) return this.playOnRemote(target, tracks, startIndex, opts?.shuffle ?? this._shuffle());
    this.mq.set(tracks, startIndex, opts?.shuffle ?? this._shuffle());
    this.mq.repeat = this._repeat();
    this.syncQueue();
    await this.startMusic(this.mq.current!);
  }

  /** The device plays go to plays the queue, in the order this one drew; nothing starts here. */
  private async playOnRemote(targetId: string, tracks: readonly MusicTrackRequest[], startIndex: number, shuffle: boolean): Promise<void> {
    const q = new MusicQueue();
    q.set(tracks, startIndex, shuffle);
    const first = q.current!;
    await this.remote.send(targetId, {
      action: 'load',
      kind: 'album',
      mediaId: first.mediaId,
      itemId: first.itemId,
      queue: { itemIds: q.tracks.map((t) => t.itemId), index: q.index },
      shuffle,
      repeat: this._repeat(),
    });
  }

  /** Adds tracks after the current one or at the end; starts them when nothing plays. */
  enqueueTracks(tracks: readonly MusicTrackRequest[], where: 'next' | 'last'): void {
    if (!tracks.length) return;
    if (!this._musicMode()) return void (this.enqueueOnObserved(tracks, where) || this.playTracks(tracks));
    if (this.routed({ type: 'enqueue', tracks, where })) return;
    if (where === 'next') this.mq.addNext(tracks);
    else this.mq.addLast(tracks);
    this.queueEdited();
  }

  /** Adds to the queue of the device this one observes, selected or session owner, instead of replacing it; false when it cannot. */
  private enqueueOnObserved(tracks: readonly MusicTrackRequest[], where: 'next' | 'last'): boolean {
    const target = this.remote.observedTargetId();
    if (!target || !this.remote.targetQueue() || this._track() || !this.remote.observedCan('enqueue')) return false;
    void this.remote.send(target, { action: 'enqueue', itemIds: tracks.map((t) => t.itemId), where });
    return true;
  }

  /** The next track of the queue, or the next chapter of a book. */
  next(): void {
    if (!this._musicMode()) return this.nextChapter();
    if (this.routed({ type: 'next' })) return;
    const t = this.mq.next(false);
    if (t) this.syncQueue(), void this.goTo(t);
  }

  /** The track a skip in that direction would play, without moving. */
  neighbour(step: 1 | -1): MusicTrackRequest | null {
    // The queue's signal mirrors, read so that a computed caller follows the queue.
    if (!this._musicMode() || this._queueIndex() < 0 || !this._queue().length || !this._repeat()) return null;
    return this.mq.neighbour(step);
  }

  /** Restarts the track past a few seconds, else the previous one. */
  /** `restart` false skips the "past 3 s restarts the track" rule: a remote prev means the previous track. */
  previous(restart = true): void {
    if (!this._musicMode()) return this.previousChapter();
    if (restart && this._position() > RESTART_S) return void this.seek(0);
    if (this.routed({ type: 'prev' })) return;
    const t = this.mq.previous();
    if (t) this.syncQueue(), void this.goTo(t);
    else void this.seek(0);
  }

  playQueueAt(index: number): void {
    if (this.routed({ type: 'item', index })) return;
    const t = this.mq.playAt(index);
    if (t) this.syncQueue(), void this.goTo(t);
  }

  removeFromQueue(index: number): void {
    // A party's playing row moves only with the party.
    if (index === this.mq.index && this.routed({ type: 'drives' })) return;
    const removingCurrent = index === this.mq.index;
    this.mq.remove(index);
    if (!removingCurrent) return this.queueEdited();
    this.dropPreload();
    this.syncQueue();
    this.pushQueue();
    const t = this.mq.current;
    if (!t) void this.close();
    else if (!this.nativeOn) void this.goTo(t);
  }

  moveInQueue(from: number, to: number): void {
    this.mq.move(from, to);
    this.queueEdited();
  }

  setShuffle(on: boolean): void {
    if (this.routed({ type: 'drives' })) return;
    this.mq.setShuffle(on);
    this.queueEdited();
  }

  cycleRepeat(): void {
    this.setRepeat(({ off: 'all', all: 'one', one: 'off' } as const)[this.mq.repeat]);
  }

  setRepeat(mode: Repeat): void {
    this.mq.repeat = mode;
    this.dropPreload();
    this.syncQueue();
    if (this.nativeOn) void this.nativeAudio!.setRepeat({ mode: this.mq.repeat });
  }

  private queueEdited(): void {
    this.dropPreload();
    this.syncQueue();
    this.pushQueue();
    // Under a party the edited list is the programme: the party takes it and the queue follows its event.
    this.routed({ type: 'queue', tracks: [...this.mq.tracks] });
  }

  /** A party's programme becomes the queue: the loaded track keeps playing, nothing reloads. */
  adoptQueue(tracks: readonly MusicTrackRequest[], index: number): void {
    const held = this.mq.tracks;
    if (index === this.mq.index && held.length === tracks.length && held.every((t, i) => t.itemId === tracks[i].itemId)) return;
    this.mq.adopt(tracks, index, false);
    this.mq.repeat = 'off';
    this.dropPreload();
    this.syncQueue();
    this.pushQueue();
  }

  setReplayGain(mode: ReplayGainMode): void {
    this.updatePrefs({ replayGain: mode });
    this.applyGains();
  }

  setPreamp(preamp: number): void {
    this.updatePrefs({ preamp });
    this.applyGains();
  }

  setCrossfade(seconds: number): void {
    this.updatePrefs({ crossfade: Math.min(CROSSFADE_MAX_S, Math.max(0, Math.round(seconds))) });
    this.crossfadeChanged();
  }

  /** The native player takes the new length, and a track already queued on the receiver is queued again with it. */
  private crossfadeChanged(): void {
    this.pushGain();
    if (this.castOut.hasNext()) this.dropPreload();
  }

  private routed(c: PlaybackCommand | PartyQuery): boolean {
    return this.session.toParty(c, 'audio');
  }

  private blockedByParty(): boolean {
    return this.routed({ type: 'external' });
  }

  /** The party opens its track paused, where the queue already holds it, and the group starts it. */
  async openForParty(req: MusicTrackRequest): Promise<void> {
    const at = this.mq.tracks.findIndex((t) => t.itemId === req.itemId);
    if (at >= 0) this.mq.playAt(at);
    else this.mq.set([req], 0, false);
    this.mq.repeat = 'off';
    this.syncQueue();
    await this.startMusic(req, false);
  }

  /** True when the loaded track can be seeked: metadata is in and no load is in flight. */
  partyReady(): boolean {
    if (this.nativeOn) return !!this.info && !this._loading() && this.nativeReady;
    const el = this.el();
    return !!el && !!this.info && !this._loading() && !this.castOut.active() && el.readyState >= 1;
  }

  /** Plays the loaded track without going through the party. */
  playLoaded(): void {
    this.userPlays();
    if (this.broken) return void this.reopen();
    if (this.castOut.active()) return this.castOut.play();
    if (this.nativeOn) return void this.nativeAudio!.play();
    void this.el()?.play().catch(() => undefined);
  }

  /** Playback speed of the element, which the party nudges to stay in sync. */
  elementRate(): number {
    if (this.nativeOn) return this.nativeRate;
    return this.el()?.playbackRate ?? 1;
  }

  /** A party's rate nudge: never saved to the prefs. */
  setElementRate(rate: number): void {
    this.setNativeRate(rate);
    for (const el of this.els) el.playbackRate = rate;
  }

  /** Voice-chat ducking: a factor on the track's level, never saved. */
  setDuck(factor: number): void {
    this.duck = factor;
    this.applyGains();
  }

  duckLevel(): number {
    return this.duck;
  }

  /** The speed the track actually plays at: a cast receiver and a party's server clock ignore the preference. */
  private effectiveRate(): number {
    if (this.castOut.active()) return 1;
    return this._musicMode() ? this.playRate() : this.rate();
  }

  private playRate(): number {
    return this.routed({ type: 'drives' }) ? 1 : this.rate();
  }

  private syncQueue(): void {
    this._queue.set([...this.mq.tracks]);
    this._queueIndex.set(this.mq.index);
    this._shuffle.set(this.mq.shuffle);
    this._repeat.set(this.mq.repeat);
  }

  /** The one way off the stage: its mix and hold go and the music plays as recorded, from the next beat on. */
  private endStage(): void {
    this.dropHold();
    if (!this._stageMix()) return;
    this._stageMix.set(null);
    this.setStemMode('original');
    this.crossfadeChanged();
  }

  private leaveMusic(): void {
    this.endStage();
    this._musicMode.set(false);
    this._stemMode.set('original');
    this.mq.clear();
    this.syncQueue();
    this.applyGains();
  }

  private audioOf(t: MusicTrackRequest): AudioRequest {
    return { mediaId: t.mediaId, itemId: t.itemId, title: t.title, artist: t.artists, album: t.albumTitle, coverUrl: t.coverUrl };
  }

  /** Swaps to the preloaded element when it holds `t`, else opens it. */
  private async goTo(t: MusicTrackRequest): Promise<void> {
    this.endFade();
    if (this.nativeOn) {
      await this.nativeAudio!.skipTo({ index: this.mq.index });
      this.autoplayPending = t.itemId;
      return this.nativeAudio!.play();
    }
    if (this.pre?.req === t) this.swapToPreloaded(this.pre);
    else await this.startMusic(t);
  }

  /** An item is open here, which a receiver that connects can take or silence. */
  holds(): boolean {
    return this._track() !== null;
  }

  /** Hands the playing music over with its position and play state; null for a book, a party track, a track still loading or one already on the receiver. */
  async release(): Promise<MusicHandoff | null> {
    const req = this.mq.current;
    if (!this._musicMode() || !req || this._loading() || this.castOut.active() || this.blockedByParty()) return null;
    const snapshot: MusicSnapshot = { track: req, position: this._position(), paused: !this._playing(), karaoke: { mode: this._stemMode(), level: this._vocalLevel() } };
    await this.teardown(true);
    return { kind: 'music', snapshot };
  }

  /** Another output already plays: the local engine pauses, the receiver is left alone. */
  stepAside(): void {
    if (this.nativeOn) void this.nativeAudio!.pause();
    else this.el()?.pause();
  }

  /** Plays the snapshot's track here, where and as it played elsewhere. */
  async resume(s: MusicSnapshot): Promise<void> {
    await this.startMusic(s.track, !s.paused, s.position, false, s.karaoke);
  }

  /** False when the start was overtaken by another one or failed. A paused open stays here unless `toCast`: the party opens its track paused on this device. */
  private async startMusic(req: MusicTrackRequest, autoplay = true, startAt = 0, toCast = autoplay, karaoke?: MusicSnapshot['karaoke']): Promise<boolean> {
    const generation = ++this.generation;
    await this.teardown(true);
    if (generation !== this.generation) return false;
    this.dropHold();
    this._pitch.set(0);
    if (karaoke) {
      this._stemMode.set(karaoke.mode);
      this._vocalLevel.set(karaoke.level);
    }
    this.restoreStageMix();
    this._musicMode.set(true);
    this._track.set(this.audioOf(req));
    this.markStarting(autoplay);
    this._loading.set(true);
    this._position.set(startAt);
    this._duration.set(req.durationSeconds ?? 0);
    this._chapters.set([]);
    this._bookmarks.set([]);
    try {
      if (this.network.isOnline()) await this.sync.flush();
      if (toCast && this.castOut.isConnected()) {
        await this.startCast(req, generation, autoplay, startAt, !!karaoke);
        return generation === this.generation && this._track() !== null;
      }
      if (this.nativeAudio) {
        await this.startNative(autoplay, startAt);
        return generation === this.generation && this._track() !== null;
      }
      const local = await this.localParts(req.itemId);
      const opened = !local || this.network.isOnline()
        ? await this.openInfo(req.itemId, { startAt }).catch((e) => {
            if (!local) throw e;
            return null;
          })
        : null;
      if (generation !== this.generation) {
        if (opened?.sessionId) void this.streaming.stopSession(opened.sessionId).catch(() => undefined);
        return false;
      }
      const info = local
        ? ({ ...opened, mediaFileId: local.mediaFileId, playMethod: 'DirectPlay', durationSeconds: local.book.durationSeconds || opened?.durationSeconds } as PlaybackInfoResponse)
        : opened!;
      this.info = info;
      this.sessionId = info.sessionId;
      this.parts = local ? local.parts : this.partsOf(info);
      this._duration.set(info.durationSeconds ?? req.durationSeconds ?? 0);
      this.setupMediaSession(this._track()!);
      await this.load(startAt, autoplay);
      void this.refreshStems();
      return true;
    } catch {
      // The queue stays: play retries, next moves on.
      if (generation === this.generation) this.markBroken();
      return false;
    } finally {
      if (generation === this.generation) {
        this.markStarting(autoplay && !this.broken);
        this._loading.set(false);
      }
    }
  }

  /** Takes the track the receiver already plays: no LOAD, the receiver's session keeps beating from here. */
  private async adoptCast(a: MusicAdoption): Promise<boolean> {
    if (this._track() || this.blockedByParty()) return false;
    const generation = ++this.generation;
    const queued = a.queue ? await this.queueOf({ itemIds: a.queue.itemIds, index: a.queue.index }) : null;
    let tracks = queued?.tracks ?? [];
    let at = tracks.findIndex((t, i) => i >= queued!.index && t.itemId === a.itemId);
    if (at < 0) at = tracks.findIndex((t) => t.itemId === a.itemId);
    const kept = at >= 0;
    if (!kept) {
      tracks = await this.music.trackRequests([a.itemId]);
      at = 0;
    }
    if (generation !== this.generation || this._track() || !tracks.length) return false;
    this.mq.adopt(tracks, at, kept && a.queue!.shuffle);
    this.mq.repeat = kept ? a.queue!.repeat : 'off';
    this.syncQueue();
    const req = tracks[at];
    this._pitch.set(0);
    this._musicMode.set(true);
    this._track.set(this.audioOf(req));
    this.info = { playMethod: 'DirectPlay', mediaFileId: a.mediaFileId, sessionId: a.sid ?? undefined, durationSeconds: req.durationSeconds ?? 0 } as PlaybackInfoResponse;
    this.sessionId = a.sid ?? undefined;
    this._duration.set(req.durationSeconds ?? 0);
    this._stemMode.set(a.stemMode);
    this._vocalLevel.set(a.vocalLevel);
    this.setupMediaSession(this._track()!);
    return true;
  }

  private async startCast(req: MusicTrackRequest, generation: number, autoplay: boolean, startAt: number, keepKaraoke: boolean): Promise<void> {
    await this.nativeAudio?.stop().catch(() => undefined);
    const play = this.autoplays(autoplay);
    this.autoplayPending = play ? req.itemId : null;
    const info = await this.castOut.load(req, play, startAt, () => generation === this.generation);
    if (info) this.outputItem = req.itemId;
    if (generation !== this.generation) return;
    // The queue stays, as for a track that does not open here.
    if (!info) throw new Error('cast load failed');
    this.info = info;
    this.sessionId = info.sessionId;
    this._duration.set(info.durationSeconds ?? req.durationSeconds ?? 0);
    this.setupMediaSession(this._track()!);
    this.onPlayState(autoplay);
    if (!keepKaraoke && !this.restoreStageMix()) this._stemMode.set('original');
    void this.refreshStems();
  }

  private preloadNear(position: number): void {
    const duration = this._duration();
    if (this._musicMode() && !this.pre && !this.fade && !this.castOut.hasNext() && duration > 0 && duration - position < PRELOAD_S) this.preloadNext();
  }

  /** Loads the next track's stream on the standby element, or queues it on the receiver, once the current one nears its end. */
  private preloadNext(): void {
    const next = this.mq.peekNext();
    if (!next || this.routed({ type: 'drives' })) return;
    if (this.castOut.active()) return this.castOut.queueNext(next);
    if (!this.preloads() || this.preTried === next) return;
    this.preTried = next;
    const generation = this.generation;
    void this.localParts(next.itemId)
      .then(async (local) => {
        const opened = !local || this.network.isOnline()
          ? await this.openInfo(next.itemId, { startAt: 0 }).catch((e) => {
              if (!local) throw e;
              return null;
            })
          : null;
        const stale = generation !== this.generation || this.preTried !== next;
        if (stale || (!local && opened?.playMethod !== 'DirectPlay')) {
          if (opened?.sessionId) void this.streaming.stopSession(opened.sessionId).catch(() => undefined);
          return;
        }
        const info = local
          ? ({ ...opened, mediaFileId: local.mediaFileId, playMethod: 'DirectPlay', durationSeconds: local.book.durationSeconds || opened?.durationSeconds } as PlaybackInfoResponse)
          : opened!;
        const parts = local ? local.parts : this.partsOf(info);
        const url = parts[0].url;
        const standby = this.els[1 - this.current];
        standby.src = url;
        standby.load();
        this.applyGain(standby, next, url);
        this.pre = { req: next, info, url, parts };
      })
      .catch(() => undefined);
  }

  private dropPreload(): void {
    const pre = this.pre;
    this.pre = null;
    this.preTried = null;
    this.castOut.dropNext();
    if (!pre) return;
    if (pre.info.sessionId) void this.streaming.stopSession(pre.info.sessionId).catch(() => undefined);
    const standby = this.els[1 - this.current];
    standby?.removeAttribute('src');
    standby?.load();
  }

  /** Ends the finished track's session and starts the buffered one on the standby element. */
  private swapToPreloaded(pre: NonNullable<typeof this.pre>, fade?: { n: number; from: MusicTrackRequest | null }): void {
    const old = this.els[this.current];
    const standby = this.els[1 - this.current];
    this.retireTrack();
    this.pre = null;
    this.preTried = null;
    this.current = 1 - this.current;
    this.parts = pre.parts;
    this.partIndex = 0;
    this.takeTrack(pre.req, pre.info);
    this.restoreStageMix();
    standby.playbackRate = this.playRate();
    standby.currentTime = 0;
    if (fade) this.beginFade(old, fade);
    void standby.play().catch(() => undefined);
    if (!fade) {
      old.pause();
      old.removeAttribute('src');
    }
    this.dropStems();
    void this.refreshStems();
  }

  /** At the natural end only: the buffered track starts `n` s early and both ramp until the old one is done. */
  private maybeFade(position: number): void {
    const pre = this.pre;
    const el = this.el();
    if (this.fade || !pre || !el || el.paused || this.routed({ type: 'drives' })) return;
    if (this._stemMode() !== 'original' || this.mq.peekNext() !== pre.req) return;
    const standby = this.els[1 - this.current];
    const duration = Number.isFinite(el.duration) && el.duration > 0 ? el.duration : this._duration();
    const n = this.fadeOut();
    if (!fadeDue(n, duration, position) || standby.readyState < HTMLMediaElement.HAVE_FUTURE_DATA) return;
    const from = this.mq.current;
    this.mq.next(true);
    this.syncQueue();
    this.swapToPreloaded(pre, { n: duration - position, from });
  }

  private beginFade(old: HTMLAudioElement, f: { n: number; from: MusicTrackRequest | null }): void {
    this.fade = { old, oldReq: f.from, n: f.n, p: 0, timer: setInterval(() => this.tickFade(), FADE_TICK_MS) };
    this.applyGain(old, f.from, old.src);
    const el = this.el();
    if (el) this.applyGain(el, this.mq.current, el.src);
  }

  private tickFade(): void {
    const f = this.fade;
    const el = this.el();
    if (!f || !el) return;
    f.p = el.currentTime / f.n;
    if (f.p >= 1 || f.old.ended) return this.endFade();
    this.applyGain(f.old, f.oldReq, f.old.src);
    this.applyGain(el, this.mq.current, el.src);
  }

  /** Stops the old track and leaves the incoming one at full level; a manual jump during a fade lands here too. */
  private endFade(): void {
    const f = this.fade;
    if (!f) return;
    clearInterval(f.timer);
    this.fade = null;
    this.applyGain(f.old, null, f.old.src);
    f.old.pause();
    f.old.removeAttribute('src');
    const el = this.el();
    if (el) this.applyGain(el, this._musicMode() ? this.mq.current : null, el.src);
  }

  private fadeFactor(el: HTMLAudioElement): number {
    const f = this.fade;
    if (!f) return 1;
    if (el === f.old) return fadeFactors(f.p).out;
    return el === this.el() ? fadeFactors(f.p).incoming : 1;
  }

  /** The receiver moved on to the track queued on it: the queue follows, nothing reloads. */
  private onCastAdvanced(req: MusicTrackRequest, info: PlaybackInfoResponse): void {
    this.retireTrack();
    this.mq.next(true);
    this.syncQueue();
    this.takeTrack(req, info);
    if (!this.restoreStageMix()) this._stemMode.set('original');
    this.dropStems();
    void this.refreshStems();
  }

  /** Reports the finished track at its end; its session stops once the next one beats. */
  private retireTrack(): void {
    this._position.set(this._duration());
    this.beat();
    if (this.sessionId) this.retiring.push(this.sessionId);
  }

  /** `req` already streams under `info`: it becomes the playing track. */
  private takeTrack(req: MusicTrackRequest, info: PlaybackInfoResponse): void {
    this.dropHold();
    this._pitch.set(0);
    this.broken = false;
    this.info = info;
    this.sessionId = info.sessionId;
    this._track.set(this.audioOf(req));
    this._duration.set(info.durationSeconds ?? req.durationSeconds ?? 0);
    this._position.set(0);
    this.setupMediaSession(this._track()!);
  }

  /** Moves on after a track ends: repeat one replays it, else the next track, else stops. */
  private async onMusicEnded(): Promise<void> {
    if (this.routed({ type: 'drives' })) {
      this._playing.set(false);
      this._position.set(this._duration());
      this._ended.set(true);
      this.beat();
      return;
    }
    const t = this.mq.next(true);
    if (t && this.mq.repeat === 'one' && !this.castOut.active()) {
      const el = this.el();
      if (el) {
        el.currentTime = 0;
        void el.play().catch(() => undefined);
      }
      return;
    }
    if (t) {
      this.syncQueue();
      return this.goTo(t);
    }
    this.endStage();
    this._playing.set(false);
    this._position.set(this._duration());
    this.beat();
  }

  private gainOf(req: MusicTrackRequest | null): number {
    return req ? replayGainFactor(this.replayGain(), this.preamp(), req, this.mq.singleAlbum) : 1;
  }

  /** Applies the ReplayGain of the playing track to its element and of the buffered one to the standby. */
  private applyGains(): void {
    if (this.nativeAudio) {
      this.pushGain();
      return this.pushNativeStems();
    }
    const cur = this.el();
    if (cur) this.applyGain(cur, this._musicMode() ? this.mq.current : null, cur.src);
    const standby = this.els[1 - this.current];
    if (standby && this.pre) this.applyGain(standby, this.pre.req, this.pre.url);
    if (this.fade) this.applyGain(this.fade.old, this.fade.oldReq, this.fade.old.src);
    this.applyStemGains();
  }

  private applyStemGains(): void {
    if (this.nativeAudio) return this.pushNativeStems();
    this.loadStems();
    if (!this.stems?.loaded) return;
    this.stems.setGains(this.mix(), this.gainOf(this.mq.current) * this.duck * this.userLevel());
    void this.audioCtx?.resume().catch(() => undefined);
  }

  private mix() {
    return mixGains(this._stemMode(), this._vocalLevel(), !!this.stems?.loaded || (!!this.nativeAudio && this.stemFile !== null));
  }

  private context(): AudioContext | null {
    if (typeof AudioContext === 'undefined') return null;
    try {
      return (this.audioCtx ??= new AudioContext());
    } catch {
      return null;
    }
  }

  /** A GainNode when the stream is same-origin (a cross-origin element would go silent through Web Audio), else attenuation by `volume`. */
  private applyGain(el: HTMLAudioElement, req: MusicTrackRequest | null, url: string): void {
    const factor = this.gainOf(req) * this.duck * this.userLevel() * this.mix().main * this.fadeFactor(el);
    let node = this.gainNodes.get(el);
    const ctx = !node && factor !== 1 && sameOrigin(url) ? this.context() : null;
    if (ctx) {
      try {
        node = ctx.createGain();
        ctx.createMediaElementSource(el).connect(node).connect(ctx.destination);
        this.gainNodes.set(el, node);
      } catch {
        node = undefined;
      }
    }
    if (node) {
      node.gain.value = factor;
      el.volume = 1;
      void this.audioCtx?.resume().catch(() => undefined);
    } else el.volume = Math.min(1, factor);
  }

  setStemMode(mode: StemMode): void {
    this._stemMode.set(mode);
    if (mode !== 'original') this._vocalLevel.set(mode === 'guide' ? GUIDE_VOCAL_LEVEL : 0);
    if (this._stageMix()) this._stageMix.set({ mode, level: this._vocalLevel() });
    this.applyGains();
    if (this.castOut.active()) void this.castOut.applyStems();
  }

  setKaraokeStage(on: boolean): void {
    if (!on) {
      // A held track plays on when its stage closes.
      this.releaseHold(false);
      return this.endStage();
    }
    if (!this._stageMix()) {
      this._stageMix.set({ mode: this._stemMode(), level: this._vocalLevel() });
      this.crossfadeChanged();
    }
    if (!this._stemsAvailable()) void this.refreshStems();
  }

  /** A new track, or the key back to 0, plays the stage's mix again; false off stage. */
  private restoreStageMix(): boolean {
    const mix = this._stageMix();
    if (!mix || this._pitch() !== 0) return false;
    this._stemMode.set(mix.mode);
    this._vocalLevel.set(mix.level);
    return true;
  }

  /** Sets the vocal stem gain; from `original` it only stores the level for the next stem mode. */
  setVocalLevel(level: number): void {
    const v = Math.min(1, Math.max(0, level));
    this._vocalLevel.set(v);
    if (this._stemMode() !== 'original') this._stemMode.set(v === 0 ? 'instrumental' : 'guide');
    const mix = this._stageMix();
    if (mix) this._stageMix.set({ mode: this._stemMode() === 'original' ? mix.mode : this._stemMode(), level: v });
    this.applyGains();
    if (this.castOut.active()) void this.castOut.applyStems();
    this.reportSettled();
  }

  /** Looks the playing track's stems up again, e.g. once a preparation made them. */
  async refreshStems(): Promise<void> {
    const run = ++this.stemsRun;
    const library = this.playbackAccess.allows().library;
    const itemId = library && this._musicMode() && this._pitch() === 0 ? this._track()?.itemId : undefined;
    if (itemId === undefined) return this.dropStems();
    try {
      const state = await this.injector.get(KaraokeApiService).itemState(itemId);
      if (run !== this.stemsRun) return;
      this.holdFor(itemId, state);
      if (!stemsReady(state)) return this.dropStems();
      if (this.castOut.active()) {
        this.castOut.setStemSource(state.fileId);
        this._stemsAvailable.set(true);
        return this._stemMode() === 'original' ? undefined : this.castOut.applyStems();
      }
      if (!this.nativeAudio && typeof AudioContext === 'undefined') return this.dropStems();
      this.stemFile = state.fileId;
      this._stemsAvailable.set(true);
      this.applyStemGains();
    } catch {
      if (run === this.stemsRun) this.dropStems();
    }
  }

  /** Holds a staged track whose stems are being made, and lets it go from 0 once its job ended (karaoke rule 43). */
  private holdFor(itemId: number, s: KaraokeItemState): void {
    const making = !stemsReady(s) && (s.state === 'queued' || s.state === 'running');
    if (!making) {
      if (this._karaokeHold() === itemId) this.releaseHold(true);
      return;
    }
    const may = (this._stageMix()?.mode ?? 'original') !== 'original' && !this.session.partyActive() && this.uiPlaying();
    if (this._karaokeHold() !== null || this.holdSkip === itemId || !may) return;
    this._karaokeHold.set(itemId);
    this.holdSkip = itemId;
    this.markStarting(false);
    this.pause();
    // A start that never played fires no pause event: the paused start keeps the beats going.
    this.onPlayState(false);
  }

  private releaseHold(fromStart: boolean): void {
    if (this._karaokeHold() === null) return;
    this._karaokeHold.set(null);
    if (fromStart) void this.seekLocal(0);
    this.playLoaded();
  }

  /** An explicit play ends the hold where the track is. */
  private userPlays(): void {
    this._karaokeHold.set(null);
  }

  /** A play state from the native player or the receiver: while held, our own late autoplay is paused again and any other play is the user's. */
  private onOutputPlayState(playing: boolean, willPlay = playing): void {
    const repeat = playing === this.outputPlaying;
    this.outputPlaying = playing;
    const ours = playing && this.autoplayPending !== null;
    // No play is acknowledged: a play answers it, and so does a will-not-play report once its item is current.
    if (playing || (!willPlay && this.autoplayPending === this.outputItem)) this.autoplayPending = null;
    if (this._karaokeHold() !== null) {
      if (repeat) return;
      if (ours) return this.pause();
      if (playing) this.userPlays();
    }
    this.onPlayState(playing);
  }

  private dropHold(): void {
    this._karaokeHold.set(null);
    this.holdSkip = undefined;
  }

  /** The stems stream only in a stem mode: a plain listen never fetches them. */
  private loadStems(): void {
    const file = this._stemMode() === 'original' ? null : this.stemFile;
    if (file === null) return void (this.stems?.file != null && this.stems.clear());
    if (this.stems?.file === file) return this.stems.decode();
    const run = this.stemsRun;
    void this.stemToken(file).then(() => {
      if (run !== this.stemsRun || this.stemFile !== file || this._stemMode() === 'original') return;
      const api = this.injector.get(KaraokeApiService);
      this.stems ??= new StemMix(() => this.context(), (id, kind) => api.stemUrl(id, kind), () => this.onStemsReady(), () => this.onStemsFailed(), this.singlePipeline);
      if (!this.stems.load(file)) return this.onStemsFailed();
      this.stems.decode();
    });
  }

  /** Opens a track, minting the file-bound token a standalone shell's URLs need. */
  private async openInfo(
    itemId: number,
    opts: { startAt?: number; pitchSemitones?: number } = {},
    extra: { rejectCopy?: boolean } = {},
  ): Promise<PlaybackInfoResponse> {
    const info = await this.streaming.getItemPlaybackInfo(itemId, { ...this.deviceProfile.getProfile(), ...extra }, opts);
    if (this.access.sendsToken) {
      await this.access.ensureStreamToken(info.mediaFileId);
      // No fallback to the cookie: it names the account, which a share's session refuses.
      if (!this.access.tokenFor(info.mediaFileId)) throw new Error('stream token unavailable');
    }
    return info;
  }

  /** Stem URLs that name a token name a file-bound one. */
  private stemToken(file: number): Promise<unknown> {
    return this.access.sendsToken ? this.access.ensureStreamToken(file).catch(() => null) : Promise.resolve();
  }

  /** Re-opens the playing track in another key (clamped to +-12 semitones) at the same position. */
  async setPitch(semitones: number): Promise<void> {
    const n = Math.min(12, Math.max(-12, Math.round(semitones)));
    const req = this.mq.current;
    if (n === this._pitch() || !req || !this._musicMode() || this.castOut.active() || this.nativeAudio) return;
    const generation = ++this.generation;
    const position = this._position();
    const autoplay = this._playing();
    const info = await this.openInfo(req.itemId, { startAt: position, pitchSemitones: n }).catch(() => null);
    if (!info || generation !== this.generation) {
      if (info?.sessionId) void this.streaming.stopSession(info.sessionId).catch(() => undefined);
      return;
    }
    this._pitch.set(n);
    this.dropPreload();
    this.dropStems();
    this._stemMode.set('original');
    this.restoreStageMix();
    this.applyGains();
    await this.swapInfo(info);
    await this.loadSwapped(position, autoplay, generation);
    if (n === 0) void this.refreshStems();
  }

  /** Makes `info` the open session, closing the previous one. */
  private async swapInfo(info: PlaybackInfoResponse): Promise<void> {
    await this.hls?.destroy().catch(() => undefined);
    this.hls = null;
    if (this.sessionId) void this.streaming.stopSession(this.sessionId).catch(() => undefined);
    this.broken = false;
    this.info = info;
    this.sessionId = info.sessionId;
    this.parts = this.partsOf(info);
  }

  /** A Direct Play file the element reported it opens but cannot play: the track restarts as a transcode from the same position. */
  private async reopenTranscoded(): Promise<void> {
    const req = this.mq.current;
    if (!req || !this._musicMode() || this.castOut.active() || this.nativeAudio) return;
    const generation = ++this.generation;
    const position = this._position();
    const info = await this.openInfo(req.itemId, { startAt: position }, { rejectCopy: true }).catch(() => null);
    if (!info || generation !== this.generation || info.playMethod === 'DirectPlay') {
      if (generation === this.generation) this.broken = true;
      if (info?.sessionId) void this.streaming.stopSession(info.sessionId).catch(() => undefined);
      return;
    }
    this.dropPreload();
    await this.swapInfo(info);
    await this.loadSwapped(position, true, generation);
  }

  /** A stream that does not load leaves the track for play to open again. */
  private async loadSwapped(position: number, autoplay: boolean, generation: number): Promise<void> {
    await this.load(position, autoplay).catch(() => {
      if (generation === this.generation) this.markBroken();
    });
  }

  /** The file whose stems are ready for the playing track; they load only in a stem mode. */
  private stemFile: number | null = null;

  /** The native player mixes the stems with ReplayGain applied on its side. */
  private pushNativeStems(): void {
    const n = this.nativeAudio;
    if (!n) return;
    const file = this.stemFile;
    if (file === null || this._stemMode() === 'original') return void n.clearStems().catch(() => undefined);
    const api = this.injector.get(KaraokeApiService);
    const current = () => this.stemFile === file && this._stemMode() !== 'original';
    void this.stemToken(file)
      .then(async () => {
        if (!current()) return;
        await n.setStems({ key: String(file), instrumentalUrl: api.stemUrl(file, 'instrumental'), vocalsUrl: api.stemUrl(file, 'vocals') });
        const g = this.mix();
        if (current()) await n.setStemMix({ main: g.main, instrumental: g.instrumental, vocals: g.vocals });
      })
      .catch(() => undefined);
  }

  /** A stem that errors (evicted, token expired) hands the sound back to the original. */
  private onStemsFailed(): void {
    this.dropStems();
    this._stemMode.set('original');
    this.applyGains();
  }

  private onStemsReady(): void {
    this.applyGains();
    this.stems?.sync(this.el());
  }

  private dropStems(): void {
    this.stemsRun++;
    this._stemsAvailable.set(false);
    this.castOut.clearStems();
    const native = this.nativeAudio && this.stemFile !== null;
    this.stemFile = null;
    if (native) void this.nativeAudio!.clearStems().catch(() => undefined);
    if (!this.stems) return;
    this.stems.clear();
    this.applyGains();
  }

  toggle(): void {
    if (this.routed({ type: 'toggle' })) return;
    this.userPlays();
    if (this.broken) return void this.reopen();
    if (this.nativeOn) return void (this._playing() ? this.nativeAudio!.pause() : this.nativeAudio!.play());
    if (this.castOut.active()) return this.castOut.toggle();
    const el = this.el();
    if (!el) return;
    if (el.paused) void el.play().catch(() => undefined);
    else el.pause();
  }

  pause(): void {
    if (this.nativeOn) return void this.nativeAudio!.pause();
    if (this.castOut.active()) return this.castOut.pause();
    this.el()?.pause();
  }

  /** Seeks on the item timeline, switching part when the position lies in another one. */
  async seek(position: number): Promise<void> {
    const target = Math.min(Math.max(0, position), this._duration());
    if (this._musicMode() && this.routed({ type: 'seek', at: target })) return;
    return this.seekLocal(target);
  }

  /** The seek itself, never routed to a party. */
  async seekLocal(target: number): Promise<void> {
    this.endFade();
    this._ended.set(false);
    // Nothing is loaded to move in: play reopens at this position, unknown without a duration.
    if (this.broken) return void (this._duration() && (this._position.set(target), this.beat()));
    if (this.castOut.active()) {
      this._position.set(target);
      this.castOut.seek(target);
      return this.beat();
    }
    if (this.nativeOn) {
      this._position.set(target);
      if (this._musicMode()) await this.nativeAudio!.seek({ position: target });
      else {
        const at = locate(this.parts, target);
        this.partIndex = at.index;
        await this.nativeAudio!.seek({ position: at.local, index: at.index });
      }
      return this.beat();
    }
    const { index, local } = locate(this.parts, target);
    this._position.set(target);
    const el = this.el();
    if (el && index === this.partIndex) {
      this.resumeSeek = false;
      el.currentTime = local;
    } else await this.load(target, !(el?.paused ?? true));
    this.beat();
  }

  skip(seconds: number): void {
    void this.seek(this._position() + seconds);
  }

  /** Without chapters it steps back like the skip button: it never rewinds a book to its start. */
  previousChapter(): void {
    if (!this._chapters().length) return this.skip(-this.skipBack());
    void this.seek(previousChapterStart(this._chapters(), this._position()));
  }

  nextChapter(): void {
    if (!this._chapters().length) return this.skip(this.skipForward());
    const next = nextChapterStart(this._chapters(), this._position());
    if (next !== null) void this.seek(next);
  }

  setRate(rate: number): void {
    this.updatePrefs({ rate });
    this.setNativeRate(rate);
    for (const el of this.els) el.playbackRate = rate;
    this.updatePositionState();
  }

  setSkips(skipBack: number, skipForward: number): void {
    this.updatePrefs({ skipBack, skipForward });
  }

  /** Pauses after `minutes`, or at the end of the chapter playing now; null clears it. */
  setSleep(timer: { minutes: number } | 'chapter' | null): void {
    clearInterval(this.sleepTimer);
    if (timer === null) {
      this._sleep.set(null);
      return;
    }
    if (timer === 'chapter') {
      const i = this.chapterIndex();
      const end = i >= 0 ? this._chapters()[i].end : this._duration();
      this._sleep.set({ kind: 'chapter', end });
      return;
    }
    const endsAt = Date.now() + timer.minutes * 60_000;
    this._sleep.set({ kind: 'duration', endsAt, minutes: timer.minutes });
    this._sleepLeft.set(timer.minutes * 60);
    this.sleepTimer = setInterval(() => {
      const left = Math.max(0, Math.round((endsAt - Date.now()) / 1000));
      this._sleepLeft.set(left);
      if (left === 0) this.fireSleep();
    }, 1000);
  }

  addBookmark(): void {
    const track = this._track();
    if (!track) return;
    const position = Math.floor(this._position());
    const list = [...this._bookmarks().filter((b) => b.position !== position), { position, createdAt: Date.now() }];
    this.saveBookmarks(track.itemId, list.sort((a, b) => a.position - b.position));
  }

  removeBookmark(b: AudioBookmark): void {
    const track = this._track();
    if (track) this.saveBookmarks(track.itemId, this._bookmarks().filter((x) => x.position !== b.position));
  }

  expand(): void {
    if (this._track() !== null) this.fullPlayer.show('audio', false);
  }

  collapse(): void {
    this.fullPlayer.hide();
  }

  /** Saves the position, ends the session and drops the player. */
  async close(): Promise<void> {
    this.generation++;
    this._muted.set(false);
    this.endStage();
    this.castOut.stop();
    await this.teardown();
    this.stopRetired();
    void this.nativeAudio?.stop().catch(() => undefined);
    this.leaveMusic();
    this._track.set(null);
    if (this.fullPlayer.open() === 'audio' && !this.fullPlayer.remote()) this.fullPlayer.hide();
    this._loading.set(false);
    this.markStarting(false);
    this._position.set(0);
    this._duration.set(0);
    this._chapters.set([]);
    this.setSleep(null);
    this.clearMediaSession();
  }

  private el(): HTMLAudioElement | null {
    return this.els[this.current] ?? null;
  }

  private ensureElements(): void {
    if (this.els.length) return;
    this.els = [new Audio(), new Audio()];
    for (const el of this.els) {
      el.preload = 'auto';
      el.preservesPitch = true;
      const mine = (fn: () => void) => () => {
        if (this.el() === el) fn();
      };
      el.addEventListener('timeupdate', mine(() => this.onTime(el)));
      el.addEventListener('play', mine(() => {
        if (this.fade && !this.fade.old.ended) void this.fade.old.play().catch(() => undefined);
        this.onPlayState(true);
      }));
      el.addEventListener('pause', mine(() => {
        this.fade?.old.pause();
        this.onPlayState(false);
      }));
      el.addEventListener('ended', mine(() => void this.onEnded()));
      el.addEventListener('error', () => (this.el() === el ? this.onError() : this.onStandbyError(el)));
      el.addEventListener('waiting', mine(() => this._buffering.set(true)));
      for (const e of ['play', 'pause', 'playing', 'waiting', 'seeking', 'seeked', 'ratechange', 'timeupdate'] as const) {
        el.addEventListener(e, mine(() => this.stems?.sync(el)));
      }
      for (const e of ['playing', 'canplay', 'pause', 'emptied'] as const) el.addEventListener(e, mine(() => this._buffering.set(false)));
    }
  }

  /** The downloaded audio of an item as local part URLs, or null when it is not (fully) on the device. */
  private async localParts(itemId: number) {
    if (!this.access.allows().downloads) return null;
    const task = this.downloads.tasks().find((t) => t.book?.family === 'audio' && t.book.itemId === itemId && t.status === 'ready');
    const book = task?.book;
    if (!task || !book) return null;
    const parts: PlayPart[] = [];
    for (const f of book.files) {
      const url = await this.store.fileUrl(book, f.key);
      if (!url) return null;
      parts.push({ url, offset: f.offsetS, duration: f.durationS });
    }
    return { book, parts, mediaFileId: task.mediaFileId };
  }

  private partsOf(info: PlaybackInfoResponse): PlayPart[] {
    if (info.playMethod === 'DirectPlay' && info.parts?.length) {
      return info.parts.map((p) => ({
        url: this.streaming.buildPlayUrl({ playMethod: 'DirectPlay', playUrl: p.playUrl }, { sid: info.sessionId }),
        offset: p.offsetS,
        duration: p.durationS,
      }));
    }
    const url = this.streaming.buildPlayUrl(info, { sid: info.sessionId });
    return [{ url, offset: 0, duration: info.durationSeconds ?? 0 }];
  }

  private chaptersOf(info: PlaybackInfoResponse): TimelineChapter[] {
    if (info.chapters?.length) {
      return info.chapters.map((c) => ({ title: c.title ?? null, start: c.startSeconds, end: c.endSeconds }));
    }
    return info.parts && info.parts.length > 1
      ? chaptersFromParts(info.parts.map((p) => ({ offset: p.offsetS, duration: p.durationS })))
      : [];
  }

  /** Puts the part holding `position` on the active element and starts it there. */
  private async load(position: number, autoplay: boolean): Promise<void> {
    const generation = this.generation;
    const { index, local } = locate(this.parts, position);
    if (this.nativeAudio) {
      await this.loadNativeParts(index, local, this.autoplays(autoplay));
    } else {
      this.ensureElements();
      this.partIndex = index;
      this.preloaded = -1;
      const el = this.els[this.current];
      const part = this.parts[index];
      el.playbackRate = this._musicMode() ? this.playRate() : this.rate();
      this.applyGain(el, this._musicMode() ? this.mq.current : null, part.url);
      if (this.info?.playMethod === 'DirectPlay') {
        el.src = part.url;
        this.startAt(el, local, autoplay);
      } else if (this.native(el)) {
        el.src = part.url;
        this.startAt(el, position, autoplay);
      } else {
        await this.attachHls(el, part.url, position);
        if (generation !== this.generation) return;
        if (this.autoplays(autoplay)) void el.play().catch(() => undefined);
      }
    }
    this.pausedStart(this.autoplays(autoplay));
  }

  /** Every autoplay a load starts gives way to a karaoke hold. */
  private autoplays(autoplay: boolean): boolean {
    return autoplay && this._karaokeHold() === null;
  }

  /** A paused start fires no play event, yet its owner must beat like any paused player or the session parks. */
  private pausedStart(autoplay: boolean): void {
    if (!autoplay) this.onPlayState(false);
  }

  /** False once the user seeks: the resume point still waiting for metadata must not undo it. */
  private resumeSeek = true;

  private native(el: HTMLAudioElement): boolean {
    // Tizen's WebView answers "maybe" for HLS yet its <audio> fails on it.
    return typeof MediaSource === 'undefined' && el.canPlayType('application/vnd.apple.mpegurl') !== '';
  }

  private startAt(el: HTMLAudioElement, seconds: number, autoplay: boolean): void {
    this.resumeSeek = true;
    this.startAbort?.abort();
    const abort = (this.startAbort = new AbortController());
    el.addEventListener(
      'loadedmetadata',
      () => {
        // Chromium below 90 (older TVs) ignores the `signal` option.
        if (abort.signal.aborted) return;
        if (seconds > 0 && this.resumeSeek) el.currentTime = seconds;
        if (this.autoplays(autoplay)) void el.play().catch(() => undefined);
      },
      { once: true, signal: abort.signal },
    );
  }

  private async attachHls(el: HTMLAudioElement, url: string, position: number): Promise<void> {
    const generation = this.generation;
    const shaka = (await import('shaka-player')).default;
    shaka.polyfill.installAll();
    if (generation !== this.generation) return;
    const player = new shaka.Player();
    // Held before attaching, so a newer start destroys it.
    this.hls = player;
    await player.attach(el);
    player.addEventListener('error', (e) => {
      const { detail } = e as unknown as { detail: { severity: number } };
      if (this.hls !== player || detail.severity !== shaka.util.Error.Severity.CRITICAL) return;
      el.pause();
      this.onError();
    });
    await player.load(url, position > 0 ? position : undefined);
  }

  private onTime(el: HTMLAudioElement): void {
    const part = this.parts[this.partIndex];
    if (!part) return;
    const position = part.offset + el.currentTime;
    this._position.set(position);
    const sleep = this._sleep();
    if (sleep?.kind === 'chapter' && position >= sleep.end - 0.3) this.fireSleep();
    const next = this.parts[this.partIndex + 1];
    if (next && !this.singlePipeline && this.preloaded !== this.partIndex + 1 && part.duration - el.currentTime < PRELOAD_S) {
      this.preloaded = this.partIndex + 1;
      const standby = this.els[1 - this.current];
      standby.src = next.url;
      standby.load();
    }
    this.preloadNear(position);
    this.maybeFade(position);
    const now = Date.now();
    if (now - this.lastPositionState > POSITION_STATE_MS) {
      this.lastPositionState = now;
      this.updatePositionState();
    }
  }

  private onPlayState(playing: boolean): void {
    this._playing.set(playing);
    if (playing) this.markStarting(false);
    // Paused too while online: a silent owner is parked, and a parked owner is never told of a takeover.
    clearInterval(this.beatTimer);
    this.beatTimer = setInterval(() => {
      if (playing || this.network.isOnline()) this.beat();
    }, BEAT_MS);
    if (!this.nativeAudio && 'mediaSession' in navigator) navigator.mediaSession.playbackState = playing ? 'playing' : 'paused';
  }

  /** Next part on the standby element (already buffered when preloaded), else the next volume of the queue. */
  private async onEnded(): Promise<void> {
    if (this._musicMode()) return this.onMusicEnded();
    const next = this.parts[this.partIndex + 1];
    if (next) {
      const el = this.els[this.current];
      const standby = this.els[1 - this.current];
      this.current = 1 - this.current;
      this.partIndex++;
      this.preloaded = -1;
      standby.playbackRate = this.rate();
      if (!standby.src.endsWith(next.url)) standby.src = next.url;
      standby.currentTime = 0;
      void standby.play().catch(() => undefined);
      el.removeAttribute('src');
      return;
    }
    this._playing.set(false);
    this._position.set(this._duration());
    this.beat();
    await this.playNextVolume();
  }

  private async playNextVolume(): Promise<void> {
    const track = this._track();
    if (!track || !this.access.allows().queue || !this.bookQueue.autoplay() || this.bookQueue.current()?.mediaId !== track.mediaId) return;
    const next = this.bookQueue.advance();
    if (!next) return;
    try {
      const req = await this.audioItemRequest(next.mediaId);
      if (req) await this.play(req);
    } catch {
      // The failed request already toasted.
    }
  }

  private userLevel(): number {
    return this._muted() ? 0 : this.volume();
  }

  /** Web elements only: a native or cast output keeps its own volume. */
  private volumeReport() {
    const supportsVolume = !this.nativeOn && !this.castOut.active();
    return { supportsVolume, ...(supportsVolume && { volume: this.volume(), muted: this._muted() }) };
  }

  /** `exact` is false when the queue's current track is unavailable and `index` lands on a later one; `tracks` is empty when none follows. */
  private async queueOf(q: WireQueue): Promise<{ tracks: MusicTrackRequest[]; index: number; exact: boolean }> {
    const aligned = alignTrackRows(q.itemIds, await this.music.trackRequests(q.itemIds));
    const found = aligned.findIndex((a) => a.wireIndex >= q.index);
    // Nothing at or after the sender's current track: no queue, rather than a restart from the first.
    if (found < 0) return { tracks: [], index: 0, exact: false };
    return { tracks: aligned.map((a) => a.row), index: found, exact: aligned[found].wireIndex === q.index };
  }

  /** Opens a remote queue where the sender left it, from the start of the next track when the current one is unavailable;
   * the order is the sender's, never reshuffled. False when nothing was loaded. */
  private async startQueue(q: WireQueue, shuffle: boolean, repeat: Repeat, startAt: number, autoplay: boolean, toCast = autoplay): Promise<boolean> {
    if (this.blockedByParty()) return false;
    const generation = ++this.generation;
    const { tracks, index, exact } = await this.queueOf(q);
    if (generation !== this.generation || !tracks.length || this.blockedByParty()) return false;
    this.mq.adopt(tracks, index, shuffle);
    this.mq.repeat = repeat;
    this.syncQueue();
    return this.startMusic(this.mq.current!, autoplay, exact ? startAt : 0, toCast);
  }

  /** `load` of an audio family: an album queue, the audio edition of a book or a podcast episode; false when nothing was loaded. */
  async loadFromRemote(cmd: Pick<RemoteCommand, 'kind' | 'mediaId' | 'itemId' | 'queue' | 'shuffle' | 'repeat' | 'positionSeconds' | 'paused'>): Promise<boolean> {
    const startAt = cmd.positionSeconds ?? 0;
    const autoplay = cmd.paused !== true;
    if (cmd.kind === 'album' && cmd.queue?.itemIds.length) {
      return this.startQueue(cmd.queue, cmd.shuffle ?? false, cmd.repeat ?? 'off', startAt, autoplay);
    }
    if (!cmd.itemId || this.blockedByParty()) return false;
    const generation = ++this.generation;
    const req = cmd.kind === 'album' ? null : cmd.mediaId ? await this.audioItemRequest(cmd.mediaId, cmd.itemId) : null;
    if (generation !== this.generation) return false;
    if (req) return this.play(req, { startAt, paused: !autoplay });
    return this.startQueue({ itemIds: [cmd.itemId], index: 0 }, false, 'off', startAt, autoplay);
  }

  /** "Play here" on a session of another device: its queue and its position now. */
  private async resumeSession(s: AccountSession, positionSeconds: number): Promise<void> {
    const paused = s.state === 'paused';
    const itemIds = s.queue?.itemIds ?? [s.item.id];
    let loaded: boolean;
    if (s.item.kind === 'album') {
      const q = s.queue ?? { itemIds, index: 0, shuffle: false, repeat: 'off' as const };
      // A receiver this device casts to takes it, paused or not.
      loaded = await this.startQueue(q, q.shuffle, q.repeat, positionSeconds, !paused, true);
    } else {
      const req = await this.audioItemRequest(s.item.mediaId, s.item.id);
      loaded = !!req && (await this.play(req, { startAt: positionSeconds, paused }));
    }
    if (loaded) this.fullPlayer.handTo('audio', false);
  }

  /** Commands of a controller for the playback this device holds; a `load` goes through the loader. */
  private async applyRemote(cmd: RemoteCommand): Promise<void> {
    if (!this._track() || this.blockedByParty()) return;
    const music = this._musicMode();
    const wasPlaying = this._playing();
    const shown = this.published();
    switch (cmd.action) {
      case 'play':
        this.playLoaded();
        break;
      case 'pause':
        this.pause();
        break;
      case 'playpause':
        this.toggle();
        break;
      case 'seek':
        if (cmd.positionSeconds !== undefined) await this.seek(cmd.positionSeconds);
        break;
      case 'next':
        this.next();
        break;
      case 'prev':
        this.previous(false);
        break;
      case 'stop':
        this.remote.markApplied(cmd.cmdId);
        await this.close();
        return;
      case 'volume':
        if (cmd.level !== undefined) this.setLevel(cmd.level, this._muted());
        break;
      case 'mute':
        this.setLevel(this.volume(), cmd.muted ?? !this._muted());
        break;
      case 'shuffle':
        if (music) this.setShuffle(cmd.shuffle ?? !this.mq.shuffle);
        break;
      case 'repeat':
        if (music) this.setRepeat(cmd.repeat ?? this.mq.repeat);
        break;
      case 'enqueue':
        if (music && cmd.itemIds?.length && cmd.where) this.enqueueTracks(await this.music.trackRequests(cmd.itemIds), cmd.where);
        break;
      case 'queue':
        if (music && cmd.queue) await this.replaceQueue(cmd.queue, cmd.shuffle ?? this.mq.shuffle);
        break;
      case 'karaoke':
        if (music) await this.applyKaraoke(cmd);
        break;
      default:
        return;
    }
    this.remote.markApplied(cmd.cmdId);
    // A real play or pause beats on the element's event, a change of what observers see on its own effect, both with this
    // ack: a beat now would report the old state or repeat that one.
    const flips = cmd.action === 'playpause' || (cmd.action === 'play' && !wasPlaying) || (cmd.action === 'pause' && wasPlaying);
    if (!flips && this.published() === shown) this.beat();
  }

  /** Pitch first: it reopens the track and resets the mix, so a mix sent with it applies after. */
  private async applyKaraoke(cmd: RemoteCommand): Promise<void> {
    if (cmd.pitch !== undefined) await this.setPitch(cmd.pitch);
    if (cmd.stemMode !== undefined) this.setStemMode(cmd.stemMode);
    if (cmd.stage !== undefined) this.setKaraokeStage(cmd.stage);
    if (cmd.level !== undefined) this.setVocalLevel(cmd.level);
  }

  private setLevel(level: number, muted: boolean): void {
    this.level.set(Math.min(1, Math.max(0, level)));
    this._muted.set(muted);
    this.applyGains();
  }

  /** Web elements only: a native player or a cast keeps its own level. */
  readonly canSetVolume = computed(() => !this.nativeAudio && !this.castOut.active());

  setVolume(level: number): void {
    this.setLevel(level, false);
    this.reportSettled();
  }

  /** At level 0 the button restores a level instead of toggling a mute nobody hears. */
  toggleMute(): void {
    if (this.volume() === 0) this.setLevel(0.5, false);
    else this.setLevel(this.volume(), !this._muted());
    this.reportSettled();
  }

  /** A dragged slider (volume, vocal level) reports its level once it settles, not on every step. */
  private reportSettled(): void {
    clearTimeout(this.settleBeat);
    this.settleBeat = setTimeout(() => this.beat(), 300);
  }

  /** Swaps the queue under the running track; another current track starts it. */
  private async replaceQueue(q: WireQueue, shuffle: boolean): Promise<void> {
    const { tracks, index } = await this.queueOf(q);
    if (!tracks.length) return;
    if (tracks.length === this.mq.tracks.length && tracks.every((t, i) => t.itemId === this.mq.tracks[i].itemId)) {
      this.playQueueAt(index);
      return;
    }
    if (tracks[index].itemId !== this.mq.current?.itemId) {
      this.mq.adopt(tracks, index, shuffle);
      this.syncQueue();
      await this.startMusic(this.mq.current!);
      return;
    }
    this.mq.adopt(tracks, index, shuffle);
    this.dropPreload();
    this.syncQueue();
    this.pushQueue();
  }

  /** The request of an item of an audio edition, a book's audiobook or a podcast episode; null when it has no file. */
  private async audioItemRequest(mediaId: number, itemId?: number): Promise<AudioRequest | null> {
    const media = await this.mediaService.getOne(mediaId);
    const podcast = asPodcastMedia(media);
    if (podcast) {
      const episode = podcast.podcast.episodes.find((e) => e.hasFile && (!itemId || e.itemId === itemId));
      return episode ? episodeRequest(podcast, episode) : null;
    }
    const book = asBookMedia(media)?.book;
    const edition = book?.editions.find((e) => e.family === 'audio' && e.hasFile && e.itemId != null && (!itemId || e.itemId === itemId));
    if (!book || !edition?.itemId) return null;
    return {
      mediaId,
      itemId: edition.itemId,
      title: media.title,
      artist: book.authors.map((a) => a.name).join(', '),
      coverUrl: edition.coverUrl ?? media.posterUrl,
    };
  }

  private onError(): void {
    this._playing.set(false);
    this._loading.set(false);
    this.markStarting(false);
    if (this.info?.playMethod === 'DirectPlay' && this._musicMode()) void this.reopenTranscoded();
    else this.broken = true;
  }

  private markBroken(): void {
    this.broken = true;
    this._playing.set(false);
  }

  /** A new session at the same position. */
  private async reopen(): Promise<void> {
    const position = this._position();
    if (this._musicMode()) {
      const req = this.mq.current;
      if (req) await this.startMusic(req, true, position);
      return;
    }
    const req = this._track();
    if (!req) return;
    // play() only toggles an item that still has its info.
    this.info = null;
    await this.play(req, { startAt: position, keepOnFailure: true });
  }

  /** The buffered source failed: the end of the current one opens it afresh. */
  private onStandbyError(el: HTMLAudioElement): void {
    if (!this.pre) return void el.removeAttribute('src');
    const tried = this.preTried;
    this.dropPreload();
    this.preTried = tried;
  }

  /** A play or pause key: a party hears it as a toggle, and only when it changes something. */
  private setPlaying(want: boolean): void {
    if (want === this._playing()) return;
    if (this.routed({ type: 'toggle' })) return;
    if (want) this.playLoaded();
    else this.pause();
  }

  private fireSleep(): void {
    this.setSleep(null);
    this.pause();
  }

  private body() {
    const track = this._track();
    const info = this.info;
    if (!track || !info) return null;
    return {
      mediaId: track.mediaId,
      payload: {
        positionSeconds: this._position(),
        durationSeconds: this._duration(),
        mediaFileId: info.mediaFileId,
        itemId: track.itemId,
        sessionId: this.sessionId,
        // A start in flight reports playing: a skip never shows as a pause elsewhere.
        state: this.uiPlaying() ? ('playing' as const) : ('paused' as const),
        hasNext: this._musicMode() && this.neighbour(1) !== null,
        playbackRate: this.effectiveRate(),
        ...(this._musicMode() && { stemMode: this._stemMode(), vocalLevel: this._vocalLevel(), pitch: this._pitch(), stemsAvailable: this._stemsAvailable(), karaokeStage: this.karaokeStage(), karaokeHold: this.karaokeHold(), canShiftKey: this.canShiftKey() }),
        ...this.volumeReport(),
        ...(this.castOut.active() && { castDevice: this.castOut.deviceName() ?? undefined }),
      } satisfies BeatBody,
    } as { mediaId: number; payload: BeatBody };
  }

  /** A beat the server does not take is kept, and replayed once it answers. */
  private beat(final = false): void {
    const b = this.body();
    if (!b) return;
    const { positionSeconds, durationSeconds, mediaFileId, itemId } = b.payload;
    // The closing beat belongs to the ended session: a queue adopted for the next one must not ride on it.
    const queue = final || this.queueAhead() ? null : this.queueToSend();
    if (queue) b.payload.queue = queue;
    const ack = this.remote.lastAppliedCmdId();
    if (ack) b.payload.lastCmdId = ack;
    const saved = { mediaId: b.mediaId, mediaFileId, itemId, positionSeconds, durationSeconds, updatedAt: this.sync.now() };
    const keep = !this._musicMode();
    const owner = this.sync.owner();
    // A source without history writes its own position, offline too.
    if (owner !== null && !this.network.isOnline()) return keep ? void this.sync.queue(saved) : undefined;
    this.access
      .writePosition(b.mediaId, b.payload)
      .then((r) => {
        const sid = b.payload.sessionId;
        if (sid && !r?.superseded && !this.retiring.includes(sid)) this.stopRetired();
        if (lostCurrentSession(r, b.payload.sessionId, this.sessionId)) this.sessionId = undefined;
        if (r?.superseded && b.payload.sessionId) void this.sessionSync.handleSuperseded(b.payload.sessionId);
        if (keep) this.sync.record(saved, owner);
      })
      .catch(() => {
        if (queue) this.queueSent = null;
        if (keep) this.sync.queue(saved, owner);
      });
  }

  /** A skip moves the queue before the next track loads: until it does, no beat reports the new index against the old track. */
  private queueAhead(): boolean {
    return this._musicMode() && this._queue()[this._queueIndex()]?.itemId !== this._track()?.itemId;
  }

  /** Stops the sessions of earlier items; until the next one beats, stopping them would park the account session between tracks. */
  private stopRetired(): void {
    for (const sid of this.retiring.splice(0)) void this.streaming.stopSession(sid).catch(() => undefined);
  }

  /** What the last beat carried: the queue goes out on the first beat of a session and when it changes. */
  private queueSent: string | null = null;

  /** The queue as the wire carries it: at most 500 ids around the current track, index rebased. */
  private wireQueue(): NonNullable<BeatBody['queue']> | null {
    const ids = this.mq.tracks.map((t) => t.itemId);
    if (!ids.length) return null;
    const start = Math.max(0, Math.min(this.mq.index - WIRE_QUEUE_MAX / 2, ids.length - WIRE_QUEUE_MAX));
    return {
      itemIds: ids.slice(start, start + WIRE_QUEUE_MAX),
      index: this.mq.index - start,
      shuffle: this.mq.shuffle,
      repeat: this.mq.repeat,
      fadeOut: this.fadeOut(),
    };
  }

  private queueToSend(): BeatBody['queue'] | null {
    if (!this._musicMode()) return null;
    const value = this.wireQueue();
    if (!value) return null;
    const key = `${this.sessionId}:${JSON.stringify(value)}`;
    if (key === this.queueSent) return null;
    this.queueSent = key;
    return value;
  }

  /** Home, input switch and standby freeze JS on Tizen and webOS: stop and bank the position first, resume stays manual. */
  private onTvHidden(): void {
    if (document.visibilityState !== 'hidden') return;
    if (!this.castOut.active()) this.pause();
    this.beatOnExit(true);
  }

  /** An unloading page ends its session, so the server parks it now and a reload finds it parked, not owned by a dead tab. */
  private beatOnExit(persisted = false): void {
    const b = this.body();
    if (!b) return;
    void this.access.writePositionOnExit(b.mediaId, { ...b.payload, sessionId: undefined });
    // Native music and a cast keep playing across a WebView reload.
    if (persisted) return;
    const sids = [...this.retiring.splice(0), ...(this.sessionId && !this.castOut.active() && !(this.nativeOn && this._musicMode()) ? [this.sessionId] : [])];
    for (const sid of sids) {
      const stop = this.streaming.stopSessionRequest(sid);
      void fetch(stop.url, stop.init).catch(() => undefined);
    }
  }

  /** Saves the position and tears the current item down; `next` when another item follows, which the session plays on into. */
  private async teardown(next = false): Promise<void> {
    this.endFade();
    clearInterval(this.beatTimer);
    const el = this.el();
    if ((el || this.castOut.active() || this.nativeOn) && this.info) {
      if (!next) this._playing.set(false);
      this.beat(true);
    }
    this.dropPreload();
    this.dropStems();
    this.startAbort?.abort();
    this.broken = false;
    const hls = this.hls;
    this.hls = null;
    // Chained: a second start waits for the player still detaching from the element.
    this.destroying = this.destroying.then(() => hls?.destroy()).catch(() => undefined);
    await this.destroying;
    for (const e of this.els) {
      e.pause();
      e.removeAttribute('src');
      e.load();
    }
    // The native player ends the sessions of the tracks it resolved itself.
    if (this.sessionId && !(this.nativeOn && this._musicMode())) this.retiring.push(this.sessionId);
    this.sessionId = undefined;
    this.info = null;
    this.nativeOn = false;
    this.nativeReady = false;
    this.parts = [];
    this.partIndex = 0;
    this.current = 0;
    this.castOut.release();
    this.autoplayPending = null;
    this.outputPlaying = null;
    this.outputItem = null;
    this._playing.set(false);
    this._ended.set(false);
    this._buffering.set(false);
  }

  private onMediaKey(e: KeyboardEvent): void {
    if (!this.active()) return;
    const action = mediaKeyAction(e);
    if (!action) return;
    e.preventDefault();
    if (action === 'toggle') this.toggle();
    else if (action === 'play') this.setPlaying(true);
    else if (action === 'pause') this.setPlaying(false);
    else if (action === 'stop') void this.close();
    else if (this._musicMode()) action === 'forward' ? this.next() : this.previous();
    else this.skip(action === 'forward' ? this.skipForward() : -this.skipBack());
  }

  private setupMediaSession(req: AudioRequest): void {
    if (this.nativeAudio || !('mediaSession' in navigator)) return;
    const ms = navigator.mediaSession;
    const art = req.coverUrl ? new URL(this.images.resolve(req.coverUrl, 'medium'), document.baseURI).href : null;
    ms.metadata = new MediaMetadata({
      title: req.title,
      artist: req.artist ?? '',
      album: req.album ?? '',
      artwork: art ? [{ src: art }] : [],
    });
    const on = (a: MediaSessionAction, fn: MediaSessionActionHandler) => {
      try {
        ms.setActionHandler(a, fn);
      } catch {
        // An action this browser does not know.
      }
    };
    on('play', () => this.setPlaying(true));
    on('pause', () => this.setPlaying(false));
    on('stop', () => void this.close());
    on('seekbackward', (d) => this.skip(-(d.seekOffset ?? this.skipBack())));
    on('seekforward', (d) => this.skip(d.seekOffset ?? this.skipForward()));
    on('seekto', (d) => void this.seek(d.seekTime ?? 0));
    on('previoustrack', () => this.previous());
    on('nexttrack', () => this.next());
  }

  private updatePositionState(): void {
    if (this.nativeAudio || !('mediaSession' in navigator) || !this._duration()) return;
    try {
      const end = Math.max(0, this._duration() - this.fadeOut());
      navigator.mediaSession.setPositionState({
        duration: end,
        position: Math.min(this._position(), end),
        playbackRate: this.rate(),
      });
    } catch {
      // A position beyond the declared duration.
    }
  }

  private clearMediaSession(): void {
    if (this.nativeAudio || !('mediaSession' in navigator)) return;
    navigator.mediaSession.metadata = null;
    navigator.mediaSession.playbackState = 'none';
  }

  // ---- native player (Capacitor) ----

  private async attachNative(): Promise<void> {
    const n = this.nativeEngine!;
    void n.addListener('state', (e) => this.onNativeState(e));
    void n.addListener('position', (e) => this.onNativePosition(e));
    void n.addListener('track', (e) => this.onNativeTrack(e));
    void n.addListener('queue', (e) => this.onNativeQueue(e));
    void n.addListener('command', (e) => this.onNativeCommand(e));
    void n.addListener('stems', (e) => {
      if (e.state === 'failed') this.onStemsFailed();
    });
    void n.addListener('error', () => this.onError());
    void n.addListener('refresh', () => void this.auth.refreshAccessToken());
    await this.deviceProfile.whenNativeProbed();
    await n.configure({ deviceProfile: JSON.stringify(this.deviceProfile.getProfile()) });
    this.pushGain();
    await n.attach();
  }

  private pushGain(): void {
    void this.nativeAudio?.setGain({ mode: this.replayGain(), preamp: this.preamp(), duck: this.duck, crossfade: this.crossfade(), stage: !!this._stageMix() }).catch(() => undefined);
  }

  private setNativeRate(rate: number): void {
    if (!this.nativeOn) return;
    this.nativeRate = rate;
    void this.nativeAudio!.setRate({ rate });
  }

  private pushQueue(): void {
    if (!this.nativeOn || !this._musicMode()) return;
    const { tracks, index, shuffle, order } = this.mq;
    // The native player keeps the current entry playing at its new index: no track event marks the move.
    this.nativeIndex = index;
    this.pushed = this.pushed.then(async () => this.nativeAudio?.updateQueue({ tracks: await this.nativeTracks(tracks), index, shuffle, order })).catch(() => undefined);
  }

  /** Pushes land in the order they were made, whatever the time each one took to resolve its files. */
  private pushed: Promise<unknown> = Promise.resolve();

  /** The queue for the native player: a downloaded track carries the file to play, the others are resolved by native. */
  private async nativeTracks(tracks: readonly MusicTrackRequest[]): Promise<NativeAudioTrackRequest[]> {
    return Promise.all(
      tracks.map(async (t) => {
        const local = await this.localParts(t.itemId);
        return local ? { ...t, localUrl: local.parts[0].url } : { ...t };
      }),
    );
  }

  private async startNative(autoplay: boolean, startAt = 0): Promise<void> {
    const n = this.nativeAudio!;
    this.nativeOn = true;
    this.nativeIndex = this.mq.index;
    this.nativeEnded = false;
    this.nativeRate = this.playRate();
    this.pushGain();
    await n.setRate({ rate: this.nativeRate });
    await n.setRepeat({ mode: this.mq.repeat });
    const { tracks, index, shuffle, order } = this.mq;
    const play = this.autoplays(autoplay);
    this.autoplayPending = play ? (this.mq.current?.itemId ?? null) : null;
    await n.setQueue({ tracks: await this.nativeTracks(tracks), index, shuffle, order, autoplay: play, ...(startAt > 0 && { startAt }) });
    this.pausedStart(play);
    void this.refreshStems();
  }

  /** The parts of an audiobook, played back to back from `local` seconds into part `index`. */
  private async loadNativeParts(index: number, local: number, autoplay: boolean): Promise<void> {
    const req = this._track()!;
    this.partIndex = index;
    this.nativeOn = true;
    this.nativeEnded = false;
    this.nativeRate = this.rate();
    await this.nativeAudio!.loadParts({
      parts: this.parts.map((p) => ({ url: p.url })),
      index,
      startAt: local,
      autoplay,
      rate: this.rate(),
      title: req.title,
      artist: req.artist,
      album: req.album,
      artworkUrl: req.coverUrl ? new URL(this.images.resolve(req.coverUrl, 'medium'), document.baseURI).href : null,
      book: this.info
        ? {
            mediaId: req.mediaId,
            itemId: req.itemId,
            mediaFileId: this.info.mediaFileId,
            sessionId: this.sessionId,
            durationSeconds: this._duration(),
            offsets: this.parts.map((p) => p.offset),
          }
        : undefined,
    });
  }

  private onNativeState(s: NativeAudioState): void {
    if (!this.nativeOn) return;
    this.nativeReady = s.ready;
    this._buffering.set(s.buffering);
    // Buffering on its way to play (a skip, a seek) is still playing: no pause flickers out.
    const playing = s.playing || (s.playWhenReady && s.buffering);
    // The hold marks the player paused itself: a native report that changes is never filtered out.
    if (playing !== this._playing() || playing !== this.outputPlaying || this.autoplayPending !== null) this.onOutputPlayState(playing, s.playWhenReady);
    if (!s.ended) this.nativeEnded = false;
    else if (!this.nativeEnded) {
      this.nativeEnded = true;
      this.onNativeEnded();
    }
  }

  /** The queue or the last part ran out: a party's track waits for the server, a book moves to its next volume. */
  private onNativeEnded(): void {
    if (this._musicMode() && this.routed({ type: 'drives' })) this._ended.set(true);
    else if (this._musicMode()) this.endStage();
    this._playing.set(false);
    this._position.set(this._duration());
    this.beat();
    if (!this._musicMode()) void this.playNextVolume();
  }

  private onNativePosition(p: NativeAudioPosition): void {
    if (!this.nativeOn) return;
    let position = p.position;
    if (this._musicMode()) {
      if (p.index !== this.mq.index) return;
      if (p.duration > 0 && p.duration !== this._duration()) this._duration.set(p.duration);
    } else {
      const part = this.parts[p.index];
      if (!part) return;
      this.partIndex = p.index;
      position += part.offset;
    }
    const now = Date.now();
    // Native emits positions only while playing: after a pause the gap is not a seek.
    const continuous = this._playing() && this.positionAt > 0 && now - this.positionAt < NATIVE_POSITION_GAP_MS;
    const elapsed = continuous ? ((now - this.positionAt) / 1000) * this.rate() : 0;
    const expected = this._position() + elapsed;
    this.positionAt = now;
    this._position.set(position);
    if (continuous && Math.abs(position - expected) > SEEK_JUMP_S && this.info) this.beat();
    const sleep = this._sleep();
    if (sleep?.kind === 'chapter' && position >= sleep.end - 0.3) this.fireSleep();
  }

  private onNativeTrack(e: NativeAudioTrack): void {
    if (!this.nativeOn) return;
    if (!this._musicMode()) {
      if (this.parts[e.index]) this.partIndex = e.index;
      return;
    }
    if (e.index !== this.mq.index) {
      if (!this.mq.playAt(e.index)) return;
      this.syncQueue();
    }
    const cur = this.mq.current;
    if (!cur) return;
    this.outputItem = cur.itemId;
    if (e.index !== this.nativeIndex || this._track()?.itemId !== cur.itemId) {
      this.nativeIndex = e.index;
      this._position.set(this._duration());
      this.beat();
      this.dropHold();
      this.restoreStageMix();
      this._track.set(this.audioOf(cur));
      this._duration.set(cur.durationSeconds ?? 0);
      this._position.set(0);
      this._ended.set(false);
      this.info = null;
      this.sessionId = undefined;
      this.dropStems();
      void this.refreshStems();
    }
    if (e.mediaFileId && e.itemId === cur.itemId && !this.info) {
      this.info = { playMethod: 'DirectPlay', mediaFileId: e.mediaFileId, sessionId: e.sessionId } as PlaybackInfoResponse;
      this.sessionId = e.sessionId;
    }
  }

  /** The native player's queue (a car built it, the web layer attached late, or a remote reordered it): the web queue follows it. */
  private onNativeQueue(e: NativeAudioQueue): void {
    if (!e.tracks.length || this.blockedByParty()) return;
    if (this.nativeOn && this._musicMode() && e.tracks[e.index]?.itemId === this.mq.current?.itemId) {
      // The track this layer follows plays on: only the order and the modes change.
      this.mq.adopt(e.tracks, e.index, e.shuffle, e.order);
      this.mq.repeat = e.repeat;
      this.nativeIndex = e.index;
      this.syncQueue();
      return;
    }
    this.nativeOn = true;
    this.nativeEnded = false;
    this.nativeIndex = -1;
    this.parts = [];
    this.info = null;
    this._musicMode.set(true);
    this.mq.adopt(e.tracks, e.index, e.shuffle, e.order);
    this.mq.repeat = e.repeat;
    this.syncQueue();
    this._track.set(this.audioOf(this.mq.current!));
    this._chapters.set([]);
    this._bookmarks.set([]);
  }

  private onNativeCommand(c: NativeAudioCommand): void {
    if (c.command === 'play') this.setPlaying(true);
    else if (c.command === 'pause') this.setPlaying(false);
    else if (c.command === 'next') this.next();
    else if (c.command === 'previous') this.previous();
    else void this.seek(c.value);
  }

  private readPrefs(): Prefs {
    const base: Prefs = { rate: 1, skipBack: 15, skipForward: 30, replayGain: 'track', preamp: 0, crossfade: 0 };
    try {
      const raw = localStorage.getItem(PREFS_KEY);
      const saved = raw ? (JSON.parse(raw) as Partial<Prefs>) : {};
      return {
        rate: SPEEDS.includes(saved.rate ?? 0) ? saved.rate! : base.rate,
        skipBack: SKIP_STEPS.includes(saved.skipBack ?? 0) ? saved.skipBack! : base.skipBack,
        skipForward: SKIP_STEPS.includes(saved.skipForward ?? 0) ? saved.skipForward! : base.skipForward,
        replayGain: REPLAY_GAINS.includes(saved.replayGain!) ? saved.replayGain! : base.replayGain,
        preamp: PREAMP_STEPS.includes(saved.preamp ?? NaN) ? saved.preamp! : base.preamp,
        crossfade: Number.isInteger(saved.crossfade) && saved.crossfade! >= 0 && saved.crossfade! <= CROSSFADE_MAX_S ? saved.crossfade! : base.crossfade,
      };
    } catch {
      return base;
    }
  }

  private updatePrefs(patch: Partial<Prefs>): void {
    this._prefs.update((p) => ({ ...p, ...patch }));
    try {
      localStorage.setItem(PREFS_KEY, JSON.stringify(this._prefs()));
    } catch {
      // Storage unavailable: the choice lasts for the session.
    }
  }

  private bookmarksKey(): string {
    return `${BOOKMARKS_KEY}::${this.access.storageSuffix()}`;
  }

  private readBookmarks(itemId: number): AudioBookmark[] {
    try {
      const all = JSON.parse(localStorage.getItem(this.bookmarksKey()) ?? '{}') as Record<string, AudioBookmark[]>;
      return all[itemId] ?? [];
    } catch {
      return [];
    }
  }

  private saveBookmarks(itemId: number, list: AudioBookmark[]): void {
    this._bookmarks.set(list);
    if (!this.access.canPersist()) return;
    try {
      const all = JSON.parse(localStorage.getItem(this.bookmarksKey()) ?? '{}') as Record<string, AudioBookmark[]>;
      if (list.length) all[itemId] = list;
      else delete all[itemId];
      localStorage.setItem(this.bookmarksKey(), JSON.stringify(all));
    } catch {
      // Storage unavailable: the bookmarks last for the session.
    }
  }
}


function sameOrigin(url: string): boolean {
  try {
    return new URL(url, document.baseURI).origin === location.origin;
  } catch {
    return false;
  }
}
