import type { PlaybackSource } from '../../core/services/playback/playback-source';
import { HttpErrorResponse } from '@angular/common/http';
import { localSource } from './playback-source';
import type { PlaybackError } from '../../core/services/playback-engine/playback-error';
import { provideZonelessChangeDetection, signal } from '@angular/core';
import { ComponentFixtureAutoDetect, TestBed } from '@angular/core/testing';
import { PostureService } from '../../core/services/posture.service';
import { ActivatedRoute, Router } from '@angular/router';
import { provideTranslateService, TranslateLoader } from '@ngx-translate/core';
import { Capacitor } from '@capacitor/core';
import { EMPTY, of, Subject } from 'rxjs';
import { vi, afterEach, describe, it, expect } from 'vitest';
import { AirPlayService } from '../../core/services/airplay.service';
import { OffPagePlayer } from '../../core/services/playback/off-page-player';
import { PlaybackSession } from '../../core/services/playback/playback-session';
import { PlayerComponent } from './player';
import { PlayerStateService } from '../../core/services/player-state.service';
import { StreamingApiService, PlaybackInfoResponse } from '../../core/services/api/streaming-api.service';
import { MediaService, Media } from '../../core/services/api/media.service';
import { BrowserDeviceProfileService, DeviceProfile } from '../../core/services/browser-device-profile.service';
import { SseService, RemoteCommand } from '../../core/services/sse.service';
import { RemoteService } from '../../core/services/remote.service';
import { AuthService } from '../../core/services/auth.service';
import { CastService } from '../../core/services/cast.service';
import { MusicCastOutput } from '../../core/services/audio-player/music-cast-output';
import { CastPlayerService } from '../../core/services/cast-player.service';
import { PlaybackHeartbeat } from '../../core/services/playback/playback-heartbeat';
import { CastPlaybackTarget } from '../../core/services/cast-playback-target';
import { RemotePlaybackTarget } from '../../core/services/remote-playback-target';
import { CastSettingsService } from '../../core/services/cast-settings.service';
import { NativeEngine } from '../../core/services/playback-engine/native-engine';
import { TizenEngine } from '../../core/services/playback-engine/tizen-engine';
import { DownloadManagerService } from '../../core/services/download-manager.service';
import { OfflinePlaybackSyncService } from '../../core/services/offline-playback-sync.service';
import { AutoDownloadService } from '../../core/services/auto-download.service';
import { NetworkService } from '../../core/services/network.service';
import { SpeedTestService } from '../../core/services/speed-test.service';
import { DownloadCacheService } from '../../core/services/download-cache.service';
import { ServerConfigService } from '../../core/services/server-config.service';
import { NavigationHistoryService } from '../../core/services/navigation-history.service';
import { ToastService } from '../../core/services/toast.service';
import { NavbarService } from '../../core/services/navbar.service';
import { TrackManagerService } from '../../core/services/track-manager.service';
import { QualityManagerService } from '../../core/services/quality-manager.service';
import { PlayerSettingsService } from '../../core/services/player-settings.service';
import { DeviceService } from '../../core/services/device.service';
import { DesktopEngine } from '../../core/services/playback-engine/desktop-engine';
import { ENGINE_TRAITS, EngineKind } from '../../core/services/engine-traits';
import { SessionSyncService } from '../../core/services/session-sync.service';
import { LoadTimeoutError } from '../../core/services/playback-engine/playback-error';

/*
 * Angular's vitest builder refuses `vi.mock` on relative specifiers, so the
 * real ShakaEngine (and its `shaka-player` dependency) can't be swapped out
 * that way. These are white-box tests instead: the component is constructed
 * via TestBed (so every injected service, computed and `effect()` is real —
 * only I/O boundaries are faked below), then the pre-roll orchestration
 * methods are driven directly, with `engine` seeded to a plain fake object.
 * `TestBed.tick()` flushes the component's own `effect()`s (registered at
 * construction) without ever calling `ngAfterViewInit` or touching a real
 * playback engine.
 */

async function flush(times = 40) {
  for (let i = 0; i < times; i++) await Promise.resolve();
}

const MAIN_FILE_ID = 1;
const TRAILER_FILE_ID = 99;
const MEDIA_ID = 10;
const DEVICE_PROFILE = { deviceType: 'desktop', supportsAbr: true } as DeviceProfile;

function buildPi(mediaFileId: number, overrides: Partial<PlaybackInfoResponse> = {}): PlaybackInfoResponse {
  return {
    startAtSeconds: 0,
    mediaFileId,
    playMethod: 'DirectPlay',
    playUrl: '',
    contentType: 'video/mp4',
    transcodeReasons: [],
    videoCopyStream: true,
    audioCopyStream: true,
    outputVideoCodec: 'h264',
    outputAudioCodec: 'aac',
    outputContainer: 'mp4',
    hwAccel: 'none',
    tonemapping: false,
    source: { container: 'mp4', videoCodec: 'h264', audioCodec: 'aac', durationSeconds: mediaFileId === TRAILER_FILE_ID ? 30 : 100 },
    sessionId: `sid-${mediaFileId}`,
    ...overrides,
  };
}

function fakeEngine() {
  const loadCalls: { url: string; startTime?: number; mimeType?: string }[] = [];
  const handlers = new Map<string, Set<(data: any) => void>>();
  let gate: Promise<void> | null = null;
  return {
    loadCalls,
    /** The next loads start (`loadCalls`) but settle only on `release()` or `fail()`. */
    holdLoads() {
      let release!: () => void;
      let fail!: (e: unknown) => void;
      const held = new Promise<void>((res, rej) => ((release = res), (fail = rej)));
      held.catch(() => {});
      gate = held;
      return {
        release: () => ((gate = null), release()),
        fail: (e: unknown) => ((gate = null), fail(e)),
      };
    },
    currentTime: 0,
    duration: 100,
    muted: false,
    volume: 1,
    resetRecoveryGuard: vi.fn(),
    unload: vi.fn(async () => {}),
    load: vi.fn(async (url: string, startTime?: number, mimeType?: string) => {
      loadCalls.push({ url, startTime, mimeType });
      await gate;
    }),
    play: vi.fn(async () => {}),
    pause: vi.fn(async () => {}),
    seek: vi.fn(async (_t: number) => {}),
    destroy: vi.fn(async () => {}),
    selectAudioTrack: vi.fn(async (_id: string) => {}),
    getAudioTracks: vi.fn(() => [] as any[]),
    configure: vi.fn(),
    getVariantTracks: vi.fn(() => [] as any[]),
    getStats: vi.fn(() => ({ droppedFrames: 0 }) as any),
    addTextTrack: vi.fn(async (..._args: any[]) => ({ id: 'track' }) as any),
    selectTextTrack: vi.fn(),
    setTextVisibility: vi.fn(),
    // Minimal pub/sub so tests can wire the real listener method
    // (wireErrorRecovery) and fire an event.
    on: (event: string, handler: (data: any) => void) => {
      if (!handlers.has(event)) handlers.set(event, new Set());
      handlers.get(event)!.add(handler);
    },
    off: (event: string, handler: (data: any) => void) => {
      handlers.get(event)?.delete(handler);
    },
    emit: (event: string, data: any) => {
      for (const h of handlers.get(event) ?? []) h(data);
    },
  };
}

const MOVIE: Media = {
  id: MEDIA_ID,
  title: 'Test Movie',
  originalTitle: 'Test Movie',
  year: 2024,
  type: 'movie',
  tmdbId: 1,
  overview: '',
  status: 'released',
  monitored: true,
  posterUrl: null,
  fanartUrl: null,
  logoUrl: null,
  additionalFanartUrls: [],
  rating: 0,
  runtime: 100,
  files: [{ id: MAIN_FILE_ID, quality: '1080p', relativePath: 'x', size: 0, streamInfo: { durationSeconds: 100 } as any }],
};

type Harness = Awaited<ReturnType<typeof createHarness>>;

/** The session id the last playback-info call answered. */
const lastSid = async (h: { streamingApi: { getPlaybackInfo: { mock: { results: { value: unknown }[] } } } }) =>
  ((await h.streamingApi.getPlaybackInfo.mock.results.at(-1)!.value) as PlaybackInfoResponse).sessionId;

/** Commits `pi` (or forgets the session) through a loader op, as a launch's negotiation does. */
async function seed(component: any, pi: Partial<PlaybackInfoResponse> | null): Promise<void> {
  if (!pi) {
    component.loader.forget();
    return;
  }
  await component.loader.run('launch', (op: any) => op.negotiate(() => Promise.resolve(pi as PlaybackInfoResponse), { replace: false }));
}

/** A reload body run inside a loader op, as the recovery or a hand-back runs it. */
const refresh = (c: any, pos: number, opts: Record<string, unknown>) =>
  c.loader.run('resume', (op: unknown) => c.refreshSidAndReload(op, pos, opts), true);
const reloadInOp = (c: any, pos: number, opts: Record<string, unknown>) =>
  c.loader.run('resume', (op: unknown) => c.reloadAt(op, pos, opts), true);

/** Runs the pre-roll step of a launch inside a loader op, as `launch` does. */
function startPreRoll(h: { component: any }, startTime: number | undefined) {
  return h.component.loader.run('launch', (op: unknown) => h.component.maybeStartPreRoll(op, startTime));
}

async function createHarness(opts: {
  preRoll?: { mediaFileId: number; labelKey?: string; skippable?: boolean }[];
  trailerPlaybackInfo?: PlaybackInfoResponse | 'reject';
} = {}) {
  const router = {
    getCurrentNavigation: () => null,
    navigate: vi.fn().mockResolvedValue(true),
    navigateByUrl: vi.fn().mockResolvedValue(true),
    url: '/watch/1',
  };
  // Every negotiation opens a fresh session, as the server does.
  let opened = 0;
  const fresh = (pi: PlaybackInfoResponse): PlaybackInfoResponse => ({ ...pi, sessionId: `${pi.sessionId}-${++opened}` });
  const getPlaybackInfo = vi.fn(async (mediaFileId: number) => {
    if (mediaFileId === MAIN_FILE_ID) return fresh(buildPi(MAIN_FILE_ID, { preRoll: opts.preRoll }));
    if (mediaFileId === TRAILER_FILE_ID) {
      if (opts.trailerPlaybackInfo === 'reject') throw new Error('negotiation failed');
      return opts.trailerPlaybackInfo ?? fresh(buildPi(TRAILER_FILE_ID));
    }
    return fresh(buildPi(mediaFileId));
  });
  const getPlaybackState = vi.fn(async () => null);
  const stopSession = vi.fn(async () => ({}));
  const updatePlaybackState = vi.fn(async () => ({}));
  const directUrl = (id: number, sid?: string) => `stream://${id}?sid=${sid}`;
  const getHlsUrl = vi.fn(
    (id: number, quality?: string, startAt?: number, sid?: string) =>
      `hls://${id}?q=${quality}&startAt=${startAt}&sid=${sid}`,
  );
  // Mirrors the real dispatch (DirectPlay -> raw stream, else -> HLS master)
  // via the two mocks above, so existing loadCalls assertions stay valid.
  const buildPlayUrl = vi.fn(
    (
      pi: { mediaFileId: number; playMethod: string; sessionId?: string },
      opts: { sid?: string; startAt?: number; startQuality?: string } = {},
    ) => {
      const sid = opts.sid ?? pi.sessionId;
      return pi.playMethod === 'DirectPlay'
        ? directUrl(pi.mediaFileId, sid)
        : getHlsUrl(pi.mediaFileId, opts.startQuality, opts.startAt, sid);
    },
  );

  const streamingApi = {
    getPlaybackInfo,
    getEdl: vi.fn(async () => [] as unknown[]),
    getPlaybackState,
    stopSession,
    updatePlaybackState,
    getHlsUrl,
    buildPlayUrl,
    stopSessionRequest: vi.fn(() => ({ url: 'stop://x', init: { method: 'DELETE', keepalive: true } })),
    positionRequest: vi.fn((id: number) => ({ url: `pos://${id}`, init: { method: 'PUT', keepalive: true } })),
    getThumbnailMetadataUrl: vi.fn(() => ''),
    getThumbnailSpriteUrl: vi.fn(() => ''),
    getSubtitleUrl: vi.fn(() => ''),
    getEmbeddedSubtitleUrl: vi.fn(() => ''),
  };

  const registered: any[] = [];
  TestBed.configureTestingModule({
    providers: [
      { provide: SessionSyncService, useValue: { registerPlayer: (p: unknown) => (registered.push(p), () => {}), registerResumer: () => () => {}, handleSuperseded: vi.fn() } },
      provideZonelessChangeDetection(),
      // Never render: tests drive the class, and some wait in real time.
      { provide: ComponentFixtureAutoDetect, useValue: false },
      provideTranslateService({
        lang: 'en',
        loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } },
      }),
      {
        provide: ActivatedRoute,
        useValue: { snapshot: { params: { mediaFileId: String(MAIN_FILE_ID) }, queryParams: {} } },
      },
      {
        provide: Router,
        useValue: router,
      },
      { provide: StreamingApiService, useValue: streamingApi },
      {
        provide: MediaService,
        useValue: { getOne: vi.fn(async () => MOVIE), getFileOwner: vi.fn(() => Promise.reject(new Error('unmocked'))) },
      },
      {
        provide: BrowserDeviceProfileService,
        useValue: {
          getProfile: () => DEVICE_PROFILE,
          playableAudioCodecs: () => [], maxAudioChannels: () => 2,
          offersPassthrough: () => false,
          whenDesktopProbed: () => Promise.resolve(),
          engineTraits: () => ENGINE_TRAITS[EngineKind.WEB],
        },
      },
      { provide: SseService, useValue: { connectionId: () => null, on: () => EMPTY, stopped: EMPTY, connected: () => false, targetId: () => null, partyEvents: new Subject(), likeEvents: new Subject() } },
      {
        provide: RemoteService,
        useValue: {
          validated: new Subject<RemoteCommand>(),
          registerLoader: vi.fn(),
          markApplied: vi.fn(),
          lastAppliedCmdId: () => null,
          lastCmdRefused: () => null,
          isRemoting: () => false,
          selectedTargetId: () => null,
          playTarget: () => null,
          observedTargetId: () => null,
          targetState: () => null,
        },
      },
      {
        provide: AuthService,
        useValue: {
          ensureStreamToken: vi.fn(async () => 'tok'),
          playbackTokenFor: () => 'tok',
          accessToken: 'tok',
          user: () => ({ id: 1 }),
          hasServerFeature: () => true,
        },
      },
      {
        provide: CastService,
        useValue: {
          isConnected: () => false,
          deviceName: () => null,
          resumedState: () => null,
          settled: Promise.resolve(),
          receiverPlays: () => true,
          isAvailable: () => false,
          connecting: () => false,
          currentTime: () => 0,
          duration: () => 0,
          disconnect: vi.fn(),
          requestSession: vi.fn(),
          pause: vi.fn(),
          play: vi.fn(),
        },
      },
      { provide: MusicCastOutput, useValue: { attach: () => () => {}, active: signal(false), isConnected: () => false, hasMedia: signal(false), hasNext: () => false, dropNext: () => {}, clearStems: () => {}, stop: () => {}, release: () => {} } },
      { provide: CastPlaybackTarget, useValue: { isConnected: signal(false) } },
      { provide: RemotePlaybackTarget, useValue: { isConnected: () => false, isObserving: () => false } },
      {
        provide: CastPlayerService,
        useValue: {
          liveSessionId: () => undefined,
          controlOnly: () => false,
          qoeSample: () => null,
          getCastDeviceProfile: () => DEVICE_PROFILE,
          reloadCastStream: vi.fn(),
          startCast: vi.fn(),
          clear: vi.fn(),
          activeAudioStreamIndex: () => undefined,
          activeSubtitleId: () => null,
          resolveStartSubtitle: vi.fn(async () => null),
        },
      },
      { provide: CastSettingsService, useValue: { get: () => ({ maxQuality: 'auto' }) } },
      { provide: ServerConfigService, useValue: { isNative: false, resolveUrl: (u: string) => u, serverUrl: () => '' } },
      { provide: NavigationHistoryService, useValue: { originUrl: null } },
      { provide: ToastService, useValue: { error: vi.fn(), success: vi.fn(), info: vi.fn() } },
      { provide: NavbarService, useValue: { markAsBackNavigation: vi.fn() } },
      {
        provide: TrackManagerService,
        useValue: {
          loadSubtitles: vi.fn(async () => []),
          autoSelectSubtitle: vi.fn(async () => {}),
          saveSubtitleSelection: vi.fn(),
          saveAudioSelection: vi.fn(),
          describeSubtitle: vi.fn((s: { language: string; forced?: boolean }) => ({
            label: s.language, menuHead: s.language, menuSub: s.forced ? 'forced' : '',
          })),
        },
      },
      {
        provide: DeviceService,
        useValue: {
          isTv: () => false,
          isAndroidNative: () => false,
          isIosNative: () => false,
          reducedEffects: () => false,
          isTouch: () => false,
          isDpad: () => false,
          isDesktop: () => true,
          formFactor: () => 'desktop',
          tvPlatform: () => null,
          desktopPlatform: () => null,
          isDesktopNative: () => false,
        },
      },
      { provide: DownloadManagerService, useValue: { tasks: () => [], localSource: vi.fn(async () => null), playerFileUrl: vi.fn(async () => null) } },
      {
        provide: OfflinePlaybackSyncService,
        useValue: { queue: vi.fn(), record: vi.fn(), owner: () => 'a', now: () => Date.now(), owesWatched: () => false, resumePositionFor: vi.fn(() => null) },
      },
      { provide: AutoDownloadService, useValue: { onItemCompleted: vi.fn(async () => {}) } },
      { provide: NetworkService, useValue: { isOnline: () => true, away: () => false } },
      { provide: SpeedTestService, useValue: { measureIfStale: vi.fn(async () => {}) } },
      { provide: DownloadCacheService, useValue: { load: vi.fn(() => []) } },
    ],
  });

  const fixture = TestBed.createComponent(PlayerComponent);
  const component = fixture.componentInstance as any;
  // The server still serves the list the test put on screen; a reload re-reads it.
  vi.mocked(TestBed.inject(TrackManagerService).loadSubtitles).mockImplementation(async () => component.subs.availableSubtitles());
  const state = TestBed.inject(PlayerStateService);
  const remoteService = TestBed.inject(RemoteService) as unknown as {
    validated: Subject<RemoteCommand>;
    markApplied: (id: string, refused?: string) => void;
    lastAppliedCmdId: () => string | null;
  };

  // Seed the state ngAfterViewInit would have produced for a main-item launch.
  component.setItem({ fileId: MAIN_FILE_ID, mediaId: MEDIA_ID, episodeId: undefined, media: MOVIE });
  await seed(component, buildPi(MAIN_FILE_ID, { preRoll: opts.preRoll }));
  component.initCompleted = true;
  const engine = fakeEngine();
  component.engine = engine;
  component.attachLocalOutput();

  return {
    fixture,
    component,
    state,
    heartbeat: TestBed.inject(PlaybackHeartbeat),
    streamingApi,
    engine,
    router,
    remoteService,
    registered,
    get navigated(): boolean {
      return router.navigate.mock.calls.length > 0;
    },
  };
}

describe('PlayerComponent pre-roll', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  it('plays the pre-roll item before the main item, then the main item after it ends', async () => {
    const h = await createHarness({ preRoll: [{ mediaFileId: TRAILER_FILE_ID, labelKey: 'x' }] });

    await startPreRoll(h, undefined);

    expect(h.component.preRollActive()).toBe(true);
    expect(h.component.mediaFileId).toBe(TRAILER_FILE_ID);
    expect(h.streamingApi.stopSession).toHaveBeenCalledWith(`sid-${MAIN_FILE_ID}`, expect.anything());

    // preRollAdvanceEffect is what calls advancePreRoll() once state.ended()
    // latches — exercised directly here because Angular's only TestBed hook
    // to flush a live effect (tick()/flushEffects()) also forces a full
    // component render, which would construct a real ShakaEngine (unmockable
    // for a relative import under this project's vitest builder) and crash
    // on unrelated template directives this suite never sets up.
    h.state.ended.set(true);
    await h.component.advancePreRoll();
    await flush();

    expect(h.component.preRollActive()).toBe(false);
    expect(h.component.mediaFileId).toBe(MAIN_FILE_ID);
    expect(h.engine.loadCalls.at(-1)?.url).toBe(`stream://${MAIN_FILE_ID}?sid=${await lastSid(h)}`);
  });

  it('skips pre-roll entirely on a resume launch (startTime > 0)', async () => {
    const h = await createHarness({ preRoll: [{ mediaFileId: TRAILER_FILE_ID }] });

    await startPreRoll(h, 120);

    expect(h.component.preRollActive()).toBe(false);
    expect(h.component.mediaFileId).toBe(MAIN_FILE_ID);
    // On the recorded ids: `expect.anything()` never matches the `undefined` args this call passes.
    expect(h.streamingApi.getPlaybackInfo.mock.calls.map((c: unknown[]) => c[0])).not.toContain(TRAILER_FILE_ID);
  });

  it('a failing pre-roll negotiation does not stop the main video from playing', async () => {
    const h = await createHarness({ preRoll: [{ mediaFileId: TRAILER_FILE_ID }], trailerPlaybackInfo: 'reject' });

    await startPreRoll(h, undefined);

    expect(h.component.preRollActive()).toBe(false);
    expect(h.component.mediaFileId).toBe(MAIN_FILE_ID);
    expect(h.streamingApi.stopSession).not.toHaveBeenCalled();
  });

  /** Closing before the seek to the resume point lands must not write the
   *  engine's 0 over it. ExoPlayer renders its first frame before that seek, so
   *  the guard reads the clock rather than `videoStarted`. */
  it.each([false, true])(
    'reports the resume point while the clock still reads 0 (videoStarted=%s)',
    async (started) => {
      const h = await createHarness();
      (h.component as unknown as { pendingStartTime: number }).pendingStartTime = 3600;
      h.state.videoStarted.set(started);
      h.engine.currentTime = 0;

      await h.component.savePosition();

      expect(h.streamingApi.updatePlaybackState).toHaveBeenCalledWith(
        MEDIA_ID,
        expect.objectContaining({ positionSeconds: 3600 }),
      );
    },
  );

  it('reports the engine once it moves, and never substitutes again', async () => {
    const h = await createHarness();
    const c = h.component as unknown as { pendingStartTime: number };
    c.pendingStartTime = 3600;
    h.engine.currentTime = 12;

    await h.component.savePosition();
    expect(c.pendingStartTime).toBe(0);

    // A later reading of 0 is the truth: the user seeked to the start.
    h.engine.currentTime = 0;
    h.heartbeat.lastSaveAt = 0;
    await h.component.savePosition();

    expect(h.streamingApi.updatePlaybackState).toHaveBeenLastCalledWith(
      MEDIA_ID,
      expect.objectContaining({ positionSeconds: 0 }),
    );
  });

  it('sends no heartbeat while the error card is up', async () => {
    const h = await createHarness();
    h.engine.currentTime = 12;
    h.state.setError('failed');

    await h.component.savePosition(true);

    expect(h.streamingApi.updatePlaybackState).not.toHaveBeenCalled();
  });

  it('does not queue a beat the server refuses', async () => {
    const h = await createHarness();
    h.engine.currentTime = 12;
    h.streamingApi.updatePlaybackState.mockRejectedValueOnce(new HttpErrorResponse({ status: 409 }) as never);

    await h.component.savePosition(true);

    expect(TestBed.inject(OfflinePlaybackSyncService).queue).not.toHaveBeenCalled();
  });

  it('records no progress while a pre-roll item is playing', async () => {
    const h = await createHarness({ preRoll: [{ mediaFileId: TRAILER_FILE_ID }] });
    await startPreRoll(h, undefined);
    expect(h.component.preRollActive()).toBe(true);

    await h.component.savePosition();

    expect(h.streamingApi.updatePlaybackState).not.toHaveBeenCalled();
  });

  it('skip advances past the current pre-roll item onto the main video', async () => {
    const h = await createHarness({ preRoll: [{ mediaFileId: TRAILER_FILE_ID, skippable: true }] });
    await startPreRoll(h, undefined);
    expect(h.component.preRollActive()).toBe(true);
    expect(h.component.preRollSkippable()).toBe(true);

    h.component.skipPreRoll();
    await flush();

    expect(h.component.preRollActive()).toBe(false);
    expect(h.engine.loadCalls.at(-1)?.url).toBe(`stream://${MAIN_FILE_ID}?sid=${await lastSid(h)}`);
  });

  it('an in-place episode advance does not replay pre-roll, and still resumes that episode', async () => {
    const NEXT_FILE_ID = 2;
    // Already on the main item, as for every non-launch reload (advance(), the queue, a retry).
    const h = await createHarness();
    // The backend answers `preRoll` on every playback-info call, including a plain in-place
    // reload — the client must ignore it there.
    h.streamingApi.getPlaybackInfo.mockResolvedValueOnce(
      buildPi(NEXT_FILE_ID, { preRoll: [{ mediaFileId: TRAILER_FILE_ID }], startAtSeconds: 42 }),
    );

    await h.component.reloadForEpisode(NEXT_FILE_ID, MEDIA_ID, undefined);
    await flush();

    expect(h.component.preRollActive()).toBe(false);
    expect(h.streamingApi.getPlaybackInfo.mock.calls.map((c: unknown[]) => c[0])).not.toContain(TRAILER_FILE_ID);
    // A normal reload resumes at the server's start; only a pre-roll transition skips it.
    expect(h.streamingApi.getPlaybackState).not.toHaveBeenCalled();
    expect(h.engine.loadCalls.at(-1)?.startTime).toBe(42);
    expect(h.engine.loadCalls.at(-1)?.url).toBe(`stream://${NEXT_FILE_ID}?sid=sid-${NEXT_FILE_ID}`);
  });

  it('clears the burn-in pick the server reports as dropped', async () => {
    const h = await createHarness();
    h.component.subs.activeBurnInId = 7;
    h.component.subs.activeSubtitleId.set('burn-7');
    h.streamingApi.getPlaybackInfo.mockResolvedValueOnce(buildPi(MAIN_FILE_ID, { burnInDropped: 7 }));

    await h.component.negotiatePlayback();

    expect((h.streamingApi.getPlaybackInfo.mock.calls.at(-1) as unknown[])[2]).toBe(7);
    expect(h.component.subs.activeBurnInId).toBeNull();
    expect(h.component.subs.activeSubtitleId()).toBeNull();
    expect(TestBed.inject(ToastService).info).toHaveBeenCalledWith('player.subtitle_not_shown');
  });

  it('a pre-roll transition does not resume it from the main film\'s stored position', async () => {
    const h = await createHarness({ preRoll: [{ mediaFileId: TRAILER_FILE_ID }] });
    await startPreRoll(h, undefined);
    h.streamingApi.getPlaybackInfo.mockResolvedValueOnce(buildPi(TRAILER_FILE_ID, { startAtSeconds: 42 }));

    h.component.skipPreRoll();
    await flush();

    // `noResumeLookup`: the stored position belongs to the film, not to what plays before it.
    expect(h.engine.loadCalls.at(-1)?.startTime ?? 0).toBe(0);
  });

  it('keeps progress gated while remounting away from a dead pre-roll', async () => {
    const h = await createHarness({ preRoll: [{ mediaFileId: TRAILER_FILE_ID }] });
    await startPreRoll(h, undefined);
    expect(h.component.preRollActive()).toBe(true);

    h.component.remountWithoutPreRoll();
    await flush();

    // Teardown calls savePosition on the way out; ungated, the trailer's playhead
    // and duration would be written against the film's row.
    await h.component.savePosition();
    expect(h.streamingApi.updatePlaybackState).not.toHaveBeenCalled();
  });

  it('reaches the main video even when a transition is refused', async () => {
    const h = await createHarness({ preRoll: [{ mediaFileId: TRAILER_FILE_ID }] });
    await startPreRoll(h, undefined);
    expect(h.component.preRollActive()).toBe(true);
    // reloadForEpisode refuses silently without an engine, as it does mid-reload.
    h.component.engine = null;

    h.component.skipPreRoll();
    await flush();

    // A refusal must not strand the run on a finished trailer with no way forward.
    expect(h.navigated).toBe(true);
  });

});

