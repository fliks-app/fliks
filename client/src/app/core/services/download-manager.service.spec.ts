import { Subject } from 'rxjs';
import { TestBed } from '@angular/core/testing';
import { TranslateService } from '@ngx-translate/core';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { DownloadManagerService, pickRung } from './download-manager.service';
import { PushService } from './push.service';
import { StreamingApiService } from './api/streaming-api.service';
import { SubtitlesApiService } from './api/subtitles-api.service';
import { MediaService } from './api/media.service';
import { OfflineStorageService } from './offline-storage.service';
import { DownloadCacheService, DownloadTask } from './download-cache.service';
import { DownloadNotificationService } from './download-notification.service';
import { AuthService } from './auth.service';
import { BrowserDeviceProfileService } from './browser-device-profile.service';
import type { EngineTraits } from './engine-traits';
import { AppSettingsService } from './app-settings.service';
import { DownloadSettingsService } from './download-settings.service';
import { ImageCacheService } from './image-cache.service';
import { ServerConfigService } from './server-config.service';
import { NetworkService } from './network.service';

const source = { width: 1920, height: 1080, crop: { x: 0, y: 140, width: 1920, height: 800 } };

async function download(pi: object): Promise<DownloadTask> {
  let saved: DownloadTask[] = [];
  TestBed.configureTestingModule({
    providers: [
      DownloadManagerService,
      {
        provide: StreamingApiService,
        useValue: { getPlaybackInfo: () => Promise.resolve(pi), resolveDownloadUrl: () => 'https://x/master.m3u8' },
      },
      { provide: SubtitlesApiService, useValue: {} },
      { provide: MediaService, useValue: {} },
      { provide: OfflineStorageService, useValue: {} },
      { provide: DownloadCacheService, useValue: { load: () => saved, save: (t: DownloadTask[]) => (saved = t) } },
      { provide: DownloadNotificationService, useValue: { nativeEvents: new Subject(), startDownload: vi.fn() } },
      { provide: AuthService, useValue: { ensureStreamToken: () => Promise.resolve(), playbackTokenFor: () => 't' } },
      { provide: BrowserDeviceProfileService, useValue: { getProfile: () => ({}) } },
      { provide: TranslateService, useValue: { instant: (k: string) => k } },
      { provide: AppSettingsService, useValue: {} },
      { provide: ImageCacheService, useValue: { pin: vi.fn(), unpin: vi.fn() } },
      { provide: DownloadSettingsService, useValue: {} },
      { provide: ServerConfigService, useValue: { isNative: false } },
      { provide: NetworkService, useValue: { isOnline: () => false } },
      { provide: PushService, useValue: { askInContext: vi.fn() } },
    ],
  });
  const service = TestBed.inject(DownloadManagerService);
  vi.spyOn(service as any, 'enqueueWeb').mockImplementation(() => {});
  await service.createDownload(1, '1080p', 'Title');
  return saved[0];
}

describe('DownloadManagerService, offline crop metadata', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('persists the rectangle and source size for a copy stream', async () => {
    const task = await download({ videoCopyStream: true, source });
    expect(task.offlineCrop).toEqual({
      x: 0, y: 140, width: 1920, height: 800, sourceWidth: 1920, sourceHeight: 1080,
    });
  });

  it('persists nothing for a re-encode, the server already cropped it', async () => {
    const task = await download({ videoCopyStream: false, source });
    expect(task.offlineCrop).toBeUndefined();
  });
});

