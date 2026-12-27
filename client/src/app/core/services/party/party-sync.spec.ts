import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { Router } from '@angular/router';
import { TranslateService } from '@ngx-translate/core';
import { Subject } from 'rxjs';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { CastService } from '../cast.service';
import { CastPlayerService } from '../cast-player.service';
import { CastPlaybackTarget } from '../cast-playback-target';
import { DeviceService } from '../device.service';
import { ClockService } from '../party/clock.service';
import { VoiceService } from '../party/voice.service';
import { PartyService } from '../party/party.service';
import { PlayerStateService } from '../player-state.service';
import { MediaService } from '../api/media.service';
import { PlayerSettingsService } from '../player-settings.service';
import { PlaybackSession } from '../playback/playback-session';
import { MusicCastOutput } from '../audio-player/music-cast-output';
import { RemoteService } from '../remote.service';
import { SessionSyncService } from '../session-sync.service';
import { RemotePlaybackTarget } from '../remote-playback-target';
import { ToastService } from '../toast.service';
import { LocalPlaybackOutput, type LocalOutputHost } from '../../../features/player/local-playback-output';
import { PartySync, type PartyHost } from './party-sync';
import { MusicApiService } from '../api/music-api.service';
import { AudioPartyHost } from './audio-party-host';
import { PlaybackQueueService } from '../playback-queue.service';