describe('PlayerComponent startup pause', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  it('one tap pauses during launch, the next plays', async () => {
    const h = await createHarness();
    h.state.reset();
    h.component.onTogglePlay();
    expect(h.engine.pause).toHaveBeenCalledTimes(1);
    expect(h.state.uiPaused()).toBe(true);
    h.component.lastTogglePlayAt = 0;
    h.component.onTogglePlay();
    expect(h.engine.play).toHaveBeenCalledTimes(1);
    expect(h.state.uiPaused()).toBe(false);
  });

  it('plays on from where the viewer seeks back to after a natural end', async () => {
    const h = await createHarness();
    h.state.duration.set(1000);
    h.engine.duration = 1000;
    h.engine.currentTime = 1000;
    h.state.ended.set(true);
    h.state.paused.set(true);
    h.state.startingPlayback.set(false);
    const seek = vi.spyOn(h.component, 'seekInternal');
    h.component.onSeek(600);
    h.component.onTogglePlay();
    expect(seek.mock.calls).toEqual([[600]]);
    expect(h.engine.play).toHaveBeenCalledTimes(1);
  });

  it.each([
    [100.4, true],
    [99.6, true],
    [60, false],
  ])('a party idling at %s s of a finished 100 s film leaves it ended: %s', async (at, ended) => {
    const h = await createHarness();
    h.state.duration.set(100);
    h.engine.currentTime = 100;
    h.state.ended.set(true);
    h.component.localOutput.seek(at);
    expect(h.state.ended()).toBe(ended);
  });

  it('replays from the start on play after a natural end', async () => {
    const h = await createHarness();
    h.state.duration.set(1000);
    h.engine.currentTime = 1000;
    h.state.ended.set(true);
    h.state.paused.set(true);
    h.state.startingPlayback.set(false);
    const seek = vi.spyOn(h.component, 'seekInternal');
    h.component.onTogglePlay();
    expect(seek).toHaveBeenCalledWith(0);
    expect(h.engine.play).toHaveBeenCalledTimes(1);
    expect(h.state.ended()).toBe(false);
  });

  it('keeps an item the EDL ended watched until the viewer seeks back', async () => {
    const h = await createHarness();
    h.engine.duration = 1000;
    h.engine.currentTime = 800;
    h.component.edl.host.end();
    const reported = () => (h.streamingApi.updatePlaybackState.mock.calls.at(-1) as any[])[1].positionSeconds;
    await h.heartbeat.bank();
    expect(reported()).toBe(1000);
    h.component.seekInternal(100);
    h.engine.currentTime = 100;
    await h.heartbeat.bank();
    expect(reported()).toBe(100);
  });

  it('a remote pause during launch shows play', async () => {
    const h = await createHarness();
    h.state.reset();
    await h.component['remote'].applyRemoteCommand({ action: 'pause' });
    expect(h.state.startingPlayback()).toBe(false);
    expect(h.state.uiPaused()).toBe(true);
  });

  it('an admin pause during launch shows play', async () => {
    const h = await createHarness();
    h.state.reset();
    h.component.pausePlayback();
    expect(h.state.uiPaused()).toBe(true);
  });
});

describe('PlayerComponent wake / resume', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
    vi.unstubAllGlobals();
  });

  /** A clock gap the 1s tick can't explain = the process was frozen. */
  function sleep(component: any, ms: number) {
    component.recovery.lastTickAt = Date.now() - ms;
  }

  it('a clock gap warms the existing session instead of reloading the engine', async () => {
    const h = await createHarness();
    const fetchMock = vi.fn(async (_url: string) => ({ ok: true }) as any);
    vi.stubGlobal('fetch', fetchMock);
    h.state.playbackMode.set('transcode');
    await seed(h.component, buildPi(MAIN_FILE_ID, { playMethod: 'Transcode' }));
    h.engine.currentTime = 640;

    sleep(h.component, 10 * 60 * 1000);
    h.component.recovery.tickClockWatch();
    await flush();

    // Prewarm rides the live sid at the playhead: this is what revives the
    // backend session and respawns ffmpeg while the user is still paused.
    expect(fetchMock).toHaveBeenCalledTimes(1);
    const url = fetchMock.mock.calls[0]![0];
    expect(url).toContain(`sid=sid-${MAIN_FILE_ID}`);
    expect(url).toContain('startAt=640');
    // And a beat goes out now rather than up to 10s later.
    expect(h.streamingApi.updatePlaybackState).toHaveBeenCalled();
    // The whole point: no fresh sid, no engine.load(), so no black frame.
    expect(h.streamingApi.getPlaybackInfo).not.toHaveBeenCalled();
    expect(h.engine.loadCalls.length).toBe(0);
  });

  it('the frozen interval does not read as a stalled playhead', async () => {
    const h = await createHarness();
    vi.stubGlobal('fetch', vi.fn(async () => ({ ok: true }) as any));
    h.state.loading.set(false);
    h.state.paused.set(false);
    h.component.recovery.lastProgressPos = 640;
    h.component.recovery.lastProgressAt = Date.now() - 60_000;
    h.engine.currentTime = 640;
    h.engine.duration = 3600;

    sleep(h.component, 60_000);
    h.component.recovery.tickClockWatch();
    h.component.recovery.checkStall();
    await flush();

    // A stall recovery here would re-mint the sid and reload the engine.
    expect(h.streamingApi.getPlaybackInfo).not.toHaveBeenCalled();
    expect(h.engine.loadCalls.length).toBe(0);
  });

  it('a failed stream-token mint fails the load instead of baking the access token', async () => {
    const h = await createHarness();
    h.component.authService.ensureStreamToken = vi.fn(async () => null);

    await expect(h.component.requireStreamToken()).rejects.toThrow('stream token unavailable');
  });

  it('direct play has no encoder to warm', async () => {
    const h = await createHarness();
    const fetchMock = vi.fn(async () => ({ ok: true }) as any);
    vi.stubGlobal('fetch', fetchMock);
    h.state.playbackMode.set('direct');

    sleep(h.component, 60_000);
    h.component.recovery.tickClockWatch();
    await flush();

    expect(fetchMock).not.toHaveBeenCalled();
    expect(h.streamingApi.updatePlaybackState).toHaveBeenCalled();
  });

  it('a native tick beats the heartbeat once 10 s have passed since the last save', async () => {
    const h = await createHarness();
    vi.stubGlobal('fetch', vi.fn(async () => ({ ok: true }) as any));
    h.heartbeat.lastSaveAt = Date.now() - 4_000;
    h.component.heartbeatOnNativeTick();
    await flush();
    expect(h.streamingApi.updatePlaybackState).not.toHaveBeenCalled();

    h.heartbeat.lastSaveAt = Date.now() - 10_500;
    h.component.heartbeatOnNativeTick();
    await flush();
    expect(h.streamingApi.updatePlaybackState).toHaveBeenCalledTimes(1);
  });

  it('a heartbeat lost to the network is retried, not swallowed', async () => {
    const h = await createHarness();
    vi.stubGlobal('fetch', vi.fn(async () => ({ ok: true }) as any));
    h.streamingApi.updatePlaybackState.mockRejectedValueOnce(
      new Error('offline'),
    );

    await h.component.savePosition();
    expect(h.component.recovery.resumeDue).toBe(true);

    // Next tick, still online: the resume path runs again on its own.
    h.component.recovery.lastTickAt = Date.now();
    h.component.recovery.lastResumeAt = 0;
    h.heartbeat.lastSaveAt = 0;
    h.component.recovery.tickClockWatch();
    await flush();
    expect(h.component.recovery.resumeDue).toBe(false);
    expect(h.streamingApi.updatePlaybackState).toHaveBeenCalledTimes(2);
  });

});

describe('PlayerComponent seek OSD', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  const press = (key: string) =>
    ({ key, keyCode: 0, target: document.body, preventDefault: vi.fn(), stopPropagation: vi.fn() }) as unknown as KeyboardEvent;

  async function hiddenBar() {
    const h = await createHarness();
    const focusSeekbar = vi.fn();
    h.component.controls = () => ({ seekbar: () => ({ focus: focusSeekbar }) });
    h.component.onSeek = vi.fn();
    h.component.chrome.visible.set(false);
    h.component.chrome.seekOsd.set(false);
    return { ...h, focusSeekbar };
  }

  it('an arrow on a hidden bar raises the seek-only OSD with the seekbar focused, without seeking', async () => {
    const h = await hiddenBar();

    h.component['keyboard'].onKeyDown(press('ArrowRight'));

    expect(h.component.chrome.visible()).toBe(true);
    expect(h.component.chrome.seekOsd()).toBe(true);
    expect(h.focusSeekbar).toHaveBeenCalledTimes(1);
    expect(h.component.onSeek).not.toHaveBeenCalled();
  });

  it('a further arrow keeps the OSD, any other key escalates to the full bar', async () => {
    const h = await hiddenBar();

    h.component['keyboard'].onKeyDown(press('ArrowLeft'));
    h.component['keyboard'].onKeyDown(press('ArrowLeft'));
    expect(h.component.chrome.seekOsd()).toBe(true);

    h.component['keyboard'].onKeyDown(press('a'));
    expect(h.component.chrome.seekOsd()).toBe(false);
    expect(h.component.chrome.visible()).toBe(true);
  });

  it('hiding from the OSD fades out as-is, without flashing the full bar in', async () => {
    const h = await hiddenBar();

    h.component['keyboard'].onKeyDown(press('ArrowRight'));
    h.component.chrome.hide();

    expect(h.component.chrome.visible()).toBe(false);
    // The tier survives the hide: clearing it here would remount every full-bar
    // row for the length of the fade-out.
    expect(h.component.chrome.seekOsd()).toBe(true);
    expect(h.component.nativeSubtitleBottomBump()).toBe(0);
  });

  it('OK on a hidden bar raises it instead of pressing the button it holds', async () => {
    const h = await hiddenBar();
    const e = press('Enter');

    h.component['keyboard'].onKeyDown(e);

    expect(h.component.chrome.visible()).toBe(true);
    // Swallowed: the first focusable in the bar is the back arrow, and
    // activating it would quit the player.
    expect(e.preventDefault).toHaveBeenCalled();
  });

  it('lets a focused reaction row pick and send with the bar hidden', async () => {
    const h = await hiddenBar();
    const dock = document.createElement('app-party-reaction-dock');
    const emoji = document.createElement('button');
    dock.append(emoji);
    document.body.append(dock);
    emoji.focus();
    try {
      for (const key of ['Enter', 'ArrowLeft', 'ArrowRight']) {
        const e = press(key);
        h.component['keyboard'].onKeyDown(e);
        expect(e.preventDefault).not.toHaveBeenCalled();
      }
      expect(h.component.chrome.visible()).toBe(false);
    } finally {
      dock.remove();
    }
  });

  it('cues clear a smaller bar in OSD mode, and sit flush once it hides', async () => {
    const h = await hiddenBar();
    expect(h.component.nativeSubtitleBottomBump()).toBe(0);

    h.component['keyboard'].onKeyDown(press('ArrowRight'));
    expect(h.component.nativeSubtitleBottomBump()).toBe(5);

    h.component.chrome.show();
    expect(h.component.nativeSubtitleBottomBump()).toBe(10);
  });
});

describe('PlayerComponent tabletop posture', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  it('keeps cues flush with the bar below the hinge, toggles it on a tap, and drops the layout in PiP', async () => {
    const h = await createHarness();
    TestBed.inject(PostureService).hinge.set({ top: 336, bottom: 336 });
    h.component.chrome.show();

    expect(h.component.tabletop()).toEqual({ top: 336, bottom: 336 });
    expect(h.component.nativeSubtitleBottomBump()).toBe(0);
    h.component.onTapOverlay();
    expect(h.component.chrome.visible()).toBe(false);
    h.component.onTapOverlay();
    expect(h.component.chrome.visible()).toBe(true);

    h.component.inPipMode.set(true);
    expect(h.component.tabletop()).toBeNull();
    expect(h.component.nativeSubtitleBottomBump()).toBe(10);
  });
});

describe('PlayerComponent remote control', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  function baseCmd(overrides: Partial<RemoteCommand> = {}): RemoteCommand {
    return {
      type: 'remote.command',
      cmdId: 'cmd-1',
      expiresAt: Date.now() + 10_000,
      byTargetId: 'controller-1',
      action: 'pause',
      ...overrides,
    };
  }

  it('a remote pause always pauses, even mid-toggle-coalesce window (absolute, not a toggle)', async () => {
    const h = await createHarness();
    h.state.paused.set(false);
    // Simulate a local spacebar toggle having just fired, still inside its
    // coalesce window: onTogglePlay() would drop a second call here.
    h.component.lastTogglePlayAt = Date.now();

    h.remoteService.validated.next(baseCmd({ action: 'pause' }));

    expect(h.engine.pause).toHaveBeenCalled();
    expect(h.state.paused()).toBe(true);
  });

  it('a remote mute sets the flag absolutely instead of toggling audible/silent', async () => {
    const h = await createHarness();
    h.engine.muted = false;
    h.engine.volume = 1;

    h.remoteService.validated.next(baseCmd({ action: 'mute', muted: true }));

    expect(h.engine.muted).toBe(true);
  });

  it('rejects a seek received before duration is known instead of clamping to 0', async () => {
    const h = await createHarness();
    h.state.duration.set(0);
    h.engine.currentTime = 42;

    h.remoteService.validated.next(baseCmd({ action: 'seek', positionSeconds: 30 }));

    // No clamp-to-0 jump; the refusal is acknowledged with its reason.
    expect(h.engine.currentTime).toBe(42);
    expect(h.remoteService.markApplied).toHaveBeenCalledWith('cmd-1', 'duration_unknown');
  });

  it('reports a locally-driven pause at once instead of at the next save tick', async () => {
    const h = await createHarness();
    h.state.videoStarted.set(true);
    // The source does not matter (spacebar, click, media key, mpv, TV remote):
    // every one of them lands on the transport flag this reads.
    h.component.reportTransportChange(true);

    expect(h.streamingApi.updatePlaybackState).toHaveBeenCalled();
  });

  it('does not re-report a transport value that has not changed', async () => {
    const h = await createHarness();
    h.state.videoStarted.set(true);
    h.component.reportTransportChange(true);
    h.streamingApi.updatePlaybackState.mockClear();

    h.component.reportTransportChange(true);

    expect(h.streamingApi.updatePlaybackState).not.toHaveBeenCalled();
  });

  it('stays quiet before the first frame, when the load path moves the flag', async () => {
    const h = await createHarness();
    h.state.videoStarted.set(false);
    h.streamingApi.updatePlaybackState.mockClear();

    h.component.reportTransportChange(true);

    expect(h.streamingApi.updatePlaybackState).not.toHaveBeenCalled();
  });

  it('resolves a controller-sent audio index against this engine own track ids', async () => {
    const h = await createHarness();
    // The web engine names tracks by Shaka audioId; a controller only ever
    // knows the streamInfo order, so the index has to be translated.
    h.component.availableAudioTracks.set([
      { id: 'shaka-4', label: 'French', language: 'fr' },
      { id: 'shaka-7', label: 'English', language: 'en' },
    ]);

    h.remoteService.validated.next(baseCmd({ action: 'audio', trackId: 'audio-1' }));

    expect(h.component.activeAudioTrackId()).toBe('shaka-7');
  });

  it('ignores an audio index no local track answers to', async () => {
    const h = await createHarness();
    h.component.availableAudioTracks.set([
      { id: 'shaka-4', label: 'French', language: 'fr' },
    ]);
    h.component.activeAudioTrackId.set('shaka-4');

    h.remoteService.validated.next(baseCmd({ action: 'audio', trackId: 'audio-9' }));

    expect(h.component.activeAudioTrackId()).toBe('shaka-4');
    expect(h.remoteService.markApplied).not.toHaveBeenCalled();
  });

  it('applying a command acks it and forces an immediate heartbeat', async () => {
    const h = await createHarness();
    h.state.paused.set(true);

    h.remoteService.validated.next(baseCmd({ action: 'play' }));

    expect(h.engine.play).toHaveBeenCalled();
    expect(h.remoteService.markApplied).toHaveBeenCalledWith('cmd-1', undefined);
    expect(h.streamingApi.updatePlaybackState).toHaveBeenCalled();
  });
});

describe('PlayerComponent loading spinner', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  /** Ready to play, nothing painted yet: the state a refused autoplay leaves. */
  async function ready() {
    const h = await createHarness();
    h.state.loading.set(false);
    h.state.buffering.set(false);
    h.state.videoStarted.set(false);
    h.state.error.set(null);
    return h;
  }

  it('hides the spinner when the browser refused autoplay', async () => {
    const h = await ready();
    expect(h.component.spinnerVisible()).toBe(true);

    h.component.autoplayBlocked.set(true);

    // The media is ready and paused; the play button under the spinner is the
    // real state, and a spinner over it reads as a stuck load.
    expect(h.component.spinnerVisible()).toBe(false);
  });

  it('drops the spinner once playback fails mid-buffering', async () => {
    const h = await ready();
    h.state.buffering.set(true);
    expect(h.component.spinnerVisible()).toBe(true);

    h.state.error.set({ userMessage: 'x', source: 'session', code: 0 } as PlaybackError);

    expect(h.component.spinnerVisible()).toBe(false);
  });

  it('keeps the spinner for a genuine load or rebuffer', async () => {
    const h = await ready();
    h.component.autoplayBlocked.set(true);

    h.state.loading.set(true);
    expect(h.component.spinnerVisible()).toBe(false);

    h.component.autoplayBlocked.set(false);
    expect(h.component.spinnerVisible()).toBe(true);

    h.state.loading.set(false);
    h.state.buffering.set(true);
    expect(h.component.spinnerVisible()).toBe(true);
  });
});

describe('PlayerComponent DirectStream URL building', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  const DIRECT_STREAM_PI = () =>
    buildPi(MAIN_FILE_ID, {
      playMethod: 'DirectStream',
      playUrl: `/api/stream/${MAIN_FILE_ID}/master.m3u8?token=t&remux=1`,
    });

  it('never resolves a startQuality while playMethod is DirectStream, in auto', async () => {
    const h = await createHarness();
    await seed(h.component, DIRECT_STREAM_PI());
    TestBed.inject(QualityManagerService).activeQualityId.set('auto');

    expect(h.component.resolveStartQuality()).toBeUndefined();
  });

  it('never resolves a startQuality while playMethod is DirectStream, even for a no-ABR client in auto', async () => {
    const h = await createHarness();
    const deviceProfileService = TestBed.inject(BrowserDeviceProfileService) as any;
    deviceProfileService.getProfile = () => ({ ...DEVICE_PROFILE, supportsAbr: false });
    const qm = TestBed.inject(QualityManagerService);
    qm.activeQualityId.set('auto');
    qm.availableQualities.set([
      { id: 'auto', label: 'Auto', height: 0 },
      { id: '1080p', label: '1080p', height: 1080 },
    ]);
    // Without the DirectStream gate, a no-ABR client in auto pins the top rung
    // (proves the gate is doing real work, not vacuously passing on an empty list).
    expect(qm.topRungId()).toBe('1080p');

    await seed(h.component, DIRECT_STREAM_PI());
    expect(h.component.resolveStartQuality()).toBeUndefined();
  });

  it('resolves the picked rung once the backend has re-decided Transcode for it', async () => {
    const h = await createHarness();
    await seed(h.component, buildPi(MAIN_FILE_ID, { playMethod: 'Transcode' }));
    TestBed.inject(QualityManagerService).activeQualityId.set('720p');

    expect(h.component.resolveStartQuality()).toBe('720p');
  });

  it('never sends best as a startQuality', async () => {
    const h = await createHarness();
    await seed(h.component, buildPi(MAIN_FILE_ID, { playMethod: 'Transcode' }));
    TestBed.inject(QualityManagerService).activeQualityId.set('best');

    expect(h.component.resolveStartQuality()).toBeUndefined();
  });

  it('picking a rung during a DirectStream session reaches the backend and lands on the transcoded rung', async () => {
    const h = await createHarness();
    const qm = TestBed.inject(QualityManagerService);
    qm.availableQualities.set([
      { id: 'auto', label: 'Auto', height: 0 },
      { id: 'original', label: 'Original', height: 1080 },
      { id: '720p', label: '720p', height: 720 },
    ] as any);
    qm.activeQualityId.set('original');
    await seed(h.component, DIRECT_STREAM_PI());
    h.state.playbackMode.set('remux');
    h.streamingApi.getPlaybackInfo.mockResolvedValueOnce(
      buildPi(MAIN_FILE_ID, { playMethod: 'Transcode', playUrl: `/api/stream/${MAIN_FILE_ID}/master.m3u8?token=t` }),
    );

    await h.component.onSelectQualityById('720p');

    // The stale DirectStream decision must not swallow the rung: re-ask with it.
    expect(h.streamingApi.getPlaybackInfo).toHaveBeenCalledTimes(1);
    expect((h.streamingApi.getPlaybackInfo.mock.calls[0] as any[])[4]).toBe('720p');
    expect(h.state.playbackMode()).toBe('transcode');
    expect(h.engine.loadCalls.length).toBe(1);
    expect(h.engine.loadCalls[0]!.url).toContain('q=720p');
  });

  it('buildPlayUrl carries remux=1 and no startQuality for DirectStream; DirectPlay ignores quality entirely', async () => {
    const h = await createHarness();
    await seed(h.component, DIRECT_STREAM_PI());
    TestBed.inject(QualityManagerService).activeQualityId.set('auto');

    const { url, mimeType } = h.component.buildPlayUrl({ startTime: 30 });
    expect(mimeType).toBeUndefined();
    expect(h.streamingApi.buildPlayUrl).toHaveBeenCalledWith(
      h.component.loader.info(),
      expect.objectContaining({ startAt: 30, startQuality: undefined }),
    );
    expect(url).toContain(`hls://${MAIN_FILE_ID}`);
  });

  it('prewarm hits the exact same URL the load path would build for the same position', async () => {
    const h = await createHarness();
    await seed(h.component, DIRECT_STREAM_PI());
    h.state.playbackMode.set('remux');
    h.engine.currentTime = 77;
    const fetchMock = vi.fn(async (_url: string) => ({ ok: true }) as any);
    vi.stubGlobal('fetch', fetchMock);

    await h.component.prewarmCurrentStream();

    const prewarmUrl = fetchMock.mock.calls[0]![0];
    const { url: loadUrl } = h.component.buildPlayUrl({ startTime: 77 });
    expect(prewarmUrl).toBe(loadUrl);
  });
});

describe('PlayerComponent remux fallback (rejectCopy)', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  it('re-negotiates once with rejectCopy on an undecodable error while delivering remux, then stops', async () => {
    const h = await createHarness();
    h.state.playbackMode.set('remux');
    await seed(h.component, buildPi(MAIN_FILE_ID, {
      playMethod: 'DirectStream',
      playUrl: `/api/stream/${MAIN_FILE_ID}/master.m3u8?token=t&remux=1`,
    }));
    h.streamingApi.getPlaybackInfo.mockResolvedValueOnce(
      buildPi(MAIN_FILE_ID, { playMethod: 'Transcode', playUrl: `/api/stream/${MAIN_FILE_ID}/master.m3u8?token=t` }),
    );
    h.component.wireErrorRecovery(h.engine);

    h.engine.emit('error', { source: 'shaka', code: 4032 });
    await flush();

    expect(h.streamingApi.getPlaybackInfo).toHaveBeenCalledTimes(1);
    expect((h.streamingApi.getPlaybackInfo.mock.calls[0] as any[])[1]).toMatchObject({ rejectCopy: true });
    expect(h.engine.loadCalls.length).toBe(1);
    expect(h.state.playbackMode()).toBe('transcode');

    // A second failure on the same (still undecoded) session must not retry again.
    h.engine.emit('error', { source: 'shaka', code: 4032 });
    await flush();
    expect(h.streamingApi.getPlaybackInfo).toHaveBeenCalledTimes(1);
  });

  it('re-evaluates the video crop from the new decision and re-adds the active subtitle', async () => {
    const h = await createHarness();
    const crop = { width: 1920, height: 800, x: 0, y: 140 };
    h.state.playbackMode.set('remux');
    await seed(h.component, buildPi(MAIN_FILE_ID, {
      playMethod: 'DirectStream',
      playUrl: `/api/stream/${MAIN_FILE_ID}/master.m3u8?token=t&remux=1`,
      videoCopyStream: true,
      source: { container: 'mp4', videoCodec: 'h264', audioCodec: 'aac', durationSeconds: 100, crop },
    }));
    // Stale crop from before the fallback: replaced, never stacked on a server-side crop.
    h.component.webCrop.videoCropStyle.set({ transform: 'stale' } as any);
    h.component.subs.availableSubtitles.set([
      { id: 'sub-1', label: 'English', url: '/subs/1.vtt', language: 'en' },
    ]);
    h.component.subs.activeSubtitleId.set('sub-1');
    h.engine.addTextTrack.mockResolvedValueOnce({ id: 'sub-1' } as any);
    h.streamingApi.getPlaybackInfo.mockResolvedValueOnce(
      buildPi(MAIN_FILE_ID, {
        playMethod: 'Transcode',
        playUrl: `/api/stream/${MAIN_FILE_ID}/master.m3u8?token=t`,
        videoCopyStream: false, // the backend cropped this re-encode itself
        source: { container: 'mp4', videoCodec: 'h264', audioCodec: 'aac', durationSeconds: 100, crop },
      }),
    );
    h.component.wireErrorRecovery(h.engine);

    h.engine.emit('error', { source: 'shaka', code: 4032 });
    await flush();

    expect(h.component.webCrop.videoCropStyle()).toBeNull();
    expect(h.engine.addTextTrack).toHaveBeenCalledWith('/subs/1.vtt', 'en', 'English', undefined, 0);
    expect(h.engine.selectTextTrack).toHaveBeenCalledWith(expect.objectContaining({ id: 'sub-1' }));
    expect(h.engine.setTextVisibility).toHaveBeenCalledWith(true);
  });

  it('cards instead of leaving a dead player when the fallback reload fails', async () => {
    const h = await createHarness();
    h.state.playbackMode.set('remux');
    await seed(h.component, buildPi(MAIN_FILE_ID, {
      playMethod: 'DirectStream',
      playUrl: `/api/stream/${MAIN_FILE_ID}/master.m3u8?token=t&remux=1`,
    }));
    h.streamingApi.getPlaybackInfo.mockRejectedValue(new Error('boom'));

    expect(h.component.fallBackFromRemuxOnLoadError({ category: 4, code: 4032 }, 0)).toBe(true);

    await vi.waitFor(() => expect(h.state.error()).toBeTruthy());
  });

  it('an error during the still-pending first load waits for it instead of racing a second load()', async () => {
    const h = await createHarness();
    h.state.playbackMode.set('remux');
    await seed(h.component, buildPi(MAIN_FILE_ID, {
      playMethod: 'DirectStream',
      playUrl: `/api/stream/${MAIN_FILE_ID}/master.m3u8?token=t&remux=1`,
    }));
    h.streamingApi.getPlaybackInfo.mockResolvedValueOnce(
      buildPi(MAIN_FILE_ID, { playMethod: 'Transcode', playUrl: `/api/stream/${MAIN_FILE_ID}/master.m3u8?token=t` }),
    );
    h.component.wireErrorRecovery(h.engine);
    // The first ngAfterViewInit load() is running and hasn't resolved yet.
    let settleLaunch!: () => void;
    void h.component.loader.run('launch', () => new Promise<void>((r) => (settleLaunch = r)));

    vi.useFakeTimers();
    try {
      h.engine.emit('error', { source: 'shaka', code: 4032 });
      await vi.advanceTimersByTimeAsync(500);
      // Still waiting on the first load: no second load() fired yet.
      expect(h.streamingApi.getPlaybackInfo).not.toHaveBeenCalled();
      expect(h.engine.loadCalls.length).toBe(0);

      // The first load settles.
      settleLaunch();
      await vi.advanceTimersByTimeAsync(200);
    } finally {
      vi.useRealTimers();
    }

    expect(h.streamingApi.getPlaybackInfo).toHaveBeenCalledTimes(1);
    expect(h.engine.loadCalls.length).toBe(1);
    expect(h.state.playbackMode()).toBe('transcode');
  });
});