describe('DownloadManagerService, offline subtitle identity', () => {
  afterEach(() => TestBed.resetTestingModule());

  /** Runs the subtitle pre-download of task 5 over `rows`; returns the stored entries and the URLs fetched. */
  async function preDownload(rows: object[], traits: EngineTraits = { supportsAbr: true }, onStore = () => {}) {
    let saved = [{ id: 5, mediaId: 1, mediaFileId: 9 }] as unknown as DownloadTask[];
    const fetched: string[] = [];
    const deleted: string[] = [];
    TestBed.configureTestingModule({
      providers: [
        DownloadManagerService,
        {
          provide: StreamingApiService,
          useValue: {
            getEmbeddedSubtitleUrl: (_: number, i: number) => `emb-${i}.vtt`,
            getEmbeddedSubtitleDownloadUrl: (_: number, i: number) => `emb-${i}/download`,
            getSubtitleUrl: (_: number, id: number) => `ext-${id}.vtt`,
            getSubtitleDownloadUrl: (_: number, id: number) => `ext-${id}/download`,
          },
        },
        { provide: SubtitlesApiService, useValue: { getForMedia: () => Promise.resolve(rows) } },
        { provide: MediaService, useValue: { getOne: () => Promise.resolve({ files: [] }) } },
        {
          provide: OfflineStorageService,
          useValue: {
            downloadSmallFile: (url: string) => (fetched.push(url), onStore(), Promise.resolve(true)),
            deleteSmallFile: (key: string) => (deleted.push(key), Promise.resolve()),
          },
        },
        {
          provide: DownloadCacheService,
          useValue: { load: () => saved, save: (t: DownloadTask[]) => (saved = t), drop: () => (saved = []) },
        },
        { provide: DownloadNotificationService, useValue: { nativeEvents: new Subject() } },
        { provide: AuthService, useValue: {} },
        { provide: BrowserDeviceProfileService, useValue: { engineTraits: () => traits } },
        { provide: TranslateService, useValue: { instant: (k: string) => k, currentLang: () => 'en', fallbackLang: () => 'en' } },
        { provide: AppSettingsService, useValue: { showSubtitleFormat: () => false } },
        { provide: ImageCacheService, useValue: { prefetch: () => Promise.resolve(), pin: vi.fn(), unpin: vi.fn() } },
        { provide: DownloadSettingsService, useValue: {} },
        { provide: ServerConfigService, useValue: { isNative: false } },
        { provide: NetworkService, useValue: { isOnline: () => false } },
        { provide: PushService, useValue: { askInContext: vi.fn() } },
      ],
    });
    await (TestBed.inject(DownloadManagerService) as any).preDownloadSubtitles(5);
    return { stored: saved[0]?.offlineSubtitles ?? [], fetched, deleted };
  }

  const bitmaps = [
    { id: 50, mediaFileId: 9, language: 'fr', relativePath: null, streamIndex: 4, codec: 'hdmv_pgs_subtitle' },
    { id: 51, mediaFileId: 9, language: 'fr', relativePath: 'a.sup', streamIndex: null, codec: 'hdmv_pgs_subtitle' },
    { id: 52, mediaFileId: 9, language: 'fr', relativePath: 'a.idx', streamIndex: null, codec: 'dvd_subtitle' },
  ];

  it('records each subtitle\'s online id and descriptors, so offline playback ranks and labels it like online', async () => {
    const { stored } = await preDownload([
      { id: 40, mediaFileId: 9, language: 'en', relativePath: 'a.srt', streamIndex: null, codec: 'subrip' },
      { id: 41, mediaFileId: 9, language: 'en', relativePath: null, streamIndex: 3, codec: 'subrip', forced: true },
    ]);

    expect(stored.map((s) => s.trackKey)).toEqual(['ext-40', 'emb-3']);
    expect(stored[1]).toMatchObject({ forced: true, hearingImpaired: false, codec: 'subrip' });
  });

  it('fetches text tracks before bitmap ones', async () => {
    const text = { id: 40, mediaFileId: 9, language: 'en', relativePath: 'a.srt', streamIndex: null, codec: 'subrip' };
    const { fetched } = await preDownload([bitmaps[0], text], { supportsAbr: false, sideloadsImageSubtitles: true });

    expect(fetched).toEqual(['ext-40.vtt', 'emb-4/download']);
  });

  it('stops and drops the file it just stored when the download is deleted meanwhile', async () => {
    let cache!: DownloadCacheService;
    const { fetched, deleted } = await preDownload(
      bitmaps,
      { supportsAbr: false, sideloadsImageSubtitles: true },
      () => (cache ??= TestBed.inject(DownloadCacheService), (cache as any).drop()),
    );

    expect(fetched).toEqual(['emb-4/download']);
    expect(deleted).toEqual(['sub-9-50']);
  });

  it('keeps bitmap tracks as files of their own where the engine loads one, VobSub pairs aside', async () => {
    const { stored, fetched } = await preDownload(bitmaps, { supportsAbr: false, sideloadsImageSubtitles: true });

    expect(fetched).toEqual(['emb-4/download', 'ext-51/download']);
    expect(stored.map((s) => s.trackKey)).toEqual(['emb-4', 'ext-51']);
  });

  it('skips bitmap tracks where the engine only draws them from the container', async () => {
    const { stored, fetched } = await preDownload(bitmaps, { supportsAbr: true, supportsImageSubtitles: true });

    expect(fetched).toEqual([]);
    expect(stored).toEqual([]);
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
        { provide: SubtitlesApiService, useValue: {} },
        { provide: MediaService, useValue: {} },
        { provide: OfflineStorageService, useValue: {} },
        { provide: DownloadCacheService, useValue: { load: () => onDevice } },
        { provide: DownloadNotificationService, useValue: { nativeEvents: new Subject() } },
        { provide: AuthService, useValue: {} },
        { provide: BrowserDeviceProfileService, useValue: {} },
        { provide: TranslateService, useValue: {} },
        { provide: AppSettingsService, useValue: {} },
        { provide: ImageCacheService, useValue: { pin: vi.fn(), unpin: vi.fn() } },
        { provide: DownloadSettingsService, useValue: {} },
        { provide: ServerConfigService, useValue: { isNative: false } },
        { provide: NetworkService, useValue: { isOnline: () => false } },
        { provide: PushService, useValue: { askInContext: vi.fn() } },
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
