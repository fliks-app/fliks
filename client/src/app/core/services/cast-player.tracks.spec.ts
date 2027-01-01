import { inject, provideZonelessChangeDetection, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { TranslateService } from '@ngx-translate/core';
import { Subject } from 'rxjs';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { AppSettingsService } from './app-settings.service';
import { AuthService } from './auth.service';
import { Media, MediaService } from './api/media.service';
import { StreamingApiService } from './api/streaming-api.service';
import { SubtitlesApiService } from './api/subtitles-api.service';
import { AutoDownloadService } from './auto-download.service';
import { CastPlaybackTarget } from './cast-playback-target';
import { CastService } from './cast.service';
import { OfflinePlaybackSyncService } from './offline-playback-sync.service';
import { PlaybackHeartbeat } from './playback/playback-heartbeat';
import { RemoteService } from './remote.service';
import { CastSettingsService } from './cast-settings.service';
import { buildCastAudioOptions, castBurnInId, CastPlayerService } from './cast-player.service';
import { PlaybackSession } from './playback/playback-session';
import { PlayerSettingsService } from './player-settings.service';
import { ServerConfigService } from './server-config.service';
import { SessionSyncService, type SessionPlayer } from './session-sync.service';
import { SseService } from './sse.service';
import { heartbeatOutput } from '../../testing/heartbeat-output.stub';
import { sseStub } from '../../testing/sse.stub';
import { ToastService } from './toast.service';
import { TrackManagerService, type SubtitleOption } from './track-manager.service';

const MEDIA_FILE_ID = 7;
const MEDIA_ID = 3;

const translate = {
  instant: (k: string) => k,
  currentLang: () => 'en',
  fallbackLang: () => 'en',
} as unknown as TranslateService;

const sub = (over: Partial<SubtitleOption> & { id: string }): SubtitleOption => ({
  label: over.id,
  url: '',
  language: 'en',
  ...over,
});

const TEXT_FR = sub({ id: 'ext-11', language: 'fr', subtitleDbId: 11, forced: false });
const PGS_EN = sub({ id: 'emb-4', isImage: true, subtitleDbId: 12 });
const SUP_EN = sub({ id: 'ext-13', isImage: true, subtitleDbId: 13 });
const STREAMINFO_ONLY = sub({ id: 'emb-9', language: 'de' });

/** The cast service registers through a dynamic import, a module-runner round trip that a timer tick can outrun. */
async function registered(heartbeat: PlaybackHeartbeat): Promise<void> {
  await vi.waitFor(() => expect(heartbeat['sources']).not.toHaveLength(0));
}

async function beat(heartbeat: PlaybackHeartbeat): Promise<void> {
  await registered(heartbeat);
  await heartbeat.beat();
}

function setup(over: { autoSelect?: (subs: SubtitleOption[]) => SubtitleOption | null } = {}) {
  const cast = {
    isConnected: signal(true),
    deviceName: signal('Living room'),
    replaced: signal(false),
    receiverPlays(id: number) {
      const m = this.receiverMedia();
      return !this.replaced() && (!m || m['mediaFileId'] === id);
    },
    resumedState: signal<unknown>(null),
    settled: Promise.resolve(),
    receiverMedia: signal<Record<string, unknown> | null>(null),
    receiverPlaysSession(sid: string | null | undefined) {
      return !!sid && this.receiverMedia()?.['sid'] === sid;
    },
    receiverQoe: signal(null),
    playbackError$: new Subject<{ position?: number; mediaFileId?: number }>(),
    receiverError$: new Subject<object>(),
    saveResumeState: vi.fn(),
    saveHeartbeat: vi.fn(),
    stop: vi.fn(),
    disconnect: vi.fn(() => cast.isConnected.set(false)),
    clearResumeState: vi.fn(),
    setActiveSubtitle: vi.fn(async () => {}),
    setActiveAudioLanguage: vi.fn(async () => false),
    setCastStreamBase: vi.fn(),
    loadMedia: vi.fn(async (..._a: unknown[]) => {}),
    loadPending: vi.fn(() => false),
    currentTime: () => 0,
    duration: () => 0,
    isPaused: () => false,
    buffering: { set: vi.fn() },
  };
  const trackManager = {
    autoSelectSubtitle: vi.fn(async (...args: unknown[]) => {
      const subs = args[0] as SubtitleOption[];
      const onSelect = args[4] as (s: SubtitleOption | null) => Promise<unknown>;
      const picked = over.autoSelect?.(subs);
      if (picked) await onSelect(picked);
    }),
    saveSubtitleSelection: vi.fn(),
    saveAudioSelection: vi.fn(),
    describeSubtitle: vi.fn((t: { language: string; forced?: boolean }) => ({
      label: t.language, menuHead: t.language, menuSub: t.forced ? 'forced' : '',
    })),
  };
  const streamingApi = {
    absoluteUrl: vi.fn((u: string) => `https://server.test${u}`),
    getPlaybackInfo: vi.fn(async (..._args: unknown[]) => ({
      playMethod: 'Transcode',
      playUrl: '',
      sessionId: 'sid',
      qualities: [{ id: '1080p', label: '1080p', height: 1080 }],
    })),
    stopSession: vi.fn(async () => {}),
    retireSession: vi.fn(async () => ({})),
    buildAbsolutePlayUrl: vi.fn(() => ({ url: 'cast://x', contentType: 'application/x-mpegURL' })),
    getAbsoluteSubtitleUrl: vi.fn((mf: number, id: number) => `ext/${mf}/${id}`),
    getAbsoluteEmbeddedSubtitleUrl: vi.fn((mf: number, idx: number) => `emb/${mf}/${idx}`),
    getSubtitleUrl: vi.fn(() => ''),
    getEmbeddedSubtitleUrl: vi.fn(() => ''),
    getThumbnailMetadataUrl: vi.fn(() => ''),
    getThumbnailSpriteUrl: vi.fn(() => ''),
    getPlaybackState: vi.fn(async () => null),
    updatePlaybackState: vi.fn(async () => ({})),
  };
  const playerSettings = {
    get: () => ({ audioSelectionMode: 'default' }),
    resolveAudioStreamIndex: vi.fn((..._args: unknown[]): number | undefined => 1),
  };
  const subtitlesApi = { getForMedia: vi.fn(async () => [] as unknown[]) };

  const mediaService = { getOne: vi.fn(async (): Promise<unknown> => ({ id: MEDIA_ID, title: 'Show', files: [] })) };
  const players: SessionPlayer[] = [];
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      { provide: TranslateService, useValue: translate },
      { provide: CastService, useValue: cast },
      { provide: CastSettingsService, useValue: { get: () => ({ maxQuality: 'auto' }), getDeviceCapabilities: () => null } },
      { provide: StreamingApiService, useValue: streamingApi },
      { provide: SubtitlesApiService, useValue: subtitlesApi },
      { provide: AppSettingsService, useValue: { showSubtitleFormat: () => true } },
      { provide: AuthService, useValue: { ensureStreamToken: async () => 'st', getCastInfo: async () => ({ token: 't', streamBaseUrl: 'b' }), user: () => ({ id: 1 }) } },
      { provide: ServerConfigService, useValue: { resolveUrl: (u: string) => u, serverUrl: () => '' } },
      { provide: PlayerSettingsService, useValue: playerSettings },
      { provide: TrackManagerService, useValue: trackManager },
      { provide: MediaService, useValue: mediaService },
      { provide: ToastService, useValue: { error: vi.fn(), info: vi.fn() } },
      { provide: SseService, useValue: sseStub() },
      { provide: SessionSyncService, useValue: { registerPlayer: (p: SessionPlayer) => (players.push(p), () => {}), handleSuperseded: vi.fn() } },
      { provide: RemoteService, useValue: { lastAppliedCmdId: () => null, lastCmdRefused: () => null } },
      { provide: OfflinePlaybackSyncService, useValue: { queue: vi.fn(), record: vi.fn(), owner: () => 'a', now: () => Date.now(), owesWatched: () => false } },
      { provide: AutoDownloadService, useValue: { onItemCompleted: vi.fn() } },
      { provide: PlaybackSession, useValue: { kind: () => 'cast', nowPlaying: () => null } },
      {
        provide: CastPlaybackTarget,
        useFactory: () => {
          const cp = inject(CastPlayerService);
          return heartbeatOutput({
            reportsHere: () => cp.landed && !cp.controlOnly() && cast.receiverPlays(cp.mediaFileId()),
            sessionId: () => cp.liveSessionId() ?? undefined,
            position: () => cast.currentTime(),
            duration: () => cast.duration(),
            uiPaused: () => cast.isPaused(),
          });
        },
      },
    ],
  });
  const svc = TestBed.inject(CastPlayerService);
  return { svc, cast, trackManager, streamingApi, subtitlesApi, playerSettings, mediaService, players, heartbeat: TestBed.inject(PlaybackHeartbeat) };
}