/** The cast output the player reads its beat from, connected and reporting a 42 s playhead. */
function connectCastTarget(controlOnly: () => boolean = () => false): void {
  const target = TestBed.inject(CastPlaybackTarget) as unknown as Record<string, unknown>;
  Object.assign(target, {
    sessionId: () => 'sid-cast',
    reportsHere: () => !controlOnly(),
    position: () => 42,
    duration: () => 100,
    buffering: () => false,
    uiPaused: () => false,
    volume: () => 1,
    muted: () => false,
    canSetVolume: () => true,
    autoplayBlocked: () => false,
    canPlayNext: () => false,
    activeQualityId: () => '1080p',
    availableQualities: () => [],
    audioStreamIndex: () => 2,
    activeSubtitleId: () => 'ext-5',
    activeAudioTrackId: () => 'audio-2',
  });
  (target['isConnected'] as ReturnType<typeof signal<boolean>>).set(true);
}

describe('PlayerComponent selectSubtitle Cast guard', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  it('no-ops while casting, so a racing auto-select never reloads the local (unloaded) engine', async () => {
    const h = await createHarness();
    // volume/muted are stubbed too: ngOnDestroy's savePosition reads them once
    // isConnected is true, and the harness's default mock doesn't define them.
    h.component.castService.isConnected = () => true;
    h.component.castService.volume = () => 1;
    h.component.castService.muted = () => false;
    connectCastTarget();
    h.component.subs.activeBurnInId = 'burn-1';

    await h.component.subs.selectSubtitle({
      id: 'sub-1', label: 'English', url: '', language: 'en',
      isImage: true, subtitleDbId: 1,
    } as any);

    expect(h.engine.setTextVisibility).not.toHaveBeenCalled();
    expect(h.engine.addTextTrack).not.toHaveBeenCalled();
    expect(h.streamingApi.stopSession).not.toHaveBeenCalled();
    expect(h.component.subs.activeBurnInId).toBe('burn-1');
  });
});

describe('PlayerComponent stats overlay: delivery-based labels', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  it('labels Direct Play for a raw (non-HLS) stream URL', async () => {
    const h = await createHarness();
    await seed(h.component, buildPi(MAIN_FILE_ID, { playMethod: 'DirectPlay' }));
    h.component.lastStreamUrl = `stream://${MAIN_FILE_ID}?sid=sid-${MAIN_FILE_ID}`;
    h.component.statsVisible.set(true);

    const stats = h.component.playerStats();
    expect(stats?.streamTypeKey).toBe('player.stats_stream_type_direct');
    expect(stats?.mismatch).toBeUndefined();
  });

  it('labels Remux for remux=1 with no startQuality, even with no variant introspection', async () => {
    const h = await createHarness();
    await seed(h.component, buildPi(MAIN_FILE_ID, { playMethod: 'DirectStream' }));
    h.component.lastStreamUrl = `/api/stream/${MAIN_FILE_ID}/master.m3u8?token=t&remux=1`;
    h.component.statsVisible.set(true);

    const stats = h.component.playerStats();
    expect(stats?.streamTypeKey).toBe('player.stats_stream_type_remux');
    expect(stats?.mismatch).toBeUndefined();
  });

  it('flags the mismatch when remux=1 + startQuality collapses delivery to a transcoded rung', async () => {
    const h = await createHarness();
    await seed(h.component, buildPi(MAIN_FILE_ID, { playMethod: 'DirectStream' }));
    h.component.lastStreamUrl = `/api/stream/${MAIN_FILE_ID}/master.m3u8?token=t&remux=1&startQuality=original`;

    h.component.statsVisible.set(true);
    const stats = h.component.playerStats();

    expect(stats?.streamTypeKey).toBe('player.stats_stream_type_transcode');
    expect(stats?.mismatch).toBeTruthy();
  });

  it('remux without a source video bitrate: remuxMasterBandwidthBps, never a transcode rung target', async () => {
    const h = await createHarness();
    await seed(h.component, buildPi(MAIN_FILE_ID, {
      playMethod: 'DirectStream',
      remuxMasterBandwidthBps: 8_000_000,
      // A transcode rung target that would show through if the rateMap
      // lookup ran unconditionally instead of gating on the delivered kind.
      transcodeBitrateByQuality: {
        '1080p': { videoBitrateBps: 1_400_000, audioBitrateBps: 128_000, totalBitrateBps: 1_500_000 },
      },
    }));
    h.component.lastStreamUrl = `/api/stream/${MAIN_FILE_ID}/master.m3u8?token=t&remux=1`;
    h.component.statsVisible.set(true);

    const stats = h.component.playerStats();
    expect(stats?.videoStreamBitrate).toBe('8.0 Mbps');
  });

  it('transcode: video bitrate is the active rung\'s rateMap entry', async () => {
    const h = await createHarness();
    await seed(h.component, buildPi(MAIN_FILE_ID, {
      playMethod: 'Transcode',
      transcodeBitrateByQuality: {
        '720p': { videoBitrateBps: 1_900_000, audioBitrateBps: 128_000, totalBitrateBps: 2_000_000 },
      },
    }));
    TestBed.inject(QualityManagerService).activeQualityId.set('720p');
    h.component.lastStreamUrl = `/api/stream/${MAIN_FILE_ID}/master.m3u8?token=t&startQuality=720p`;
    h.component.statsVisible.set(true);

    const stats = h.component.playerStats();
    expect(stats?.videoStreamBitrate).toBe('1.9 Mbps');
  });

  it('direct: video bitrate falls back to the source file bitrate, not a rateMap/remux figure', async () => {
    const h = await createHarness();
    await seed(h.component, buildPi(MAIN_FILE_ID, {
      playMethod: 'DirectPlay',
      source: { container: 'mp4', videoCodec: 'h264', audioCodec: 'aac', durationSeconds: 100, videoBitRate: 5_000_000 },
    }));
    h.component.lastStreamUrl = `stream://${MAIN_FILE_ID}?sid=sid-${MAIN_FILE_ID}`;
    h.component.statsVisible.set(true);

    const stats = h.component.playerStats();
    expect(stats?.videoStreamBitrate).toBe('5.0 Mbps');
  });

  it('audio: a transcoded track shows the measured/rung bitrate, never the source codec bitrate', async () => {
    const h = await createHarness();
    await seed(h.component, buildPi(MAIN_FILE_ID, {
      playMethod: 'Transcode',
      audioCopyStream: false,
      audioTracks: [{ index: 0, codec: 'dts', copy: false, outputCodec: 'aac', reasonFlags: ['AudioCodecNotSupported'] }],
      source: { container: 'mkv', videoCodec: 'h264', audioCodec: 'dts', audioBitRate: 640_000, durationSeconds: 100 },
    }));
    h.component.activeAudioStreamIndex = 0;
    h.component.lastStreamUrl = `/api/stream/${MAIN_FILE_ID}/master.m3u8?token=t&startQuality=720p`;
    h.component.statsVisible.set(true);
    h.engine.getStats = vi.fn(() => ({
      droppedFrames: 0,
      activeVariant: { audioBandwidth: 128_000 },
    }));

    const stats = h.component.playerStats();
    // Never the source's 640 kbps DTS figure: that's not what's delivered.
    expect(stats?.audioStreamBitrate).toBe('128 kbps');
  });

  it('audio: a copied non-default track reports no figure rather than the source default track\'s bitrate', async () => {
    const h = await createHarness();
    await seed(h.component, buildPi(MAIN_FILE_ID, {
      playMethod: 'DirectStream',
      audioCopyStream: true,
      audioTracks: [
        { index: 0, codec: 'aac', copy: true, outputCodec: 'aac', reasonFlags: [] },
        { index: 1, codec: 'ac3', copy: true, outputCodec: 'ac3', reasonFlags: [] },
      ],
      source: { container: 'mkv', videoCodec: 'h264', audioCodec: 'aac', audioBitRate: 128_000, durationSeconds: 100 },
    }));
    // Track 1 (AC3) is active; sourceA (128 kbps) describes track 0, not this one.
    h.component.activeAudioStreamIndex = 1;
    h.component.lastStreamUrl = `/api/stream/${MAIN_FILE_ID}/master.m3u8?token=t&remux=1`;
    h.component.statsVisible.set(true);

    const stats = h.component.playerStats();
    expect(stats?.audioStreamBitrate).toBe('');
  });

  it('hides the audio section for a source with no audio stream', async () => {
    const h = await createHarness();
    await seed(h.component, buildPi(MAIN_FILE_ID, {
      playMethod: 'DirectPlay',
      audioCopyStream: true,
      audioTracks: [],
      outputAudioCodec: '',
      source: { container: 'mp4', videoCodec: 'h264', audioCodec: '', durationSeconds: 100 },
    }));
    h.component.lastStreamUrl = `stream://${MAIN_FILE_ID}?sid=sid-${MAIN_FILE_ID}`;
    h.component.statsVisible.set(true);

    const stats = h.component.playerStats();
    expect(stats?.hasAudio).toBe(false);
  });
});

describe('PlayerComponent: playerStats reads deliveredKind from the current stream URL', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  it('a Transcode URL reports transcode', async () => {
    const h = await createHarness();
    await seed(h.component, buildPi(MAIN_FILE_ID, { playMethod: 'Transcode' }));
    h.component.lastStreamUrl = `/api/stream/${MAIN_FILE_ID}/master.m3u8?token=t&startQuality=720p`;
    h.component.statsVisible.set(true);
    expect(h.component.playerStats()?.streamTypeKey).toBe('player.stats_stream_type_transcode');
  });

  it('a DirectStream (remux) URL reports remux', async () => {
    const h = await createHarness();
    await seed(h.component, buildPi(MAIN_FILE_ID, {
      playMethod: 'DirectStream',
      playUrl: `/api/stream/${MAIN_FILE_ID}/master.m3u8?token=t&remux=1`,
    }));
    h.component.lastStreamUrl = `/api/stream/${MAIN_FILE_ID}/master.m3u8?token=t&remux=1&sid=sid-${MAIN_FILE_ID}`;
    h.component.statsVisible.set(true);
    expect(h.component.playerStats()?.streamTypeKey).toBe('player.stats_stream_type_remux');
  });
});

describe('PlayerComponent stats overlay: bitrate cascade', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  it('video: a remux pinned to a quality id does not borrow the transcode ladder target, and prefers the source bitrate over the muxed master bandwidth', async () => {
    const h = await createHarness();
    await seed(h.component, buildPi(MAIN_FILE_ID, {
      playMethod: 'DirectStream',
      transcodeBitrateByQuality: {
        '1080p': { videoBitrateBps: 8_000_000, audioBitrateBps: 128_000, totalBitrateBps: 8_128_000 },
      },
      remuxMasterBandwidthBps: 9_000_000,
      source: {
        container: 'mkv', videoCodec: 'hevc', audioCodec: 'aac',
        videoBitRate: 7_500_000, durationSeconds: 100,
      } as any,
    }));
    h.component.lastStreamUrl = `/api/stream/${MAIN_FILE_ID}/master.m3u8?token=t&remux=1`;
    TestBed.inject(QualityManagerService).activeQualityId.set('1080p');
    h.component.statsVisible.set(true);

    const stats = h.component.playerStats();
    expect(stats?.videoStreamBitrate).toBe('7.5 Mbps');
  });

  it('video: a genuine transcode still reads the ladder target', async () => {
    const h = await createHarness();
    await seed(h.component, buildPi(MAIN_FILE_ID, {
      playMethod: 'Transcode',
      transcodeBitrateByQuality: {
        '720p': { videoBitrateBps: 3_000_000, audioBitrateBps: 128_000, totalBitrateBps: 3_128_000 },
      },
      source: { container: 'mkv', videoCodec: 'hevc', audioCodec: 'aac', videoBitRate: 7_500_000, durationSeconds: 100 } as any,
    }));
    h.component.lastStreamUrl = `/api/stream/${MAIN_FILE_ID}/master.m3u8?token=t&startQuality=720p`;
    TestBed.inject(QualityManagerService).activeQualityId.set('720p');
    h.component.statsVisible.set(true);

    const stats = h.component.playerStats();
    expect(stats?.videoStreamBitrate).toBe('3.0 Mbps');
  });

  it('audio: reads the active track\'s own bitrate/sample rate from playbackInfo.audioTracks', async () => {
    const h = await createHarness();
    await seed(h.component, buildPi(MAIN_FILE_ID, {
      playMethod: 'DirectStream',
      audioTracks: [{ index: 0, codec: 'aac', copy: true, outputCodec: 'aac', reasonFlags: [], bitrateBps: 256_000, sampleRate: 48_000 }],
      source: { container: 'mkv', videoCodec: 'hevc', audioCodec: 'ac3', audioBitRate: 640_000, audioSampleRate: 48_000, durationSeconds: 100 } as any,
    }));
    h.component.lastStreamUrl = `/api/stream/${MAIN_FILE_ID}/master.m3u8?token=t&remux=1`;
    h.component.activeAudioStreamIndex = 0;
    h.component.statsVisible.set(true);

    const stats = h.component.playerStats();
    expect(stats?.audioStreamBitrate).toBe('256 kbps');
    expect(stats?.audioDetailLine).toBe('48000 Hz');
  });

  it('audio: shows nothing (not the source\'s primary-stream numbers) when the backend sends no per-track bitrate for a non-DirectPlay delivery', async () => {
    const h = await createHarness();
    await seed(h.component, buildPi(MAIN_FILE_ID, {
      playMethod: 'DirectStream',
      audioTracks: [{ index: 0, codec: 'aac', copy: true, outputCodec: 'aac', reasonFlags: [] }],
      source: { container: 'mkv', videoCodec: 'hevc', audioCodec: 'ac3', audioBitRate: 640_000, audioSampleRate: 48_000, durationSeconds: 100 } as any,
    }));
    h.component.lastStreamUrl = `/api/stream/${MAIN_FILE_ID}/master.m3u8?token=t&remux=1`;
    h.component.activeAudioStreamIndex = 0;
    h.component.statsVisible.set(true);

    const stats = h.component.playerStats();
    expect(stats?.audioStreamBitrate).toBe('');
    expect(stats?.audioDetailLine).toBe('');
  });

  it('audio: DirectPlay falls back to the source values (byte-identical to the active track)', async () => {
    const h = await createHarness();
    await seed(h.component, buildPi(MAIN_FILE_ID, {
      playMethod: 'DirectPlay',
      source: { container: 'mp4', videoCodec: 'h264', audioCodec: 'aac', audioBitRate: 192_000, audioSampleRate: 44_100, durationSeconds: 100 } as any,
    }));
    h.component.lastStreamUrl = `stream://${MAIN_FILE_ID}?sid=sid-${MAIN_FILE_ID}`;
    h.component.statsVisible.set(true);

    const stats = h.component.playerStats();
    expect(stats?.audioStreamBitrate).toBe('192 kbps');
    expect(stats?.audioDetailLine).toBe('44100 Hz');
  });
});

describe('PlayerComponent: cropAppliedByPlayer reads what was actually applied', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  it('web: true once videoCropStyle is set, independent of the delivery kind', async () => {
    const h = await createHarness();
    await seed(h.component, buildPi(MAIN_FILE_ID, {
      playMethod: 'Transcode',
      source: { container: 'mkv', videoCodec: 'hevc', audioCodec: 'aac', durationSeconds: 100, crop: { width: 1000, height: 1000, x: 0, y: 0 } } as any,
    }));
    h.component.lastStreamUrl = `/api/stream/${MAIN_FILE_ID}/master.m3u8?token=t&startQuality=720p`;
    h.component.statsVisible.set(true);
    expect(h.component.playerStats()?.cropAppliedByPlayer).toBe(false);

    h.component.webCrop.videoCropStyle.set({ width: 100, height: 100, translateX: 0, translateY: 0 });
    expect(h.component.playerStats()?.cropAppliedByPlayer).toBe(true);
  });

  it('desktop: reads the flag applyVideoCrop set on its mpv configure() call, not the delivery kind', async () => {
    const h = await createHarness();
    h.component.isDesktopNative = true;
    await seed(h.component, buildPi(MAIN_FILE_ID, {
      playMethod: 'DirectStream',
      videoCopyStream: true,
      source: { container: 'mkv', videoCodec: 'hevc', audioCodec: 'aac', durationSeconds: 100, crop: { width: 1000, height: 1000, x: 0, y: 0 } } as any,
    }));
    h.component.lastStreamUrl = `/api/stream/${MAIN_FILE_ID}/master.m3u8?token=t&remux=1`;
    h.component.statsVisible.set(true);

    h.component.applyVideoCrop();
    expect(h.component.playerStats()?.cropAppliedByPlayer).toBe(true);

    await seed(h.component, { ...h.component.loader.info(), videoCopyStream: false });
    h.component.applyVideoCrop();
    expect(h.component.playerStats()?.cropAppliedByPlayer).toBe(false);
  });
});

describe('PlayerComponent: desktop far-seek reload gating', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  async function desktopHarness() {
    const h = await createHarness();
    h.component.isDesktopNative = true;
    Object.setPrototypeOf(h.engine, DesktopEngine.prototype);
    h.engine.currentTime = 10;
    (h.engine as any)._buffered = 12;
    h.component.availableAudioTracks.set([
      { id: 'a', label: 'A', language: 'en' },
      { id: 'b', label: 'B', language: 'fr' },
    ]);
    return h;
  }

  it('applies to a multi-audio remux master too, not only transcode', async () => {
    const h = await desktopHarness();
    h.state.playbackMode.set('remux');
    expect(h.component.desktopFarSeekNeedsReload(200)).toBe(true);
  });

  it('still applies to a multi-audio transcode master', async () => {
    const h = await desktopHarness();
    h.state.playbackMode.set('transcode');
    expect(h.component.desktopFarSeekNeedsReload(200)).toBe(true);
  });

  it('never applies to DirectPlay (one raw file, no child playlists)', async () => {
    const h = await desktopHarness();
    h.state.playbackMode.set('direct');
    expect(h.component.desktopFarSeekNeedsReload(200)).toBe(false);
  });

  it('never applies with a single audio track, regardless of mode', async () => {
    const h = await desktopHarness();
    h.component.availableAudioTracks.set([{ id: 'a', label: 'A', language: 'en' }]);
    h.state.playbackMode.set('remux');
    expect(h.component.desktopFarSeekNeedsReload(200)).toBe(false);
  });
});

describe('PlayerComponent: refreshSidAndReload adopts the fresh decision', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  it('updates playbackMode and re-applies crop from the NEW pi, not just quality', async () => {
    const h = await createHarness();
    await seed(h.component, buildPi(MAIN_FILE_ID, {
      playMethod: 'DirectStream',
      videoCopyStream: true,
      source: { container: 'mkv', videoCodec: 'hevc', audioCodec: 'aac', durationSeconds: 100, crop: { width: 1000, height: 800, x: 0, y: 100 } } as any,
    }));
    h.state.playbackMode.set('remux');
    h.streamingApi.getPlaybackInfo.mockResolvedValueOnce(
      buildPi(MAIN_FILE_ID, {
        playMethod: 'Transcode',
        videoCopyStream: false,
        source: { container: 'mkv', videoCodec: 'hevc', audioCodec: 'aac', durationSeconds: 100, crop: { width: 1000, height: 800, x: 0, y: 100 } } as any,
      }),
    );

    await refresh(h.component, 30, { preservePause: false, unmute: false });

    expect(h.state.playbackMode()).toBe('transcode');
    // videoCopyStream flipped false server-side (it re-encoded): the client must not double-crop.
    expect(h.component.webCrop.videoCropStyle()).toBeNull();
  });
});

describe('PlayerComponent: the previous session on a reload', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  const reloadWith = async (feature: boolean) => {
    const h = await createHarness();
    (TestBed.inject(AuthService) as any).hasServerFeature = (f: string) => feature && f === 'sessionReplaces';
    await seed(h.component, buildPi(MAIN_FILE_ID, {}));
    await refresh(h.component, 30, { preservePause: false, unmute: false });
    return h;
  };

  it('is retired by playback-info when the server supports it, with no serial stop', async () => {
    const h = await reloadWith(true);
    expect(h.streamingApi.stopSession).not.toHaveBeenCalled();
    expect((h.streamingApi.getPlaybackInfo.mock.calls as unknown as any[][])[0][7]).toMatchObject({ replaces: `sid-${MAIN_FILE_ID}` });
  });

  it('ends a recovery episode, with its pending retry, once a user reload lands', async () => {
    const h = await reloadWith(true);
    const end = vi.spyOn((h.component as any).recovery, 'clearEpisode');
    await h.component.reloadStream();
    expect(end).toHaveBeenCalled();
    end.mockClear();
    await (h.component as any).seekByReload(50);
    expect(end).toHaveBeenCalled();
  });

  it('is stopped after all when the reload fails before the new session exists', async () => {
    const h = await createHarness();
    (TestBed.inject(AuthService) as any).hasServerFeature = (f: string) => f === 'sessionReplaces';
    await seed(h.component, buildPi(MAIN_FILE_ID, {}));
    h.streamingApi.getPlaybackInfo.mockRejectedValueOnce(new Error('boom'));
    await expect(refresh(h.component, 30, { preservePause: false, unmute: false })).rejects.toThrow();
    expect(h.streamingApi.stopSession).toHaveBeenCalledWith(`sid-${MAIN_FILE_ID}`, expect.anything());
  });

  it('is stopped first otherwise, and no replaces is sent', async () => {
    const h = await reloadWith(false);
    expect(h.streamingApi.stopSession).toHaveBeenCalledWith(`sid-${MAIN_FILE_ID}`, expect.anything());
    expect((h.streamingApi.getPlaybackInfo.mock.calls as unknown as any[][])[0][7]?.replaces).toBeUndefined();
  });
});

describe('PlayerComponent reloadStream: startAt', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  it('passes the live position as startAt, never the backend-saved DB position', async () => {
    const h = await createHarness();
    h.engine.currentTime = 456;

    await h.component.reloadStream();

    expect((h.streamingApi.getPlaybackInfo.mock.calls[0] as any[])[5]).toBe(456);
  });

  it('passes 0 explicitly rather than omitting it, so a restart-to-0 overrides a stale saved position', async () => {
    const h = await createHarness();
    h.engine.currentTime = 0;

    await h.component.reloadStream();

    expect((h.streamingApi.getPlaybackInfo.mock.calls[0] as any[])[5]).toBe(0);
  });
});

describe('PlayerComponent session refresh: startAt and load window', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  it('puts the resume position in the play URL and loads at it', async () => {
    const h = await createHarness();

    await refresh(h.component, 321, { preservePause: true, unmute: false });

    expect(h.streamingApi.buildPlayUrl).toHaveBeenLastCalledWith(
      expect.anything(),
      expect.objectContaining({ startAt: 321 }),
    );
    expect(h.engine.loadCalls.at(-1)?.startTime).toBe(321);
  });

  it('holds the loader busy while the engine loads, and frees it once the load settled or failed', async () => {
    const h = await createHarness();
    const seen: boolean[] = [];
    h.engine.load = vi.fn(async () => {
      seen.push(h.component.loader.busy());
    }) as any;

    await refresh(h.component, 10, { preservePause: true, unmute: false });
    expect(seen).toEqual([true]);
    expect(h.component.loader.busy()).toBe(false);

    h.engine.load = vi.fn(async () => {
      throw new Error('boom');
    }) as any;
    await expect(reloadInOp(h.component, 10, { preservePause: true, unmute: false, restart: false })).rejects.toThrow();
    expect(h.component.loader.busy()).toBe(false);
  });
});

describe('PlayerComponent reload QoE event', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  async function spied() {
    const h = await createHarness();
    h.state.videoStarted.set(true);
    h.component.setItem({ media: AUDIO_MEDIA });
    await seed(h.component, buildPi(MAIN_FILE_ID, { sessionId: 'sid-old' }));
    return { h, spy: vi.spyOn((h.component as any).qoe, 'onReload') };
  }

  it('names the audio tracks of a streamInfo audio switch, on the old sid', async () => {
    const { h, spy } = await spied();
    h.component.availableAudioTracks.set([
      { id: 'si-0', label: 'Français 5.1', language: 'fr' },
      { id: 'si-1', label: 'English', language: 'en' },
    ]);
    h.component.activeAudioTrackId.set('si-0');

    await h.component.onSelectAudioTrack('si-1');

    expect(spy).toHaveBeenCalledExactlyOnceWith('sid-old', expect.any(Number), {
      reason: 'audio',
      from: 'Français 5.1',
      to: 'English',
    });
  });

  it('reloads an engine track pick on an engine that cannot switch in place, never toggling the track', async () => {
    const { h, spy } = await spied();
    (TestBed.inject(BrowserDeviceProfileService) as any).engineTraits = () => ENGINE_TRAITS[EngineKind.WEBOS];
    h.component.availableAudioTracks.set([
      { id: 'audio-0', label: 'Italiano', language: 'it' },
      { id: 'audio-1', label: 'English', language: 'en' },
    ]);
    h.component.activeAudioTrackId.set('audio-0');

    await h.component.onSelectAudioTrack('audio-1');

    expect(spy).toHaveBeenCalledExactlyOnceWith('sid-old', expect.any(Number), {
      reason: 'audio',
      from: 'Italiano',
      to: 'English',
    });
    expect(h.engine.selectAudioTrack).not.toHaveBeenCalled();
  });

  it('flags a burn-in switch with its language, and its removal without one', async () => {
    const { h, spy } = await spied();
    h.component.subs.availableSubtitles.set([
      subOption('emb-9', 'fr', { subtitleDbId: 9, isImage: true }),
    ]);

    await h.component.subs.selectSubtitle(h.component.subs.availableSubtitles()[0]);
    await h.component.subs.selectSubtitle(null);

    expect(spy.mock.calls.map((c) => c[2])).toEqual([
      { reason: 'subtitles', to: 'fr' },
      { reason: 'subtitles' },
    ]);
  });

  it('reports a quality reload as quality, so no event is added for it', async () => {
    const { h, spy } = await spied();
    TestBed.inject(QualityManagerService).availableQualities.set([
      { id: 'original', label: 'Original', height: 1080 },
      { id: '720p', label: '720p', height: 720 },
    ] as any);
    TestBed.inject(QualityManagerService).activeQualityId.set('original');
    h.state.playbackMode.set('transcode');

    await h.component.onSelectQualityById('720p');

    expect(spy.mock.calls.map((c) => c[2])).toEqual([{ reason: 'quality' }]);
  });

  it('defaults to other, and the remux fallback reports its own reason', async () => {
    const { h, spy } = await spied();
    await h.component.reloadStream();
    await h.component.reloadStream(5, { reason: 'remux_fallback' });
    expect(spy.mock.calls.map((c) => c[2])).toEqual([{ reason: 'other' }, { reason: 'remux_fallback' }]);
  });
});