function setup(opts: { canControl?: boolean; urlParty?: string; joined?: number; resumes?: boolean; film?: boolean; opens?: boolean } = {}) {
  const closed = new Subject<void>();
  const party = {
    active: signal(true),
    party: signal(opts.joined != null ? { id: opts.joined } : null),
    resume: vi.fn().mockResolvedValue(opts.resumes ?? true),
    live: signal<unknown>(null),
    canControl: signal(opts.canControl ?? true),
    isHost: signal(false),
    closed,
    sendIntent: vi.fn().mockResolvedValue(undefined),
    reportStatus: vi.fn(),
    leave: vi.fn(),
    openPlayer: vi.fn(),
    drives: signal(true),
    programme: signal<unknown[]>([]),
    setProgramme: vi.fn().mockResolvedValue(true),
    addToProgramme: vi.fn().mockResolvedValue(true),
    removeFromProgramme: vi.fn().mockResolvedValue(undefined),
    leaveOrEnd: vi.fn().mockResolvedValue(true),
  };
  const cast = {
    nextRequested$: new Subject<void>(),
    sendFliks: vi.fn(),
    isConnected: signal(false),
    resumedState: signal(null),
    isPaused: signal(true),
    buffering: signal(false),
    ended: signal(false),
    currentTime: signal(0),
    duration: signal(100),
    seek: vi.fn(),
    play: vi.fn(),
    pause: vi.fn(),
  };
  const queue = {
    items: () =>
      opts.film
        ? []
        : [
            { mediaId: 1, mediaFileId: 10, episodeId: 100, title: '' },
            { mediaId: 1, mediaFileId: 11, episodeId: 101, title: '' },
          ],
    index: () => 0,
    start: vi.fn(),
    source: () => null as string | null,
    sourceId: () => null as number | null,
    upNextFor: () => null,
    autoplayNext: () => false,
    itemStartsUnloaded: vi.fn(async () => {}),
  };
  const openItem = vi.fn().mockResolvedValue(opts.opens ?? true);
  const audio = {
    router: null as unknown as (c: { type: string }) => boolean,
    openItem: vi.fn().mockResolvedValue(true),
    requests: vi.fn().mockResolvedValue([]),
    adopt: vi.fn(),
    rowAt: vi.fn(),
    onBack: vi.fn(),
    engine: () => ({ volume: 1, supportsVolume: true }),
    urlPartyId: () => 0,
    releasePlayback: vi.fn(),
    showControls: vi.fn(),
    output: () => audio.playable,
    playable: {
      ready: () => true,
      item: () => ({ mediaId: -1, episodeId: undefined }),
      paused: () => true,
      uiPaused: signal(true),
      buffering: signal(false),
      ended: signal(false),
      seekLocked: signal(false),
      position: () => 0,
      seek: vi.fn(),
      play: vi.fn(),
      pause: vi.fn().mockResolvedValue(undefined),
      sync: { slackS: 0.5 },
    },
  };
  const toast = { info: vi.fn(), error: vi.fn() };
  const router = { navigate: vi.fn(), navigateByUrl: vi.fn() };
  TestBed.configureTestingModule({
    providers: [
      PartySync,
      { provide: AudioPartyHost, useValue: audio },
      PlayerStateService,
      { provide: PartyService, useValue: party },
      { provide: ClockService, useValue: { serverNow: () => Date.now(), rttMs: signal(0) } },
      { provide: PlaybackQueueService, useValue: queue },
      { provide: VoiceService, useValue: { duck: signal(false), othersSpeaking: signal(false), joined: signal(false) } },
      { provide: CastService, useValue: cast },
      { provide: MusicCastOutput, useValue: { hasMedia: signal(false), active: signal(false) } },
      { provide: CastPlayerService, useValue: { loads: signal(0), timeline: signal({ intro: null, outro: null, chapters: [], edl: [] }), mediaFileId: signal(10), hasMedia: signal(true), reloading: signal(false), mediaId: signal(1), episodeId: signal(undefined), itemId: signal(undefined), availableQualities: signal([]), activeAudioStreamIndex: signal(undefined), activeSubtitleId: signal(null) } },
      CastPlaybackTarget,
      { provide: RemotePlaybackTarget, useValue: { isConnected: signal(false), isObserving: signal(false) } },
      { provide: RemoteService, useValue: { registerLoader: vi.fn() } },
      { provide: SessionSyncService, useValue: { registerResumer: vi.fn() } },
      { provide: MediaService, useValue: { getOne: vi.fn().mockRejectedValue(new Error('x')) } },
      { provide: MusicApiService, useValue: { trackRequests: vi.fn().mockResolvedValue([]) } },
      { provide: PlayerSettingsService, useValue: { settings: () => ({ autoPlayNext: false }) } },
      { provide: DeviceService, useValue: { tvPlatform: () => null, isTv: () => false } },
      { provide: ToastService, useValue: toast },
      { provide: Router, useValue: router },
      { provide: TranslateService, useValue: { instant: (k: string) => k } },
    ],
  });
  const ctl = TestBed.inject(PartySync);
  const state = TestBed.inject(PlayerStateService);
  const engine = { play: vi.fn(), pause: vi.fn(), seek: vi.fn(), paused: false, playbackRate: 1, currentTime: 0 };
  const host = {
    engine: () => engine as never,
    mediaId: () => 1,
    episodeId: () => undefined,
    seekTo: vi.fn(),
    pausePlayback: vi.fn().mockResolvedValue(undefined),
    showControls: vi.fn(),
    playLocal: vi.fn(),
    releasePlayback: vi.fn(),
    urlPartyId: () => Number(opts.urlParty ?? 0),
    openItem,
    position: () => 0,
    onBack: vi.fn(),
    release: vi.fn(),
    stepAside: vi.fn(),
    resume: vi.fn(),
  } as unknown as PartyHost & LocalOutputHost;
  const session = TestBed.inject(PlaybackSession);
  audio.router = (c) => session.toParty(c as never, 'audio');
  const detachLocal = session.attachLocal(new LocalPlaybackOutput(host, state));
  const detach = ctl.attach(host);
  return { closed, ctl, party, state, engine, host, queue, toast, cast, router, session, detachLocal, detach, openItem, audio };
}