const base = {
  mediaFileId: MEDIA_FILE_ID,
  mediaId: MEDIA_ID,
  playbackMode: 'transcode' as const,
  qualities: [],
  audioTracks: [],
  activeQualityId: '1080p',
  activeAudioStreamIndex: 0,
};

const priv = (svc: CastPlayerService) =>
  svc as unknown as { activeBurnInId: number | null; reloadCastStream: () => Promise<void> };

describe('cast audio options', () => {
  it('gives same-named tracks the unique NAME the backend writes in master.m3u8', () => {
    const opts = buildCastAudioOptions(
      [{ language: 'en' }, { language: 'en' }, { language: 'fr', title: 'VF' }, { language: 'en' }],
      translate,
    );
    expect(opts.map((o) => o.name)).toEqual(['en', 'en #2', 'VF', 'en #3']);
  });
});

describe('cast session start', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('puts the active audio in the cast id space, whatever the sender called it', () => {
    const { svc } = setup();
    svc.startCast({ ...base, subtitles: [], activeSubtitleId: null, activeAudioStreamIndex: 2 });
    expect(svc.activeAudioTrackId()).toBe('audio-2');
    expect(svc.activeAudioStreamIndex()).toBe(2);
  });

  it('classifies bitmap subtitles for the receiver, embedded or sidecar', () => {
    const { svc } = setup();
    svc.startCast({ ...base, subtitles: [TEXT_FR, PGS_EN, SUP_EN], activeSubtitleId: null });
    const [text, pgs, sup] = svc.availableSubtitles();
    expect([!!text.isImage, !!pgs.isImage, !!sup.isImage]).toEqual([false, true, true]);
    expect([pgs.castTrackId, sup.castTrackId]).toEqual([12, 13]);
  });

  it('burns in a bitmap pick the local device rendered itself', () => {
    const { svc } = setup();
    svc.startCast({ ...base, subtitles: [PGS_EN], activeSubtitleId: 'emb-4' });
    expect(priv(svc).activeBurnInId).toBe(12);
  });

  it('burns in a styled track like a bitmap one: the receiver draws neither', () => {
    const { svc } = setup();
    const ass = sub({ id: 'ext-14', styled: true, subtitleDbId: 14 });
    svc.startCast({ ...base, subtitles: [TEXT_FR, ass, PGS_EN], activeSubtitleId: 'ext-14' });
    const [text, styled, pgs] = svc.availableSubtitles();
    expect([text.castTrackId, styled.castTrackId, pgs.castTrackId]).toEqual([1, 14, 12]);
    expect(priv(svc).activeBurnInId).toBe(14);
    expect(castBurnInId([TEXT_FR, ass], 'ext-11')).toBeNull();
  });

  describe('a burn-in the server dropped', () => {
    const ass = sub({ id: 'ext-14', styled: true, subtitleDbId: 14 });
    const row = (id: number, burnIn: boolean) => ({
      id, mediaFileId: MEDIA_FILE_ID, language: 'en', relativePath: `s${id}.ass`, external: true, codec: 'ass', burnIn,
    });

    async function dropped(rows: () => Promise<unknown[]>) {
      const t = setup();
      t.svc.startCast({ ...base, subtitles: [TEXT_FR, ass], activeSubtitleId: 'ext-14' });
      t.streamingApi.getPlaybackInfo.mockImplementation(async (..._a: unknown[]) => ({
        playMethod: 'Transcode', playUrl: '', sessionId: 'sid', qualities: [], burnInDropped: 14,
      }));
      t.subtitlesApi.getForMedia.mockImplementation(() => rows() as never);
      await priv(t.svc).reloadCastStream();
      return t;
    }

    it('stays picked as a text track of the LOAD when the fresh list no longer burns it in', async () => {
      const { svc, cast } = await dropped(async () => [row(11, false), row(14, false)]);

      expect(cast.loadMedia).toHaveBeenCalledTimes(1);
      const load = cast.loadMedia.mock.calls[0][0] as { subtitles: { url: string }[]; activeSubtitleTrackId: number };
      expect(load.subtitles.map((s) => s.url)).toEqual(['ext/7/11', 'ext/7/14']);
      expect(load.activeSubtitleTrackId).toBe(2);
      expect(svc.activeSubtitleId()).toBe('ext-14');
      expect(priv(svc).activeBurnInId).toBeNull();
    });

    it.each([
      ['still claims the burn-in', async () => [row(14, true)]],
      ['is gone', async () => [row(11, false)]],
      ['fails', async (): Promise<unknown[]> => { throw new Error('offline'); }],
    ])('clears the pick when the fresh list %s, with no reload loop', async (_why, rows) => {
      const { svc, cast } = await dropped(rows);

      expect(cast.loadMedia).toHaveBeenCalledTimes(1);
      expect(TestBed.inject(ToastService).info).toHaveBeenCalledWith('player.subtitle_not_shown');
      expect(svc.activeSubtitleId()).toBeNull();
      expect(priv(svc).activeBurnInId).toBeNull();
    });
  });

  it('keeps the flags a later pick is remembered with', () => {
    const { svc } = setup();
    const forced = sub({ id: 'emb-2', forced: true, hearingImpaired: true });
    svc.startCast({ ...base, subtitles: [forced], activeSubtitleId: null });
    expect(svc.availableSubtitles()[0]).toMatchObject({ forced: true, hearingImpaired: true });
  });

  it('carries the two-line menu labels to the cast picker', () => {
    const { svc } = setup();
    svc.startCast({
      ...base,
      subtitles: [sub({ id: 'emb-2', menuHead: 'French', menuSub: 'SRT' })],
      activeSubtitleId: null,
    });
    expect(svc.availableSubtitles()[0]).toMatchObject({ head: 'French', sub: 'SRT' });
  });
});