describe('PlayerComponent playback-info request', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  /** The burn-in pick and the audio index the backend marks DEFAULT: what every negotiation must carry. */
  function trackArgs(call: unknown[]) {
    return { burnIn: call[2], audio: call[3], quality: call[4] };
  }

  it('reloadStream, the recovery reload and the far-seek reload all negotiate the same track state', async () => {
    const h = await createHarness();
    h.component.subs.activeBurnInId = 7;
    h.component.activeAudioStreamIndex = 2;
    h.engine.currentTime = 30;

    await h.component.reloadStream();
    await refresh(h.component, 30, { preservePause: false, unmute: false });

    const [viaReload, viaRecovery] = h.streamingApi.getPlaybackInfo.mock.calls as unknown[][];
    expect(trackArgs(viaReload)).toEqual({ burnIn: 7, audio: 2, quality: undefined });
    expect(trackArgs(viaRecovery)).toEqual(trackArgs(viaReload));
  });
});

describe('PlayerComponent remux fallback on a rejected load', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  const REMUX_PI = (sid = `sid-${MAIN_FILE_ID}`) =>
    buildPi(MAIN_FILE_ID, {
      playMethod: 'DirectStream',
      playUrl: `/api/stream/${MAIN_FILE_ID}/master.m3u8?token=t&remux=1`,
      sessionId: sid,
    });
  const TRANSCODE_PI = () =>
    buildPi(MAIN_FILE_ID, { playMethod: 'Transcode', sessionId: 'sid-transcode' });
  const UNDECODABLE = Object.assign(new Error('unsupported'), { category: 4, code: 4032 });
  const rejectCopyOf = (h: any, call: number) =>
    (h.streamingApi.getPlaybackInfo.mock.calls[call] as any[])[1].rejectCopy;

  function failFirstLoad(h: any): void {
    h.engine.load.mockImplementationOnce(async () => {
      throw UNDECODABLE;
    });
  }

  it('reloadStream: a Shaka load-time fatal on a remux re-negotiates with rejectCopy at the same anchor', async () => {
    const h = await createHarness();
    await seed(h.component, REMUX_PI('sid-old'));
    h.state.playbackMode.set('remux');
    h.engine.currentTime = 42;
    h.streamingApi.getPlaybackInfo
      .mockResolvedValueOnce(REMUX_PI('sid-new'))
      .mockResolvedValueOnce(TRANSCODE_PI());
    failFirstLoad(h);

    await h.component.reloadStream();

    await vi.waitFor(() => expect(h.streamingApi.getPlaybackInfo).toHaveBeenCalledTimes(2));
    await vi.waitFor(() => expect(h.state.playbackMode()).toBe('transcode'));
    expect(rejectCopyOf(h, 0)).toBeUndefined();
    expect(rejectCopyOf(h, 1)).toBe(true);
    expect(h.engine.loadCalls.at(-1)!.startTime).toBe(42);
    expect(h.state.error()).toBeNull();
  });

  it('reloadStream: a load-time fatal on DirectPlay re-negotiates a remux, keeping the copy', async () => {
    const h = await createHarness();
    await seed(h.component, buildPi(MAIN_FILE_ID, { playMethod: 'DirectPlay', sessionId: 'sid-old' }));
    h.state.playbackMode.set('direct');
    h.engine.currentTime = 12;
    h.streamingApi.getPlaybackInfo
      .mockResolvedValueOnce(buildPi(MAIN_FILE_ID, { playMethod: 'DirectPlay', sessionId: 'sid-new' }))
      .mockResolvedValueOnce(REMUX_PI('sid-remux'));
    failFirstLoad(h);

    await h.component.reloadStream();

    await vi.waitFor(() => expect(h.streamingApi.getPlaybackInfo).toHaveBeenCalledTimes(2));
    await vi.waitFor(() => expect(h.state.playbackMode()).toBe('remux'));
    const profile = (h.streamingApi.getPlaybackInfo.mock.calls[1] as any[])[1];
    expect(profile.supportsDirectPlay).toBe(false);
    expect(profile.rejectCopy).toBeUndefined();
    expect(h.state.error()).toBeNull();
  });

  it('reloadForEpisode: the new file falls back when its remux fails to load', async () => {
    const h = await createHarness();
    h.component.setItem({ fileId: 7 });
    h.streamingApi.getPlaybackInfo
      .mockResolvedValueOnce(REMUX_PI('sid-ep'))
      .mockResolvedValueOnce(TRANSCODE_PI());
    failFirstLoad(h);

    await h.component.reloadForEpisode(MAIN_FILE_ID, MEDIA_ID, undefined, { noResumeLookup: true });

    await vi.waitFor(() => expect(h.streamingApi.getPlaybackInfo).toHaveBeenCalledTimes(2));
    expect(rejectCopyOf(h, 1)).toBe(true);
    expect(h.state.error()).toBeNull();
  });

  it('refreshSidAndReload: a recovery reload that lands on an undecodable remux falls back', async () => {
    const h = await createHarness();
    await seed(h.component, REMUX_PI('sid-old'));
    h.state.playbackMode.set('remux');
    h.streamingApi.getPlaybackInfo
      .mockResolvedValueOnce(REMUX_PI('sid-recovered'))
      .mockResolvedValueOnce(TRANSCODE_PI());
    failFirstLoad(h);

    await refresh(h.component, 30, { preservePause: false, unmute: false });

    await vi.waitFor(() => expect(h.streamingApi.getPlaybackInfo).toHaveBeenCalledTimes(2));
    expect(rejectCopyOf(h, 1)).toBe(true);
    expect(h.engine.loadCalls.at(-1)!.startTime).toBe(30);
  });

  it('seekByReload: hands the far seek to the fallback instead of polling under its guard', async () => {
    const h = await createHarness();
    await seed(h.component, REMUX_PI('sid-old'));
    h.state.playbackMode.set('remux');
    h.state.seekLocked.set(true);
    h.streamingApi.getPlaybackInfo
      .mockResolvedValueOnce(REMUX_PI('sid-seek'))
      .mockResolvedValueOnce(TRANSCODE_PI());
    failFirstLoad(h);

    await h.component.seekByReload(600);

    expect(h.state.seekLocked()).toBe(false);
    await vi.waitFor(() => expect(h.streamingApi.getPlaybackInfo).toHaveBeenCalledTimes(2));
    expect(rejectCopyOf(h, 1)).toBe(true);
    await vi.waitFor(() => expect(h.engine.loadCalls.at(-1)!.startTime).toBe(600));
  });

  it('initial load: the catch hands the rejection to the same gate, which absorbs a duplicate report', async () => {
    const h = await createHarness();
    await seed(h.component, REMUX_PI());
    h.state.playbackMode.set('remux');
    h.streamingApi.getPlaybackInfo.mockResolvedValueOnce(TRANSCODE_PI());
    h.component.wireErrorRecovery(h.engine);

    // Shaka can both emit `error` and reject load() for the same failure.
    h.engine.emit('error', { source: 'shaka', code: 4032 });
    expect(h.component.fallBackFromRemuxOnLoadError(UNDECODABLE, 12)).toBe(true);

    await vi.waitFor(() => expect(h.state.playbackMode()).toBe('transcode'));
    expect(h.streamingApi.getPlaybackInfo).toHaveBeenCalledTimes(1);
    // Settled on the transcode: a later failure is no longer the copy's, so it cards normally.
    expect(h.component.fallBackFromRemuxOnLoadError(UNDECODABLE, 12)).toBe(false);
  });

  it('rejectCopy sticks for the file: a later reload without a fresh failure still sends it', async () => {
    const h = await createHarness();
    await seed(h.component, REMUX_PI());
    h.state.playbackMode.set('remux');
    h.streamingApi.getPlaybackInfo.mockResolvedValue(TRANSCODE_PI());
    h.component.wireErrorRecovery(h.engine);

    h.engine.emit('error', { source: 'shaka', code: 4032 });
    await vi.waitFor(() => expect(h.streamingApi.getPlaybackInfo).toHaveBeenCalledTimes(1));
    await vi.waitFor(() => expect(h.component.loader.busy()).toBe(false));

    await refresh(h.component, 5, { preservePause: false, unmute: false });
    await h.component.reloadStream();
    expect(rejectCopyOf(h, 1)).toBe(true);
    expect(rejectCopyOf(h, 2)).toBe(true);
  });
});

describe('PlayerComponent: a negotiated stream becomes the source', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  async function reloadLocalCopy(negotiationFails: boolean) {
    const h = await createHarness();
    await seed(h.component, buildPi(MAIN_FILE_ID));
    h.component.source = localSource({ url: 'file' }, undefined, async () => []);
    if (negotiationFails) h.streamingApi.getPlaybackInfo.mockRejectedValueOnce(new Error('unreachable'));
    await refresh(h.component, 5, { preservePause: false, unmute: false }).catch(() => {});
    expect(h.streamingApi.getPlaybackInfo).toHaveBeenCalled();
    return h.component.source;
  }

  it('reads the server side once a playback-info is adopted over a local copy', async () => {
    expect((await reloadLocalCopy(false)).served).toBe(true);
  });

  it("moves the subtitle pick to the server's track", async () => {
    const h = await createHarness();
    await seed(h.component, buildPi(MAIN_FILE_ID));
    h.component.source = localSource({ url: 'file' }, undefined, async () => []);
    h.component.subs.availableSubtitles.set([{ id: 'offline-a', trackKey: 'ext-2', language: 'en' }]);
    h.component.subs.activeSubtitleId.set('offline-a');
    const order: string[] = [];
    h.component.requireStreamToken = async () => void order.push('token');
    (TestBed.inject(TrackManagerService) as any).loadSubtitles = async () => {
      order.push('list');
      return [{ id: 'ext-2', language: 'en' }];
    };

    await refresh(h.component, 5, { preservePause: false, unmute: false });

    expect(h.component.subs.activeSubtitleId()).toBe('ext-2');
    // The list's URLs carry the stream token.
    expect(order).toEqual(['token', 'list']);
  });

  it('tells the native engine where each load reads from', async () => {
    const h = await createHarness();
    const engine = Object.assign(Object.create(NativeEngine.prototype), {
      setOffline: vi.fn(),
      setPreloadedSubtitles: vi.fn(),
    });
    h.component.engine = engine;
    h.component.source = localSource({ url: 'file' }, undefined, async () => []);
    await h.component.prepareLoad();
    h.component.adoptPlaybackInfo(buildPi(MAIN_FILE_ID));
    await h.component.prepareLoad();

    expect(engine.setOffline.mock.calls).toEqual([[true], [false]]);
  });

  it('keeps the local copy when the negotiation fails', async () => {
    expect((await reloadLocalCopy(true)).served).toBe(false);
  });
});

describe('PlayerComponent stats overlay: offline delivery', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  it('claims no delivery kind or copy mode for an offline copy whose packaging is not recorded', async () => {
    const h = await createHarness();
    h.component.source = localSource({ url: 'file' }, undefined, async () => []);
    await seed(h.component, null);
    h.component.lastStreamUrl = 'offline:123';
    h.component.statsVisible.set(true);

    const stats = h.component.playerStats();
    expect(stats?.streamTypeKey).toBe('');
    expect(stats?.outputFormat).toBe('');
    expect(stats?.videoPlaybackMode).toBe('');
    expect(stats?.audioPlaybackMode).toBe('');
    expect(stats?.mismatch).toBeUndefined();
  });
});

describe('PlayerComponent: offline crop', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  const stored = { x: 0, y: 140, width: 1920, height: 800, sourceWidth: 1920, sourceHeight: 1080 };

  const downloaded = (offlineCrop: typeof stored | undefined) => localSource({ url: 'file' }, { offlineCrop } as never, async () => []);

  it('feeds the crop stored with the download through the desktop mpv path', async () => {
    const h = await createHarness();
    h.component.isDesktopNative = true;
    h.component.source = downloaded(stored);
    await seed(h.component, null);

    expect(h.component.sourceSize()).toEqual({ width: 1920, height: 1080 });
    h.component.applyVideoCrop();
    expect(h.engine.configure).toHaveBeenCalledWith({ videoCrop: '1920x800+0+140' });
  });

  it('hands the native engine the stored rect with its source size', async () => {
    const h = await createHarness();
    const engine = Object.assign(Object.create(NativeEngine.prototype), { setCrop: vi.fn(() => true) });
    h.component.engine = engine;
    h.component.source = downloaded(stored);
    await seed(h.component, null);

    h.component.applyVideoCrop();
    expect(engine.setCrop).toHaveBeenCalledWith(
      { x: 0, y: 140, width: 1920, height: 800, sourceWidth: 1920, sourceHeight: 1080 },
      1920,
      1080,
    );
  });

  it('hands the Tizen engine the stored rect with its source size', async () => {
    const h = await createHarness();
    const engine = Object.assign(Object.create(TizenEngine.prototype), { setCrop: vi.fn(() => true) });
    h.component.engine = engine;
    h.component.source = downloaded(stored);
    await seed(h.component, null);

    h.component.applyVideoCrop();
    expect(engine.setCrop).toHaveBeenCalledWith(expect.objectContaining({ y: 140 }), 1920, 1080);
  });

  it('applies nothing for a download without a stored crop', async () => {
    const h = await createHarness();
    h.component.source = downloaded(undefined);
    await seed(h.component, null);
    expect(h.component.activeCropRect()).toBeUndefined();
  });
});

describe('PlayerComponent: native PiP bypasses the crop on iOS only', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
    vi.restoreAllMocks();
  });

  async function nativeCropInPip(platform: string) {
    vi.spyOn(Capacitor, 'getPlatform').mockReturnValue(platform as never);
    const h = await createHarness();
    const engine = Object.assign(Object.create(NativeEngine.prototype), { setCrop: vi.fn(() => true) });
    h.component.engine = engine;
    h.component.isNativeEngine.set(true);
    const offlineCrop = { x: 0, y: 140, width: 1920, height: 800, sourceWidth: 1920, sourceHeight: 1080 };
    h.component.source = localSource({ url: 'file' }, { offlineCrop } as never, async () => []);
    await seed(h.component, null);
    h.component.applyVideoCrop();
    h.component.inPipMode.set(true);
    h.component.statsVisible.set(true);
    return h;
  }

  it('AVPictureInPicture renders the full frame, so the crop reads as bypassed', async () => {
    const h = await nativeCropInPip('ios');
    expect(h.component.playerStats()?.cropBypassed).toBe(true);
  });

  it('Android keeps the same view hierarchy in PiP, so the crop still applies', async () => {
    const h = await nativeCropInPip('android');
    expect(h.component.playerStats()?.cropBypassed).toBe(false);
  });
});

describe('PlayerComponent over AirPlay, off its page', () => {
  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
    TestBed.resetTestingModule();
  });

  async function airplaying() {
    const h = await createHarness();
    const slot = { insert: vi.fn(), detach: vi.fn(), indexOf: () => 0 };
    const offPage = TestBed.inject(OffPagePlayer);
    offPage.mount(slot as never);
    TestBed.inject(AirPlayService).videoActive.set(true);
    const leave = () => {
      h.component.onBack();
      if (offPage.keeps()) offPage.hold({ componentRef: { hostView: {}, destroy: () => h.fixture.destroy() } } as never);
    };
    return { ...h, offPage, leave };
  }

  it('keeps playing when the viewer leaves', async () => {
    const h = await airplaying();
    h.leave();
    expect(h.offPage.active()).toBe(true);
    await vi.waitFor(() => expect(h.router.navigateByUrl).toHaveBeenCalled());
    expect(h.engine.destroy).not.toHaveBeenCalled();
    const { playing } = TestBed.inject(PlaybackSession);
    expect(playing()?.fileId).toBe(MAIN_FILE_ID);
    h.component.setItem({ fileId: 2 });
    expect(playing()?.fileId).toBe(2);
  });

  it('stays closed once leaving decided so, even if the receiver comes back', async () => {
    const h = await airplaying();
    const airPlay = TestBed.inject(AirPlayService);
    airPlay.videoActive.set(false);
    h.component.onBack();
    airPlay.videoActive.set(true);
    expect(h.offPage.keeps()).toBe(false);
  });

  it('is kept through the drop of a reload, while the route stays on the receiver', async () => {
    const h = await airplaying();
    const airPlay = TestBed.inject(AirPlayService);
    airPlay.videoActive.set(false);
    airPlay.routeActive.set(true);
    expect(h.offPage.keeps()).toBe(false);
    const end = h.state.beginReload();
    expect(h.offPage.keeps()).toBe(true);
    end();
    expect(h.offPage.keeps()).toBe(false);
    void h.component.loader.run('switch', () => new Promise<void>(() => {}));
    expect(h.offPage.keeps()).toBe(true);
    h.component.loader.abort();
  });

  it('replays from the start when the bar plays an ended item', async () => {
    const h = await airplaying();
    h.leave();
    const seek = vi.spyOn(h.component, 'seekInternal').mockImplementation(() => {});
    h.state.ended.set(true);
    TestBed.inject(PlaybackSession).output()!.togglePlayPause();
    expect(seek).toHaveBeenCalledWith(0);
  });

  it.each(['a remount', 'an error', 'the end', 'a signed-out account'])('is not kept for %s', async (why) => {
    const h = await airplaying();
    if (why === 'a remount') (h.router as any).getCurrentNavigation = () => ({ extras: { skipLocationChange: true } });
    if (why === 'an error') h.component.error.set('x');
    if (why === 'the end') h.component.closePlayer();
    if (why === 'a signed-out account') (TestBed.inject(AuthService) as any).user = () => null;
    expect(h.offPage.keeps()).toBe(false);
  });

  it('does not go back over a navigation already leaving the page', async () => {
    const h = await airplaying();
    const back = vi.spyOn(h.component, 'onBack').mockImplementation(() => {});
    (h.router as any).getCurrentNavigation = () => ({ extras: {} });
    h.component.closePlayer();
    expect(back).not.toHaveBeenCalled();
  });

  it('stops from the bar: engine, position and server session, with no navigation', async () => {
    const h = await airplaying();
    h.leave();
    await vi.waitFor(() => expect(h.router.navigateByUrl).toHaveBeenCalled());
    h.router.navigateByUrl.mockClear();
    h.engine.currentTime = 50;
    vi.spyOn(globalThis, 'fetch').mockResolvedValue(new Response('{}'));
    TestBed.inject(PlaybackSession).stop();
    expect(h.engine.destroy).toHaveBeenCalled();
    expect(h.offPage.active()).toBe(false);
    await flush();
    expect(h.router.navigateByUrl).not.toHaveBeenCalled();
    await vi.waitFor(() => expect(h.streamingApi.stopSessionRequest).toHaveBeenCalled());
  });

  it('comes back once the receiver let go, not on a short drop', async () => {
    await TestBed.overrideTemplate(PlayerComponent, '').compileComponents();
    vi.spyOn(PlayerComponent.prototype, 'ngAfterViewInit').mockResolvedValue();
    const h = await airplaying();
    h.state.loading.set(false);
    h.fixture.detectChanges();
    h.leave();
    vi.useFakeTimers();
    const open = vi.spyOn(TestBed.inject(PlaybackSession), 'openPlayer').mockImplementation(() => {});
    const shows = (active: boolean) => {
      TestBed.inject(AirPlayService).videoActive.set(active);
      h.fixture.detectChanges();
    };
    shows(false);
    vi.advanceTimersByTime(1_000);
    shows(true);
    vi.advanceTimersByTime(10_000);
    expect(open).not.toHaveBeenCalled();
    shows(false);
    vi.advanceTimersByTime(3_000);
    expect(open).toHaveBeenCalledOnce();
  });
});

describe('PlayerComponent startup', () => {
  afterEach(() => {
    localStorage.clear();
    TestBed.resetTestingModule();
  });

  it('negotiates playback once, with the audio index resolved from the preferred language', async () => {
    const h = await createHarness();
    const audio = [{ language: 'eng' }, { language: 'fra' }];
    const media = {
      ...MOVIE,
      files: [{ ...MOVIE.files![0], streamInfo: { durationSeconds: 100, audio } as any }],
    };
    TestBed.inject(MediaService).getOne = vi.fn(async () => media) as any;
    TestBed.inject(PlayerSettingsService).patch({
      audioSelectionMode: 'preferred',
      preferredAudioLanguage: 'fra',
    });
    (TestBed.inject(ActivatedRoute).snapshot.queryParams as any) = { mediaId: String(MEDIA_ID) };
    h.component.createShakaEngine = async () => {
      h.component.engine = h.engine;
    };

    await h.component.ngAfterViewInit();

    expect(h.streamingApi.getPlaybackInfo).toHaveBeenCalledTimes(1);
    expect((h.streamingApi.getPlaybackInfo.mock.calls[0] as any[])[3]).toBe(1);
    expect(TestBed.inject(MediaService).getFileOwner).not.toHaveBeenCalled();
  });

  it('loads the media of a bare /watch/<fileId> link from its file', async () => {
    const h = await createHarness();
    const media = TestBed.inject(MediaService);
    media.getFileOwner = vi.fn(async () => ({ mediaId: MEDIA_ID, episodeId: null }));
    h.component.createShakaEngine = async () => {
      h.component.engine = h.engine;
    };

    await h.component.ngAfterViewInit();

    expect(media.getFileOwner).toHaveBeenCalledTimes(1);
    expect(media.getFileOwner).toHaveBeenCalledWith(MAIN_FILE_ID);
    expect(media.getOne).toHaveBeenCalledTimes(1);
    expect(media.getOne).toHaveBeenCalledWith(MEDIA_ID, { silent: true });
    expect((h.component as any).nowPlaying().title).toBe(MOVIE.title);
  });

  it('takes the episode of a bare link from its file', async () => {
    const h = await createHarness();
    TestBed.inject(MediaService).getFileOwner = vi.fn(async () => ({ mediaId: MEDIA_ID, episodeId: 5 }));
    h.component.createShakaEngine = async () => {
      h.component.engine = h.engine;
    };

    await h.component.ngAfterViewInit();

    expect((h.component as any).episodeId).toBe(5);
  });

  it('starts no launch when the player is left during the bare-link lookup', async () => {
    const h = await createHarness();
    const media = TestBed.inject(MediaService);
    let answer!: (v: { mediaId: number; episodeId: number | null }) => void;
    media.getFileOwner = vi.fn(() => new Promise<{ mediaId: number; episodeId: number | null }>((r) => (answer = r)));
    h.component.createShakaEngine = async () => {
      h.component.engine = h.engine;
    };

    const launch = h.component.ngAfterViewInit();
    await vi.waitFor(() => expect(media.getFileOwner).toHaveBeenCalled());
    h.component.onBack();
    answer({ mediaId: MEDIA_ID, episodeId: null });
    await launch;

    expect(media.getOne).not.toHaveBeenCalled();
    expect(h.streamingApi.getPlaybackInfo).not.toHaveBeenCalled();
  });

  it('opens the first load paused when the route was launched paused', async () => {
    const h = await createHarness();
    const tracks = { fileId: MAIN_FILE_ID, audioStreamIndex: 2, subtitleId: 'ext-5' };
    (TestBed.inject(Router) as any).getCurrentNavigation = () => ({ extras: { state: { paused: true, tracks } } });
    let armed: unknown;
    let picks: unknown;
    h.component.startLocal = vi.fn(async () => {
      armed = h.component.resumePaused;
      picks = h.component.launchTracks;
      return true;
    });
    await h.component.ngAfterViewInit();
    expect(armed).toBe(true);
    expect(picks).toEqual(tracks);
    expect(h.component.resumePaused).toBe(false);
  });

  describe('pre-roll first', () => {
    const launch = (h: Harness, query: Record<string, string> = {}) => {
      (TestBed.inject(ActivatedRoute).snapshot.queryParams as any) = { mediaId: String(MEDIA_ID), ...query };
      h.component.createShakaEngine = async () => { h.component.engine = h.engine; };
      return h.component.ngAfterViewInit();
    };
    const deferred = (): PlaybackInfoResponse =>
      ({ deferred: true, preRoll: [{ mediaFileId: TRAILER_FILE_ID }] }) as unknown as PlaybackInfoResponse;
    const asked = (h: Harness) =>
      (h.streamingApi.getPlaybackInfo.mock.calls as any[][]).map((c) => [c[0], c[7]?.preRollFirst]);

    it('asks for the pre-roll first on a plain launch', async () => {
      const h = await createHarness();
      await launch(h);
      expect(asked(h)).toEqual([[MAIN_FILE_ID, true]]);
    });

    it.each<Record<string, string>>([{ t: '30' }, { noPreRoll: '1' }])('does not ask when %o', async (query) => {
      const h = await createHarness();
      await launch(h, query);
      expect(asked(h)).toEqual([[MAIN_FILE_ID, false]]);
    });

    it('plays the pre-roll without ever opening the film, which opens after the last item', async () => {
      const h = await createHarness();
      h.streamingApi.getPlaybackInfo.mockResolvedValueOnce(deferred());
      await launch(h);

      expect(asked(h)).toEqual([[MAIN_FILE_ID, true], [TRAILER_FILE_ID, undefined]]);
      expect(h.streamingApi.stopSession).not.toHaveBeenCalled();
      expect(h.component.preRollActive()).toBe(true);
      expect(h.component.mediaFileId).toBe(TRAILER_FILE_ID);

      h.state.ended.set(true);
      await h.component.advancePreRoll();
      await flush();
      expect(asked(h).at(-1)).toEqual([MAIN_FILE_ID, undefined]);
      expect(h.component.mediaFileId).toBe(MAIN_FILE_ID);
    });

    it('opens the film at once when every pre-roll item fails to negotiate', async () => {
      const h = await createHarness({ trailerPlaybackInfo: 'reject' });
      h.streamingApi.getPlaybackInfo.mockResolvedValueOnce(deferred());
      await launch(h);

      expect(asked(h)).toEqual([[MAIN_FILE_ID, true], [TRAILER_FILE_ID, undefined], [MAIN_FILE_ID, undefined]]);
      expect(h.component.preRollActive()).toBe(false);
      expect(h.component.loader.info().sessionId).toBe(await lastSid(h));
    });

    it('still stops the film session a server older than this opened for it', async () => {
      const h = await createHarness({ preRoll: [{ mediaFileId: TRAILER_FILE_ID }] });
      await launch(h);
      expect(h.streamingApi.stopSession).toHaveBeenCalledWith(`sid-${MAIN_FILE_ID}-1`, expect.anything());
      expect(h.component.mediaFileId).toBe(TRAILER_FILE_ID);
    });
  });

  it('crops on the Tizen engine before its first load', async () => {
    const h = await createHarness();
    const crop = { x: 0, y: 140, width: 1920, height: 800 };
    h.streamingApi.getPlaybackInfo.mockResolvedValueOnce(
      buildPi(MAIN_FILE_ID, {
        source: { container: 'mp4', videoCodec: 'h264', audioCodec: 'aac', durationSeconds: 100, width: 1920, height: 1080, crop },
      }),
    );
    (TestBed.inject(ActivatedRoute).snapshot.queryParams as any) = { mediaId: String(MEDIA_ID) };
    const calls: string[] = [];
    const engine = Object.assign(Object.create(TizenEngine.prototype), {
      setCrop: vi.fn(() => (calls.push('setCrop'), true)),
      load: vi.fn(async () => void calls.push('load')),
      on: () => () => {},
      setSubtitleStyle: () => {},
      configure: () => {},
    });
    (h.component as any).isTizen = true;
    h.component.createTizenEngine = async () => {
      h.component.engine = engine;
    };

    await h.component.ngAfterViewInit().catch(() => {});

    expect(engine.setCrop).toHaveBeenCalledWith(crop, 1920, 1080);
    expect(calls.indexOf('setCrop')).toBeLessThan(calls.indexOf('load'));
  });
});

