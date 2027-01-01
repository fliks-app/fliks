import { signal } from '@angular/core';
import { Capacitor } from '@capacitor/core';
import { TestBed } from '@angular/core/testing';
import { TranslateService } from '@ngx-translate/core';
import { Subject } from 'rxjs';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { NativeDownloadTransport } from './download-transport/native-download-transport';
import { DownloadManagerService } from './download-manager.service';
import { PushService } from './push.service';
import { DownloadCacheService, type DownloadTask } from './download-cache.service';
import { DownloadNotificationService, type NativeDownloadEvent } from './download-notification.service';
import { SubtitlesApiService } from './api/subtitles-api.service';
import { MediaService } from './api/media.service';
import { AuthService } from './auth.service';
import { BrowserDeviceProfileService } from './browser-device-profile.service';
import { AppSettingsService } from './app-settings.service';
import { DownloadSettingsService } from './download-settings.service';
import { ImageCacheService } from './image-cache.service';
import { ServerConfigService } from './server-config.service';
import { NetworkService, Reach } from './network.service';
import { OfflinePlaybackSyncService } from './offline-playback-sync.service';
import { StreamingApiService, AccountStreamingApi } from './api/streaming-api.service';

vi.mock('@capacitor/keyboard', () => ({ Keyboard: { addListener: vi.fn() } }));

const task = (id: number, status: DownloadTask['status'], progress = 0): DownloadTask => ({
  id,
  mediaId: 0,
  mediaFileId: id * 10,
  quality: '1080p',
  status,
  progress,
  createdAt: '',
});

const EXPIRED_URL = `https://s/master.m3u8?token=x.${btoa(JSON.stringify({ iat: 0, exp: 1 }))}.y`;

describe('DownloadManagerService native events', () => {
  const events = new Subject<NativeDownloadEvent>();
  const removeDownload = vi.fn(() => Promise.resolve());
  let cache: DownloadCacheService;
  let service: DownloadManagerService;

  beforeEach(() => {
    localStorage.clear();
    removeDownload.mockClear();
    vi.spyOn(Capacitor, 'isNativePlatform').mockReturnValue(true);
    TestBed.configureTestingModule({
      providers: [
        DownloadManagerService,
        { provide: AccountStreamingApi, useValue: { getDownloadQualities: async () => [{ key: '1080p' }] } },
        { provide: OfflinePlaybackSyncService, useValue: { pullResumePoints: vi.fn() } },
        { provide: SubtitlesApiService, useValue: {} },
        { provide: MediaService, useValue: {} },
        {
          provide: DownloadNotificationService,
          useValue: {
            nativeEvents: events,
            removeDownload,
            getDownloadSize: () => Promise.resolve(1),
            setNotificationCopy: vi.fn(),
            setActivityCopy: vi.fn(),
            dismissActivity: vi.fn(),
            setServerDown: vi.fn(),
            getDownloads: () => Promise.resolve([]),
          },
        },
        {
          provide: AuthService,
          useValue: { user: signal({ id: 1 }), sessionEpoch: () => 0, isAuthenticated: () => false },
        },
        { provide: BrowserDeviceProfileService, useValue: {} },
        { provide: TranslateService, useValue: { instant: (k: string) => k } },
        { provide: AppSettingsService, useValue: {} },
        { provide: ImageCacheService, useValue: { pin: vi.fn(), unpin: vi.fn() } },
        { provide: DownloadSettingsService, useValue: {} },
        { provide: ServerConfigService, useValue: { serverUrl: signal('s') } },
        { provide: NetworkService, useValue: { isOnline: () => false, reach: () => 'online', linkChanges: () => 0 } },
        { provide: PushService, useValue: { askInContext: vi.fn() } },
      ],
    });
    cache = TestBed.inject(DownloadCacheService);
    service = TestBed.inject(DownloadManagerService);
  });

  afterEach(() => vi.restoreAllMocks());

  it('leaves the task ready in tasks() as soon as a complete event lands', () => {
    cache.save([task(1, 'downloading', 92)]);
    events.next({ type: 'complete', id: '1', progress: 100 });
    expect(service.tasks()[0]).toMatchObject({ status: 'ready', progress: 100 });
  });

  it('puts every progress tick on the signal and keeps the held states', () => {
    cache.save([task(1, 'preparing')]);
    events.next({ type: 'progress', id: '1', progress: 10, state: 'downloading' });
    expect(service.tasks()[0]).toMatchObject({ status: 'downloading', progress: 10 });
    events.next({ type: 'progress', id: '1', progress: 11, state: 'downloading' });
    expect(service.tasks()[0].progress).toBe(11);
    events.next({ type: 'progress', id: '1', progress: 11, state: 'waiting_wifi' });
    expect(service.tasks()[0].status).toBe('waiting_wifi');
  });

  it('takes the bytes and playable end of a tick, and waits on a cut network', () => {
    cache.save([task(1, 'downloading', 10)]);
    events.next({ type: 'progress', id: '1', progress: 20, state: 'waiting_network', bytesDone: 5, bytesTotal: 25, playableUntilS: 90 });
    expect(service.tasks()[0]).toMatchObject({ status: 'waiting_network', bytesDone: 5, bytesTotal: 25, playableUntilS: 90 });
    events.next({ type: 'failed', id: '1', progress: 20, failure: 'network' });
    expect(service.tasks()[0].status).toBe('waiting_network');
    events.next({ type: 'failed', id: '1', progress: 20, failure: 'no_space' });
    expect(service.tasks()[0]).toMatchObject({ status: 'failed', failure: 'no_space' });
  });

  it('waits on a refusal of an expired URL, met live', () => {
    cache.save([{ ...task(1, 'downloading', 10), hlsUrl: EXPIRED_URL }]);
    events.next({ type: 'failed', id: '1', progress: 10, failure: 'refused' });
    expect(service.tasks()[0].status).toBe('waiting_network');
  });

  it('ignores a late progress tick once the task is ready', () => {
    cache.save([task(1, 'ready', 100)]);
    events.next({ type: 'progress', id: '1', progress: 95, state: 'downloading' });
    expect(service.tasks()[0]).toMatchObject({ status: 'ready', progress: 100 });
  });

  it('deletes the task on a removed event', async () => {
    cache.save([task(1, 'downloading', 40), task(2, 'ready', 100)]);
    events.next({ type: 'removed', id: '1', progress: 40 });
    await vi.waitFor(() => expect(service.tasks().map((t) => t.id)).toEqual([2]));
    expect(removeDownload).toHaveBeenCalledWith('1');
  });

  it('drops the task from the list as soon as its deletion starts', async () => {
    cache.save([task(1, 'downloading', 40), task(2, 'ready', 100)]);
    const done = service.deleteDownload(service.tasks()[0]);
    expect(service.tasks().map((t) => t.id)).toEqual([2]);
    await done;
    expect(service.tasks().map((t) => t.id)).toEqual([2]);
  });
});