describe('cast rejoin after a tab reload', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('adopts the media the receiver is playing from its LOAD customData', () => {
    const { svc, cast } = setup();
    TestBed.tick();
    expect(svc.hasMedia()).toBe(false);
    cast.receiverMedia.set({ mediaFileId: 7, mediaId: 3, episodeId: 5, sid: 'sid-1', playbackId: 'pb', title: 'T', userId: 1 });
    TestBed.tick();
    expect(svc.hasMedia()).toBe(true);
    expect(svc.mediaFileId()).toBe(7);
    expect(svc.liveSessionId()).toBe('sid-1');
  });

  it('does not take over a session loaded without an owner', () => {
    const { svc, cast } = setup();
    cast.receiverMedia.set({ mediaFileId: 7, mediaId: 3, sid: 'sid-1' });
    TestBed.tick();
    expect(svc.controlOnly()).toBe(true);
  });
});

describe('a takeover of the cast session', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('leaves the receiver like a local player stops: the Cast session ends and its media is forgotten', async () => {
    const { svc, cast, players } = setup();
    cast.receiverMedia.set({ mediaFileId: 7, mediaId: 3, sid: 'sid-1', userId: 1 });
    TestBed.tick();
    const [player] = players;
    expect(player.sessionId()).toBe('sid-1');
    expect(player.active()).toBe(true);
    await player.yield(true);
    expect(cast.disconnect).toHaveBeenCalled();
    expect(cast.isConnected()).toBe(false);
    expect(svc.hasMedia()).toBe(false);
    expect(player.sessionId()).toBeUndefined();
  });

  it('leaves the receiver alone when another sender already plays the same file there', async () => {
    const { svc, cast, players } = setup();
    cast.receiverMedia.set({ mediaFileId: 7, mediaId: 3, sid: 'sid-1', userId: 1 });
    TestBed.tick();
    cast.receiverMedia.set({ mediaFileId: 7, mediaId: 3, sid: 'sid-2', userId: 1 });
    TestBed.tick();
    await players[0].yield(true);
    expect(cast.disconnect).not.toHaveBeenCalled();
    expect(svc.hasMedia()).toBe(false);
  });
});