/** Two-language file: the target audio is an index into this list. */
const AUDIO_STREAMS = [{ language: 'eng' }, { language: 'fra' }];
const AUDIO_MEDIA: Media = {
  ...MOVIE,
  files: [{ ...MOVIE.files![0], streamInfo: { durationSeconds: 100, audio: AUDIO_STREAMS } as any }],
};

async function audioHarness() {
  const h = await createHarness();
  h.component.setItem({ media: AUDIO_MEDIA });
  h.component.activeAudioStreamIndex = 0;
  return h;
}

const engineTrack = (id: string, language: string, selected = false) => ({ id, language, label: id, selected });

describe('PlayerComponent audio target', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  it.each([
    ['shaka-4', 'shaka-7'],
    ['avplay-audio-1', 'avplay-audio-2'],
  ])('a pick of %s / %s reaches the next negotiation as a streamInfo index', async (first, second) => {
    const h = await audioHarness();
    h.component.availableAudioTracks.set([
      { id: first, label: '', language: 'en' },
      { id: second, label: '', language: 'fr' },
    ]);

    await h.component.onSelectAudioTrack(second);
    await h.component.reloadStream();

    expect(h.engine.selectAudioTrack).toHaveBeenCalledWith(second);
    expect((h.streamingApi.getPlaybackInfo.mock.calls[0] as any[])[3]).toBe(1);
  });

  it('lists the engine audio tracks in file order whatever order the engine reports', async () => {
    const h = await audioHarness();
    (h.component as any).adoptAudioTracks([engineTrack('audio-0', 'fra', true), engineTrack('audio-1', 'eng')]);
    expect(h.component.availableAudioTracks().map((t: { id: string }) => t.id)).toEqual(['audio-1', 'audio-0']);
  });

  it('configures the engine with the target language before every load, not the session-start one', async () => {
    const h = await audioHarness();
    h.component.activeAudioStreamIndex = 1;
    h.engine.currentTime = 10;

    await h.component.reloadStream();
    await refresh(h.component, 10, { preservePause: false, unmute: false });

    const configures = h.engine.configure.mock.calls
      .map((c: any[], i: number) => (c[0]?.preferredAudioLanguage != null ? h.engine.configure.mock.invocationCallOrder[i] : 0))
      .filter(Boolean);
    const loads = h.engine.load.mock.invocationCallOrder;
    expect(configures).toHaveLength(2);
    expect(h.engine.configure).toHaveBeenCalledWith({ preferredAudioLanguage: 'fr' });
    configures.forEach((order: number, i: number) => expect(order).toBeLessThan(loads[i]));
  });

  it('leaves a server master\'s DEFAULT rendition to Shaka instead of preferring a language', async () => {
    const h = await audioHarness();
    h.component.activeAudioStreamIndex = 1;
    h.streamingApi.getPlaybackInfo.mockResolvedValueOnce(buildPi(MAIN_FILE_ID, { playMethod: 'DirectStream' }));

    await h.component.reloadStream();

    expect(h.engine.configure).toHaveBeenCalledWith({ preferredAudioLanguage: '' });
    expect(h.engine.configure).not.toHaveBeenCalledWith({ preferredAudioLanguage: 'fr' });
  });

  it('puts an engine that fell back to its default track back on the target, keeping the target', async () => {
    const h = await audioHarness();
    h.component.activeAudioStreamIndex = 1;
    h.component.wireAudioTracks(h.engine);

    h.engine.emit('audioTracksChanged', {
      tracks: [engineTrack('audio-0', 'eng', true), engineTrack('audio-1', 'fra')],
    });

    expect(h.engine.selectAudioTrack).toHaveBeenCalledWith('audio-1');
    expect(h.component.activeAudioTrackId()).toBe('audio-1');
    expect(h.component.activeAudioStreamIndex).toBe(1);
  });

  it('does nothing when the engine already plays the target', async () => {
    const h = await audioHarness();
    h.component.activeAudioStreamIndex = 1;
    h.component.wireAudioTracks(h.engine);

    h.engine.emit('audioTracksChanged', {
      tracks: [engineTrack('audio-0', 'eng'), engineTrack('audio-1', 'fra', true)],
    });

    expect(h.engine.selectAudioTrack).not.toHaveBeenCalled();
    expect(h.component.activeAudioTrackId()).toBe('audio-1');
  });

  it('lists an undecodable track as unsupported without moving the others', async () => {
    const h = await audioHarness();
    h.component.wireAudioTracks(h.engine);

    h.engine.emit('audioTracksChanged', {
      tracks: [engineTrack('audio-0', 'eng', true), { ...engineTrack('audio-1', 'fra'), supported: false }],
    });

    expect(h.component.availableAudioTracks().map((t: any) => [t.id, t.supported])).toEqual([
      ['audio-0', undefined],
      ['audio-1', false],
    ]);
  });

  it('never switches the engine to an unsupported target', async () => {
    const h = await audioHarness();
    h.component.activeAudioStreamIndex = 1;
    h.component.wireAudioTracks(h.engine);

    h.engine.emit('audioTracksChanged', {
      tracks: [engineTrack('audio-0', 'eng', true), { ...engineTrack('audio-1', 'fra'), supported: false }],
    });

    expect(h.engine.selectAudioTrack).not.toHaveBeenCalled();
    expect(h.component.activeAudioTrackId()).toBe('audio-0');
  });

  it('ignores a pick of an unsupported track', async () => {
    const h = await audioHarness();
    h.component.availableAudioTracks.set([
      { id: 'audio-0', label: '', language: 'en' },
      { id: 'audio-1', label: '', language: 'fr', supported: false },
    ]);

    await h.component.onSelectAudioTrack('audio-1');

    expect(h.engine.selectAudioTrack).not.toHaveBeenCalled();
    expect(h.component.activeAudioStreamIndex).toBe(0);
  });

  it('asks once for a switch even when the engine keeps reporting the old track for a moment', async () => {
    const h = await audioHarness();
    h.component.activeAudioStreamIndex = 1;
    h.component.wireAudioTracks(h.engine);
    const stale = { tracks: [engineTrack('audio-0', 'eng', true), engineTrack('audio-1', 'fra')] };
    const landed = { tracks: [engineTrack('audio-0', 'eng'), engineTrack('audio-1', 'fra', true)] };

    h.engine.emit('audioTracksChanged', stale);
    h.engine.emit('audioTracksChanged', stale);
    h.engine.emit('audioTracksChanged', landed);
    expect(h.engine.selectAudioTrack).toHaveBeenCalledTimes(1);

    // Once the switch has landed, a later revert (webOS reloads on a seek) is corrected again.
    h.engine.emit('audioTracksChanged', stale);
    expect(h.engine.selectAudioTrack).toHaveBeenCalledTimes(2);
  });

  it('lets the latest of two quick picks keep the target and the check mark', async () => {
    const h = await audioHarness();
    h.component.availableAudioTracks.set([
      { id: 'shaka-4', label: '', language: 'en' },
      { id: 'shaka-7', label: '', language: 'fr' },
    ]);
    const releases: (() => void)[] = [];
    h.engine.selectAudioTrack.mockImplementation(() => new Promise<void>((r) => releases.push(r)));

    const first = h.component.onSelectAudioTrack('shaka-7');
    const second = h.component.onSelectAudioTrack('shaka-4');
    releases[1]();
    await second;
    releases[0]();
    await first;

    expect(h.component.activeAudioTrackId()).toBe('shaka-4');
    expect(h.component.activeAudioStreamIndex).toBe(0);
    expect(h.engine.play).toHaveBeenCalledTimes(1);
  });

  it('wires the Tizen engine to the same track reports as the others', async () => {
    const h = await audioHarness();
    h.component.activeAudioStreamIndex = 1;
    h.component.createSurface = async () => ({ engine: h.engine });

    await h.component.createTizenEngine();
    h.engine.emit('audioTracksChanged', {
      tracks: [engineTrack('avplay-audio-1', 'eng', true), engineTrack('avplay-audio-2', 'fra')],
    });

    expect(h.component.availableAudioTracks().map((t: { id: string }) => t.id)).toEqual([
      'avplay-audio-1',
      'avplay-audio-2',
    ]);
    expect(h.engine.selectAudioTrack).toHaveBeenCalledWith('avplay-audio-2');
    expect(h.component.activeAudioTrackId()).toBe('avplay-audio-2');
  });
});

const EP1_FILE_ID = MAIN_FILE_ID;
const EP2_FILE_ID = 2;
/** Episode 1 lists [en, fr]; episode 2 lists the same languages the other way round. */
const TWO_EPISODES: Media = {
  ...MOVIE,
  files: [
    { ...MOVIE.files![0], id: EP1_FILE_ID, streamInfo: { durationSeconds: 100, audio: [{ language: 'eng' }, { language: 'fra' }] } as any },
    { ...MOVIE.files![0], id: EP2_FILE_ID, streamInfo: { durationSeconds: 100, audio: [{ language: 'fra' }, { language: 'eng', isDefault: true }] } as any },
  ],
};

const subOption = (id: string, language: string, extra: Record<string, unknown> = {}) =>
  ({ id, label: id, url: `/${id}`, language, ...extra }) as any;

/** An engine the player sees as a NativeEngine (Android/iOS), without the Capacitor plugin. */
function nativeStub() {
  return Object.assign(Object.create(NativeEngine.prototype), {
    configure: vi.fn(),
    setPreloadedSubtitles: vi.fn(),
    setTextVisibility: vi.fn(),
    resetRecoveryGuard: vi.fn(),
    load: vi.fn(async () => {}),
    play: vi.fn(async () => {}),
    pause: vi.fn(async () => {}),
    getVariantTracks: () => [],
    getStats: () => ({ droppedFrames: 0 }),
    on: () => {},
  });
}

describe('PlayerComponent item change', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  async function episodeHarness() {
    const h = await createHarness();
    h.component.setItem({ media: TWO_EPISODES });
    h.component.activeAudioStreamIndex = 1;
    h.component.availableAudioTracks.set([
      { id: 'audio-0', label: 'English', language: 'en' },
      { id: 'audio-1', label: 'French', language: 'fr' },
    ]);
    h.component.activeAudioTrackId.set('audio-1');
    h.component.subs.availableSubtitles.set([subOption('ext-1', 'en')]);
    h.component.subs.activeSubtitleId.set('ext-1');
    h.component.subs.activeBurnInId = 5;
    return h;
  }

  it('starts the next episode from a clean track state, subtitle off on the engine before it loads', async () => {
    const h = await episodeHarness();

    await h.component.reloadForEpisode(EP2_FILE_ID, MEDIA_ID, undefined);

    expect(h.engine.setTextVisibility).toHaveBeenCalledWith(false);
    expect(h.engine.setTextVisibility.mock.invocationCallOrder[0]).toBeLessThan(h.engine.load.mock.invocationCallOrder[0]);
    expect(h.component.subs.activeSubtitleId()).toBeNull();
    expect(h.component.activeAudioTrackId()).toBeNull();
    expect(h.component.availableAudioTracks()).toEqual([]);
    // The new file's own pick is negotiated: no burn-in, and its default-flagged English track (index 1).
    const [, , burnIn, audio] = h.streamingApi.getPlaybackInfo.mock.calls[0] as any[];
    expect(burnIn).toBeUndefined();
    expect(audio).toBe(1);
    expect(h.engine.configure).toHaveBeenCalledWith({ preferredAudioLanguage: 'en' });
  });

  describe('an item sent to this device', () => {
    const sent = { fileId: EP2_FILE_ID, mediaId: MEDIA_ID };

    async function playing() {
      const h = await episodeHarness();
      h.component.postLoadDone = true;
      h.component.session.attachLocal(h.component.localOutput);
      return h;
    }
    const settled = (h: Awaited<ReturnType<typeof playing>>) => vi.waitFor(() => {
      expect(h.engine.load).toHaveBeenCalledOnce();
      expect(h.component.loader.busy()).toBe(false);
    });

    it('replaces the one playing on the same engine, at the position and picks sent', async () => {
      const h = await playing();
      const engine = h.component.engine;
      const navigate = vi.spyOn(TestBed.inject(Router), 'navigate').mockResolvedValue(true);
      const open = h.component.localOutput.open({
        ...sent, positionSeconds: 30, tracks: { fileId: EP2_FILE_ID, audioStreamIndex: 0 },
      });
      expect(open).toBe(true);
      await settled(h);
      expect(h.component.engine).toBe(engine);
      expect(h.component.mediaFileId).toBe(EP2_FILE_ID);
      const [, , , audio, , startAt] = h.streamingApi.getPlaybackInfo.mock.calls[0] as any[];
      expect([audio, startAt]).toEqual([0, 30]);
      expect((h.engine.load.mock.calls[0] as any[])[1]).toBe(30);
      expect(navigate).toHaveBeenCalledWith(['/watch', EP2_FILE_ID], { queryParams: { mediaId: MEDIA_ID }, replaceUrl: true });
      expect(h.engine.play).toHaveBeenCalled();
    });

    it('opens it paused when it is sent paused', async () => {
      const h = await playing();
      h.engine.play.mockClear();
      h.component.localOutput.open({ ...sent, paused: true });
      await settled(h);
      await vi.waitFor(() => expect(h.engine.pause).toHaveBeenCalled());
      expect(h.engine.play).not.toHaveBeenCalled();
      expect(h.component.uiPaused()).toBe(true);
      expect(h.component.resumePaused).toBe(false);
    });

    it('reloads the file already playing where it is sent', async () => {
      const h = await playing();
      const resume = vi.spyOn(h.component, 'resumeLocal').mockResolvedValue(undefined);
      expect(h.component.localOutput.open({ fileId: EP1_FILE_ID, mediaId: MEDIA_ID, positionSeconds: 0 })).toBe(true);
      expect(resume).toHaveBeenCalledWith(expect.objectContaining({ position: 0, paused: false }));
    });

    it.each<[string, (c: any) => void]>([
      ['no engine', (c) => (c.engine = null)],
      ['a first load still settling', (c) => (c.postLoadDone = false)],
      ['a pre-roll on screen', (c) => c.preRollCurrent.set({ mediaFileId: TRAILER_FILE_ID })],
      ['a copy on the device playing', (c) => (c.source = { served: false })],
    ])('leaves it to a new mount with %s', async (_name, arrange) => {
      const h = await playing();
      arrange(h.component);
      expect(h.component.localOutput.open(sent)).toBe(false);
      expect(h.engine.load).not.toHaveBeenCalled();
    });
  });

  it('menus the new episode\'s tracks, not the previous episode\'s same-count list', async () => {
    const h = await episodeHarness();
    h.component.wireAudioTracks(h.engine);

    await h.component.reloadForEpisode(EP2_FILE_ID, MEDIA_ID, undefined);
    h.engine.emit('audioTracksChanged', {
      tracks: [engineTrack('audio-0', 'fra'), engineTrack('audio-1', 'eng', true)],
    });

    expect(h.component.availableAudioTracks().map((t: { language: string }) => t.language)).toEqual(['fr', 'en']);
    expect(h.component.activeAudioTrackId()).toBe('audio-1');
  });
});

describe('PlayerComponent native sidecar subtitles', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  async function sidecarHarness(lists: Record<number, unknown[]>) {
    const h = await createHarness();
    h.component.setItem({ media: TWO_EPISODES });
    const engine = nativeStub();
    h.component.engine = engine;
    TestBed.inject(TrackManagerService).loadSubtitles = vi.fn(async (_m: number, fileId: number) => lists[fileId] ?? []) as any;
    h.state.playbackMode.set('direct');
    return { h, engine };
  }

  it('lists the direct-play externals in the order subtitleOrdinal ranks them, forced flag included', async () => {
    const { h, engine } = await sidecarHarness({
      [EP1_FILE_ID]: [
        subOption('ext-9', 'en', { subtitleDbId: 9 }),
        subOption('emb-2', 'en', { subtitleDbId: undefined }),
        subOption('ext-3', 'en', { subtitleDbId: 3, forced: true }),
        subOption('ext-1', 'en', { subtitleDbId: 1 }),
      ],
    });

    await h.component.prepareLoad();

    expect(engine.setPreloadedSubtitles).toHaveBeenCalledWith([
      { url: '/ext-1', language: 'en', label: 'ext-1', forced: false },
      { url: '/ext-3', language: 'en', label: 'ext-3', forced: true },
      { url: '/ext-9', language: 'en', label: 'ext-9', forced: false },
    ]);
  });

  it('lists a styled external file too: burn-in is a delivery choice, the track stays a text sidecar', async () => {
    const { h, engine } = await sidecarHarness({
      [EP1_FILE_ID]: [
        subOption('ext-1', 'en', { subtitleDbId: 1, styled: true }),
        subOption('ext-2', 'en', { subtitleDbId: 2, isImage: true, url: '' }),
      ],
    });

    await h.component.prepareLoad();

    expect(engine.setPreloadedSubtitles).toHaveBeenCalledWith([
      { url: '/ext-1', language: 'en', label: 'ext-1', forced: false },
    ]);
  });

  it('hands each load the sidecars of the file and mode it is about to play', async () => {
    const { h, engine } = await sidecarHarness({
      [EP1_FILE_ID]: [subOption('ext-1', 'en', { subtitleDbId: 1 })],
      [EP2_FILE_ID]: [subOption('ext-7', 'fr', { subtitleDbId: 7 })],
    });

    await h.component.prepareLoad();
    // Next episode, still direct play: never the previous episode's files.
    h.component.setItem({ fileId: EP2_FILE_ID });
    await h.component.prepareLoad();
    // HLS carries its subtitles as renditions: a list here would show each twice.
    h.state.playbackMode.set('transcode');
    await h.component.prepareLoad();
    // Back to direct play (the "original" rung): the externals return.
    h.state.playbackMode.set('direct');
    await h.component.prepareLoad();

    expect(engine.setPreloadedSubtitles.mock.calls.map((c: any[][]) => c[0].map((s: { url: string }) => s.url))).toEqual([
      ['/ext-1'],
      ['/ext-7'],
      [],
      ['/ext-7'],
    ]);
  });

  it('passes an episode its sidecars before its load', async () => {
    const { h, engine } = await sidecarHarness({ [EP2_FILE_ID]: [subOption('ext-7', 'fr', { subtitleDbId: 7 })] });

    await h.component.reloadForEpisode(EP2_FILE_ID, MEDIA_ID, undefined);

    expect(engine.setPreloadedSubtitles).toHaveBeenCalledWith([
      { url: '/ext-7', language: 'fr', label: 'ext-7', forced: false },
    ]);
    expect(engine.setPreloadedSubtitles.mock.invocationCallOrder[0]).toBeLessThan(engine.load.mock.invocationCallOrder[0]);
  });
});

describe('PlayerComponent subtitle selection', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  const ext = (n: number, language: string, extra: Record<string, unknown> = {}) =>
    subOption(`ext-${n}`, language, { subtitleDbId: n, ...extra });

  async function subtitleHarness() {
    const h = await createHarness();
    h.state.videoStarted.set(true);
    return { h, tracks: TestBed.inject(TrackManagerService) as any };
  }

  /** The descriptor the picker builds on a click, so a restore must build the same one. */
  const lastSelected = (h: Harness) =>
    h.engine.selectTextTrack.mock.calls.at(-1)?.[0] as Record<string, unknown>;

  it.each([
    ['reloadStream', (c: any) => c.reloadStream()],
    ['refreshSidAndReload', (c: any) => refresh(c, 10, { preservePause: false, unmute: false })],
  ])('%s restores the active subtitle with its ordinal, embedded index and image flag', async (_name, reload) => {
    const { h } = await subtitleHarness();
    // An engine that draws the bitmap from the DirectPlay container: the image track stays soft.
    (TestBed.inject(BrowserDeviceProfileService) as any).engineTraits = () => ENGINE_TRAITS[EngineKind.ANDROID];
    h.state.playbackMode.set('direct');
    h.engine.currentTime = 10;
    h.component.subs.availableSubtitles.set([
      ext(1, 'en'),
      ext(2, 'en'),
      subOption('emb-4', 'en', { url: '/emb4' }),
      subOption('emb-5', 'en', { url: '', isImage: true }),
    ]);

    for (const [id, ordinal, embIndex, image] of [
      ['ext-2', 2, null, undefined],
      ['emb-4', 0, 4, undefined],
      ['emb-5', 0, 5, true],
    ] as const) {
      h.component.subs.activeSubtitleId.set(id);
      h.engine.addTextTrack.mockClear();
      await reload(h.component);
      expect(h.engine.addTextTrack.mock.calls.at(-1)?.[4], id).toBe(ordinal);
      expect(lastSelected(h), id).toMatchObject({ embIndex, image });
    }
  });

  it('reloads onto the successor of a subtitle the server replaced since the last load', async () => {
    const { h, tracks } = await subtitleHarness();
    h.component.subs.availableSubtitles.set([ext(1, 'en', { url: '/subs/1.vtt' })]);
    h.component.subs.activeSubtitleId.set('ext-1');
    tracks.loadSubtitles.mockImplementation(async () => [ext(7, 'en', { url: '/subs/7.vtt' })]);

    await h.component.reloadStream();

    expect(h.component.subs.activeSubtitleId()).toBe('ext-7');
    expect(h.engine.addTextTrack.mock.calls.at(-1)?.[0]).toBe('/subs/7.vtt');
  });

  it('restores on a native engine too, which the recovery reload used to skip', async () => {
    const { h } = await subtitleHarness();
    h.component.isNativeEngine.set(true);
    h.component.subs.availableSubtitles.set([ext(1, 'en')]);
    h.component.subs.activeSubtitleId.set('ext-1');

    await refresh(h.component, 10, { preservePause: false, unmute: false });

    expect(h.engine.selectTextTrack).toHaveBeenCalled();
  });

  it('restores nothing while Off, and leaves a burn-in to the server', async () => {
    const { h } = await subtitleHarness();
    h.component.subs.availableSubtitles.set([ext(1, 'en', { isImage: true })]);
    await h.component.reloadStream();
    h.component.subs.activeSubtitleId.set('ext-1');
    await h.component.reloadStream();

    expect(h.engine.addTextTrack).not.toHaveBeenCalled();
  });

  it('turns the soft subtitle off before a burn-in reload, and does not bring it back', async () => {
    const { h } = await subtitleHarness();
    h.component.subs.availableSubtitles.set([ext(1, 'en'), subOption('emb-9', 'en', { subtitleDbId: 9, isImage: true })]);
    await h.component.subs.selectSubtitle(h.component.subs.availableSubtitles()[0]);
    h.engine.setTextVisibility.mockClear();
    h.engine.addTextTrack.mockClear();

    await h.component.subs.selectSubtitle(h.component.subs.availableSubtitles()[1]);

    expect(h.engine.setTextVisibility).toHaveBeenCalledWith(false);
    expect(h.engine.setTextVisibility.mock.invocationCallOrder[0]).toBeLessThan(
      h.engine.load.mock.invocationCallOrder.at(-1)!,
    );
    expect((h.streamingApi.getPlaybackInfo.mock.calls.at(-1) as unknown[])[2]).toBe(9);
    expect(h.engine.addTextTrack).not.toHaveBeenCalled();
    expect(h.component.subs.activeSubtitleId()).toBe('emb-9');
  });

  it('keeps the latest pick when an older one finishes loading last', async () => {
    const { h, tracks } = await subtitleHarness();
    const a = ext(1, 'en');
    const b = ext(2, 'fr');
    h.component.subs.availableSubtitles.set([a, b]);
    const loads: Record<string, (t: unknown) => void> = {};
    h.engine.addTextTrack.mockImplementation(
      (_url: string, language: string) => new Promise((resolve) => (loads[language] = resolve)),
    );

    const first = h.component.subs.selectSubtitle(a);
    const second = h.component.subs.selectSubtitle(b);
    loads['fr']({ id: 'fr' });
    await second;
    loads['en']({ id: 'en' });
    await first;

    expect(h.component.subs.activeSubtitleId()).toBe('ext-2');
    expect(h.engine.selectTextTrack).toHaveBeenCalledTimes(1);
    expect(lastSelected(h)).toMatchObject({ id: 'fr' });
    expect(tracks.saveSubtitleSelection).toHaveBeenCalledTimes(1);
    expect(tracks.saveSubtitleSelection.mock.calls[0][1]).toBe('fr');
  });

  it('does not let a pick of the previous episode land on the next one', async () => {
    const { h } = await subtitleHarness();
    h.component.setItem({ media: TWO_EPISODES });
    const a = ext(1, 'en');
    h.component.subs.availableSubtitles.set([a]);
    let finish: (t: unknown) => void = () => {};
    h.engine.addTextTrack.mockImplementation(() => new Promise((resolve) => (finish = resolve)));

    const pick = h.component.subs.selectSubtitle(a);
    await h.component.reloadForEpisode(EP2_FILE_ID, MEDIA_ID, undefined);
    finish({ id: 'late' });
    await pick;

    expect(h.component.subs.activeSubtitleId()).toBeNull();
    expect(h.engine.selectTextTrack).not.toHaveBeenCalled();
  });

  it('remembers a viewer\'s pick and not the automatic one', async () => {
    const { h, tracks } = await subtitleHarness();
    const a = ext(1, 'en', { forced: true });
    tracks.loadSubtitles = vi.fn(async () => [a]);
    tracks.autoSelectSubtitle = vi.fn(async (_s: unknown, _a: unknown, _i: unknown, _f: unknown, onSelect: (s: unknown) => Promise<unknown>) => {
      await onSelect(a);
    });

    await h.component.completeEpisodeSwitchSetup();
    expect(h.component.subs.activeSubtitleId()).toBe('ext-1');
    expect(tracks.saveSubtitleSelection).not.toHaveBeenCalled();

    await h.component.subs.selectById('ext-1');
    expect(tracks.saveSubtitleSelection).toHaveBeenCalledWith(MEDIA_ID, 'en', true, false, false, undefined, undefined);

    await h.component.subs.selectById(null);
    expect(tracks.saveSubtitleSelection).toHaveBeenLastCalledWith(MEDIA_ID, null, undefined, false, false, undefined, undefined);
  });

  it('decides the automatic pick from the audio that will play, before any engine lists a track', async () => {
    const { h, tracks } = await subtitleHarness();
    h.component.setItem({ media: AUDIO_MEDIA });
    h.component.activeAudioStreamIndex = 1;

    await h.component.completeEpisodeSwitchSetup();

    const call = tracks.autoSelectSubtitle.mock.calls.at(-1) as unknown[];
    expect(call[2]).toBeNull();
    expect(call[6]).toBe('fra');
  });
});