describe('DownloadManagerService native start', () => {
  const setNotificationCopy = vi.fn();
  const ask = vi.fn();
  const startDownload = vi.fn();
  const removeDownload = vi.fn(async () => undefined);
  const resumeDownload = vi.fn(async () => undefined);
  const resolveDownloadUrl = vi.fn((..._a: unknown[]) => 'https://s.test/hls');
  const mintDownloadToken = vi.fn(async (_id: number) => ({ token: 'dl', expiresAt: Date.now() + 7 * 86_400_000 }));
  const events = new Subject<NativeDownloadEvent>();
  const getDownloads = vi.fn(async (): Promise<unknown[]> => []);

  function setup(): DownloadManagerService {
    vi.spyOn(Capacitor, 'isNativePlatform').mockReturnValue(true);
    TestBed.configureTestingModule({
      providers: [
        DownloadManagerService,
        {
          provide: AccountStreamingApi,
          useValue: {
            getPlaybackInfo: async () => ({ sessionId: 's' }),
            getDownloadQualities: async () => [{ key: '1080p' }],
            resolveDownloadUrl,
            stopSession: async () => undefined,
          },
        },
        { provide: OfflinePlaybackSyncService, useValue: { pullResumePoints: vi.fn() } },
        { provide: SubtitlesApiService, useValue: {} },
        { provide: MediaService, useValue: {} },
        {
          provide: DownloadNotificationService,
          useValue: {
            nativeEvents: events,
            setServerDown: vi.fn(),
            startDownload,
            removeDownload,
            resumeDownload,
            pauseDownload: async () => undefined,
            setNotificationCopy,
            getDownloads,
          },
        },
        {
          provide: AuthService,
          useValue: {
            user: signal({ id: 1 }),
            sessionEpoch: () => 0,
            isAuthenticated: () => false,
            ensureStreamToken: async () => undefined,
            mintDownloadToken,
          },
        },
        { provide: BrowserDeviceProfileService, useValue: { getProfile: () => ({}) } },
        { provide: TranslateService, useValue: { instant: (k: string) => k } },
        { provide: AppSettingsService, useValue: {} },
        { provide: ImageCacheService, useValue: { pin: vi.fn(), unpin: vi.fn() } },
        { provide: DownloadSettingsService, useValue: {} },
        { provide: ServerConfigService, useValue: { serverUrl: signal('s') } },
        { provide: NetworkService, useValue: { isOnline: () => false, reach: () => 'online', linkChanges: () => 0 } },
        { provide: PushService, useValue: { askInContext: ask } },
      ],
    });
    return TestBed.inject(DownloadManagerService);
  }

  beforeEach(() => {
    localStorage.clear();
    for (const m of [ask, startDownload, removeDownload, resumeDownload, resolveDownloadUrl, mintDownloadToken]) m.mockClear();
  });
  afterEach(() => {
    vi.restoreAllMocks();
    TestBed.resetTestingModule();
  });

  it('starts the transfer on a download token kept with the task', async () => {
    const service = setup();
    const task = await service.createDownload(10, '1080p', 'T');
    expect(resolveDownloadUrl.mock.calls[0][3]).toBe('dl');
    expect(startDownload).toHaveBeenCalledWith(String(task.id), 'https://s.test/hls', 'dl', expect.anything());
    expect(task.downloadToken?.token).toBe('dl');
  });

  it('gives the notification the text of a waiting download', async () => {
    await setup().createDownload(10, '1080p', 'T');
    expect(setNotificationCopy).toHaveBeenCalledWith(expect.objectContaining({ waitingNetwork: 'downloads.waiting_connection' }));
  });

  it('restarts a paused transfer on a fresh token and session once its token nears expiry', async () => {
    const service = setup();
    const task = await service.createDownload(10, '1080p', 'T');
    startDownload.mockClear();
    await service.resumeDownload(task);
    expect(resumeDownload).toHaveBeenCalledWith(String(task.id));
    expect(removeDownload).not.toHaveBeenCalled();

    mintDownloadToken.mockResolvedValueOnce({ token: 'dl2', expiresAt: Date.now() + 7 * 86_400_000 });
    await service.resumeDownload({ ...task, downloadToken: { token: 'dl', expiresAt: Date.now() + 3_600_000 } });
    expect(removeDownload).toHaveBeenCalledWith(String(task.id));
    expect(startDownload).toHaveBeenCalledWith(String(task.id), 'https://s.test/hls', 'dl2', expect.anything());
  });

  const lost = (id: number) => events.next({ type: 'failed', id: String(id), progress: 0, failure: 'session_lost' });

  it('starts over on a new session when the server drops the one it had', async () => {
    const service = setup();
    const task = await service.createDownload(10, '1080p', 'T');
    events.next({ type: 'progress', id: String(task.id), progress: 40, state: 'downloading' });
    startDownload.mockClear();
    lost(task.id);
    await vi.waitFor(() => expect(startDownload).toHaveBeenCalledTimes(1));
    expect(removeDownload).toHaveBeenCalledWith(String(task.id));
    expect(service.tasks()[0]).toMatchObject({ status: 'preparing', progress: 0, hlsUrl: 'https://s.test/hls' });
  });

  it('waits for the retry timer when a session is lost before any progress', async () => {
    const service = setup();
    const task = await service.createDownload(10, '1080p', 'T');
    startDownload.mockClear();
    vi.useFakeTimers();
    try {
      lost(task.id);
      await vi.advanceTimersByTimeAsync(0);
      expect(startDownload).not.toHaveBeenCalled();
      expect(service.tasks()[0]).toMatchObject({ status: 'waiting_network', hlsUrl: undefined });
    } finally {
      vi.useRealTimers();
    }
  });

  it('waits for the retry timer when the old transfer cannot be removed', async () => {
    const service = setup();
    const task = await service.createDownload(10, '1080p', 'T');
    startDownload.mockClear();
    removeDownload.mockRejectedValueOnce(new Error('x'));
    vi.useFakeTimers();
    try {
      lost(task.id);
      await vi.advanceTimersByTimeAsync(0);
      expect(startDownload).not.toHaveBeenCalled();
      expect(service.tasks()[0].status).toBe('waiting_network');
      expect((service as unknown as { retry: unknown }).retry).toBeTruthy();
    } finally {
      vi.useRealTimers();
    }
  });

  it('keeps a paused task paused, and opens a session when it is resumed', async () => {
    const service = setup();
    const task = await service.createDownload(10, '1080p', 'T');
    await service.pauseDownload(service.tasks()[0]);
    startDownload.mockClear();
    lost(task.id);
    expect(service.tasks()[0]).toMatchObject({ status: 'paused', hlsUrl: undefined });
    expect(startDownload).not.toHaveBeenCalled();
    await service.resumeDownload(service.tasks()[0]);
    expect(startDownload).toHaveBeenCalledTimes(1);
  });

  it('starts over a session lost while the app was closed', async () => {
    const service = setup();
    const task = await service.createDownload(10, '1080p', 'T');
    startDownload.mockClear();
    getDownloads.mockResolvedValueOnce([{ id: String(task.id), progress: 30, state: 'failed', failure: 'session_lost' }]);
    await (service as unknown as { recover(): Promise<void> }).recover();
    expect(removeDownload).toHaveBeenCalledWith(String(task.id));
    expect(startDownload).toHaveBeenCalledTimes(1);
  });

  it('offers notifications when the user starts a download, not for an automatic one', async () => {
    const service = setup();
    await service.createDownload(10, '1080p', 'T', undefined, { auto: true });
    expect(ask).not.toHaveBeenCalled();
    await service.createDownload(11, '1080p', 'T');
    expect(ask).toHaveBeenCalledWith('download');
  });
});