describe('another sender loads on the receiver', () => {
  afterEach(() => TestBed.resetTestingModule());

  const ours = { mediaId: 3, mediaFileId: 7, sid: 'a', userId: 1 };

  it('adopts the item the receiver now plays', () => {
    const { svc, cast } = setup();
    svc.startCast({ ...base, mediaFileId: 7, mediaId: 3, subtitles: [], activeSubtitleId: null });
    cast.receiverMedia.set(ours);
    TestBed.tick();
    cast.receiverMedia.set({ mediaId: 4, mediaFileId: 9, episodeId: 2, sid: 'b', userId: 1 });
    TestBed.tick();
    expect(svc.mediaFileId()).toBe(9);
    expect(svc.mediaId()).toBe(4);
    expect(svc.episodeId()).toBe(2);
  });

  it('leaves a music track to the audio player, its video stream stopped', () => {
    const { svc, cast } = setup();
    svc.startCast({ ...base, mediaFileId: 7, mediaId: 3, subtitles: [], activeSubtitleId: null });
    cast.receiverMedia.set(ours);
    TestBed.tick();
    cast.receiverMedia.set({ mediaId: 4, mediaFileId: 9, itemId: 12, sid: 'm' });
    TestBed.tick();
    expect(svc.hasMedia()).toBe(false);
    expect(svc.liveSessionId()).toBeNull();
  });

  it('stops mirroring media from another app', () => {
    const { svc, cast } = setup();
    svc.startCast({ ...base, mediaFileId: 7, mediaId: 3, subtitles: [], activeSubtitleId: null });
    cast.receiverMedia.set({});
    TestBed.tick();
    expect(svc.hasMedia()).toBe(false);
    expect(svc.mediaFileId()).toBe(0);
  });

  it('saves nothing while the receiver plays another file', async () => {
    const { svc, cast, streamingApi, heartbeat } = setup();
    const save = streamingApi.updatePlaybackState;
    cast.currentTime = () => 120;
    svc.startCast({ ...base, mediaFileId: 7, mediaId: 3, subtitles: [], activeSubtitleId: null });
    await registered(heartbeat);
    cast.receiverMedia.set({ mediaId: 4, mediaFileId: 9, userId: 1 });
    await heartbeat.beat();
    expect(save).not.toHaveBeenCalled();
    cast.receiverMedia.set(ours);
    TestBed.tick();
    await beat(heartbeat);
    expect(save).toHaveBeenCalledTimes(1);
  });
});

describe('another sender takes the receiver while this one plays', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('issues no LOAD, adopts the new item read-only and saves nothing for the old one', async () => {
    const { svc, cast, streamingApi, heartbeat } = setup();
    cast.currentTime = () => 205;
    svc.startCast({ ...base, mediaFileId: 69, mediaId: 5, subtitles: [], activeSubtitleId: null });
    cast.receiverMedia.set({ mediaId: 5, mediaFileId: 69, sid: 'a', userId: 1 });
    TestBed.tick();
    // The old media goes IDLE/INTERRUPTED, then the receiver reports a failure of it.
    cast.replaced.set(true);
    cast.playbackError$.next({});
    cast.playbackError$.next({ mediaFileId: 26 });
    await beat(heartbeat);
    cast.receiverMedia.set({ mediaId: 6, mediaFileId: 26, sid: 'b', userId: 1 });
    cast.replaced.set(false);
    TestBed.tick();
    await beat(heartbeat);
    expect(cast.loadMedia).not.toHaveBeenCalled();
    expect(svc.mediaFileId()).toBe(26);
    const saved = streamingApi.updatePlaybackState.mock.calls as unknown as [number, { mediaFileId: number; castDevice?: string }][];
    expect(saved.map((c) => c[1].mediaFileId)).toEqual([26]);
    expect(saved[0][1].castDevice).toBe('Living room');
  });
});

describe('a session another user loaded', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('is mirrored as a remote control: no heartbeat, QoE, recovery or session stop', async () => {
    const { svc, cast, streamingApi, heartbeat } = setup();
    cast.currentTime = () => 205;
    cast.receiverMedia.set({ mediaId: 6, mediaFileId: 26, sid: 'b', userId: 2 });
    TestBed.tick();
    expect(svc.hasMedia()).toBe(true);
    expect(svc.liveSessionId()).toBeNull();
    heartbeat.register(svc.heartbeatSource, 'receiver');
    await beat(heartbeat);
    cast.playbackError$.next({});
    svc.clear();
    expect(streamingApi.updatePlaybackState).not.toHaveBeenCalled();
    expect(streamingApi.stopSession).not.toHaveBeenCalled();
    expect(cast.loadMedia).not.toHaveBeenCalled();
    expect(cast.saveHeartbeat).not.toHaveBeenCalled();
  });

  it('still saves a session this user loaded', async () => {
    const { svc, cast, streamingApi, heartbeat } = setup();
    cast.currentTime = () => 205;
    cast.receiverMedia.set({ mediaId: 6, mediaFileId: 26, sid: 'b', userId: 1 });
    TestBed.tick();
    await beat(heartbeat);
    expect(svc.liveSessionId()).toBe('b');
    expect(streamingApi.updatePlaybackState).toHaveBeenCalledTimes(1);
  });
});