describe('PlayerComponent cast session picks', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  const castSub = (id: string, over: Record<string, unknown> = {}) => ({
    id, label: id, url: '', language: 'en', subtitleDbId: Number(id.replace(/\D/g, '')), ...over,
  });

  async function casting() {
    const h = await createHarness();
    const cast = TestBed.inject(CastService) as unknown as Record<string, unknown>;
    Object.assign(cast, {
      isConnected: () => true, deviceName: () => 'Living room', currentTime: () => 42, duration: () => 100, volume: () => 1, muted: () => false,
    });
    const cp = TestBed.inject(CastPlayerService) as unknown as Record<string, ReturnType<typeof vi.fn>>;
    connectCastTarget(() => (cp as unknown as { controlOnly(): boolean }).controlOnly());
    return { h, cp };
  }

  it('reports the cast output\'s sid, picks and rung, not the local ones, while casting', async () => {
    const { h } = await casting();
    h.component.activeAudioStreamIndex = 0;
    h.component.subs.activeSubtitleId.set('emb-1');

    await h.component.savePosition(true);

    expect(h.streamingApi.updatePlaybackState).toHaveBeenLastCalledWith(
      MEDIA_ID,
      expect.objectContaining({
        sessionId: 'sid-cast',
        quality: '1080p',
        qualities: [],
        audioTrackIndex: 2,
        subtitleId: 'ext-5',
        positionSeconds: 42,
        castDevice: 'Living room',
      }),
    );
  });

  it('makes no session call for a stream another user loaded', async () => {
    const { h, cp } = await casting();
    (cp as unknown as Record<string, unknown>)['controlOnly'] = () => true;
    await h.component.savePosition(true);
    expect(h.streamingApi.updatePlaybackState).not.toHaveBeenCalled();
  });

  describe('when the session ends and the player stays', () => {
    async function resumeWith(
      picked: { subtitleId: string | null; audioStreamIndex: number | undefined } | null,
      subs: unknown[],
    ) {
      const { h } = await casting();
      h.component.subs.availableSubtitles.set(subs);
      h.component.activeAudioStreamIndex = 0;
      h.component.subs.activeBurnInId = 99;
      h.component.subs.activeSubtitleId.set('ext-1');
      let seen: unknown;
      let opts: unknown;
      h.component.postLoadDone = true;
      h.component.refreshSidAndReload = vi.fn(async (_op: unknown, _p: number, o: unknown) => {
        opts = o;
        seen = {
          audio: h.component.activeAudioStreamIndex,
          burnIn: h.component.subs.activeBurnInId,
          subtitle: h.component.subs.activeSubtitleId(),
        };
        return true;
      });
      return { h, run: (paused = false) => h.component.resumeLocal({
          item: { fileId: MAIN_FILE_ID, mediaId: MEDIA_ID },
          position: 30,
          paused,
          tracks: { fileId: picked ? MAIN_FILE_ID : MAIN_FILE_ID + 1, ...picked },
        }), seen: () => seen, opts: () => opts };
    }

    it('reloads on the audio and the burn-in picked on the receiver', async () => {
      const r = await resumeWith(
        { subtitleId: 'emb-4', audioStreamIndex: 2 },
        [castSub('ext-1'), castSub('emb-4', { isImage: true })],
      );
      await r.run();
      expect(r.seen()).toEqual({ audio: 2, burnIn: 4, subtitle: 'emb-4' });
    });

    it('reloads paused when the receiver was paused', async () => {
      const r = await resumeWith(null, []);
      await r.run(true);
      expect(r.opts()).toEqual(expect.objectContaining({ paused: true }));
    });

    it('opens the first load paused when the receiver was paused', async () => {
      const r = await resumeWith(null, []);
      const c = r.h.component;
      c.engine = undefined;
      let armed: unknown;
      c.startLocal = vi.fn(async () => {
        armed = c.resumePaused;
        return true;
      });
      await r.run(true);
      expect(armed).toBe(true);
      expect(c.resumePaused).toBe(false);
    });

    it('shows paused after re-pausing an engine that fired no event', async () => {
      const c = (await createHarness()).component;
      c.engine = { paused: true, pause: vi.fn(async () => {}), play: vi.fn(), destroy: vi.fn(async () => {}) };
      c.state.paused.set(false);
      c.state.startingPlayback.set(true);
      c.restorePlayState(true);
      expect(c.state.uiPaused()).toBe(true);
    });

    it('shows playing after a reload that resumes an engine already playing', async () => {
      const c = (await createHarness()).component;
      c.engine = { paused: false, pause: vi.fn(async () => {}), play: vi.fn(async () => {}), destroy: vi.fn(async () => {}) };
      c.state.paused.set(true);
      c.state.startingPlayback.set(false);
      c.restorePlayState(false);
      expect(c.state.uiPaused()).toBe(false);
    });

    it('skips the post-load play of an engine that cannot open paused', async () => {
      const c = (await createHarness()).component;
      c.resumePaused = true;
      c.armStartPaused({});
      expect(c.loadedPaused).toBe(true);
    });

    it('shows a bitmap pick the local engine renders itself without burning it in', async () => {
      const r = await resumeWith(
        { subtitleId: 'emb-4', audioStreamIndex: 0 },
        [castSub('emb-4', { isImage: true })],
      );
      (TestBed.inject(BrowserDeviceProfileService) as any).engineTraits = () => ENGINE_TRAITS[EngineKind.ANDROID];
      r.h.state.playbackMode.set('direct');
      await r.run();
      expect(r.seen()).toEqual({ audio: 0, burnIn: null, subtitle: 'emb-4' });
    });

    it('clears the subtitle and burn-in turned off on the receiver', async () => {
      const r = await resumeWith({ subtitleId: null, audioStreamIndex: 0 }, [castSub('ext-1')]);
      await r.run();
      expect(r.seen()).toEqual({ audio: 0, burnIn: null, subtitle: null });
    });

    it('keeps the local picks when the receiver was playing another file', async () => {
      const r = await resumeWith(null, [castSub('ext-1')]);
      await r.run();
      expect(r.seen()).toEqual({ audio: 0, burnIn: 99, subtitle: 'ext-1' });
    });
  });

  it('hands the local session id over so the session can stop it once the cast stream is up', async () => {
    const { h } = await casting();
    await seed(h.component, { sessionId: 'local-sid' } as PlaybackInfoResponse);
    h.component.engine.unload = vi.fn(async () => {});

    const handoff = await h.component.releaseForHandoff();

    expect(handoff).toMatchObject({ localSessionId: 'local-sid' });
    expect(h.component.engine.unload).toHaveBeenCalled();
  });

  it('hands a local Off over to the cast as Off', async () => {
    const { h } = await casting();
    h.component.subs.availableSubtitles.set([castSub('ext-5')]);
    h.component.subs.activeSubtitleId.set(null);

    const start = h.component.castStart();

    expect(start).toMatchObject({ activeSubtitleId: null });
    expect(start.subtitles).toEqual(h.component.subs.availableSubtitles());
  });
});

describe('PlayerComponent subtitle delivery', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  const dbSub = (id: string, language: string, extra: Record<string, unknown> = {}) =>
    subOption(id, language, { subtitleDbId: Number(id.slice(4)), ...extra });
  const pgs = (id: string) => dbSub(id, 'en', { isImage: true, url: '' });

  async function deliveryHarness(kind: EngineKind, opts: { serverFeature?: boolean } = {}) {
    const h = await createHarness();
    h.state.videoStarted.set(true);
    const profiles = TestBed.inject(BrowserDeviceProfileService) as any;
    profiles.engineTraits = () => ENGINE_TRAITS[kind];
    (TestBed.inject(AuthService) as any).hasServerFeature = () => opts.serverFeature ?? true;
    return h;
  }

  /** The server's answer: an HLS remux whenever the request rules DirectPlay out, a transcode for a burn-in. */
  function answerLikeServer(h: Harness) {
    (h.streamingApi.getPlaybackInfo as any).mockImplementation(async (id: number, profile: any, burnIn?: number) =>
      buildPi(id, {
        playMethod: burnIn ? 'Transcode' : profile.needsHlsSubtitles ? 'DirectStream' : 'DirectPlay',
      }),
    );
  }

  const negotiations = (h: Harness) => h.streamingApi.getPlaybackInfo.mock.calls as any[][];

  describe('bitmap subtitles', () => {
    it('are rendered by an engine that can, from the DirectPlay container', async () => {
      const h = await deliveryHarness(EngineKind.ANDROID);
      h.component.subs.availableSubtitles.set([pgs('emb-9')]);

      await h.component.subs.selectSubtitle(h.component.subs.availableSubtitles()[0]);

      expect(negotiations(h)).toHaveLength(0);
      expect(h.engine.addTextTrack).toHaveBeenCalled();
      expect(h.component.subs.activeSubtitleId()).toBe('emb-9');
    });

    it.each([
      ['an HLS session carries no bitmap track', EngineKind.ANDROID, 'remux', 'emb-9'],
      ['an external bitmap file is never in the container', EngineKind.ANDROID, 'direct', 'ext-9'],
      ['AVPlayer renders no bitmap at all', EngineKind.IOS, 'direct', 'emb-9'],
      ['the browser renders no bitmap at all', EngineKind.WEB, 'direct', 'emb-9'],
    ])('are burned in when %s', async (_why, kind, mode, id) => {
      const h = await deliveryHarness(kind);
      answerLikeServer(h);
      h.state.playbackMode.set(mode as 'direct' | 'remux');
      h.component.subs.availableSubtitles.set([pgs(id)]);

      await h.component.subs.selectSubtitle(h.component.subs.availableSubtitles()[0]);

      expect(negotiations(h).at(-1)![2]).toBe(9);
      expect(h.engine.addTextTrack).not.toHaveBeenCalled();
    });

    it('follow the play mode a reload lands on: rendered in DirectPlay, burned in once it is HLS', async () => {
      const h = await deliveryHarness(EngineKind.ANDROID);
      answerLikeServer(h);
      h.component.subs.availableSubtitles.set([pgs('emb-9')]);
      await h.component.subs.selectSubtitle(h.component.subs.availableSubtitles()[0]);
      h.engine.addTextTrack.mockClear();
      // A quality below the source: the reload is no longer DirectPlay.
      (h.streamingApi.getPlaybackInfo as any).mockImplementation(async (id: number, _p: any, burnIn?: number) =>
        buildPi(id, { playMethod: burnIn ? 'Transcode' : 'DirectStream' }),
      );

      await h.component.reloadStream();
      // The burn-in is restored once the reload has ended, as a reload of its own.
      await vi.waitFor(() => expect(negotiations(h)).toHaveLength(2));

      expect(negotiations(h).map((c) => c[2])).toEqual([undefined, 9]);
      expect(h.component.subs.activeBurnInId).toBe(9);
      expect(h.component.playbackMode()).toBe('transcode');
      expect(h.engine.addTextTrack).not.toHaveBeenCalled();
    });

    it('stay burned in across further reloads without renegotiating again', async () => {
      const h = await deliveryHarness(EngineKind.IOS);
      answerLikeServer(h);
      h.component.subs.availableSubtitles.set([pgs('emb-9')]);
      await h.component.subs.selectSubtitle(h.component.subs.availableSubtitles()[0]);
      const before = negotiations(h).length;

      await h.component.reloadStream();

      expect(negotiations(h)).toHaveLength(before + 1);
    });

    it('are not brought back when a text subtitle replaces the burned-in one', async () => {
      const h = await deliveryHarness(EngineKind.WEB);
      answerLikeServer(h);
      h.component.subs.availableSubtitles.set([pgs('emb-9'), dbSub('ext-1', 'en')]);
      await h.component.subs.selectSubtitle(h.component.subs.availableSubtitles()[0]);
      const before = negotiations(h).length;

      await h.component.subs.selectSubtitle(h.component.subs.availableSubtitles()[1]);

      expect(negotiations(h)).toHaveLength(before + 1);
      expect(negotiations(h).at(-1)![2]).toBeUndefined();
      expect(h.component.subs.activeBurnInId).toBeNull();
      expect(h.component.subs.activeSubtitleId()).toBe('ext-1');
    });
  });

  describe('styled subtitles', () => {
    const styled = (id: string, language = 'en') => dbSub(id, language, { styled: true });

    it.each([EngineKind.WEB, EngineKind.IOS, EngineKind.ANDROID, EngineKind.ANDROID_TV, EngineKind.TIZEN, EngineKind.WEBOS])(
      'are burned in on %s',
      async (kind) => {
        const h = await deliveryHarness(kind);
        answerLikeServer(h);
        h.component.subs.availableSubtitles.set([styled('ext-9')]);

        await h.component.subs.selectSubtitle(h.component.subs.availableSubtitles()[0]);

        expect(negotiations(h).at(-1)![2]).toBe(9);
        expect(h.engine.addTextTrack).not.toHaveBeenCalled();
      },
    );

    it('are drawn as text by an engine that renders them', async () => {
      const h = await deliveryHarness(EngineKind.DESKTOP);
      h.component.subs.availableSubtitles.set([styled('ext-9')]);

      await h.component.subs.selectSubtitle(h.component.subs.availableSubtitles()[0]);

      expect(negotiations(h)).toHaveLength(0);
      expect(h.engine.addTextTrack).toHaveBeenCalled();
    });

    it('stay text renditions for the Nth-pick ordinal: an SRT next to an ASS of the same language is the 2nd', async () => {
      const h = await deliveryHarness(EngineKind.WEB);
      const ass = styled('ext-1');
      const srt = dbSub('ext-2', 'en');
      h.component.subs.availableSubtitles.set([ass, srt]);

      expect([ass, srt].map((s) => h.component.subs.subtitleOrdinal(s))).toEqual([0, 1]);
    });

    it('burns an embedded track in off DirectPlay on desktop, and draws it from the container in DirectPlay', async () => {
      const h = await deliveryHarness(EngineKind.DESKTOP);
      const emb = styled('emb-4');
      expect(h.component.subs.burnsIn(emb, 'direct')).toBe(false);
      expect(h.component.subs.burnsIn(emb, 'remux')).toBe(true);
      expect(h.component.subs.burnsIn(styled('ext-4'), 'remux')).toBe(false);

      h.state.playbackMode.set('direct');
      h.component.subs.availableSubtitles.set([emb]);
      await h.component.subs.selectSubtitle(emb);

      expect(h.engine.addTextTrack.mock.calls[0][0]).toBe('');
    });

    it('draws a bitmap file in DirectPlay on an engine that loads one, burns it in elsewhere', async () => {
      const sup = { ...dbSub('ext-7', 'fr'), isImage: true, imageFile: true };
      const desktop = await deliveryHarness(EngineKind.DESKTOP);
      expect(desktop.component.subs.burnsIn(sup, 'direct')).toBe(false);
      expect(desktop.component.subs.burnsIn(sup, 'remux')).toBe(true);
      expect(desktop.component.subs.burnsIn({ ...sup, imageFile: false }, 'direct')).toBe(true);
      TestBed.resetTestingModule();
      const android = await deliveryHarness(EngineKind.ANDROID);
      expect(android.component.subs.burnsIn(sup, 'direct')).toBe(true);
    });

    describe('a list that changed under the player', () => {
      const reloadWith = async (h: Harness, fresh: unknown[]) => {
        (TestBed.inject(TrackManagerService) as any).loadSubtitles = vi.fn(async () => fresh);
        await h.component.reloadStream();
      };

      it('carries a burn-in the setting turned on in the same reload', async () => {
        const h = await deliveryHarness(EngineKind.WEB);
        answerLikeServer(h);
        h.component.subs.availableSubtitles.set([dbSub('ext-9', 'en')]);
        h.component.subs.activeSubtitleId.set('ext-9');

        await reloadWith(h, [styled('ext-9')]);

        expect(negotiations(h).map((c) => c[2])).toEqual([9]);
        expect(h.component.subs.activeBurnInId).toBe(9);
      });

      const dropped = async (fresh: unknown) => {
        const h = await deliveryHarness(EngineKind.WEB);
        (h.streamingApi.getPlaybackInfo as any).mockImplementation(async (id: number, _p: any, burnIn?: number) =>
          buildPi(id, burnIn ? { burnInDropped: burnIn } : {}),
        );
        const stale = styled('ext-9');
        const reads = vi.fn().mockResolvedValueOnce([stale]).mockResolvedValue(fresh);
        (TestBed.inject(TrackManagerService) as any).loadSubtitles = reads;
        h.component.subs.availableSubtitles.set([stale]);
        h.component.subs.activeSubtitleId.set('ext-9');
        h.component.subs.activeBurnInId = 9;
        await h.component.reloadStream();
        return h;
      };

      it('keeps the pick as text when the fresh list no longer burns it in, with no reload loop', async () => {
        const h = await dropped([dbSub('ext-9', 'en')]);
        await vi.waitFor(() => expect(h.engine.addTextTrack).toHaveBeenCalled());

        expect(negotiations(h)).toHaveLength(1);
        expect(h.component.subs.activeSubtitleId()).toBe('ext-9');
        expect(h.component.subs.activeBurnInId).toBeNull();
      });

      it('clears the pick when the fresh list still claims the burn-in', async () => {
        const h = await dropped([styled('ext-9')]);

        expect(negotiations(h)).toHaveLength(1);
        expect(h.component.subs.activeSubtitleId()).toBeNull();
        expect(h.component.subs.activeBurnInId).toBeNull();
      });

      it('keeps the list, the pick and the burn-in when the re-read fails', async () => {
        const h = await deliveryHarness(EngineKind.WEB);
        answerLikeServer(h);
        const burned = styled('ext-9');
        (TestBed.inject(TrackManagerService) as any).loadSubtitles = vi.fn().mockRejectedValue(new Error('offline'));
        h.component.subs.availableSubtitles.set([burned]);
        h.component.subs.activeSubtitleId.set('ext-9');
        h.component.subs.activeBurnInId = 9;

        await h.component.reloadStream();

        expect(h.component.subs.availableSubtitles()).toEqual([burned]);
        expect(h.component.subs.activeSubtitleId()).toBe('ext-9');
        expect(h.component.subs.activeBurnInId).toBe(9);
        expect(negotiations(h).map((c) => c[2])).toEqual([9]);
      });

      it('drops a re-read that finishes after the item changed', async () => {
        const h = await deliveryHarness(EngineKind.WEB);
        answerLikeServer(h);
        let release!: (l: unknown[]) => void;
        const tracks = TestBed.inject(TrackManagerService) as any;
        tracks.loadSubtitles = vi.fn(() => new Promise((r) => (release = r)));
        const current = dbSub('ext-1', 'en');
        h.component.subs.availableSubtitles.set([current]);

        const run = h.component.reloadStream();
        await vi.waitFor(() => expect(tracks.loadSubtitles).toHaveBeenCalled());
        h.component.setItem({ fileId: 99 });
        h.component.subs.activeBurnInId = 5;
        release([dbSub('ext-2', 'fr')]);
        await run;

        expect(h.component.subs.availableSubtitles()).toEqual([current]);
        expect((h.component as any).subtitleFetch?.fileId).not.toBe(99);
        expect(h.component.subs.activeBurnInId).toBe(5);
      });

      it('moves the burn-in with a successor that replaces the burned track', async () => {
        const h = await deliveryHarness(EngineKind.WEB);
        h.component.subs.availableSubtitles.set([styled('ext-1')]);
        h.component.subs.activeSubtitleId.set('ext-1');
        h.component.subs.activeBurnInId = 1;

        h.component.subs.replaceAvailable([dbSub('ext-2', 'en')]);

        expect(h.component.subs.activeSubtitleId()).toBe('ext-2');
        expect(h.component.subs.activeBurnInId).toBeNull();
      });
    });

    describe('resync', () => {
      const open = async (kind: EngineKind, active: string | null) => {
        const h = await deliveryHarness(kind);
        answerLikeServer(h);
        const tracks = [styled('ext-1'), dbSub('ext-2', 'fr'), pgs('emb-9')];
        h.component.subs.availableSubtitles.set(tracks);
        h.component.subs.activeSubtitleId.set(active);
        return h;
      };

      it('is offered for soft text only: not a burned-in or bitmap track', async () => {
        const h = await open(EngineKind.WEB, null);
        expect(h.component.subs.syncTextTracks().map((s: { id: string }) => s.id)).toEqual(['ext-2']);
      });

      it('includes a styled track an engine draws itself', async () => {
        const h = await open(EngineKind.DESKTOP, null);
        expect(h.component.subs.syncTextTracks().map((s: { id: string }) => s.id)).toEqual(['ext-1', 'ext-2']);
      });

      it('is not offered while the active track is burned in, and opening it switches nothing', async () => {
        const h = await open(EngineKind.WEB, 'ext-1');
        expect(h.component.subs.canSync()).toBe(false);

        h.component.subs.onOpenSubtitleSync(null);

        expect(h.component.subs.subtitleSyncOpen()).toBe(false);
        expect(h.component.subs.activeSubtitleId()).toBe('ext-1');
        expect(negotiations(h)).toHaveLength(0);
      });

      it('is not offered for an embedded bitmap the engine draws itself in DirectPlay', async () => {
        const h = await open(EngineKind.ANDROID, 'emb-9');
        h.state.playbackMode.set('direct');

        expect(h.component.subs.canSync()).toBe(false);
        h.component.subs.onOpenSubtitleSync(null);
        expect(h.component.subs.subtitleSyncOpen()).toBe(false);
      });

      it('opens on a soft track and picks the first one only when nothing is active', async () => {
        const h = await open(EngineKind.WEB, null);
        expect(h.component.subs.canSync()).toBe(true);

        h.component.subs.onOpenSubtitleSync(null);

        expect(h.component.subs.subtitleSyncOpen()).toBe(true);
        await vi.waitFor(() => expect(h.component.subs.activeSubtitleId()).toBe('ext-2'));
      });
    });
  });

  describe('text subtitles on an engine that cannot sideload them in DirectPlay', () => {
    const text = () => dbSub('ext-1', 'en');

    it('renegotiates once for HLS on an explicit pick in DirectPlay, before selecting the track', async () => {
      const h = await deliveryHarness(EngineKind.IOS);
      answerLikeServer(h);
      h.component.subs.availableSubtitles.set([text(), dbSub('ext-2', 'fr')]);

      await h.component.subs.selectSubtitle(h.component.subs.availableSubtitles()[0]);

      expect(negotiations(h)).toHaveLength(1);
      expect(negotiations(h)[0][1]).toMatchObject({ needsHlsSubtitles: true });
      expect(h.component.playbackMode()).toBe('remux');
      expect(h.engine.load.mock.invocationCallOrder[0]).toBeLessThan(h.engine.addTextTrack.mock.invocationCallOrder[0]);

      // The rendition exists now: the next pick needs no reload.
      await h.component.subs.selectSubtitle(h.component.subs.availableSubtitles()[1]);
      expect(negotiations(h)).toHaveLength(1);
    });

    it('stops asking for HLS once the subtitle is turned off', async () => {
      const h = await deliveryHarness(EngineKind.IOS);
      answerLikeServer(h);
      h.component.subs.availableSubtitles.set([text()]);
      await h.component.subs.selectSubtitle(h.component.subs.availableSubtitles()[0]);

      await h.component.subs.selectSubtitle(null);
      await h.component.reloadStream();

      expect(negotiations(h).at(-1)![1].needsHlsSubtitles).toBeUndefined();
    });

    it.each([
      ['an engine that sideloads', EngineKind.WEB, true],
      ['a server that does not know the field', EngineKind.IOS, false],
    ])('keeps DirectPlay for %s', async (_why, kind, serverFeature) => {
      const h = await deliveryHarness(kind, { serverFeature });
      h.component.subs.availableSubtitles.set([text()]);

      await h.component.subs.selectSubtitle(h.component.subs.availableSubtitles()[0]);

      expect(negotiations(h)).toHaveLength(0);
      expect(h.engine.addTextTrack).toHaveBeenCalled();
    });

    it('does not leave a bitmap pick the engine renders itself', async () => {
      const h = await deliveryHarness(EngineKind.IOS);
      h.component.subs.availableSubtitles.set([pgs('emb-9')]);

      await h.component.subs.selectSubtitle(h.component.subs.availableSubtitles()[0]);

      expect(negotiations(h).at(-1)![1].needsHlsSubtitles).toBeUndefined();
    });

    describe('before the first negotiation', () => {
      const withAutoPick = (h: Harness, pick: unknown, list: unknown[] = [text(), pgs('emb-9')]) => {
        const tracks = TestBed.inject(TrackManagerService) as any;
        tracks.loadSubtitles = vi.fn(async () => list);
        tracks.autoSelectSubtitle = vi.fn(async (_s: unknown, _a: unknown, _i: unknown, _f: unknown, onSelect: (s: unknown) => Promise<unknown>) => {
          await onSelect(pick);
        });
        return tracks;
      };

      it('asks for HLS when the automatic selection will pick a text subtitle', async () => {
        const h = await deliveryHarness(EngineKind.IOS);
        const tracks = withAutoPick(h, text());

        await h.component.planSubtitleDelivery();
        await h.component.negotiatePlayback();

        expect(negotiations(h)[0][1]).toMatchObject({ needsHlsSubtitles: true });
        // The selection rules are the track manager's own, fed the audio that will play.
        expect(tracks.autoSelectSubtitle).toHaveBeenCalledTimes(1);
      });

      it.each([
        ['picks nothing', null, EngineKind.IOS],
        ['picks a bitmap subtitle', pgs('emb-9'), EngineKind.IOS],
        ['picks text on an engine that sideloads', text(), EngineKind.WEB],
      ])('does not when the selection %s', async (_why, pick, kind) => {
        const h = await deliveryHarness(kind);
        withAutoPick(h, pick);

        await h.component.planSubtitleDelivery();
        await h.component.negotiatePlayback();

        expect(negotiations(h)[0][1].needsHlsSubtitles).toBeUndefined();
      });

      it('fetches the list on any engine: a burned-in pick belongs in the first negotiation', async () => {
        const h = await deliveryHarness(EngineKind.WEB);
        const tracks = withAutoPick(h, text());

        await h.component.planSubtitleDelivery();

        expect(tracks.loadSubtitles).toHaveBeenCalledTimes(1);
      });

      it('negotiates an automatic styled pick burned in, then neither the pick nor a reload renegotiates it', async () => {
        const h = await deliveryHarness(EngineKind.WEB);
        answerLikeServer(h);
        const styled = dbSub('ext-9', 'en', { styled: true });
        withAutoPick(h, styled, [styled]);

        await h.component.planSubtitleDelivery();
        await h.component.negotiatePlayback();
        expect(negotiations(h)[0][2]).toBe(9);
        expect(h.component.subs.needsHlsSubtitles).toBe(false);

        h.component.subs.availableSubtitles.set([styled]);
        await h.component.subs.applySubtitle(styled);
        expect(negotiations(h)).toHaveLength(1);
        expect(h.engine.addTextTrack).not.toHaveBeenCalled();

        await h.component.reloadStream();
        expect(negotiations(h).map((c) => c[2])).toEqual([9, 9]);
        expect(h.component.subs.activeBurnInId).toBe(9);
        expect(h.component.subs.activeSubtitleId()).toBe('ext-9');
      });

      it('does not plan a burn-in from the previous item\'s mode: an embedded bitmap is judged as DirectPlay', async () => {
        const h = await deliveryHarness(EngineKind.ANDROID);
        h.state.playbackMode.set('transcode');
        withAutoPick(h, pgs('emb-9'));

        await h.component.planSubtitleDelivery();
        await h.component.negotiatePlayback();

        expect(negotiations(h)[0][2]).toBeUndefined();
        expect(h.component.subs.activeBurnInId).toBeNull();
      });

      it('applies the planned pick after load instead of deciding again', async () => {
        const h = await deliveryHarness(EngineKind.WEB);
        answerLikeServer(h);
        const styled = dbSub('ext-9', 'en', { styled: true });
        const tracks = withAutoPick(h, styled, [styled]);
        await h.component.planSubtitleDelivery();
        await h.component.negotiatePlayback();
        h.component.subs.availableSubtitles.set([styled]);
        tracks.autoSelectSubtitle.mockClear();

        await h.component.autoSelectSubtitle();

        expect(tracks.autoSelectSubtitle).not.toHaveBeenCalled();
        expect(h.component.subs.activeSubtitleId()).toBe('ext-9');
        expect(negotiations(h)).toHaveLength(1);
      });

      it('leaves an automatic styled pick as text on an engine that draws it', async () => {
        const h = await deliveryHarness(EngineKind.DESKTOP);
        withAutoPick(h, dbSub('ext-9', 'en', { styled: true }));

        await h.component.planSubtitleDelivery();
        await h.component.negotiatePlayback();

        expect(negotiations(h)[0][2]).toBeUndefined();
      });

      it('applies to the next episode\'s first negotiation too', async () => {
        const h = await deliveryHarness(EngineKind.IOS);
        h.component.setItem({ media: TWO_EPISODES });
        withAutoPick(h, text());

        await h.component.reloadForEpisode(EP2_FILE_ID, MEDIA_ID, undefined);

        expect(negotiations(h)[0][1]).toMatchObject({ needsHlsSubtitles: true });
      });
    });
  });
});

