import { signal } from '@angular/core';
import { Subject } from 'rxjs';
import { TestBed } from '@angular/core/testing';
import { TranslateService } from '@ngx-translate/core';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { DownloadManagerService, pickRung } from './download-manager.service';
import { StreamingApiService } from './api/streaming-api.service';
import { MediaService } from './api/media.service';
import { DownloadCacheService, DownloadTask } from './download-cache.service';
import { AuthService } from './auth.service';
import { DownloadSettingsService } from './download-settings.service';
import { DownloadAssetsService } from './download-assets.service';
import { ImageCacheService } from './image-cache.service';
import { NetworkService } from './network.service';
import { ToastService } from './toast.service';
import type { TransportEvent } from './download-transport/download-transport';
import { VIDEO_TRANSPORT } from './download-transport/video-transport';
import { FilesDownloadTransport } from './download-transport/files-download-transport';

/** A platform that does nothing; tests drive it through `events`. */
const fakeTransport = () => ({
  events: new Subject<TransportEvent>(),
  restartable: true,
  prepare: async (t: DownloadTask) => ({ hlsUrl: 'u' }),
  start: vi.fn(async (_: DownloadTask) => {}),
  pause: vi.fn(async (_: DownloadTask) => {}),
  resume: vi.fn(async (_: DownloadTask) => ({})),
  remove: vi.fn(async (_: DownloadTask) => {}),
  reconcile: async () => async (t: DownloadTask) => ({ kind: 'running' as const, status: t.status, progress: t.progress }),
  localSource: async () => null,
  size: async () => null,
});

const task = (id: number, status: DownloadTask['status'], progress = 0): DownloadTask => ({
  id, mediaId: 0, mediaFileId: id * 10, quality: '1080p', status, progress, createdAt: '',
});

describe('DownloadManagerService states', () => {
  const settle = async () => {
    TestBed.tick();
    await vi.advanceTimersByTimeAsync(0);
  };

  async function setup(tasks: DownloadTask[]) {
    vi.useFakeTimers();
    localStorage.clear();
    const video = fakeTransport();
    const toast = { error: vi.fn() };
    TestBed.configureTestingModule({
      providers: [
        { provide: VIDEO_TRANSPORT, useValue: video },
        { provide: FilesDownloadTransport, useValue: { events: new Subject(), reconcile: async () => async () => ({ kind: 'lost' }) } },
        { provide: DownloadAssetsService, useValue: { fetch: vi.fn(), fetchAll: vi.fn(), remove: async () => {} } },
        { provide: StreamingApiService, useValue: { stopSession: async () => {} } },
        { provide: MediaService, useValue: {} },
        { provide: ToastService, useValue: toast },
        { provide: TranslateService, useValue: { instant: (k: string) => k } },
        { provide: ImageCacheService, useValue: { pin: vi.fn(), unpin: vi.fn() } },
        { provide: DownloadSettingsService, useValue: {} },
        { provide: AuthService, useValue: { user: signal({ id: 1 }), sessionEpoch: () => 0, isAuthenticated: () => true } },
      ],
    });
    TestBed.inject(DownloadCacheService).save(tasks);
    const service = TestBed.inject(DownloadManagerService);
    await settle();
    const states = () => service.tasks().map((t) => t.status);
    return { service, video, toast, states, network: TestBed.inject(NetworkService) };
  }

  afterEach(() => {
    vi.useRealTimers();
    TestBed.resetTestingModule();
  });

  it('holds running transfers in offline mode and resumes them after, the paused one aside', async () => {
    const { video, states, network } = await setup([task(1, 'downloading', 40), task(2, 'paused', 20)]);
    network.setOfflineMode(true);
    await settle();
    expect(states()).toEqual(['waiting_network', 'paused']);
    expect(video.pause.mock.calls.map((c) => c[0].id)).toEqual([1]);
    video.events.next({ id: 1, type: 'progress', progress: 40, state: 'paused' });
    expect(states()[0]).toBe('waiting_network');
    network.setOfflineMode(false);
    await settle();
    expect(states()).toEqual(['downloading', 'paused']);
    expect(video.resume.mock.calls.map((c) => c[0].id)).toEqual([1]);
  });

  it('waits for the network on a cut and tries again, never a failure', async () => {
    const { video, states, network } = await setup([task(1, 'downloading', 40), task(2, 'paused', 20)]);
    video.events.next({ id: 1, type: 'failed', failure: 'network' });
    video.events.next({ id: 2, type: 'failed', failure: 'network' });
    expect(states()).toEqual(['waiting_network', 'paused']);
    await vi.advanceTimersByTimeAsync(30_000);
    expect(states()).toEqual(['downloading', 'paused']);
    video.events.next({ id: 1, type: 'failed', failure: 'network' });
    network.linkChanges.update((n) => n + 1);
    await settle();
    expect(states()).toEqual(['downloading', 'paused']);
  });

  it('keeps waiting when the resume itself fails, and tries again', async () => {
    const { video, states, network } = await setup([task(1, 'downloading', 40)]);
    vi.spyOn(console, 'warn').mockImplementation(() => undefined);
    video.events.next({ id: 1, type: 'failed', failure: 'network' });
    video.resume.mockRejectedValueOnce(new Error('no answer'));
    network.linkChanges.update((n) => n + 1);
    await settle();
    expect(states()).toEqual(['waiting_network']);
    await vi.advanceTimersByTimeAsync(30_000);
    expect(states()).toEqual(['downloading']);
  });

  it('keeps the reason of a failure that needs the user', async () => {
    const { video, toast, service } = await setup([task(1, 'downloading', 40)]);
    video.events.next({ id: 1, type: 'failed', failure: 'quota' });
    expect(service.tasks()[0]).toMatchObject({ status: 'failed', failure: 'quota' });
    expect(toast.error).toHaveBeenCalledWith('downloads.quota_reached');
  });

  it('asks for the missing files at the end of a download and at start-up', async () => {
    const { video } = await setup([{ ...task(1, 'downloading', 40), offlineSubtitles: [] }, task(2, 'ready', 100)]);
    const assets = TestBed.inject(DownloadAssetsService);
    expect(vi.mocked(assets.fetchAll).mock.calls[0][0].map((t) => t.id)).toEqual([1, 2]);
    video.events.next({ id: 1, type: 'done' });
    expect(assets.fetch).toHaveBeenCalledWith(1);
  });

  it('does not judge a task added while the platform was being read', async () => {
    const { video, service } = await setup([task(1, 'ready', 100)]);
    const cache = TestBed.inject(DownloadCacheService);
    video.reconcile = async () => {
      cache.save([...cache.load(), task(2, 'preparing')]);
      return async () => ({ kind: 'lost' }) as never;
    };
    await (service as unknown as { recover(s: boolean): Promise<void> }).recover(true);
    expect(service.tasks().map((t) => [t.id, t.status])).toEqual([[2, 'preparing']]);
  });

  it('gives the speed and time left of a running transfer', async () => {
    const { video, service } = await setup([task(1, 'downloading')]);
    const tick = (bytesDone: number) => video.events.next({ id: 1, type: 'progress', progress: 0, state: 'downloading', bytesDone, bytesTotal: 1000 });
    tick(0);
    expect(service.rate(1)).toBeNull();
    vi.advanceTimersByTime(1000);
    tick(100);
    expect(service.rate(1)).toEqual({ bytesPerSecond: 100, secondsLeft: 9 });
    expect(service.totals()).toEqual({ bytesPerSecond: 100, secondsLeft: 9 });
    video.events.next({ id: 1, type: 'done' });
    expect(service.rate(1)).toBeNull();
    expect(service.totals()).toBeNull();
  });
});