describe('cast heartbeat without the player page', () => {
  afterEach(() => TestBed.resetTestingModule());

  function playing(over: Record<string, unknown> = {}) {
    const t = setup();
    t.cast.currentTime = () => 30;
    t.cast.receiverMedia.set({ mediaId: 6, mediaFileId: 26, sid: 'b', userId: 1, ...over });
    TestBed.tick();
    return t;
  }

  it('hands the native side the heartbeat to repeat while the phone is locked', async () => {
    const { cast, heartbeat } = playing();
    await beat(heartbeat);
    expect(cast.saveHeartbeat).toHaveBeenCalledWith({
      url: '/api/playback/media/6/state',
      token: 'st',
      body: expect.objectContaining({ positionSeconds: 30, mediaFileId: 26, sessionId: 'b', castDevice: 'Living room' }),
    });
  });

  it('carries the receiver QoE sample, but not to the native side', async () => {
    const { cast, heartbeat, streamingApi } = playing();
    (cast.receiverQoe as any).set({ sample: { engine: 'cast', stallCount: 0, recoveryReloads: 0, bandwidthBps: 9 }, receivedAt: Date.now(), sid: 'b' });
    await beat(heartbeat);
    expect(streamingApi.updatePlaybackState).toHaveBeenCalledWith(6, expect.objectContaining({ qoe: expect.objectContaining({ bandwidthBps: 9 }) }));
    expect(cast.saveHeartbeat.mock.calls[0][0].body.qoe).toBeUndefined();
  });

  it('reloads once, then records the recovery, when the backend lost the session', async () => {
    const { svc, heartbeat, streamingApi } = playing();
    streamingApi.updatePlaybackState.mockResolvedValueOnce({ sessionLost: true } as never);
    const reload = vi.spyOn(svc, 'reloadCastStream').mockResolvedValue('done');
    const record = vi.spyOn(svc, 'recordRecovery');
    await beat(heartbeat);
    await vi.waitFor(() => expect(record).toHaveBeenCalledWith(30, 'session_lost'));
    expect(reload).toHaveBeenCalledTimes(1);
    expect(reload).toHaveBeenCalledWith(30);
  });

  it('stops for a takeover instead of reloading the session another device took', async () => {
    const { svc, heartbeat, streamingApi } = playing();
    streamingApi.updatePlaybackState.mockResolvedValueOnce({ sessionLost: true, superseded: true } as never);
    const reload = vi.spyOn(svc, 'reloadCastStream').mockResolvedValue('done');
    await beat(heartbeat);
    expect(TestBed.inject(SessionSyncService).handleSuperseded).toHaveBeenCalledWith('b');
    expect(reload).not.toHaveBeenCalled();
  });

  it('keeps the receiver beating at the final position when the cast clears', async () => {
    const { svc, streamingApi, heartbeat } = playing();
    await registered(heartbeat);
    svc.clear();
    await vi.waitFor(() => expect(streamingApi.updatePlaybackState).toHaveBeenCalledTimes(1));
    expect(streamingApi.updatePlaybackState).toHaveBeenCalledWith(6, expect.objectContaining({ positionSeconds: 30, sessionId: 'b' }));
  });
});