describe('PlayerComponent launch picks', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  it('opens on the audio picked before play, ahead of the automatic rules', async () => {
    const h = await audioHarness();
    h.component.launchTracks = { fileId: MAIN_FILE_ID, audioStreamIndex: 1 };

    h.component.resolveAudioTarget();

    expect(h.component.activeAudioStreamIndex).toBe(1);
  });

  it('ignores a pick made on another file or outside the file\'s tracks', async () => {
    const h = await audioHarness();

    h.component.launchTracks = { fileId: TRAILER_FILE_ID, audioStreamIndex: 1 };
    h.component.resolveAudioTarget();
    expect(h.component.activeAudioStreamIndex).toBe(0);

    h.component.launchTracks = { fileId: MAIN_FILE_ID, audioStreamIndex: 7 };
    h.component.resolveAudioTarget();
    expect(h.component.activeAudioStreamIndex).toBe(0);
  });

  it('hands the picked subtitle to the first selection only', async () => {
    const h = await createHarness();
    const tracks = TestBed.inject(TrackManagerService) as any;
    h.component.launchTracks = { fileId: MAIN_FILE_ID, subtitleId: null };

    await h.component.autoSelectSubtitle();
    await h.component.autoSelectSubtitle();

    expect(tracks.autoSelectSubtitle.mock.calls.map((c: unknown[]) => c[7])).toEqual([null, undefined]);
  });

  it('adopts a handed-over pick against the item\'s own list, not the menu the receiver emptied', async () => {
    const h = await createHarness();
    (TestBed.inject(BrowserDeviceProfileService) as any).engineTraits = () => ENGINE_TRAITS[EngineKind.WEB];
    (TestBed.inject(TrackManagerService) as any).loadSubtitles = vi.fn(async () => [
      subOption('ext-9', 'en', { subtitleDbId: 9, styled: true }),
    ]);
    h.component.subs.availableSubtitles.set([]);

    await h.component.adoptTracks({ fileId: MAIN_FILE_ID, subtitleId: 'ext-9' });

    expect(h.component.subs.activeSubtitleId()).toBe('ext-9');
    expect(h.component.subs.activeBurnInId).toBe(9);
  });

  it('plans the HLS subtitle delivery for the picked subtitle', async () => {
    const h = await createHarness();
    (TestBed.inject(BrowserDeviceProfileService) as any).engineTraits = () => ENGINE_TRAITS[EngineKind.IOS];
    const tracks = TestBed.inject(TrackManagerService) as any;
    h.component.launchTracks = { fileId: MAIN_FILE_ID, subtitleId: 'ext-3' };

    await h.component.planSubtitleDelivery();

    expect(tracks.autoSelectSubtitle.mock.calls[0][7]).toBe('ext-3');
  });
});

describe('PlayerComponent offline subtitle order', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  async function offlineHarness(trackKeys: (string | undefined)[], extra: Record<string, unknown> = {}) {
    const h = await createHarness();
    const subtitles = trackKeys.map((trackKey, i) => ({
      key: `sub-${i}`, language: 'en', label: `s${i}`, forced: false, trackKey, ...extra,
    }));
    (TestBed.inject(DownloadCacheService) as any).load = () => [
      { mediaFileId: MAIN_FILE_ID, status: 'ready', offlineSubtitles: subtitles },
    ];
    (TestBed.inject(DownloadManagerService) as any).playerFileUrl = async (key: string) => `file://${key}`;
    return h;
  }

  const local = (h: any) => {
    const [task] = (TestBed.inject(DownloadCacheService) as any).load();
    return localSource({ url: 'file' }, task, () => h.component.offlineSubtitleOptions(task));
  };

  it('lists the sidecars embedded-first by stream index, then externals by DB id', async () => {
    const h = await offlineHarness(['ext-9', 'emb-4', 'ext-2']);

    const urls = (await local(h).sidecars()).map((s: { url: string }) => s.url);

    expect(urls).toEqual(['file://sub-1', 'file://sub-2', 'file://sub-0']);
  });

  it('ranks same-language downloads like the manifest, so the Nth pick is the Nth rendition', async () => {
    const h = await offlineHarness(['ext-9', 'emb-4']);
    h.component.subs.availableSubtitles.set(await local(h).subtitles());
    const [first, second] = h.component.subs.availableSubtitles();

    expect([first.id, second.id]).toEqual(['offline-sub-1', 'offline-sub-0']);
    expect(h.component.subs.subtitleOrdinal(first)).toBe(0);
    expect(h.component.subs.subtitleOrdinal(second)).toBe(1);
  });

  it('labels downloads on two lines like the online menu, the flags on the subline', async () => {
    const h = await offlineHarness(['emb-3'], { forced: true, hearingImpaired: false, codec: 'subrip' });
    h.component.subs.availableSubtitles.set(await local(h).subtitles());
    const [sub] = h.component.subs.availableSubtitles();

    expect([sub.menuHead, sub.menuSub]).toEqual(['en', 'forced']);
  });

  it('shows the stored one-line label for a download saved before its descriptors', async () => {
    const h = await offlineHarness(['emb-3']);
    h.component.subs.availableSubtitles.set(await local(h).subtitles());
    const [sub] = h.component.subs.availableSubtitles();

    expect([sub.menuHead, sub.menuSub]).toEqual(['s0', '']);
  });

  it('offers a downloaded bitmap track as a file the engine loads, and no resync offline', async () => {
    const h = await offlineHarness(['emb-4', 'ext-2'], { codec: 'hdmv_pgs_subtitle' });
    h.component.source = local(h);
    h.component.subs.availableSubtitles.set(await local(h).subtitles());
    const subs = h.component.subs.availableSubtitles();

    expect(subs.map((s: any) => [s.url, s.isImage, s.imageFile])).toEqual([
      ['file://sub-0', true, true],
      ['file://sub-1', true, true],
    ]);
    expect(h.component.subs.canSync()).toBe(false);
  });

  it('keeps the stored order for a download saved before the source was recorded', async () => {
    const h = await offlineHarness([undefined, undefined]);

    const urls = (await local(h).sidecars()).map((s: { url: string }) => s.url);

    expect(urls).toEqual(['file://sub-0', 'file://sub-1']);
  });
});

describe('PlayerComponent negotiation entry points', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  it('negotiates a pre-roll item through the shared path, without the main file\'s picks', async () => {
    const h = await createHarness({ preRoll: [{ mediaFileId: TRAILER_FILE_ID }] });
    h.component.subs.activeBurnInId = 7;
    h.component.activeAudioStreamIndex = 2;
    h.component.subs.needsHlsSubtitles = true;
    const negotiate = vi.spyOn(h.component, 'negotiatePlayback');

    await startPreRoll(h, undefined);

    expect(negotiate).toHaveBeenCalledWith(undefined, { fileId: TRAILER_FILE_ID }, { skipErrorToast: true, timeoutMs: 30_000 });
    const call = h.streamingApi.getPlaybackInfo.mock.calls[0] as unknown[];
    expect(call[0]).toBe(TRAILER_FILE_ID);
    expect(call[1]).toEqual(DEVICE_PROFILE);
    expect([call[2], call[3]]).toEqual([undefined, undefined]);
  });

  it('hands the local rung to the cast without a playback-info of its own', async () => {
    const h = await createHarness();
    h.component.activeQualityId.set('720p');
    h.streamingApi.getPlaybackInfo.mockClear();

    expect(h.component.castStart()).toMatchObject({ activeQualityId: '720p' });
    expect(h.streamingApi.getPlaybackInfo).not.toHaveBeenCalled();
  });
});

describe('PlayerComponent stall counting', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  async function stalling() {
    const h = await createHarness();
    const c = h.component as any;
    return { c, spy: vi.spyOn(c.qoe, 'setStalled') };
  }

  it('counts buffering that nothing explains', async () => {
    const { c, spy } = await stalling();
    c.trackStall(true);
    expect(spy).toHaveBeenLastCalledWith(true, expect.objectContaining({ ignored: false }));
  });

  it('does not count buffering behind a fatal error', async () => {
    const { c, spy } = await stalling();
    c.state.failWith(new Error('boom'));
    c.trackStall(true);
    expect(spy).toHaveBeenLastCalledWith(false, expect.anything());
  });

  it('ignores buffering inside the grace window a finished reload leaves', async () => {
    const { c, spy } = await stalling();
    c.qoeGraceUntil = Date.now() + 3_000;
    c.trackStall(true);
    expect(spy).toHaveBeenLastCalledWith(true, expect.objectContaining({ ignored: true }));
  });

  it('reports an unknown buffer when the engine only echoes the playhead', async () => {
    const { c, spy } = await stalling();
    c.engine.bufferAheadS = null;
    c.trackStall(true);
    expect(spy).toHaveBeenLastCalledWith(true, expect.objectContaining({ bufferAheadS: null }));
  });

  it('flags a frozen playhead without any buffering event', async () => {
    const h = await createHarness();
    const c = h.component as any;
    h.state.loading.set(false);
    h.state.paused.set(false);
    h.state.videoStarted.set(true);
    h.engine.currentTime = 191;
    h.engine.duration = 3600;
    const spy = vi.spyOn(Date, 'now');
    spy.mockReturnValue(10_000);
    c.watchPlayhead();
    spy.mockReturnValue(10_500);
    c.watchPlayhead();
    expect(c.frozenSince()).toBe(0);
    spy.mockReturnValue(11_000);
    c.watchPlayhead();
    expect(c.frozenSince()).toBe(10_000);
    h.engine.currentTime = 191.5;
    spy.mockReturnValue(11_250);
    c.watchPlayhead();
    expect(c.frozenSince()).toBe(0);
    spy.mockRestore();
  });

  it('judges the ignore windows at the backdated start', async () => {
    const { c, spy } = await stalling();
    const now = Date.now();
    c.lastSeekAt = now - 3_000;
    c.trackStall(true, now - 2_500);
    expect(spy).toHaveBeenLastCalledWith(true, expect.objectContaining({ ignored: true }));
    c.lastSeekAt = now - 10_000;
    c.trackStall(true, now - 2_500);
    expect(spy).toHaveBeenLastCalledWith(true, expect.objectContaining({ ignored: false }));
  });

  it('keeps one episode when the engine ends a short buffering but the playhead stays frozen', async () => {
    const spy = vi.spyOn(Date, 'now').mockReturnValue(100_000);
    const h = await createHarness();
    const c = h.component as any;
    h.state.loading.set(false);
    h.state.paused.set(false);
    h.state.videoStarted.set(true);
    h.engine.currentTime = 191;
    h.engine.duration = 3600;
    spy.mockReturnValue(101_000);
    c.watchPlayhead();
    h.state.buffering.set(true);
    c.syncStall();
    spy.mockReturnValue(101_300);
    h.state.buffering.set(false);
    c.syncStall();
    expect(c.frozenSince()).toBe(101_000);
    for (let t = 101_500; t <= 106_000; t += 250) {
      spy.mockReturnValue(t);
      c.watchPlayhead();
    }
    expect(c.frozenSince()).toBe(101_000);
    h.engine.currentTime = 192;
    spy.mockReturnValue(106_250);
    c.watchPlayhead();
    c.syncStall();
    expect(c.frozenSince()).toBe(0);
    expect(c.qoe.stalls.count).toBe(1);
    expect(c.qoe.stalls.totalMs).toBe(5_250);
    spy.mockRestore();
  });

  it('does not carry buffering over into a stall before the first frame', async () => {
    const spy = vi.spyOn(Date, 'now').mockReturnValue(100_000);
    const h = await createHarness();
    const c = h.component as any;
    h.state.loading.set(false);
    h.state.paused.set(false);
    h.state.videoStarted.set(false);
    h.engine.currentTime = 0;
    h.state.buffering.set(true);
    c.syncStall();
    spy.mockReturnValue(103_000);
    h.state.buffering.set(false);
    c.syncStall();
    expect(c.frozenSince()).toBe(0);
    expect(c.qoe.stalls.count).toBe(0);
    spy.mockRestore();
  });

  it('does not flag a native engine whose position refreshes once a second', async () => {
    const h = await createHarness();
    const c = h.component as any;
    h.state.loading.set(false);
    h.state.paused.set(false);
    h.state.videoStarted.set(true);
    h.engine.currentTime = 191;
    h.engine.duration = 3600;
    (h.engine as any).positionUpdateMs = 1_000;
    const spy = vi.spyOn(Date, 'now');
    for (const t of [10_000, 10_250, 10_500, 10_750, 11_000, 11_250, 11_500, 11_750, 12_000]) {
      spy.mockReturnValue(t);
      c.watchPlayhead();
    }
    expect(c.frozenSince()).toBe(0);
    spy.mockRestore();
  });

  it('counts a freeze once when the recovery it triggers follows it', async () => {
    const spy = vi.spyOn(Date, 'now').mockReturnValue(100_000);
    const h = await createHarness();
    const c = h.component as any;
    c.setItem({ fileId: 1 });
    await seed(c, { sessionId: 's1' });
    c.qoe.current('s1');
    const record = vi.spyOn(c.qoe.reporter, 'record').mockImplementation(() => {});
    h.state.loading.set(false);
    c.trackStall(true, 100_000);
    spy.mockReturnValue(117_000);
    vi.spyOn(c, 'refreshSidAndReload').mockImplementation(async (op: any) => {
      spy.mockReturnValue(119_000);
      await op.negotiate(() => Promise.resolve({ sessionId: 's2' }), { replace: false });
      return true;
    });
    await c.recovery.recoverFromLostSession('stall', 100_000);
    spy.mockReturnValue(120_000);
    expect(c.qoe.stalls.totalMs).toBe(2_000);
    const stalls = record.mock.calls.filter((a) => (a[1] as { type: string }).type === 'stall');
    expect(stalls.map((a) => [a[0], (a[1] as { durationMs: number }).durationMs])).toEqual([['s1', 17_000]]);
    spy.mockRestore();
  });

  it('stamps the seek grace from the video seeking event', async () => {
    const h = await createHarness();
    const c = h.component as any;
    c.lastSeekAt = 0;
    c.onSeeking();
    expect(c.lastSeekAt).toBeGreaterThan(0);
  });

  it('leaves the engine position unread while the playhead is not watched', async () => {
    const h = await createHarness();
    const c = h.component as any;
    h.state.paused.set(true);
    const read = vi.fn(() => 5);
    Object.defineProperty(h.engine, 'currentTime', { get: read, configurable: true });
    c.watchPlayhead();
    expect(read).not.toHaveBeenCalled();
  });

  it('does not flag a paused playhead', async () => {
    const h = await createHarness();
    const c = h.component as any;
    h.state.loading.set(false);
    h.state.paused.set(true);
    h.state.videoStarted.set(true);
    for (let t = 1000; t <= 5000; t += 1000) {
      vi.spyOn(Date, 'now').mockReturnValue(t);
      c.watchPlayhead();
    }
    expect(c.frozenSince()).toBe(0);
    vi.restoreAllMocks();
  });

  it('awaitSeekUnlock: holds the bar until the engine lands, wherever it lands, or the cap', async () => {
    const h = await createHarness();
    const c = h.component as any;
    let land!: () => void;
    (h.engine as any).seek = vi.fn(() => new Promise<void>((r) => (land = r)));
    Object.assign(h.engine, { currentTime: 106 });
    h.state.seekLocked.set(true);
    const landing = c.awaitSeekUnlock(100);
    await flush();
    expect(h.state.seekLocked()).toBe(true);
    land();
    await landing;
    expect(h.state.seekLocked()).toBe(false);

    vi.useFakeTimers();
    h.state.seekLocked.set(true);
    const lost = c.awaitSeekUnlock(100);
    await vi.advanceTimersByTimeAsync(30_000);
    await lost;
    vi.useRealTimers();
    expect(h.state.seekLocked()).toBe(false);
  });

  it('awaitSeekUnlock: a seek that lands while the engine buffers keeps the speed', async () => {
    const h = await createHarness();
    const c = h.component as any;
    c.playbackRate.set(1.5);
    Object.assign(h.engine, { seek: vi.fn(async () => {}), playbackRate: 0 });
    await c.awaitSeekUnlock(100);
    expect([c.playbackRate(), (h.engine as any).playbackRate]).toEqual([1.5, 0]);
  });

  it('awaitSeekUnlock: a rejected seek releases the seekbar lock', async () => {
    const h = await createHarness();
    h.state.seekLocked.set(true);
    (h.engine as any).seek = vi.fn().mockRejectedValue(new Error('seek timeout'));
    await (h.component as any).awaitSeekUnlock(100);
    expect(h.state.seekLocked()).toBe(false);
  });

  it('TV hide banks the position and pauses; show does nothing', async () => {
    const h = await createHarness();
    const c = h.component as any;
    const save = vi.spyOn(c, 'savePosition').mockResolvedValue(undefined);
    const vis = vi.spyOn(document, 'visibilityState', 'get');
    vis.mockReturnValue('hidden');
    c.onTvVisibility();
    expect(save).toHaveBeenCalledWith(true);
    expect(h.engine.pause).toHaveBeenCalled();
    vis.mockReturnValue('visible');
    save.mockClear();
    c.onTvVisibility();
    expect(save).not.toHaveBeenCalled();
    vis.mockRestore();
  });

  it('destroy stops the server session only after the engine has torn down', async () => {
    const h = await createHarness();
    const c = h.component as any;
    c.session.isLocal = () => true;
    await seed(c, buildPi(MAIN_FILE_ID, { playMethod: 'Transcode' }));
    const fetchSpy = vi.spyOn(globalThis, 'fetch').mockResolvedValue(new Response());
    let finish!: () => void;
    h.engine.destroy.mockImplementation(() => new Promise<void>((r) => (finish = r)));
    c.ngOnDestroy();
    expect(fetchSpy.mock.calls.some(([u]) => u === 'stop://x')).toBe(false);
    finish();
    await flush();
    expect(fetchSpy.mock.calls.some(([u]) => u === 'stop://x')).toBe(true);
  });

  it('unload banks the playhead with a keepalive PUT that carries no sid', async () => {
    const h = await createHarness();
    const c = h.component as any;
    h.engine.currentTime = 123;
    const fetchSpy = vi.spyOn(globalThis, 'fetch').mockResolvedValue(new Response());
    c.onBeforeUnload();
    const put = fetchSpy.mock.calls.find(([u]) => String(u).startsWith('pos://'))!;
    expect(put[1]!.method).toBe('PUT');
    const body = JSON.parse(put[1]!.body as string);
    expect(body.positionSeconds).toBe(123);
    expect(body.sessionId).toBeUndefined();
    fetchSpy.mockRestore();
  });
});

describe('PlayerComponent: passthrough and .edl mute ranges', () => {
  afterEach(() => TestBed.resetTestingModule());

  const negotiate = async (edl: unknown[] | 'reject', offers = true) => {
    const h = await createHarness();
    const profiles = TestBed.inject(BrowserDeviceProfileService) as any;
    profiles.offersPassthrough = () => offers;
    profiles.getProfile = vi.fn(() => DEVICE_PROFILE);
    if (edl === 'reject') h.streamingApi.getEdl.mockRejectedValue(new Error('offline'));
    else h.streamingApi.getEdl.mockResolvedValue(edl);
    await (h.component as any).negotiatePlayback();
    return { h, profiles };
  };
  const last = (p: any) => p.getProfile.mock.calls.map((c: unknown[]) => c[0]).filter(Boolean).at(-1);

  it('keeps passthrough when the file has no mute range', async () => {
    const { profiles } = await negotiate([{ start: 1, end: 2, action: 'cut' }]);
    expect(last(profiles)).toEqual({ passthrough: true });
  });

  it('drops passthrough when the file has a mute range', async () => {
    const { profiles } = await negotiate([{ start: 1, end: 2, action: 'mute' }]);
    expect(last(profiles)).toEqual({ passthrough: false });
  });

  it('drops it when the .edl cannot be read', async () => {
    const { profiles } = await negotiate('reject');
    expect(last(profiles)).toEqual({ passthrough: false });
  });

  it('never fetches the .edl where passthrough is not offered', async () => {
    const { h, profiles } = await negotiate([{ start: 1, end: 2, action: 'mute' }], false);
    expect(h.streamingApi.getEdl).not.toHaveBeenCalled();
    expect(last(profiles)).toEqual({ passthrough: true });
  });
});

describe('PlayerComponent review fixes', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  it('parks a reload picked while the launch loads and replays it once the launch ends', async () => {
    const h = await createHarness();
    let endLaunch!: () => void;
    h.component.launch = () => new Promise<boolean>((r) => (endLaunch = () => r(true)));

    const starting = h.component.startLocal(undefined, 'launch');
    const picked = h.component.reloadStream(undefined, { reason: 'quality' });
    await flush();
    expect(h.streamingApi.getPlaybackInfo).not.toHaveBeenCalled();

    endLaunch();
    await starting;

    expect(await picked).toBe('done');
    expect(h.streamingApi.getPlaybackInfo).toHaveBeenCalledTimes(1);
    expect(h.engine.loadCalls).toHaveLength(1);
  });

  it('writes no position while an episode switch holds the old stream under the new ids', async () => {
    const h = await createHarness();
    h.engine.currentTime = 95;
    void h.component.loader.run('switch', () => new Promise<void>(() => {}));

    await h.component.savePosition(true);

    expect(h.streamingApi.updatePlaybackState).not.toHaveBeenCalled();
    h.component.loader.abort();
  });

  it.each(['onBack', 'ngOnDestroy'])('saves nothing under the new ids when %s leaves during a switch', async (leave) => {
    const h = await createHarness();
    h.engine.currentTime = 95;
    void h.component.loader.run('switch', () => new Promise<void>(() => {}));
    h.heartbeat.lastSaveAt = 0;

    h.component[leave]();
    await flush();

    expect(h.streamingApi.updatePlaybackState).not.toHaveBeenCalled();
  });

  it('hands off where the new item starts, not the old clock, while a switch runs', async () => {
    const h = await createHarness();
    h.engine.currentTime = 95;
    void h.component.loader.run('switch', () => new Promise<void>(() => {}));
    h.component.pendingStartTime = 40;

    expect(h.component.snapshot().position).toBe(40);
    h.component.loader.abort();
  });

  it('reloads where playback failed, though the failure emptied the engine', async () => {
    const h = await createHarness();
    h.engine.currentTime = 95;
    h.engine.unload.mockImplementation(async () => {
      h.engine.currentTime = 0;
    });
    h.component.recovery.fail();
    await flush();
    expect(h.state.error()).toBeTruthy();
    vi.mocked(h.engine.load).mockClear();

    await h.component.reloadStream(undefined, { reason: 'quality' });

    expect(vi.mocked(h.engine.load).mock.calls[0][1]).toBe(95);
  });

  it('hands off the old item at its own position while its native stream unloads', async () => {
    const h = await createHarness();
    h.component.isNativeEngine.set(true);
    h.engine.currentTime = 95;
    h.engine.unload.mockImplementation(() => {
      h.engine.currentTime = 0;
      return new Promise<void>(() => {});
    });
    void h.component.reloadForEpisode(2, MEDIA_ID, undefined);
    await vi.waitFor(() => expect(h.engine.unload).toHaveBeenCalled());

    const { item, position } = h.component.snapshot();
    expect([item.fileId, position]).toEqual([MAIN_FILE_ID, 95]);
    h.component.loader.abort();
  });

  it('keeps the episode ids unsaved until the new stream is loaded', async () => {
    const h = await createHarness();
    h.engine.currentTime = 95;
    h.engine.load = vi.fn(async () => {
      await h.component.savePosition(true);
    });

    await h.component.reloadForEpisode(2, MEDIA_ID, undefined);

    // Only the outgoing item's bank-before-switch save went out.
    const saves = h.streamingApi.updatePlaybackState.mock.calls as unknown as [number, { mediaFileId: number; positionSeconds: number }][];
    expect(saves).toHaveLength(1);
    expect(saves[0][1]).toMatchObject({ mediaFileId: MAIN_FILE_ID, positionSeconds: 95 });
    expect(h.component.loader.busy()).toBe(false);
  });

  it('a reload outdated by the player leaving never loads the engine and stops the session it opened', async () => {
    const h = await createHarness();
    let answer!: (pi: PlaybackInfoResponse) => void;
    h.streamingApi.getPlaybackInfo.mockReturnValueOnce(new Promise((r) => (answer = r)));

    const reloading = refresh(h.component, 30, { preservePause: false, unmute: false });
    await flush();
    h.component.loader.abort();
    answer(buildPi(MAIN_FILE_ID, { sessionId: 'late' }));
    await reloading;

    expect(h.engine.load).not.toHaveBeenCalled();
    expect(h.streamingApi.stopSession).toHaveBeenCalledWith('late', expect.anything());
  });

  it('reloads with the same anchor it negotiated, 0 included', async () => {
    const h = await createHarness();

    await refresh(h.component, 0, { preservePause: false, unmute: false });

    expect((h.streamingApi.getPlaybackInfo.mock.calls.at(-1) as unknown[])[5]).toBe(0);
    expect(h.engine.loadCalls.at(-1)!.startTime).toBeUndefined();
  });

  it('loads the media aside to build the series queue', async () => {
    const h = await createHarness();
    h.component.queueCtl.itemStarted = vi.fn();

    h.component.loadMediaAside();
    await vi.waitFor(() => expect(h.component.queueCtl.itemStarted).toHaveBeenCalled());

    expect(h.component.media).toBe(MOVIE);
  });

  it('follows the item the output switches to', async () => {
    const h = await createHarness();
    h.component.queueCtl.itemStarted = vi.fn();

    await h.component.adoptOutputItem({ fileId: 2, mediaId: MEDIA_ID, episodeId: 5 });

    expect(h.component.mediaFileId).toBe(2);
    expect((h.component as any).episodeId).toBe(5);
    expect(h.component.itemAdopted).toBe(true);
    expect(h.router.navigate).toHaveBeenCalledWith(['/watch', 2], {
      queryParams: expect.objectContaining({ mediaId: MEDIA_ID, episodeId: 5 }),
      replaceUrl: true,
    });
  });

  it('leaves the local seek lock alone while dragging over another output', async () => {
    const h = await createHarness();
    h.component.session.isLocal = () => false;
    h.component.onSeekDragChange(true);
    expect(h.state.seekLocked()).toBe(false);
  });

  it('keyboard seeks read the output while casting, not the unloaded engine', async () => {
    const h = await createHarness();
    h.component.elsewhere = () => ({ paused: () => false, position: () => 600 });

    expect(h.component.keyboard.host.playhead()).toEqual({ paused: false, currentTime: 600 });
  });
});