describe('PartySync user actions', () => {
  it('shows the controls when the party goes from playing to paused, whoever paused', () => {
    const { ctl, party, host } = setup();
    party.live.set({ state: 'playing' });
    TestBed.tick();
    expect(host.showControls).not.toHaveBeenCalled();
    party.live.set({ state: 'paused' });
    TestBed.tick();
    expect(host.showControls).toHaveBeenCalledTimes(1);
  });

  it('sends play/pause as intents and leaves the engine alone', () => {
    const { ctl, party, state, engine, host } = setup();
    party.live.set({ state: 'paused' });
    state.paused.set(true);
    state.startingPlayback.set(false);
    expect(ctl.togglePlay()).toBe(true);
    expect(party.sendIntent).toHaveBeenCalledWith('play');
    expect(engine.play).not.toHaveBeenCalled();
    expect(host.playLocal).not.toHaveBeenCalled();
  });

  it('turns a seek into an intent and releases the drag lock', () => {
    const { ctl, party, state, host } = setup();
    state.seekLocked.set(true);
    expect(ctl.seek(120)).toBe(true);
    expect(party.sendIntent).toHaveBeenCalledWith('seek', { position: 120 });
    expect(state.seekLocked()).toBe(false);
    expect(host.seekTo).not.toHaveBeenCalled();
  });

  it('does nothing and says why when the policy is host-only', () => {
    const { ctl, party, toast } = setup({ canControl: false });
    party.live.set({ state: 'paused' });
    ctl.togglePlay();
    expect(party.sendIntent).not.toHaveBeenCalled();
    expect(toast.info).toHaveBeenCalled();
  });

  it('sends a picked queue item as one setItem intent and does not navigate', async () => {
    const { ctl, party, router } = setup();
    await ctl.requestQueueItem(1);
    expect(party.sendIntent).toHaveBeenCalledWith('setItem', {
      item: { mediaId: 1, mediaFileId: 11, episodeId: 101 },
    });
    expect(router.navigate).not.toHaveBeenCalled();
  });

  it('ignores the playing item and refuses a pick without control', async () => {
    const { ctl, party, toast } = setup();
    await ctl.requestQueueItem(0);
    expect(party.sendIntent).not.toHaveBeenCalled();
    party.canControl.set(false);
    await ctl.requestQueueItem(1);
    expect(party.sendIntent).not.toHaveBeenCalled();
    expect(toast.info).toHaveBeenCalled();
  });

  it('lets the player act normally outside a party', () => {
    const { ctl, party } = setup();
    party.active.set(false);
    expect(ctl.togglePlay()).toBe(false);
    expect(ctl.seek(5)).toBe(false);
  });
});

describe('PartySync queue', () => {
  it('asks the server for the next and the previous item instead of picking one', async () => {
    const { ctl, party, router } = setup({ joined: 3 });
    await ctl.requestNext();
    await ctl.requestPrevious();
    expect(party.sendIntent.mock.calls).toEqual([['next'], ['previous']]);
    expect(router.navigate).not.toHaveBeenCalled();
  });

  it('refuses next and previous without control', async () => {
    const { ctl, party, toast } = setup({ joined: 3, canControl: false });
    await ctl.requestNext();
    await ctl.requestPrevious();
    expect(party.sendIntent).not.toHaveBeenCalled();
    expect(toast.info).toHaveBeenCalledTimes(2);
  });

  it('reports the end of an item and lets the server advance', async () => {
    const { ctl, party, state } = setup({ joined: 3 });
    party.isHost.set(true);
    state.ended.set(true);
    TestBed.tick();
    await Promise.resolve();
    expect(party.sendIntent.mock.calls).toEqual([['ended', { item: { mediaId: 1 } }]]);
  });

  it('leaves the answer on a film to the server', async () => {
    const { ctl, party } = setup({ joined: 3, film: true });
    await ctl.requestNext();
    await ctl.requestPrevious();
    expect(party.sendIntent.mock.calls).toEqual([['next'], ['previous']]);
  });

  it('closes the player and tells the group it is ready when the new item cannot be opened', async () => {
    const { party, state, host } = setup({ joined: 3, opens: false });
    state.videoStarted.set(true);
    party.live.set({ state: 'paused', item: { mediaId: 2, episodeId: null }, anchor: { position: 5, serverTimeMs: 0 } });
    TestBed.tick();
    await new Promise<void>((r) => setTimeout(r));
    expect(host.onBack).toHaveBeenCalled();
    expect(host.seekTo).not.toHaveBeenCalled();
    expect(party.reportStatus).toHaveBeenCalledWith('ready', 5);
    expect(party.leave).not.toHaveBeenCalled();
  });

  it('sends an item picked from the queue menu as setItem', async () => {
    const { ctl, party } = setup({ joined: 3 });
    await ctl.requestQueueItem(1);
    expect(party.sendIntent).toHaveBeenCalledWith('setItem', {
      item: { mediaId: 1, mediaFileId: 11, episodeId: 101 },
    });
  });
});