describe('cast start before its first LOAD lands', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('reports no position until the receiver holds the item', async () => {
    const { svc, heartbeat, streamingApi } = setup();
    svc.startCast({ ...base, subtitles: [], activeSubtitleId: null });
    await beat(heartbeat);
    expect(streamingApi.updatePlaybackState).not.toHaveBeenCalled();

    await svc.reloadCastStream(120, true, '1080p');
    await beat(heartbeat);
    expect(streamingApi.updatePlaybackState).toHaveBeenCalledTimes(1);
  });

  it('loads nothing after a stop, and ends the session it opened meanwhile', async () => {
    const { svc, cast, streamingApi } = setup();
    let answer!: (pi: unknown) => void;
    streamingApi.getPlaybackInfo.mockReturnValueOnce(new Promise((r) => (answer = r)) as never);
    const starting = svc.quickStart({ mediaFileId: MEDIA_FILE_ID, mediaId: MEDIA_ID, streamInfo: { audio: [] }, startTime: 0 });
    await vi.waitFor(() => expect(streamingApi.getPlaybackInfo).toHaveBeenCalled());
    svc.stop();
    answer({ playMethod: 'Transcode', playUrl: '', sessionId: 'late', qualities: [] });
    await starting;

    expect(cast.loadMedia).not.toHaveBeenCalled();
    expect(streamingApi.stopSession).toHaveBeenCalledWith('late');
    expect(svc.hasMedia()).toBe(false);
  });

  describe('stopped while its LOAD is in flight', () => {
    /** `sid` is on its way to the receiver when the viewer stops; `land` is the receiver playing it all the same. */
    async function stopped() {
      const t = setup();
      let answer!: () => void;
      t.cast.loadMedia.mockReturnValueOnce(new Promise<void>((r) => (answer = r)));
      t.svc.startCast({ ...base, subtitles: [], activeSubtitleId: null });
      const loading = t.svc.reloadCastStream(120, true, '1080p');
      await vi.waitFor(() => expect(t.cast.loadMedia).toHaveBeenCalled());
      t.svc.stop();
      t.cast.stop.mockClear();
      const report = (sid = 'sid') => {
        t.cast.receiverMedia.set({ mediaFileId: MEDIA_FILE_ID, mediaId: MEDIA_ID, sid, userId: 1 });
        TestBed.tick();
      };
      const land = async () => (answer(), await loading);
      return { ...t, report, land };
    }

    it.each(['before', 'after'])('stops the receiver when it reports the media %s the LOAD answers', async (order) => {
      const { svc, cast, report, land } = await stopped();
      cast.loadPending.mockReturnValue(true);
      if (order === 'before') report();
      cast.loadPending.mockReturnValue(false);
      expect(await land()).toBe('superseded');
      if (order === 'after') report();

      expect(cast.stop).toHaveBeenCalledTimes(1);
      expect(svc.hasMedia()).toBe(false);
    });

    it.each([
      ['lands', () => Promise.resolve()],
      ['fails', () => Promise.reject(new Error('LOAD_FAILED'))],
    ])('stops the first of two LOADs in flight when it lands and the second %s', async (_name, second) => {
      const { svc, cast, streamingApi } = setup();
      const settle: ((p: Promise<void>) => void)[] = [];
      cast.loadMedia.mockImplementation(() => new Promise<void>((r) => settle.push(r)));
      svc.startCast({ ...base, subtitles: [], activeSubtitleId: null });
      const loads: Promise<string>[] = [];
      for (const sessionId of ['a', 'b']) {
        streamingApi.getPlaybackInfo.mockResolvedValueOnce({ playMethod: 'Transcode', playUrl: '', sessionId, qualities: [] });
        loads.push(svc.reloadCastStream(0, true, '1080p'));
        await vi.waitFor(() => expect(settle).toHaveLength(loads.length));
      }
      svc.stop();
      cast.stop.mockClear();

      cast.loadPending.mockReturnValue(true);
      cast.receiverMedia.set({ mediaFileId: MEDIA_FILE_ID, mediaId: MEDIA_ID, sid: 'a', userId: 1 });
      TestBed.tick();
      settle[0](Promise.resolve());
      await loads[0];
      expect(cast.stop).not.toHaveBeenCalled();
      expect(svc.hasMedia()).toBe(false);

      cast.loadPending.mockReturnValue(false);
      settle[1](second());
      expect(await loads[1]).toBe('superseded');
      expect(cast.stop).toHaveBeenCalledTimes(1);
    });

    it('leaves the receiver to a newer load, and to another sender', async () => {
      const newer = await stopped();
      newer.svc.startCast({ ...base, subtitles: [], activeSubtitleId: null });
      newer.streamingApi.getPlaybackInfo.mockReturnValue(new Promise(() => {}) as never);
      void newer.svc.reloadCastStream(0, true, '1080p');
      newer.report();
      await newer.land();
      expect(newer.cast.stop).not.toHaveBeenCalled();
      TestBed.resetTestingModule();

      const other = await stopped();
      other.report('theirs');
      await other.land();
      expect(other.cast.stop).not.toHaveBeenCalled();
      expect(other.svc.hasMedia()).toBe(true);
    });

    it('leaves the receiver to a music track on its way', async () => {
      const { svc, cast, report, land } = await stopped();
      cast.loadPending.mockReturnValue(true);
      report();
      await land();
      expect(cast.stop).not.toHaveBeenCalled();
      expect(svc.hasMedia()).toBe(false);
    });
  });
});

describe('cast session that outlived the renderer', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('is restored before the player route decides to launch locally', () => {
    const { svc } = setup();
    svc.adopt({ kind: 'video', mediaFileId: 9, mediaId: 3, activeSubtitleId: null, availableSubtitles: [] });
    expect(svc.hasMedia()).toBe(true);
    expect(svc.mediaFileId()).toBe(9);
  });
});

describe('cast subtitle tracks sent with the LOAD', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('numbers exactly the tracks it sends, streamInfo-only ones included', async () => {
    const { svc, cast } = setup();
    svc.startCast({
      ...base,
      subtitles: [STREAMINFO_ONLY, PGS_EN, TEXT_FR],
      activeSubtitleId: 'ext-11',
    });
    await svc.reloadCastStream();
    const load = (cast.loadMedia.mock.calls as unknown as [Record<string, unknown>][])[0][0];
    expect((load['subtitles'] as { language: string }[]).map((s) => s.language)).toEqual(['de', 'fr']);
    expect(load['activeSubtitleTrackId']).toBe(2);
    expect(svc.availableSubtitles().map((s) => s.castTrackId)).toEqual([1, 12, 2]);
  });
});