describe('DownloadManagerService native recovery', () => {
  const events = new Subject<NativeDownloadEvent>();
  const removeDownload = vi.fn(() => Promise.resolve());
  let cache: DownloadCacheService;
  let service: DownloadManagerService;
  const reach = signal<Reach>('online');

  beforeEach(() => {
    localStorage.clear();
    removeDownload.mockClear();
    reach.set('online');
    vi.spyOn(Capacitor, 'isNativePlatform').mockReturnValue(true);
    TestBed.configureTestingModule({
      providers: [
        DownloadManagerService,
        { provide: StreamingApiService, useValue: {} },
        { provide: AccountStreamingApi, useValue: { stopSession: () => Promise.resolve() } },
        { provide: SubtitlesApiService, useValue: {} },
        { provide: MediaService, useValue: {} },
        {
          provide: DownloadNotificationService,
          useValue: {
            nativeEvents: events,
            removeDownload,
            getDownloadSize: () => Promise.resolve(1),
            setNotificationCopy: vi.fn(),
            setActivityCopy: vi.fn(),
            dismissActivity: vi.fn(),
            setServerDown: vi.fn(),
            getDownloads: () =>
              Promise.resolve([
                { id: '1', progress: 0, state: 'failed' },
                { id: '2', progress: 100, state: 'completed' },
                { id: '9', progress: 50, state: 'downloading' },
              ]),
          },
        },
        { provide: AuthService, useValue: { user: signal({ id: 1 }), sessionEpoch: () => 0, isAuthenticated: () => false } },
        { provide: BrowserDeviceProfileService, useValue: {} },
        { provide: TranslateService, useValue: { instant: (k: string) => k } },
        { provide: AppSettingsService, useValue: {} },
        { provide: ImageCacheService, useValue: { pin: vi.fn(), unpin: vi.fn() } },
        { provide: DownloadSettingsService, useValue: {} },
        { provide: ServerConfigService, useValue: { serverUrl: signal('s') } },
        { provide: NetworkService, useValue: { isOnline: () => false, reach, linkChanges: () => 0 } },
        { provide: PushService, useValue: { askInContext: vi.fn() } },
      ],
    });
    cache = TestBed.inject(DownloadCacheService);
    service = TestBed.inject(DownloadManagerService);
  });

  afterEach(() => {
    vi.restoreAllMocks();
    TestBed.resetTestingModule();
  });

  const recover = () => (service as unknown as { recover(): Promise<void> }).recover();

  it('keeps a failed row on reconnect and frees only the entries no scope references', async () => {
    cache.save([task(1, 'failed'), task(2, 'ready', 100)]);
    localStorage.setItem('fliks.downloads.cache.other::7', JSON.stringify([task(9, 'ready', 100)]));
    await recover();
    expect(service.tasks().map((t) => [t.id, t.status])).toEqual([[1, 'failed'], [2, 'ready']]);
    expect(removeDownload).not.toHaveBeenCalled();
    localStorage.clear();
    cache.save([task(2, 'ready', 100)]);
    await recover();
    expect(removeDownload.mock.calls.map((c) => (c as unknown[])[0])).toEqual(['1', '9']);
  });

  it('removes nothing from the device when no list was ever stored', async () => {
    await recover();
    expect(removeDownload).not.toHaveBeenCalled();
  });

  it('keeps a download the network cut while the app was closed', async () => {
    const held = { hlsUrl: 'https://s/master.m3u8' };
    cache.save([{ ...task(1, 'downloading', 30), ...held }, { ...task(2, 'paused', 30), ...held }]);
    const cut = (id: string) => ({ id, progress: 30, state: 'failed', failure: 'network' as const });
    TestBed.inject(DownloadNotificationService).getDownloads = async () => [cut('1'), cut('2')];
    await recover();
    expect(removeDownload).not.toHaveBeenCalled();
    expect(service.tasks().map((t) => t.status)).toEqual(['waiting_network', 'paused']);
  });

  it('waits on a refusal of an expired URL, met while the app was closed', async () => {
    cache.save([{ ...task(1, 'downloading', 30), hlsUrl: EXPIRED_URL }]);
    TestBed.inject(DownloadNotificationService).getDownloads = async () => [
      { id: '1', progress: 30, state: 'failed', failure: 'refused' as const },
    ];
    await recover();
    expect(service.tasks()[0].status).toBe('waiting_network');
  });

  it('plays a running copy as far as it goes', async () => {
    const running = { ...task(1, 'downloading', 30), hlsUrl: 'https://s/master.m3u8' };
    const notif = TestBed.inject(DownloadNotificationService);
    notif.getDownloads = async () => [{ id: '1', progress: 30, state: 'downloading', playableUntilS: 90 }];
    expect(await service.localSource(running)).toEqual({ url: 'https://s/master.m3u8', playableUntilS: 90, grows: true });
    notif.getDownloads = async () => [{ id: '1', progress: 0, state: 'queued' }];
    expect(await service.localSource(running)).toBeNull();
  });

  it('on iOS plays what the plugin offers of a stopped transfer, and streams otherwise', async () => {
    Object.assign(TestBed.inject(NativeDownloadTransport), { ios: true });
    const notif = TestBed.inject(DownloadNotificationService);
    cache.save([{ ...task(1, 'downloading', 30), hlsUrl: 'https://s/master.m3u8', durationS: 600 }]);
    const copy = { url: 'file:///a.movpkg', playableUntilS: 90 };
    notif.getPartialCopy = async () => copy;
    expect(await service.localSource(service.tasks()[0])).toEqual(copy);
    notif.getPartialCopy = async () => null;
    expect(await service.localSource(service.tasks()[0])).toBeNull();

    events.next({ type: 'progress', id: '1', progress: 30, state: 'paused', playableUntilS: 90 });
    expect(service.tasks()[0].playableUntilS).toBe(90);
    events.next({ type: 'progress', id: '1', progress: 30, state: 'downloading', playableUntilS: 0 });
    expect(service.tasks()[0].playableUntilS).toBe(0);
  });

  it('tells the transport when the server stops answering, before any recovery', () => {
    const told = TestBed.inject(DownloadNotificationService).setServerDown;
    reach.set('server_down');
    TestBed.tick();
    reach.set('no_network');
    TestBed.tick();
    expect(vi.mocked(told).mock.calls.slice(-2)).toEqual([[true], [false]]);
  });

  it('keeps a transfer started while the native list was read', async () => {
    cache.save([]);
    const notif = TestBed.inject(DownloadNotificationService);
    notif.getDownloads = async () => {
      cache.save([task(9, 'downloading', 1)]);
      return [{ id: '9', progress: 1, state: 'downloading' }] as never;
    };
    await recover();
    expect(removeDownload).not.toHaveBeenCalled();
    expect(service.tasks().map((t) => t.status)).toEqual(['downloading']);
  });

  it('judges no task when the native list cannot be read', async () => {
    cache.save([{ ...task(1, 'downloading', 80), hlsUrl: 'https://s/master.m3u8' }]);
    const notif = TestBed.inject(DownloadNotificationService);
    notif.isDownloaded = async () => false;
    notif.getDownloads = async () => {
      throw new Error('unreadable');
    };
    await recover();
    expect(removeDownload).not.toHaveBeenCalled();
    expect(service.tasks().map((t) => [t.status, t.progress])).toEqual([['downloading', 80]]);
  });

  it('judges an unfinished task lost when the native list is read and empty', async () => {
    cache.save([{ ...task(1, 'downloading', 80), hlsUrl: 'https://s/master.m3u8' }]);
    const notif = TestBed.inject(DownloadNotificationService);
    notif.isDownloaded = async () => false;
    notif.getDownloads = async () => [];
    await recover();
    expect(removeDownload).toHaveBeenCalledWith('1');
    expect(service.tasks().map((t) => t.status)).toEqual(['failed']);
  });

  it('deleteAll frees every task of the account: native entry and row', async () => {
    cache.save([task(1, 'failed'), task(2, 'ready', 100)]);
    await service.deleteAll();
    expect(service.tasks()).toEqual([]);
    expect(removeDownload.mock.calls.map((c) => (c as unknown[])[0])).toEqual(['1', '2']);
  });
});