describe('PartySync resume from the URL', () => {
  const flush = () => new Promise<void>((r) => setTimeout(r));

  it('joins the party named by a reloaded player URL', () => {
    const { ctl, party } = setup({ urlParty: '37' });
    expect(party.resume).toHaveBeenCalledWith(37);
  });

  it('does not join twice when the app already is in that party', () => {
    const { ctl, party } = setup({ urlParty: '37', joined: 37 });
    expect(party.resume).not.toHaveBeenCalled();
  });

  it('does nothing without the param', () => {
    const { ctl, party } = setup();
    expect(party.resume).not.toHaveBeenCalled();
  });

  it('toasts and drops the param when the party cannot be rejoined', async () => {
    const { ctl, toast, router } = setup({ urlParty: '37', resumes: false });
    await flush();
    expect(toast.error).toHaveBeenCalledWith('party.error_resume');
    expect(router.navigate).toHaveBeenCalledWith([], expect.objectContaining({ queryParams: { party: null }, replaceUrl: true }));
  });

  it('leaves the party it joined once the player is gone', async () => {
    const { party, detach } = setup({ urlParty: '37' });
    detach();
    await flush();
    expect(party.leave).toHaveBeenCalled();
  });

  it('keeps the param after a successful join', async () => {
    const { ctl, toast, router } = setup({ urlParty: '37' });
    await flush();
    expect(toast.error).not.toHaveBeenCalled();
    expect(router.navigate).not.toHaveBeenCalled();
  });
});

describe('PartySync on a Cast session', () => {
  afterEach(() => vi.useRealTimers());

  it('turns the overlay controls into intents and leaves the receiver alone', () => {
    const { ctl, party, cast } = setup();
    cast.isConnected.set(true);
    cast.isPaused.set(false);
    party.live.set({ state: 'playing' });
    expect(ctl.togglePlay()).toBe(true);
    expect(party.sendIntent).toHaveBeenCalledWith('pause');
    expect(cast.pause).not.toHaveBeenCalled();
  });

  it('holds a receiver inside the 1.5 s band and seeks it past that, never touching the rate', async () => {
    vi.useFakeTimers();
    const { ctl, party, cast, engine } = setup();
    cast.isConnected.set(true);
    cast.isPaused.set(false);
    const anchor = { position: 50, serverTimeMs: Date.now() };
    party.live.set({ state: 'playing', anchor, item: { mediaId: 1 } });
    await vi.advanceTimersByTimeAsync(0);
    cast.seek.mockClear();
    const base = Date.now();
    const follow = async (ms: number, lead: number) => {
      for (let t = 0; t < ms; t += 1000) {
        cast.currentTime.set(50 + (Date.now() - base) / 1000 + lead);
        await vi.advanceTimersByTimeAsync(1000);
      }
    };
    await follow(16_000, 1.2);
    expect(cast.seek).not.toHaveBeenCalled();
    await follow(2000, 5);
    expect(cast.seek).toHaveBeenCalledTimes(1);
    cast.seek.mockClear();
    await follow(10_000, 5);
    expect(cast.seek).not.toHaveBeenCalled();
    expect(engine.playbackRate).toBe(1);
  });
});

describe('PartySync leaving', () => {
  const exits = (router: { navigate: ReturnType<typeof vi.fn> }) =>
    expect(router.navigate).toHaveBeenCalledWith([], { queryParams: { party: null }, queryParamsHandling: 'merge', replaceUrl: true });

  it.each(['the host ends the party', 'a member leaves'])('keeps the player and its queue, and drops the party from the URL when %s', (_why) => {
    const { party, router, host, queue } = setup({ joined: 3 });
    TestBed.tick();
    party.active.set(false);
    TestBed.tick();
    exits(router);
    expect(router.navigateByUrl).not.toHaveBeenCalled();
    expect(host.onBack).not.toHaveBeenCalled();
    expect(queue.start).not.toHaveBeenCalled();
  });

  it('leaves the URL alone while the party stays', () => {
    const { router } = setup({ joined: 3 });
    TestBed.tick();
    expect(router.navigate).not.toHaveBeenCalled();
  });
});