describe('cast subtitle pick', () => {
  afterEach(() => TestBed.resetTestingModule());

  function startOnBurnIn() {
    const h = setup();
    h.svc.startCast({ ...base, subtitles: [PGS_EN, TEXT_FR], activeSubtitleId: 'emb-4' });
    const reload = vi.spyOn(priv(h.svc), 'reloadCastStream').mockResolvedValue();
    return { ...h, reload };
  }

  it('drops the burned-in bitmap when a text track is picked', async () => {
    const { svc, reload, cast } = startOnBurnIn();
    await svc.selectSubtitle('ext-11');
    expect(priv(svc).activeBurnInId).toBeNull();
    expect(reload).toHaveBeenCalledTimes(1);
    expect(cast.setActiveSubtitle).not.toHaveBeenCalled();
    expect(svc.activeSubtitleId()).toBe('ext-11');
  });

  it('drops the burned-in bitmap on Off', async () => {
    const { svc, reload } = startOnBurnIn();
    await svc.selectSubtitle(null);
    expect(priv(svc).activeBurnInId).toBeNull();
    expect(reload).toHaveBeenCalledTimes(1);
    expect(svc.activeSubtitleId()).toBeNull();
  });

  it('switches text tracks without a reload', async () => {
    const h = setup();
    h.svc.startCast({ ...base, subtitles: [TEXT_FR, STREAMINFO_ONLY], activeSubtitleId: 'ext-11' });
    const reload = vi.spyOn(priv(h.svc), 'reloadCastStream').mockResolvedValue();
    await h.svc.selectSubtitle('emb-9');
    expect(reload).not.toHaveBeenCalled();
    expect(h.cast.setActiveSubtitle).toHaveBeenCalledWith(2);
    await h.svc.selectSubtitle(null);
    expect(h.cast.setActiveSubtitle).toHaveBeenLastCalledWith(0);
  });

  it('refuses an id the receiver does not have', async () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
    const { svc, reload } = startOnBurnIn();
    expect(await svc.selectSubtitle('emb-99')).toBe(false);
    expect(svc.activeSubtitleId()).toBe('emb-4');
    expect(reload).not.toHaveBeenCalled();
    warn.mockRestore();
  });

  it('remembers the pick with its flags', async () => {
    const h = setup();
    const hi = sub({ id: 'emb-5', forced: true, hearingImpaired: true });
    h.svc.startCast({ ...base, subtitles: [hi, SUP_EN], activeSubtitleId: null });
    vi.spyOn(priv(h.svc), 'reloadCastStream').mockResolvedValue();
    await h.svc.selectSubtitle('emb-5');
    expect(h.trackManager.saveSubtitleSelection).toHaveBeenLastCalledWith(MEDIA_ID, 'en', true, true, false, true, undefined);
    await h.svc.selectSubtitle('ext-13');
    expect(h.trackManager.saveSubtitleSelection).toHaveBeenLastCalledWith(MEDIA_ID, 'en', undefined, false, true, undefined, undefined);
    await h.svc.selectSubtitle(null);
    expect(h.trackManager.saveSubtitleSelection).toHaveBeenLastCalledWith(MEDIA_ID, null, undefined, false, false, undefined, undefined);
  });

  it('remembers the variant of an embedded pick', async () => {
    const h = setup();
    h.svc.startCast({ ...base, subtitles: [sub({ id: 'emb-6', language: 'pt', languageTag: 'pt-PT' }), SUP_EN], activeSubtitleId: null });
    vi.spyOn(priv(h.svc), 'reloadCastStream').mockResolvedValue();
    await h.svc.selectSubtitle('emb-6');
    expect(h.trackManager.saveSubtitleSelection).toHaveBeenLastCalledWith(MEDIA_ID, 'pt', undefined, true, false, undefined, 'pt-PT');
  });
});

describe('cast stop', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('forgets the media and its resume state so no bar or reloaded renderer shows it', () => {
    const { svc, cast } = setup();
    svc.startCast({ ...base, subtitles: [], activeSubtitleId: null });
    svc.clear();
    expect(svc.mediaId()).toBe(0);
    expect(cast.clearResumeState).toHaveBeenCalledWith('video');
  });

  it('saves its resume state as video', () => {
    const { svc, cast } = setup();
    svc.startCast({ ...base, subtitles: [], activeSubtitleId: null });
    TestBed.tick();
    expect(cast.saveResumeState).toHaveBeenCalledWith('video', expect.objectContaining({ mediaFileId: MEDIA_FILE_ID }));
  });
});

