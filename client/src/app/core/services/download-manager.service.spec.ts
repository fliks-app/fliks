import { HttpErrorResponse } from '@angular/common/http';
import { OfflinePlaybackSyncService } from './offline-playback-sync.service';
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
  keepsOriginal: false,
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
  id, mediaId: 0, mediaFileId: id * 10, quality: '1080p', status, progress, createdAt: '', hlsUrl: 'u',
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
        { provide: StreamingApiService, useValue: { stopSession: async () => {}, getDownloadQualities: async () => [{ key: '1080p' }] } },
        { provide: OfflinePlaybackSyncService, useValue: { pullResumePoints: vi.fn() } },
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

  const missing = () => Promise.reject({ status: 404 });
  const there = () => Promise.resolve([]);
  const silent = () => Promise.reject({ status: 0 });
  it.each([
    ['file_gone', 'missing', missing, 'file_gone'],
    ['file_gone', 'there', there, 'unknown'],
    ['file_gone', 'unanswered', silent, 'unknown'],
    ['refused', 'missing', missing, 'file_gone'],
    ['refused', 'there', there, 'refused'],
    ['refused', 'unanswered', silent, 'refused'],
  ] as const)('asks the server about a %s transfer, file %s', async (reported, _, answer, failure) => {
    const { video, service } = await setup([task(1, 'downloading', 40)]);
    TestBed.inject(StreamingApiService).getDownloadQualities = answer as never;
    video.events.next({ id: 1, type: 'failed', failure: reported });
    await settle();
    expect(service.tasks()[0].failure).toBe(failure);
  });

  it('sums up what runs, what can be paused and what is, and pauses or resumes all of it', async () => {
    const { video, service } = await setup([task(1, 'downloading', 40), task(2, 'downloading', 20), task(3, 'paused', 90)]);
    expect([service.percent(), service.pausable().map((t) => t.id), service.paused().map((t) => t.id)]).toEqual([30, [1, 2], [3]]);
    service.pauseAll();
    service.resumeAll();
    await settle();
    expect(video.pause.mock.calls.map(([t]) => t.id)).toEqual([1, 2]);
    expect(video.resume.mock.calls.map(([t]) => t.id)).toContain(3);
  });

  it('pauses the waiting downloads before the running one, so that none starts in between', async () => {
    const { video, service } = await setup([task(1, 'downloading', 40), task(2, 'queued'), task(3, 'queued')]);
    service.pauseAll();
    await settle();
    expect(video.pause.mock.calls.map(([t]) => t.id)).toEqual([2, 3, 1]);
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

  it.each([true, false])('starts again what a restartable platform no longer runs (auto: %s)', async (auto) => {
    const { video, service, states } = await setup([]);
    TestBed.inject(DownloadCacheService).save([{ ...task(1, 'downloading', 40), auto }, task(2, 'paused', 10)]);
    video.reconcile = async () => async () => ({ kind: 'lost' }) as never;
    await (service as unknown as { recover(s: boolean): Promise<void> }).recover(true);
    expect(video.remove).not.toHaveBeenCalled();
    expect(video.resume.mock.calls.map(([t]) => t.id)).toEqual([1]);
    expect(states()).toEqual(['downloading', 'paused']);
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

describe('DownloadManagerService queued without the server', () => {
  const noAnswer = new HttpErrorResponse({ status: 0 });
  const refusal = new HttpErrorResponse({ status: 409, error: { message: 'download_quota_reached' } });
  const opened = { hlsUrl: 'u', sessionId: 'sid' };
  const settle = async () => {
    TestBed.tick();
    await vi.advanceTimersByTimeAsync(0);
  };

  async function setup(tasks: DownloadTask[] = []) {
    vi.useFakeTimers();
    localStorage.clear();
    const prepare = vi.fn(async (_: DownloadTask): Promise<Partial<DownloadTask>> => opened);
    const video = { ...fakeTransport(), prepare };
    const stopSession = vi.fn(async () => {});
    const getDownloadQualities = vi.fn(async () => [{ key: '1080p' }]);
    const pullResumePoints = vi.fn();
    TestBed.configureTestingModule({
      providers: [
        { provide: VIDEO_TRANSPORT, useValue: video },
        { provide: FilesDownloadTransport, useValue: { events: new Subject(), reconcile: async () => async () => ({ kind: 'lost' }) } },
        { provide: DownloadAssetsService, useValue: { fetch: vi.fn(), fetchAll: vi.fn(), remove: async () => {} } },
        { provide: StreamingApiService, useValue: { stopSession, getDownloadQualities } },
        { provide: OfflinePlaybackSyncService, useValue: { pullResumePoints } },
        { provide: MediaService, useValue: {} },
        { provide: ToastService, useValue: { error: vi.fn() } },
        { provide: TranslateService, useValue: { instant: (k: string) => k } },
        { provide: ImageCacheService, useValue: { pin: vi.fn(), unpin: vi.fn() } },
        { provide: DownloadSettingsService, useValue: {} },
        { provide: AuthService, useValue: { user: signal({ id: 1 }), sessionEpoch: () => 0, isAuthenticated: () => true } },
      ],
    });
    TestBed.inject(DownloadCacheService).save(tasks);
    const service = TestBed.inject(DownloadManagerService);
    await settle();
    const network = TestBed.inject(NetworkService);
    const states = () => service.tasks().map((t) => t.status);
    const create = () => service.createDownload(10, '1080p', 'T');
    /** A `prepare` left unanswered until the returned function is called. */
    const hold = () => {
      let answer!: () => void;
      prepare.mockImplementationOnce(() => new Promise((r) => (answer = () => r(opened))));
      return async () => {
        answer();
        await settle();
      };
    };
    return { service, video, prepare, stopSession, getDownloadQualities, pullResumePoints, network, states, create, hold };
  }

  afterEach(() => {
    vi.useRealTimers();
    TestBed.resetTestingModule();
  });

  it.each([
    ['keeps the file', true, 'original'],
    ['has rungs only', false, '1080p'],
  ])('reads "original" on a transport that %s', async (_, keeps, quality) => {
    const { service, video, prepare } = await setup([]);
    video.keepsOriginal = keeps;
    await service.createDownload(10, 'original', 'T');
    await vi.advanceTimersByTimeAsync(0);
    expect(prepare.mock.calls[0][0].quality).toBe(quality);
  });

  it.each([
    ['keeps the file', true, 'original'],
    ['has rungs only', false, '1080p'],
  ])('downloads a season set to "original" on a transport that %s', async (_, keeps, quality) => {
    const { service, video, prepare } = await setup([]);
    video.keepsOriginal = keeps;
    const episode = (id: number) => ({ mediaId: 1, mediaFileId: id, title: 'S', type: 'series', posterUrl: null, episodeId: id });
    await service.createMany([episode(20), episode(21)], 'original');
    await vi.advanceTimersByTimeAsync(0);
    expect(prepare.mock.calls.map(([t]) => t.quality)).toEqual([quality, quality]);
  });

  it('opens a download queued without the server at the original file it asked for', async () => {
    const { service, video, prepare, getDownloadQualities, states } = await setup([]);
    video.keepsOriginal = true;
    prepare.mockRejectedValueOnce(noAnswer);
    await service.createDownload(10, 'original', 'T');
    await vi.advanceTimersByTimeAsync(0);
    expect(states()).toEqual(['waiting_network']);
    await vi.advanceTimersByTimeAsync(30_000);
    expect(prepare.mock.calls.map(([t]) => t.quality)).toEqual(['original', 'original']);
    expect(getDownloadQualities).not.toHaveBeenCalled();
  });

  it('keeps a download the server did not answer and starts it by itself', async () => {
    const { video, prepare, states, create } = await setup();
    prepare.mockRejectedValueOnce(noAnswer);
    await create();
    expect(states()).toEqual(['waiting_network']);
    expect(video.start).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(30_000);
    expect(video.start).toHaveBeenCalledOnce();
    expect(video.resume).not.toHaveBeenCalled();
  });

  it('takes a restarting server for no answer', async () => {
    const { prepare, states, create } = await setup();
    prepare.mockRejectedValueOnce(new HttpErrorResponse({ status: 502 }));
    await create();
    expect(states()).toEqual(['waiting_network']);
  });

  it('drops a refused download and tells the caller', async () => {
    const { prepare, states, create } = await setup();
    prepare.mockRejectedValueOnce(refusal);
    await expect(create()).rejects.toBe(refusal);
    expect(states()).toEqual([]);
  });

  it('keeps the row of a retry the server refuses, with the reason', async () => {
    const { prepare, service } = await setup([task(1, 'failed')]);
    prepare.mockRejectedValueOnce(refusal);
    await expect(service.retryDownload(service.tasks()[0])).rejects.toBe(refusal);
    expect(service.tasks()).toMatchObject([{ id: 1, status: 'failed', failure: 'quota' }]);
  });

  it('names no transfer state as the reason of a retry that could not start', async () => {
    const { service } = await setup([task(1, 'failed')]);
    vi.spyOn(service, 'createDownload').mockRejectedValueOnce(noAnswer);
    await expect(service.retryDownload(service.tasks()[0])).rejects.toBe(noAnswer);
    expect(service.tasks()).toMatchObject([{ id: 1, failure: 'unknown' }]);
  });

  it('keeps a retry refused after a switch out of the next account list', async () => {
    const { prepare, service } = await setup([task(1, 'failed')]);
    const cache = TestBed.inject(DownloadCacheService);
    const own = cache.scopeSuffix();
    let fail!: (e: unknown) => void;
    prepare.mockImplementationOnce(() => new Promise((_, reject) => (fail = reject)));
    const retry = service.retryDownload(service.tasks()[0]);
    await settle();
    vi.spyOn(cache, 'scopeSuffix').mockReturnValue('other::2');
    cache.save([]);
    fail(refusal);
    await expect(retry).rejects.toBe(refusal);
    expect(cache.load()).toEqual([]);
    expect(JSON.parse(localStorage.getItem(`fliks.downloads.cache.${own}`)!)).toHaveLength(1);
  });

  it('marks a queued download refused on return as failed, with the reason', async () => {
    const { prepare, service, create } = await setup();
    prepare.mockRejectedValueOnce(noAnswer);
    await create();
    prepare.mockRejectedValueOnce(refusal);
    await vi.advanceTimersByTimeAsync(30_000);
    expect(service.tasks()[0]).toMatchObject({ status: 'failed', failure: 'quota' });
  });

  it.each([
    ['deleted', []],
    ['paused', ['paused']],
    ['put in offline mode', ['waiting_network']],
  ])('does not start a download %s while it prepares', async (how, expected) => {
    const { service, video, stopSession, network, states, create, hold } = await setup();
    const answer = hold();
    const created = create();
    await settle();
    const [task] = service.tasks();
    if (how === 'deleted') await service.deleteDownload(task);
    else if (how === 'paused') await service.pauseDownload(task);
    else network.setOfflineMode(true);
    await settle();
    await answer();
    await created;
    expect(states()).toEqual(expected);
    expect(video.start).not.toHaveBeenCalled();
    expect(video.pause).not.toHaveBeenCalled();
    expect(stopSession).toHaveBeenCalledWith('sid');
  });

  it('opens one session for a download paused and resumed while it prepares', async () => {
    const { service, video, prepare, create, hold } = await setup();
    const answer = hold();
    const created = create();
    await settle();
    await service.pauseDownload(service.tasks()[0]);
    await service.resumeDownload(service.tasks()[0]);
    await answer();
    await created;
    expect(prepare).toHaveBeenCalledOnce();
    expect(video.start).toHaveBeenCalledOnce();
  });

  it('begins again a download the app died preparing, without judging it lost', async () => {
    const unprepared = { ...task(1, 'preparing'), hlsUrl: undefined };
    const queued = { ...task(2, 'waiting_network'), hlsUrl: undefined };
    const { video, prepare, states } = await setup([unprepared, queued]);
    expect(prepare.mock.calls.map((c) => c[0].id).sort()).toEqual([1, 2]);
    expect(video.start).toHaveBeenCalledTimes(2);
    expect(states()).not.toContain('failed');
  });

  it('queues a download whose qualities went unanswered, and takes its rung on return', async () => {
    const { service, prepare, states, getDownloadQualities, pullResumePoints } = await setup();
    getDownloadQualities.mockRejectedValueOnce(noAnswer);
    await service.createDownload(10, '2160p', 'T');
    expect(states()).toEqual(['waiting_network']);
    expect(prepare).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(30_000);
    expect(prepare.mock.calls[0][0].quality).toBe('1080p');
    expect(service.tasks()[0].quality).toBe('1080p');
    expect(pullResumePoints).toHaveBeenCalled();
  });

  it('keeps the earlier copy of a file until the new one has its session', async () => {
    const { prepare, service, create } = await setup([task(1, 'ready', 100)]);
    prepare.mockRejectedValueOnce(noAnswer);
    await create();
    expect(service.tasks().map((t) => t.status)).toEqual(['ready', 'waiting_network']);
    await vi.advanceTimersByTimeAsync(30_000);
    expect(service.tasks()).toHaveLength(1);
    expect(service.tasks()[0].id).not.toBe(1);
  });
});

describe('DownloadManagerService.createMany', () => {
  afterEach(() => TestBed.resetTestingModule());

  function setup(onDevice: DownloadTask[]) {
    let session = 0;
    TestBed.configureTestingModule({
      providers: [
        DownloadManagerService,
        { provide: StreamingApiService, useValue: {} },
        { provide: OfflinePlaybackSyncService, useValue: {} },
        { provide: MediaService, useValue: {} },
        { provide: DownloadCacheService, useValue: { load: () => onDevice } },
        { provide: AuthService, useValue: { sessionEpoch: () => session } },
        { provide: TranslateService, useValue: {} },
        { provide: ImageCacheService, useValue: { pin: vi.fn(), unpin: vi.fn() } },
        { provide: DownloadSettingsService, useValue: {} },
        { provide: VIDEO_TRANSPORT, useValue: fakeTransport() },
        { provide: FilesDownloadTransport, useValue: fakeTransport() },
      ],
    });
    const service = TestBed.inject(DownloadManagerService);
    const create = vi.spyOn(service, 'createDownload').mockResolvedValue({} as DownloadTask);
    return { service, create, switchAccount: () => session++ };
  }

  const target = (mediaFileId: number) => ({ mediaId: 1, mediaFileId, title: 'T', posterUrl: null, type: 'series' });

  it('skips files already on device and asks the others at the wanted rung', async () => {
    const { service, create } = setup([{ mediaFileId: 1, status: 'ready' } as DownloadTask, { mediaFileId: 4, status: 'failed' } as DownloadTask]);
    const res = await service.createMany([target(1), target(2), target(4)], '1080p');
    expect(create.mock.calls.map((c) => [c[0], c[1]])).toEqual([[2, '1080p'], [4, '1080p']]);
    expect(res).toEqual({ started: 2, failed: 0, skipped: 1 });
  });

  it('never takes a second version of a title already on device', async () => {
    const { service, create } = setup([{ mediaId: 1, mediaFileId: 9, status: 'ready' } as DownloadTask]);
    expect(await service.createMany([target(1)], '720p')).toEqual({ started: 0, failed: 0, skipped: 1 });
    expect(create).not.toHaveBeenCalled();
  });

  it('counts a failing target and keeps going', async () => {
    const { service, create } = setup([]);
    create.mockRejectedValueOnce(new Error('x'));
    const res = await service.createMany([target(1), target(2)], '720p');
    expect(res).toEqual({ started: 1, failed: 1, skipped: 0 });
  });

  it('stops once another account signs in', async () => {
    const { service, create, switchAccount } = setup([]);
    create.mockImplementationOnce(async () => (switchAccount(), {} as DownloadTask));
    const res = await service.createMany([target(1), target(2)], '720p');
    expect(res).toEqual({ started: 1, failed: 0, skipped: 0 });
  });

  it('stops before the next target once stop() turns true', async () => {
    const { service, create } = setup([]);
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