describe('PartySync outside the player', () => {
  const flush = () => new Promise<void>((r) => setTimeout(r));
  const held = { state: 'paused', item: { mediaId: 1, episodeId: null }, anchor: { position: 5, serverTimeMs: 0 } };

  it('keeps the party when the player closes', async () => {
    const { party, detach, detachLocal } = setup({ joined: 3 });
    detachLocal();
    detach();
    TestBed.tick();
    await flush();
    expect(party.leave).not.toHaveBeenCalled();
    expect(party.active()).toBe(true);
  });

  it('reports ready at the anchor when the output goes, so a waiting group is not held', async () => {
    const { party, detachLocal } = setup({ joined: 3 });
    party.live.set({ ...held, state: 'waiting' });
    TestBed.tick();
    await flush();
    party.reportStatus.mockClear();
    detachLocal();
    TestBed.tick();
    expect(party.reportStatus).toHaveBeenCalledWith('ready', 5);
  });

  it('does not report ready for a waiting phase before any output drove the party', async () => {
    const { party, detachLocal } = setup({ joined: 3 });
    detachLocal();
    TestBed.tick();
    party.live.set({ ...held, state: 'waiting' });
    TestBed.tick();
    await flush();
    expect(party.reportStatus).not.toHaveBeenCalled();
  });

  it('answers a later waiting phase with ready while nothing plays', async () => {
    const { party, detachLocal } = setup({ joined: 3 });
    party.live.set(held);
    TestBed.tick();
    await flush();
    detachLocal();
    TestBed.tick();
    party.reportStatus.mockClear();
    party.live.set({ ...held, state: 'waiting', anchor: { position: 0, serverTimeMs: 0 } });
    TestBed.tick();
    await flush();
    expect(party.reportStatus).toHaveBeenCalledWith('ready', 0);
    party.reportStatus.mockClear();
    party.live.set({ ...held, state: 'paused' });
    TestBed.tick();
    await flush();
    expect(party.reportStatus).not.toHaveBeenCalled();
  });

  it('brings a reopened player to the live state', async () => {
    const { party, session, state, detachLocal, engine, host } = setup({ joined: 3 });
    detachLocal();
    party.live.set({ ...held, state: 'playing', anchor: { position: 50, serverTimeMs: Date.now() } });
    TestBed.tick();
    await flush();
    const reopened = { ...host, seekTo: vi.fn(), playLocal: vi.fn(), position: () => 0 } as unknown as LocalOutputHost;
    state.videoStarted.set(true);
    session.attachLocal(new LocalPlaybackOutput(reopened, state));
    TestBed.tick();
    await flush();
    expect(reopened.seekTo).toHaveBeenCalledWith(expect.closeTo(50, 0));
    expect(reopened.playLocal).toHaveBeenCalled();
    expect(engine.play).not.toHaveBeenCalled();
  });

  it('keeps a newer player registered when an older one tears down', () => {
    const { party, detach } = setup({ joined: 3 });
    const sync = TestBed.inject(PartySync);
    const newer = { engine: () => null, urlPartyId: () => 0, showControls: vi.fn(), releasePlayback: vi.fn(), onBack: vi.fn(), openItem: vi.fn() } as unknown as PartyHost;
    sync.attach(newer);
    detach();
    party.live.set({ ...held, state: 'playing' });
    TestBed.tick();
    party.live.set(held);
    TestBed.tick();
    expect(newer.showControls).toHaveBeenCalledTimes(1);
  });
});