describe('PlayerComponent next item warm-up', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('reads the next item media once the credits start', async () => {
    const h = await createHarness();
    const getOne = TestBed.inject(MediaService).getOne as ReturnType<typeof vi.fn>;
    h.component.queueCtl.upNext = () => ({ mediaId: 42, title: 'next' });
    h.state.duration.set(100);
    h.component.outroMarker.set({ startSeconds: 80, endSeconds: 100 });
    h.state.currentTime.set(50);
    h.component.warmNext();
    expect(getOne).not.toHaveBeenCalledWith(42, { silent: true });

    h.state.currentTime.set(81);
    h.component.warmNext();
    expect(getOne).toHaveBeenCalledWith(42, { silent: true });
  });
});

describe('PlayerComponent: leaving during the launch', () => {
  afterEach(() => TestBed.resetTestingModule());

  /** playback-info answers when the test says so, with a fresh session id per answer. */
  async function slowLaunch() {
    const h = await createHarness();
    const answers: ((pi: PlaybackInfoResponse) => void)[] = [];
    h.streamingApi.getPlaybackInfo.mockImplementation(
      () => new Promise<PlaybackInfoResponse>((resolve) => answers.push(resolve)),
    );
    const surfaces: { resolve: () => void; engine: ReturnType<typeof fakeEngine> }[] = [];
    h.component.engine = null;
    h.component.videoEl = () => ({ nativeElement: document.createElement('video') });
    h.component.surfaceFactory = () => {
      const engine = fakeEngine();
      let resolve!: () => void;
      const created = new Promise<{ engine: unknown }>((r) => (resolve = () => r({ engine })));
      surfaces.push({ resolve, engine });
      return created;
    };
    (TestBed.inject(ActivatedRoute).snapshot.queryParams as any) = { mediaId: String(MEDIA_ID) };
    const launching = h.component.ngAfterViewInit();
    return { h, answers, surfaces, launching, answer: (sid: string) => answers[0](buildPi(MAIN_FILE_ID, { sessionId: sid })) };
  }

  async function timedOutLaunch(timeouts: number, playMethod: 'DirectStream' | 'DirectPlay') {
    const launch = await slowLaunch();
    const setUp = vi.spyOn(launch.h.component, 'completePostLoadSetup').mockResolvedValue(undefined);
    await flush();
    launch.answers[0](buildPi(MAIN_FILE_ID, { sessionId: 'sid-1', playMethod }));
    await flush();
    const { engine } = launch.surfaces[0];
    Object.assign(engine, { setMuteRanges: vi.fn() });
    for (let i = 0; i < timeouts; i++) engine.load.mockRejectedValueOnce(new LoadTimeoutError('test'));
    launch.surfaces[0].resolve();
    await launch.launching;
    await flush();
    return { ...launch, setUp, engine };
  }

  it('a load timeout on the last step goes to the recovery, and the setup survives a second one', async () => {
    const { h, answers, setUp, engine } = await timedOutLaunch(2, 'DirectStream');
    answers[1](buildPi(MAIN_FILE_ID, { sessionId: 'sid-2', playMethod: 'DirectStream' }));
    // The backoff before the second attempt.
    await vi.waitFor(() => expect(answers).toHaveLength(3), { timeout: 4_000 });
    expect(setUp).not.toHaveBeenCalled();
    answers[2](buildPi(MAIN_FILE_ID, { sessionId: 'sid-3', playMethod: 'DirectStream' }));
    await flush();

    expect(engine.load).toHaveBeenCalledTimes(3);
    expect(h.state.error()).toBeNull();
    expect(setUp).toHaveBeenCalledTimes(1);
    h.component.ngOnDestroy();
  });

  it('a direct-play load timeout steps down to a remux', async () => {
    const { h, answers } = await timedOutLaunch(1, 'DirectPlay');
    await vi.waitFor(() => expect(answers.length).toBeGreaterThan(1));
    expect(h.component.copyFallback.shouldForceRemux(MAIN_FILE_ID)).toBe(true);
    h.component.ngOnDestroy();
  });

  it('registers the listeners before the first await', async () => {
    const add = vi.spyOn(window, 'addEventListener');
    const { h, launching } = await slowLaunch();
    expect(add.mock.calls.some(([e]) => e === 'app:playerBack')).toBe(true);
    h.component.ngOnDestroy();
    await launching;
    add.mockRestore();
  });

  it('Back during the negotiation deletes the session the late answer opens and creates no engine', async () => {
    const { h, answer, surfaces, launching } = await slowLaunch();
    await flush();
    h.component.onBack();
    h.component.ngOnDestroy();
    answer('late-sid');
    await launching;
    await flush();
    expect(h.streamingApi.stopSession).toHaveBeenCalledWith('late-sid', expect.anything());
    expect(surfaces).toHaveLength(0);
    expect(h.component.engine).toBeNull();
  });

  it('destroys an engine that is created after the view was left', async () => {
    const { h, answer, surfaces, launching } = await slowLaunch();
    await flush();
    answer('sid-1');
    await flush();
    expect(surfaces).toHaveLength(1);
    h.component.ngOnDestroy();
    surfaces[0].resolve();
    await launching;
    await flush();
    expect(surfaces[0].engine.destroy).toHaveBeenCalled();
    expect(h.component.engine).toBeNull();
    expect(surfaces[0].engine.load).not.toHaveBeenCalled();
  });

  it('stops the committed session on destroy when the answer came before it', async () => {
    const { h, answer, launching } = await slowLaunch();
    await flush();
    answer('sid-1');
    await flush();
    const fetchSpy = vi.spyOn(globalThis, 'fetch').mockResolvedValue(new Response());
    h.component.session.isLocal = () => true;
    h.component.ngOnDestroy();
    await launching;
    await flush();
    expect(fetchSpy.mock.calls.some(([u]) => u === 'stop://x')).toBe(true);
    fetchSpy.mockRestore();
  });

  it('bounds the launch negotiation at 30 s', async () => {
    const { h, answer, launching } = await slowLaunch();
    await flush();
    answer('sid-1');
    const opts = (h.streamingApi.getPlaybackInfo.mock.calls[0] as any[])[7];
    expect(opts.timeoutMs).toBe(30_000);
    h.component.ngOnDestroy();
    await launching;
  });
});

describe('PlayerComponent: every load goes through the loader', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  const sidOf = async (h: Harness, n: number) =>
    ((await h.streamingApi.getPlaybackInfo.mock.results[n].value) as PlaybackInfoResponse).sessionId;
  const optsOf = (h: Harness, n: number) => (h.streamingApi.getPlaybackInfo.mock.calls[n] as unknown as any[])[7];
  const loads = (h: Harness, n: number) => vi.waitFor(() => expect(h.engine.load).toHaveBeenCalledTimes(n));

  it('a switch replaces the old file\'s session inside its own playback-info call', async () => {
    const h = await createHarness();

    await h.component.reloadForEpisode(2, MEDIA_ID, undefined);

    expect(optsOf(h, 0)).toMatchObject({ replaces: `sid-${MAIN_FILE_ID}` });
    expect(h.streamingApi.stopSession).not.toHaveBeenCalled();
    expect(h.component.loader.sessionId()).toBe(await sidOf(h, 0));
  });

  it('a quality pick during a recovery reload waits for it: two loads in a row, one session at the end', async () => {
    const h = await createHarness();
    const gate = h.engine.holdLoads();

    const recovering = h.component.recoverStream(10);
    await loads(h, 1);
    const picked = h.component.reloadStream(undefined, { reason: 'quality' });
    await flush();
    expect(h.engine.load).toHaveBeenCalledTimes(1);
    gate.release();
    await recovering;

    expect(await picked).toBe('done');
    expect(h.engine.load).toHaveBeenCalledTimes(2);
    expect(optsOf(h, 1)).toMatchObject({ replaces: await sidOf(h, 0) });
    expect(h.streamingApi.stopSession).not.toHaveBeenCalled();
    expect(h.component.loader.sessionId()).toBe(await sidOf(h, 1));
  });

  it('an item switch during a reload outdates it instead of being refused', async () => {
    const h = await createHarness();
    const gate = h.engine.holdLoads();

    const reloading = h.component.reloadStream(undefined, { reason: 'quality' });
    await loads(h, 1);
    const switching = h.component.reloadForEpisode(2, MEDIA_ID, undefined);
    await loads(h, 2);
    gate.release();

    await switching;
    expect(await reloading).toBe('superseded');
    expect(h.component.mediaFileId).toBe(2);
    expect(h.component.loader.sessionId()).toBe(await sidOf(h, 1));
  });

  it('a Cast started during a reload hands over the live session and the stale reload never plays', async () => {
    const h = await createHarness();
    const gate = h.engine.holdLoads();

    const reloading = h.component.reloadStream(undefined, { reason: 'quality' });
    await loads(h, 1);
    const handoff = await h.component.releaseForHandoff();
    gate.release();

    expect(handoff?.localSessionId).toBe(await sidOf(h, 0));
    expect(h.component.loader.sessionId()).toBeUndefined();
    expect(await reloading).toBe('superseded');
    expect(h.engine.play).not.toHaveBeenCalled();
  });

  it('a step aside during the launch, then a take-back, reopens through startLocal with one engine', async () => {
    const h = await createHarness();
    const second = fakeEngine();
    const made = [h.engine, second];
    h.component.engine = null;
    h.component.createShakaEngine = async () => {
      h.component.engine = made.shift();
    };
    (TestBed.inject(ActivatedRoute).snapshot.queryParams as any) = { mediaId: String(MEDIA_ID) };
    const gate = h.engine.holdLoads();

    const launching = h.component.ngAfterViewInit();
    await loads(h, 1);
    h.component.stepAside();
    await launching;
    expect(h.component.engine).toBeNull();

    await h.component.resumeLocal({ item: { fileId: MAIN_FILE_ID, mediaId: MEDIA_ID }, position: 0, paused: false, tracks: null });
    gate.release();

    expect(h.component.engine).toBe(second);
    expect(second.load).toHaveBeenCalledTimes(1);
    expect(h.engine.destroy).toHaveBeenCalledTimes(1);
    expect(second.destroy).not.toHaveBeenCalled();
  });

  it('a seek made during a reload lands once the load did, and frees the seek bar', async () => {
    const h = await createHarness();
    h.engine.seek = vi.fn(async (t: number) => {
      h.engine.currentTime = t;
    });
    const gate = h.engine.holdLoads();

    const reloading = h.component.reloadStream(undefined, { reason: 'quality' });
    await loads(h, 1);
    h.component.seekInternal(500);
    expect(h.engine.seek).not.toHaveBeenCalled();
    expect(h.state.seekLocked()).toBe(true);
    gate.release();
    await reloading;

    await vi.waitFor(() => expect(h.engine.seek).toHaveBeenCalledWith(500));
    await vi.waitFor(() => expect(h.state.seekLocked()).toBe(false));
  });

  it.each([
    ['a Shaka engine', false],
    ['a native-surface engine', true],
  ])('a quality reload failing before its load hands over to the recovery, not a card (%s)', async (_name, native) => {
    const h = await createHarness();
    h.component.isNativeEngine.set(native);
    const recover = vi.spyOn(h.component.recovery, 'recoverFromLostSession').mockResolvedValue(undefined);
    h.streamingApi.getPlaybackInfo.mockRejectedValueOnce(new Error('boom'));

    expect(await h.component.reloadStream(undefined, { reason: 'quality' })).toBe('failed');

    await vi.waitFor(() => expect(recover).toHaveBeenCalledWith('other'));
    expect(h.state.error()).toBeNull();
  });

  it.each([false, true])('a restart reload pauses the old stream through the engine (native surface: %s)', async (native) => {
    const h = await createHarness();
    h.component.isNativeEngine.set(native);

    await h.component.reloadStream();

    expect(h.engine.pause).toHaveBeenCalled();
    expect(h.engine.unload).not.toHaveBeenCalled();
  });

  it.each([
    [false, 0],
    [true, 1],
  ])('a switch unloads the old stream of a native-surface engine only (native surface: %s)', async (native, unloads) => {
    const h = await createHarness();
    h.component.isNativeEngine.set(native);

    await h.component.reloadForEpisode(2, MEDIA_ID, undefined);

    expect(h.engine.unload).toHaveBeenCalledTimes(unloads);
  });

  it('an engine error right after a reload\'s load, during the subtitle restore, reaches the recovery', async () => {
    const h = await createHarness();
    h.state.loading.set(false);
    h.component.wireErrorRecovery(h.engine);
    h.component.subs.restoreSubtitle = vi.fn(() => new Promise<void>(() => {}));
    const recover = vi.spyOn(h.component.recovery, 'recoverFromLostSession').mockResolvedValue(undefined);

    expect(await h.component.reloadStream()).toBe('done');
    await vi.waitFor(() => expect(h.component.subs.restoreSubtitle).toHaveBeenCalled());
    h.engine.emit('error', { source: 'shaka', code: 1001 });

    expect(recover).toHaveBeenCalledWith('other');
  });

  it('a burn-in the refreshed list requires is carried by the reload itself, not by a second one', async () => {
    const h = await createHarness();
    h.component.subs.availableSubtitles.set([subOption('emb-9', 'en', { subtitleDbId: 9, isImage: true, url: '' })]);
    h.component.subs.activeSubtitleId.set('emb-9');

    expect(await h.component.reloadStream()).toBe('done');

    await vi.waitFor(() => expect(h.component.loader.busy()).toBe(false));
    expect(h.engine.load).toHaveBeenCalledTimes(1);
    expect(h.component.subs.activeBurnInId).toBe(9);
    expect((h.streamingApi.getPlaybackInfo as any).mock.calls[0][2]).toBe(9);
  });
});

describe('PlayerComponent recovery reload', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('resumes where the old stream played on to', async () => {
    const h = await createHarness();
    h.state.bindEngine(h.engine as never);
    h.engine.emit('firstFrame', undefined);
    h.engine.emit('stateChanged', { state: 'playing' });
    h.engine.currentTime = 110;

    await h.component.recoverStream(100);

    expect(h.engine.loadCalls.at(-1)?.startTime).toBe(110);
  });
});

describe('PlayerComponent: a source that names where an item starts', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('starts there when the address says nothing', async () => {
    const h = await createHarness();
    const component = h.component as unknown as { access: PlaybackSource };
    const account = component.access;
    component.access = Object.assign(Object.create(account) as PlaybackSource, {
      startAt: () => 42,
    });
    h.component.createShakaEngine = async () => {
      h.component.engine = h.engine;
    };
    await (h.component.ngAfterViewInit() as unknown as Promise<void>);
    expect(h.engine.loadCalls[0]?.startTime).toBe(42);
  });
});

describe('PlayerComponent launching a download', () => {
  afterEach(() => {
    localStorage.clear();
    TestBed.resetTestingModule();
  });

  /** A downloads-page launch: this device last stopped at `localAt` of 1000 s, the server answers through `answer`. */
  async function launchDownload(localAt: number) {
    const h = await createHarness();
    let answer!: (state: unknown) => void;
    let reject!: (e: unknown) => void;
    h.streamingApi.getPlaybackState.mockReturnValue(
      new Promise((ok, ko) => {
        answer = ok;
        reject = ko;
      }) as never,
    );
    (TestBed.inject(DownloadCacheService) as any).load = () => [{ mediaFileId: MAIN_FILE_ID, status: 'ready' }];
    vi.mocked(TestBed.inject(DownloadManagerService).localSource).mockResolvedValue({ url: 'offline:1' });
    vi.mocked(TestBed.inject(OfflinePlaybackSyncService).resumePositionFor).mockReturnValue({
      mediaId: MEDIA_ID, mediaFileId: MAIN_FILE_ID, positionSeconds: localAt, durationSeconds: 1000, updatedAt: 1_000_000,
    });
    (TestBed.inject(ActivatedRoute).snapshot.queryParams as any) = { mediaId: String(MEDIA_ID), offline: '1' };
    h.component.createShakaEngine = async () => {
      h.component.engine = h.engine;
    };
    const serverAt = (positionSeconds: number, completed = false) =>
      answer({ positionSeconds, durationSeconds: 1000, completed, lastPlayedAt: new Date(2_000_000).toISOString() });
    const launched = h.component.ngAfterViewInit() as Promise<void>;
    return { h, serverAt, refuse: (status: number) => reject(new HttpErrorResponse({ status })), launched };
  }

  it('starts from the position of this device while the server has not answered', async () => {
    const { h, launched } = await launchDownload(120);
    await launched;
    expect(h.engine.loadCalls[0]?.startTime).toBe(120);
  });

  it('moves to a newer server position while no picture is up', async () => {
    const { h, serverAt, launched } = await launchDownload(120);
    await launched;
    serverAt(500);
    await flush();
    expect(h.engine.seek).toHaveBeenCalledWith(500);
  });

  it('leaves the picture where it is once the viewer is watching', async () => {
    const { h, serverAt, launched } = await launchDownload(120);
    await launched;
    h.state.videoStarted.set(true);
    serverAt(500);
    await flush();
    expect(h.engine.seek).not.toHaveBeenCalled();
  });

  it.each([403, 404])('keeps the file playing when the server answers %i', async (status) => {
    const { h, refuse, launched } = await launchDownload(120);
    await launched;
    refuse(status);
    await flush();
    expect(h.state.error()).toBeNull();
    expect(h.engine.loadCalls[0]?.startTime).toBe(120);
  });

  it('restarts a finished title from the beginning', async () => {
    const { h, launched } = await launchDownload(960);
    await launched;
    expect(h.engine.loadCalls[0]?.startTime ?? 0).toBe(0);
  });
});

describe('PlayerComponent: watching while it downloads', () => {
  const PART = 90;
  const FULL = 600;

  async function partial() {
    const h = await createHarness();
    const manager = TestBed.inject(DownloadManagerService);
    const task = {
      mediaFileId: MAIN_FILE_ID,
      status: 'downloading',
      playableUntilS: PART,
      durationS: FULL,
      audioStreams: [{ language: 'en' }, { language: 'fr' }],
    };
    const tasks = signal([task]);
    (manager as any).tasks = tasks;
    (TestBed.inject(DownloadCacheService) as any).load = () => tasks();
    await seed(h.component, buildPi(MAIN_FILE_ID));
    const c = h.component as any;
    const copy = (playableUntilS?: number) =>
      vi.mocked(manager.localSource).mockResolvedValue({ url: 'file://part', playableUntilS });
    copy(PART);
    const downloaded = (playableUntilS: number) => tasks.set([{ ...task, playableUntilS }]);
    const playLocal = (playableUntilS: number | undefined) =>
      (c.source = localSource({ url: 'file://part', playableUntilS }, task as any, async () => []));
    const network = (online: boolean) =>
      (c.network = { isOnline: () => online, away: () => !online });
    return { h, c, copy, playLocal, downloaded, network };
  }

  it('leaves the copy only for a seek past what it holds', async () => {
    const { c, playLocal } = await partial();
    playLocal(PART);
    expect([c.sourceChangesAt(50), c.sourceChangesAt(200)]).toEqual([false, true]);
    playLocal(undefined);
    expect(c.sourceChangesAt(200)).toBe(false);
  });

  it('takes a copy that reaches the end of the media as whole', async () => {
    const { h, c, playLocal } = await partial();
    playLocal(FULL - 2);
    const recover = vi.spyOn(c.recovery, 'recoverFromLostSession').mockResolvedValue(undefined);
    h.state.currentTime.set(FULL - 1);
    c.onStall();
    expect([c.source.playableUntilS, c.sourceChangesAt(FULL - 1)]).toEqual([undefined, false]);
    expect(recover).not.toHaveBeenCalled();
  });

  it('takes an unfinished copy from the stream, never a finished one', async () => {
    const { c, copy } = await partial();
    expect((await c.copyTakingOver(50))?.url).toBe('file://part');
    expect(await c.copyTakingOver(200)).toBeNull();
    copy(undefined);
    expect(await c.copyTakingOver(50)).toBeNull();
  });

  it('reloads a copy only when it has grown since it was taken', async () => {
    const { c, copy, playLocal } = await partial();
    playLocal(PART);
    expect(await c.copyTakingOver(50)).toBeNull();
    copy(300);
    expect((await c.copyTakingOver(88))?.playableUntilS).toBe(300);
    // A finished copy that fails has nothing further to offer: the stream takes over.
    playLocal(undefined);
    expect(await c.copyTakingOver(50)).toBeNull();
  });

  it('stops an offline seek where the download is now, not where the copy was taken', async () => {
    const { h, c, playLocal, downloaded, network } = await partial();
    playLocal(PART);
    downloaded(400);
    network(false);
    h.state.duration.set(FULL);
    const seek = vi.spyOn(c, 'seekInternal').mockImplementation(() => {});
    c.onSeek(300);
    c.onSeek(500);
    expect(seek.mock.calls.map(([t]) => t)).toEqual([300, 394]);
  });

  it('retries a stopped copy once it has grown, without the network', async () => {
    const { h, c, playLocal, downloaded, network } = await partial();
    playLocal(PART);
    network(false);
    h.state.currentTime.set(PART - 1);
    expect(c.recovery.host.isOnline()).toBe(false);
    downloaded(300);
    expect(c.recovery.host.isOnline()).toBe(true);
  });

  it('waits where a copy stops and says the part is missing', async () => {
    const { h, c, playLocal, network } = await partial();
    network(false);
    h.state.setRecovering(true);
    for (const end of [PART, undefined]) {
      playLocal(end);
      expect([c.recovery.host.isNetworkAway(), c.copyStopped(), c.waitingForNetwork()]).toEqual([true, true, true]);
    }
    c.source = c.stream;
    expect(c.copyStopped()).toBe(false);
  });

  it('loads the copy again for a seek made while it is stopped', async () => {
    const { h, c, playLocal, network } = await partial();
    network(false);
    playLocal(PART);
    h.state.setRecovering(true);
    h.state.duration.set(FULL);
    h.state.currentTime.set(PART - 1);
    c.backToDownloaded();
    await flush();
    expect(h.engine.loadCalls.at(-1)).toMatchObject({ url: 'file://part', startTime: PART - 31 });
    expect(h.state.recovering()).toBe(false);
  });

  it('hands a stall at the end of the part to the recovery', async () => {
    const { h, c, playLocal } = await partial();
    playLocal(PART);
    const recover = vi.spyOn(c.recovery, 'recoverFromLostSession').mockResolvedValue(undefined);
    h.state.currentTime.set(40);
    c.onStall();
    expect(recover).not.toHaveBeenCalled();
    h.state.currentTime.set(PART - 1);
    c.onStall();
    expect(recover).toHaveBeenCalledOnce();
  });

  it('takes the end of the media as its end, though the copy was loaded unfinished', async () => {
    const { h, c, playLocal } = await partial();
    playLocal(PART);
    h.state.currentTime.set(FULL - 1);
    expect(c.atCopyEnd()).toBe(false);
    h.state.currentTime.set(FULL - 8); // past the loaded part, short of the media
    expect(c.atCopyEnd()).toBe(true);
  });

  it('keeps the audio and subtitle picks from the stream to the copy', async () => {
    const { h, c } = await partial();
    vi.spyOn(c, 'offlineSubtitleOptions').mockResolvedValue([
      { id: 'offline-a', trackKey: 'ext-2', language: 'fr', label: 'fr', url: 'file://s' },
    ]);
    c.subs.availableSubtitles.set([{ id: 'ext-2', trackKey: 'ext-2', language: 'fr', label: 'fr', url: 'u' }]);
    c.subs.activeSubtitleId.set('ext-2');
    c.activeAudioStreamIndex = 1;
    await c.seekByReload(50);
    await flush();
    expect(h.engine.loadCalls.at(-1)).toMatchObject({ url: 'file://part' });
    expect([c.subs.activeSubtitleId(), c.activeAudioStreamIndex]).toEqual(['offline-a', 1]);
    // The fresh load opens on its default track; the pick is applied over it.
    const apply = vi.spyOn(c, 'applyAudioTrack').mockResolvedValue(undefined);
    c.adoptAudioTracks([
      { id: 'a0', language: 'en', label: '', selected: true },
      { id: 'a1', language: 'fr', label: '' },
    ]);
    expect(apply).toHaveBeenCalledWith('a1');
  });

  it('borrows the server previews for a copy saved without any, never offline', async () => {
    const { c, playLocal, network } = await partial();
    const urls = TestBed.inject(StreamingApiService).getThumbnailMetadataUrl as ReturnType<typeof vi.fn>;
    playLocal(PART);
    network(false);
    urls.mockClear();
    await c.loadSpriteMetadata();
    expect(urls).not.toHaveBeenCalled();
    network(true);
    await c.loadSpriteMetadata();
    expect(urls).toHaveBeenCalledWith(MAIN_FILE_ID);
  });

  it('reads the previews again when the stream replaces a copy', async () => {
    const { c, playLocal } = await partial();
    playLocal(PART);
    const previews = vi.spyOn(c, 'loadSpriteMetadata').mockResolvedValue(undefined);
    c.adoptPlaybackInfo(buildPi(MAIN_FILE_ID));
    c.adoptPlaybackInfo(buildPi(MAIN_FILE_ID));
    expect(previews).toHaveBeenCalledOnce();
  });

  it('plays what takes over from a copy the engine paused at its end', async () => {
    const { h, c, playLocal } = await partial();
    playLocal(PART);
    h.state.videoStarted.set(true);
    h.state.paused.set(true);
    h.state.currentTime.set(PART - 1);
    const [play, pause] = [vi.spyOn(c, 'playPlayback'), vi.spyOn(c, 'pausePlayback')];
    await c.recoverStream(PART - 1);
    await flush();
    expect([play.mock.calls.length, pause.mock.calls.length]).toEqual([1, 0]);
  });

  it('ends on the card, without a retry, when nothing of the copy plays offline', async () => {
    const { h, c, playLocal, network } = await partial();
    network(false);
    for (const run of [
      { from: 0, played: false, back: false },
      { from: 3000, played: false, back: true },
    ]) {
      h.state.error.set(null);
      playLocal(undefined);
      c.copyRun = run;
      await c.recovery.recoverFromLostSession('other');
      expect(h.state.error()?.userMessage).toBe('player.offline_not_found');
      expect(c.canRetry()).toBe(false);
    }
  });

  it('counts a copy as played once the watched playhead moves past its start', async () => {
    const { h, c, playLocal } = await partial();
    playLocal(PART);
    c.copyRun = { from: 60, played: false, back: false };
    Object.assign(h.engine, { currentTime: 62, duration: 7200 });
    h.state.videoStarted.set(true);
    h.state.loading.set(false);
    h.state.paused.set(false);
    c.watchPlayhead();
    expect(c.copyRun.played).toBe(true);
  });

  it('keeps waiting for a copy that played, or that can still step back', async () => {
    const { h, c, playLocal, network } = await partial();
    network(false);
    playLocal(PART);
    for (const run of [
      { from: 0, played: true, back: false },
      { from: 60, played: false, back: false },
    ]) {
      c.recovery.clearEpisode();
      c.copyRun = run;
      await c.recovery.recoverFromLostSession('other');
      expect([h.state.error(), h.state.recovering()]).toEqual([null, true]);
    }
  });
});