describe('cast quick start', () => {
  afterEach(() => TestBed.resetTestingModule());

  const rows = (...ids: number[]) =>
    ids.map((id) => ({
      id,
      mediaFileId: MEDIA_FILE_ID,
      language: 'en',
      codec: 'hdmv_pgs_subtitle',
      relativePath: 'a.sup', external: true,
      streamIndex: null,
    }));

  it('starts on what the player rules pick, and burns in a bitmap sidecar', async () => {
    const h = setup({ autoSelect: (subs) => subs[0] });
    h.subtitlesApi.getForMedia.mockResolvedValue(rows(21));
    const startCast = vi.spyOn(h.svc, 'startCast');

    await h.svc.quickStart({
      mediaFileId: MEDIA_FILE_ID,
      mediaId: MEDIA_ID,
      streamInfo: { audio: [{ language: 'en' }, { language: 'fr' }] },
      startTime: 0,
    });

    expect(h.trackManager.autoSelectSubtitle.mock.calls[0][6]).toBe('fr');
    expect(startCast.mock.calls[0][0]).toMatchObject({ activeSubtitleId: 'ext-21', activeAudioStreamIndex: 1 });
    expect(h.streamingApi.getPlaybackInfo.mock.calls[0][2]).toBe(21);
    expect(priv(h.svc).activeBurnInId).toBe(21);
  });

  it('settles a burn-in the server dropped at the first start, like at a reload', async () => {
    const h = setup({ autoSelect: (subs) => subs[0] });
    const row = (burnIn: boolean) => ({
      id: 14, mediaFileId: MEDIA_FILE_ID, language: 'en', codec: 'ass', relativePath: 'a.ass', external: true, burnIn,
    });
    h.subtitlesApi.getForMedia.mockResolvedValueOnce([row(true)] as never).mockResolvedValue([row(false)] as never);
    h.streamingApi.getPlaybackInfo.mockImplementation(async (..._a: unknown[]) => ({
      playMethod: 'Transcode', playUrl: '', sessionId: 'sid', qualities: [], burnInDropped: 14,
    }));

    await h.svc.quickStart({ mediaFileId: MEDIA_FILE_ID, mediaId: MEDIA_ID, streamInfo: { audio: [] }, startTime: 0 });

    const load = h.cast.loadMedia.mock.calls[0][0] as { subtitles: unknown[]; activeSubtitleTrackId: number };
    expect([load.subtitles.length, load.activeSubtitleTrackId]).toEqual([1, 1]);
    expect(h.svc.activeSubtitleId()).toBe('ext-14');
    expect(priv(h.svc).activeBurnInId).toBeNull();
  });

  it('sends the media title, episode label and artwork read from the media, whatever the caller passed', async () => {
    const h = setup();
    h.mediaService.getOne.mockResolvedValue({
      id: MEDIA_ID, title: 'Show', fanartUrl: '/f.jpg', posterUrl: '/p.jpg', files: [],
      seasons: [{ seasonNumber: 1, episodes: [{ id: 10, episodeNumber: 2, title: 'Pilot' }] }],
    });
    await h.svc.quickStart({
      mediaFileId: MEDIA_FILE_ID, mediaId: MEDIA_ID, episodeId: 10, streamInfo: { audio: [] }, startTime: 0,
    });
    expect(h.cast.loadMedia.mock.calls[0][0]).toMatchObject({ title: 'Show', subtitle: 'S1:E2 - Pilot', posterUrl: 'https://server.test/f.jpg' });
  });

  it('reads an already loaded media without fetching it', async () => {
    const h = setup();
    const media = { id: MEDIA_ID, title: 'Loaded', files: [] } as unknown as Media;
    await h.svc.quickStart({ mediaFileId: MEDIA_FILE_ID, mediaId: MEDIA_ID, media, streamInfo: { audio: [] }, startTime: 0 });
    expect(h.mediaService.getOne).not.toHaveBeenCalled();
    expect(h.cast.loadMedia.mock.calls[0][0]).toMatchObject({ title: 'Loaded' });
  });

  describe('with the picks made on the detail page', () => {
    const start = (h: ReturnType<typeof setup>, tracks: { fileId: number; audioStreamIndex?: number; subtitleId?: string | null }) =>
      h.svc.quickStart({
        mediaFileId: MEDIA_FILE_ID,
        mediaId: MEDIA_ID,
        streamInfo: { audio: [{ language: 'en' }, { language: 'fr' }] },
        startTime: 0,
        tracks,
      });

    it('hands them to the audio and subtitle resolvers, and starts on them', async () => {
      const h = setup({ autoSelect: (subs) => subs[0] });
      h.subtitlesApi.getForMedia.mockResolvedValue(rows(21));
      h.playerSettings.resolveAudioStreamIndex.mockImplementation((...a) => (a[4] as number | undefined) ?? 1);
      const startCast = vi.spyOn(h.svc, 'startCast');

      await start(h, { fileId: MEDIA_FILE_ID, audioStreamIndex: 0, subtitleId: null });

      expect(h.playerSettings.resolveAudioStreamIndex.mock.calls[0][4]).toBe(0);
      expect(h.trackManager.autoSelectSubtitle.mock.calls[0][7]).toBeNull();
      expect(startCast.mock.calls[0][0]).toMatchObject({ activeAudioStreamIndex: 0 });
      expect(h.trackManager.saveSubtitleSelection).not.toHaveBeenCalled();
      expect(h.trackManager.saveAudioSelection).not.toHaveBeenCalled();
    });

    it('ignores picks made on another file', async () => {
      const h = setup();
      await start(h, { fileId: MEDIA_FILE_ID + 1, audioStreamIndex: 0, subtitleId: 'ext-21' });
      expect(h.playerSettings.resolveAudioStreamIndex.mock.calls[0][4]).toBeUndefined();
      expect(h.trackManager.autoSelectSubtitle.mock.calls[0][7]).toBeUndefined();
    });
  });

  it('gives the quick-start subtitle rows the two-line menu labels', async () => {
    const h = setup();
    h.subtitlesApi.getForMedia.mockResolvedValue(rows(21));
    await h.svc.quickStart({
      mediaFileId: MEDIA_FILE_ID,
      mediaId: MEDIA_ID,
      streamInfo: { audio: [{ language: 'en' }] },
      startTime: 0,
    });
    const [row] = h.svc.availableSubtitles();
    expect([row.head, row.sub]).toEqual([row.language, '']);
  });

  it('starts without subtitles when the rules pick none', async () => {
    const h = setup();
    h.subtitlesApi.getForMedia.mockResolvedValue(rows(21));
    await h.svc.quickStart({
      mediaFileId: MEDIA_FILE_ID,
      mediaId: MEDIA_ID,
      streamInfo: { audio: [{ language: 'en' }] },
      startTime: 0,
    });
    expect(h.svc.activeSubtitleId()).toBeNull();
    expect(h.streamingApi.getPlaybackInfo.mock.calls[0][2]).toBeUndefined();
  });
});

describe('cast start from the player', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('makes one cast playback-info call and builds the ladder from it', async () => {
    const { svc, streamingApi } = setup();
    svc.startCast({
      ...base, subtitles: [PGS_EN], activeSubtitleId: 'emb-4', activeQualityId: 'original', qualities: [],
    });
    await svc.reloadCastStream(5, true, 'original');
    const calls = streamingApi.getPlaybackInfo.mock.calls as unknown as unknown[][];
    expect(calls).toHaveLength(1);
    expect(calls[0][1]).toEqual(svc.getCastDeviceProfile());
    expect(calls[0][2]).toBe(12);
    expect(svc.availableQualities().map((q) => q.id)).toEqual(['1080p']);
    expect(svc.activeQualityId()).toBe('1080p');
  });
});