describe('PartySync with a track item', () => {
  const track = { mediaId: 4, itemId: 70, episodeId: null, mediaFileId: null, mediaType: 'album' };
  const live = (state: string, item: unknown = track) => ({ state, item, anchor: { position: 0, serverTimeMs: Date.now() }, whenMs: null });

  it('hands the party to the audio player and leaves the video one', () => {
    const { party, host, audio } = setup();
    party.live.set(live('paused'));
    TestBed.tick();
    expect(audio.router({ type: 'drives' })).toBe(true);
    expect(host.onBack).toHaveBeenCalled();
  });

  it('opens the track on the audio player and reports ready once it is held at the anchor', async () => {
    const { party, audio } = setup();
    party.live.set(live('paused'));
    TestBed.tick();
    await vi.waitFor(() => expect(audio.openItem).toHaveBeenCalledWith(track));
    await vi.waitFor(() => expect(party.reportStatus).toHaveBeenCalledWith('ready', 0));
  });

  it('turns audio transport into intents', () => {
    const { party, audio } = setup();
    party.live.set(live('playing'));
    TestBed.tick();
    const route = audio.router;
    expect(route({ type: 'drives' })).toBe(true);
    expect(route({ type: 'toggle' })).toBe(true);
    expect(party.sendIntent).toHaveBeenCalledWith('play');
    expect(route({ type: 'seek', at: 33 } as never)).toBe(true);
    expect(party.sendIntent).toHaveBeenCalledWith('seek', { position: 33 });
    route({ type: 'next' });
    route({ type: 'prev' });
    expect(party.sendIntent).toHaveBeenCalledWith('next');
    expect(party.sendIntent).toHaveBeenCalledWith('previous');
    expect(route({ type: 'item', index: 2 } as never)).toBe(true);
  });

  it('refuses an outside play with a toast while the party drives the audio player', () => {
    const { party, audio, toast } = setup();
    party.live.set(live('paused'));
    TestBed.tick();
    expect(audio.router({ type: 'external' })).toBe(true);
    expect(toast.info).toHaveBeenCalledWith('party.audio_busy');
  });

  it('reports the natural end of a track with its item id', () => {
    const { party, audio } = setup();
    party.isHost.set(true);
    party.live.set(live('playing'));
    TestBed.tick();
    audio.playable.item = () => ({ mediaId: 4, episodeId: undefined, itemId: 70 }) as never;
    (audio.playable.ended as unknown as ReturnType<typeof signal<boolean>>).set(true);
    TestBed.tick();
    expect(party.sendIntent).toHaveBeenCalledWith('ended', { item: { mediaId: 4, itemId: 70 } });
  });

  it('keeps the audio player and its queue playing solo when the party stops driving it', () => {
    const { party, audio } = setup();
    party.live.set(live('paused'));
    TestBed.tick();
    expect(audio.router({ type: 'drives' })).toBe(true);
    party.active.set(false);
    TestBed.tick();
    expect(audio.onBack).not.toHaveBeenCalled();
    expect(party.openPlayer).not.toHaveBeenCalled();
    expect(audio.router({ type: 'next' })).toBe(false);
    expect(audio.router({ type: 'drives' })).toBe(false);
  });

  it('leaves the audio player alone while a film hosts the party', () => {
    const { party, audio } = setup({ film: true });
    party.live.set(live('paused', { mediaId: 1, itemId: 9, episodeId: null, mediaType: 'movie' }));
    TestBed.tick();
    expect(audio.router({ type: 'drives' })).toBe(false);
    expect(audio.router({ type: 'external' })).toBe(false);
  });

  it('closes the audio player and opens the film when the group moves to a film', () => {
    const { party, audio } = setup();
    party.live.set(live('paused'));
    TestBed.tick();
    const film = { mediaId: 1, itemId: 9, episodeId: null, mediaType: 'movie' };
    party.live.set(live('paused', film));
    TestBed.tick();
    expect(audio.onBack).toHaveBeenCalled();
    expect(party.openPlayer).toHaveBeenCalledWith(film);
  });
});