describe('DownloadManagerService.createMany', () => {
  afterEach(() => TestBed.resetTestingModule());

  function setup(onDevice: DownloadTask[], offered: Record<number, string[]>) {
    TestBed.configureTestingModule({
      providers: [
        DownloadManagerService,
        {
          provide: StreamingApiService,
          useValue: {
            getDownloadQualities: (id: number) =>
              Promise.resolve(offered[id].map((key) => ({ key, label: key, estimatedSize: 1 }))),
          },
        },
        { provide: MediaService, useValue: {} },
        { provide: DownloadCacheService, useValue: { load: () => onDevice } },
        { provide: AuthService, useValue: {} },
        { provide: TranslateService, useValue: {} },
        { provide: ImageCacheService, useValue: { pin: vi.fn(), unpin: vi.fn() } },
        { provide: DownloadSettingsService, useValue: {} },
        { provide: VIDEO_TRANSPORT, useValue: fakeTransport() },
        { provide: FilesDownloadTransport, useValue: fakeTransport() },
      ],
    });
    const service = TestBed.inject(DownloadManagerService);
    const create = vi.spyOn(service, 'createDownload').mockResolvedValue({} as DownloadTask);
    return { service, create };
  }

  const target = (mediaFileId: number) => ({ mediaId: 1, mediaFileId, title: 'T', posterUrl: null, type: 'series' });

  it('skips files already on device and falls back to the nearest lower rung', async () => {
    const { service, create } = setup(
      [{ mediaFileId: 1, status: 'ready' } as DownloadTask, { mediaFileId: 4, status: 'failed' } as DownloadTask],
      { 2: ['1080p', '720p'], 3: ['720p', '480p'], 4: ['1080p'] },
    );
    const res = await service.createMany([target(1), target(2), target(3), target(4)], '1080p');
    expect(create.mock.calls.map((c) => [c[0], c[1]])).toEqual([[2, '1080p'], [3, '720p'], [4, '1080p']]);
    expect(res).toEqual({ started: 3, failed: 0, skipped: 1 });
  });

  it('counts a failing target and keeps going', async () => {
    const { service, create } = setup([], { 1: ['720p'], 2: ['720p'] });
    create.mockRejectedValueOnce(new Error('x'));
    const res = await service.createMany([target(1), target(2)], '720p');
    expect(res).toEqual({ started: 1, failed: 1, skipped: 0 });
  });

  it('stops before the next target once stop() turns true', async () => {
    const { service, create } = setup([], { 1: ['720p'], 2: ['720p'] });
    const res = await service.createMany([target(1), target(2)], '720p', { stop: () => create.mock.calls.length > 0 });
    expect(res).toEqual({ started: 1, failed: 0, skipped: 0 });
  });
});

describe('pickRung', () => {
  const q = (...keys: string[]) => keys.map((key) => ({ key }));

  it('prefers the exact rung, then the best below, then the lowest on offer', () => {
    expect(pickRung(q('1080p', '720p'), '720p')?.key).toBe('720p');
    expect(pickRung(q('720p', '480p'), '1080p')?.key).toBe('720p');
    expect(pickRung(q('720p', '480p'), '360p')?.key).toBe('480p');
    expect(pickRung(q('original', '720p'), '1080p')?.key).toBe('720p');
  });
});