describe('PartySync programme as queue', () => {
  const row = (mediaId: number, episodeId: number | null, mediaType = 'series', itemId = mediaId * 100 + (episodeId ?? 0)) => ({
    mediaId, episodeId, itemId, mediaType, mediaFileId: null, title: `t${mediaId}-${episodeId}`, fanartUrl: null, hidden: false,
  });
  const live = (item: unknown) => ({ state: 'paused', item, anchor: { position: 0, serverTimeMs: Date.now() }, whenMs: null });

  it('shows the programme rows on the video queue, the cursor on the playing one', () => {
    const { party, queue } = setup({ joined: 3 });
    party.programme.set([row(1, 100), row(1, 101), row(1, 102)]);
    party.live.set(live(row(1, 101)));
    TestBed.tick();
    expect(queue.start).toHaveBeenCalledWith(
      [expect.objectContaining({ mediaId: 1, episodeId: 100 }), expect.objectContaining({ episodeId: 101 }), expect.objectContaining({ episodeId: 102 })],
      1,
      { source: 'party', sourceId: 3, autoplay: false },
    );
  });

  it('does not project the queue again on a play, a pause or a seek', () => {
    const { party, queue } = setup({ joined: 3 });
    party.programme.set([row(1, 100), row(1, 101)]);
    party.live.set(live(row(1, 100)));
    TestBed.tick();
    queue.start.mockClear();
    party.live.set({ ...live(row(1, 100)), state: 'playing' });
    TestBed.tick();
    party.live.set({ ...live(row(1, 100)), state: 'paused', anchor: { position: 40, serverTimeMs: Date.now() } });
    TestBed.tick();
    expect(queue.start).not.toHaveBeenCalled();
  });

  it('puts the cursor before the first row when the playing item is off the programme', () => {
    const { party, queue } = setup({ joined: 3 });
    party.programme.set([row(1, 100), row(1, 101)]);
    party.live.set(live(row(9, null, 'movie')));
    TestBed.tick();
    expect(queue.start).toHaveBeenCalledWith(expect.any(Array), -1, { source: 'party', sourceId: 3, autoplay: false });
  });

  it('sends a queue pick of the audio player as setItem naming the row', async () => {
    const { party, audio } = setup({ joined: 3 });
    const t = row(4, null, 'album', 70);
    party.live.set(live(t));
    TestBed.tick();
    audio.rowAt.mockReturnValue({ mediaId: 4, itemId: 71 });
    expect(audio.router({ type: 'item', index: 1 } as never)).toBe(true);
    await vi.waitFor(() => expect(party.sendIntent).toHaveBeenCalledWith('setItem', { item: { mediaId: 4, itemId: 71 } }));
  });

  it('adopts the programme tracks as the audio queue without reloading the playing one', async () => {
    const { party, audio } = setup({ joined: 3 });
    const a = row(4, null, 'album', 70);
    const b = row(4, null, 'album', 71);
    party.programme.set([a, b]);
    audio.requests.mockResolvedValue([{ mediaId: 4, itemId: 70 }, { mediaId: 4, itemId: 71 }]);
    party.live.set(live(b));
    TestBed.tick();
    await vi.waitFor(() => expect(audio.adopt).toHaveBeenCalledWith([{ mediaId: 4, itemId: 70 }, { mediaId: 4, itemId: 71 }], 1));
  });

  it('sends the edited audio queue as the programme when the host edits it', async () => {
    const { party, audio } = setup({ joined: 3 });
    const a = row(4, null, 'album', 70);
    party.isHost.set(true);
    party.programme.set([a]);
    party.live.set(live(a));
    TestBed.tick();
    audio.router({ type: 'queue', tracks: [{ mediaId: 4, itemId: 71 }, { mediaId: 4, itemId: 70 }] } as never);
    await vi.waitFor(() => expect(party.setProgramme).toHaveBeenCalledWith([{ mediaId: 4, itemId: 71 }, { mediaId: 4, itemId: 70 }]));
  });

  it('adds enqueued tracks to the programme, after the host-only gate', async () => {
    const { party, audio, toast } = setup({ joined: 3 });
    const a = row(4, null, 'album', 70);
    party.programme.set([a]);
    party.live.set(live(a));
    TestBed.tick();
    const tracks = [{ mediaId: 4, itemId: 70 }];
    expect(audio.router({ type: 'enqueue', tracks, where: 'next' } as never)).toBe(true);
    expect(party.addToProgramme).toHaveBeenCalledWith(tracks, 'next');
    party.canControl.set(false);
    expect(audio.router({ type: 'enqueue', tracks, where: 'last' } as never)).toBe(true);
    expect(party.addToProgramme).toHaveBeenCalledTimes(1);
    expect(toast.info).toHaveBeenCalled();
  });

  it('removes the rows a member took out of the queue and keeps a mixed host programme read-only', async () => {
    const { party, audio } = setup({ joined: 3 });
    const a = row(4, null, 'album', 70);
    const b = row(4, null, 'album', 71);
    party.programme.set([a, b]);
    party.live.set(live(a));
    TestBed.tick();
    audio.router({ type: 'queue', tracks: [{ mediaId: 4, itemId: 70 }] } as never);
    await vi.waitFor(() => expect(party.removeFromProgramme).toHaveBeenCalledWith(71));
    expect(party.setProgramme).not.toHaveBeenCalled();
    party.isHost.set(true);
    party.programme.set([a, row(1, 5)]);
    audio.router({ type: 'queue', tracks: [{ mediaId: 4, itemId: 70 }, { mediaId: 4, itemId: 73 }] } as never);
    await Promise.resolve();
    expect(party.setProgramme).not.toHaveBeenCalled();
    expect(party.removeFromProgramme).toHaveBeenCalledTimes(1);
  });
});
