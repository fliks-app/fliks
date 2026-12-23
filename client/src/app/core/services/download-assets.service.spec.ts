import { TestBed } from '@angular/core/testing';
import { TranslateService } from '@ngx-translate/core';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { DownloadAssetsService } from './download-assets.service';
import { StreamingApiService } from './api/streaming-api.service';
import { SubtitlesApiService } from './api/subtitles-api.service';
import { MediaService } from './api/media.service';
import { DownloadCacheService, type DownloadTask } from './download-cache.service';
import { BrowserDeviceProfileService } from './browser-device-profile.service';
import type { EngineTraits } from './engine-traits';
import { AppSettingsService } from './app-settings.service';
import { ImageCacheService } from './image-cache.service';
import { ImageUrls } from '../pipes/resolve-url.pipe';
import { VIDEO_TRANSPORT } from './download-transport/video-transport';
import { AuthService } from './auth.service';
import { NetworkService } from './network.service';
import { OfflinePlaybackSyncService } from './offline-playback-sync.service';

/** Runs the fetch of task 5 over `rows`; returns the task, the subtitle URLs fetched and the keys dropped. */
async function fetchAssets(rows: object[], opts: { traits?: EngineTraits; onStore?: () => void; previews?: boolean; fails?: Set<string>; oldServer?: boolean; timelineFails?: boolean; store?: Promise<void>; state?: object; played?: boolean } = {}) {
  const record = vi.fn();
  const hasThumbnails = vi.fn(async () => !!opts.previews);
  const getTimeline = vi.fn(async () => {
    if (opts.timelineFails) throw new Error('500');
    return { markers: { intro: { startSeconds: 1, endSeconds: 8 } }, chapters: [] };
  });
  const ensureStreamToken = vi.fn(async () => 't');
  let saved = [{ id: 5, mediaId: 1, mediaFileId: 9 }] as unknown as DownloadTask[];
  const fetched: string[] = [];
  const deleted: string[] = [];
  const sidecars = {
    save: async (url: string, key: string) => {
      if (key.startsWith('sprite')) return true;
      fetched.push(url);
      opts.onStore?.();
      await opts.store;
      return !opts.fails?.has(url);
    },
    remove: async (key: string) => void deleted.push(key),
  };
  TestBed.configureTestingModule({
    providers: [
      { provide: VIDEO_TRANSPORT, useValue: { sidecars } },
      { provide: AuthService, useValue: { ensureStreamToken } },
      { provide: OfflinePlaybackSyncService, useValue: { record, resumePositionFor: () => (opts.played ? {} : null) } },
      { provide: NetworkService, useValue: { reach: () => 'online' } },
      {
        provide: StreamingApiService,
        useValue: {
          getEmbeddedSubtitleUrl: (_: number, i: number) => `emb-${i}.vtt`,
          getEmbeddedSubtitleDownloadUrl: (_: number, i: number) => `emb-${i}/download`,
          getSubtitleUrl: (_: number, id: number) => `ext-${id}.vtt`,
          getSubtitleDownloadUrl: (_: number, id: number) => `ext-${id}/download`,
          getThumbnailMetadataUrl: (id: number) => `thumbs-${id}.json`,
          getThumbnailSpriteUrl: (id: number) => `thumbs-${id}.jpg`,
          hasThumbnails,
          getPlaybackState: async () => opts.state ?? null,
          hasTimeline: async () => !opts.oldServer,
          getTimeline,
        },
      },
      { provide: SubtitlesApiService, useValue: { getForMedia: () => Promise.resolve(rows) } },
      { provide: MediaService, useValue: { getOne: () => Promise.resolve({ files: [{ id: 9, streamInfo: { durationSeconds: 600 } }] }) } },
      {
        provide: DownloadCacheService,
        useValue: { load: () => saved, save: (t: DownloadTask[]) => (saved = t), drop: () => (saved = []) },
      },
      { provide: BrowserDeviceProfileService, useValue: { engineTraits: () => opts.traits ?? { supportsAbr: true } } },
      { provide: TranslateService, useValue: { instant: (k: string) => k, currentLang: () => 'en', fallbackLang: () => 'en' } },
      { provide: AppSettingsService, useValue: { showSubtitleFormat: () => false } },
      { provide: ImageCacheService, useValue: { prefetch: () => Promise.resolve(), pin: vi.fn(), unpin: vi.fn() } },
      { provide: ImageUrls, useValue: { resolve: (u: string) => u } },
    ],
  });
  const service = TestBed.inject(DownloadAssetsService);
  const getOne = vi.spyOn(TestBed.inject(MediaService), 'getOne');
  await service.fetch(5);
  return { record, getOne, service, task: saved[0], stored: saved[0]?.offlineSubtitles ?? [], fetched, deleted, current: () => saved[0], hasThumbnails, getTimeline, ensureStreamToken };
}

describe('DownloadAssetsService', () => {
  afterEach(() => TestBed.resetTestingModule());

  // A title removed from the server keeps its copy: no "not found" toast for it.
  it('looks the title up without reporting a failure', async () => {
    const { getOne } = await fetchAssets([]);
    expect(getOne).toHaveBeenCalledWith(expect.anything(), { silent: true });
  });

  it('fetches again only what an earlier pass missed', async () => {
    const rows = [1, 2].map((id) => ({ id, mediaFileId: 9, language: 'en', relativePath: 'a.srt', streamIndex: null, codec: 'subrip' }));
    const fails = new Set(['ext-2.vtt']);
    const { service, fetched, current } = await fetchAssets(rows, { fails });
    expect(current().subtitlesComplete).toBeUndefined();

    fails.clear();
    fetched.length = 0;
    await service.fetch(5);
    expect(fetched).toEqual(['ext-2.vtt']);
    expect(current().offlineSubtitles?.map((s) => s.key)).toEqual(['sub-9-1', 'sub-9-2']);
    expect(current().subtitlesComplete).toBe(true);
  });

  it('records the length of a file whose download opened no session', async () => {
    expect((await fetchAssets([])).task.durationS).toBe(600);
  });

  it('fills the timeline once and asks a file without previews once per launch', async () => {
    const { service, current, hasThumbnails, getTimeline } = await fetchAssets([]);
    expect(current().offlineMarkers?.intro?.endSeconds).toBe(8);
    expect(current().chapters).toEqual([]);
    await service.fetch(5);
    expect(hasThumbnails).toHaveBeenCalledTimes(1);
    expect(getTimeline).toHaveBeenCalledTimes(1);
  });

  it('sends nothing again, mint included, to a server without the timeline route', async () => {
    const { service, getTimeline, ensureStreamToken } = await fetchAssets([], { oldServer: true });
    await service.fetch(5);
    expect(ensureStreamToken).toHaveBeenCalledTimes(1);
    expect(getTimeline).not.toHaveBeenCalled();
  });

  it('ends a run only once every file has settled', async () => {
    let release!: () => void;
    const store = new Promise<void>((r) => (release = r));
    const rows = [{ id: 40, mediaFileId: 9, language: 'en', relativePath: 'a.srt', streamIndex: null, codec: 'subrip' }];
    let ended = false;
    const run = fetchAssets(rows, { timelineFails: true, store }).then((r) => ((ended = true), r));
    await new Promise((r) => setTimeout(r));
    expect(ended).toBe(false);
    release();
    expect((await run).current().subtitlesComplete).toBe(true);
  });

  it('records the seek previews of a file that has them', async () => {
    expect((await fetchAssets([], { previews: true })).task.spriteKey).toBe('sprite-9');
    TestBed.resetTestingModule();
    expect((await fetchAssets([])).task.spriteKey).toBeUndefined();
  });

  const bitmaps = [
    { id: 50, mediaFileId: 9, language: 'fr', relativePath: null, streamIndex: 4, codec: 'hdmv_pgs_subtitle' },
    { id: 51, mediaFileId: 9, language: 'fr', relativePath: 'a.sup', streamIndex: null, codec: 'hdmv_pgs_subtitle' },
    { id: 52, mediaFileId: 9, language: 'fr', relativePath: 'a.idx', streamIndex: null, codec: 'dvd_subtitle' },
  ];

  it('records each subtitle\'s online id and descriptors, so offline playback ranks and labels it like online', async () => {
    const { stored } = await fetchAssets([
      { id: 40, mediaFileId: 9, language: 'en', relativePath: 'a.srt', streamIndex: null, codec: 'subrip' },
      { id: 41, mediaFileId: 9, language: 'en', relativePath: null, streamIndex: 3, codec: 'subrip', forced: true },
    ]);

    expect(stored.map((s) => s.trackKey)).toEqual(['ext-40', 'emb-3']);
    expect(stored[1]).toMatchObject({ forced: true, hearingImpaired: false, codec: 'subrip' });
  });

  it('fetches text tracks before bitmap ones', async () => {
    const text = { id: 40, mediaFileId: 9, language: 'en', relativePath: 'a.srt', streamIndex: null, codec: 'subrip' };
    const { fetched } = await fetchAssets([bitmaps[0], text], { traits: { supportsAbr: false, sideloadsImageSubtitles: true } });

    expect(fetched).toEqual(['ext-40.vtt', 'emb-4/download']);
  });

  it('stops and drops the file it just stored when the download is deleted meanwhile', async () => {
    let cache!: DownloadCacheService;
    const { fetched, deleted } = await fetchAssets(
      bitmaps,
      {
        traits: { supportsAbr: false, sideloadsImageSubtitles: true },
        onStore: () => (cache ??= TestBed.inject(DownloadCacheService), (cache as any).drop()),
      },
    );

    expect(fetched).toEqual(['emb-4/download']);
    expect(deleted).toEqual(['sub-9-50']);
  });

  it('keeps bitmap tracks as files of their own where the engine loads one, VobSub pairs aside', async () => {
    const { stored, fetched } = await fetchAssets(bitmaps, { traits: { supportsAbr: false, sideloadsImageSubtitles: true } });

    expect(fetched).toEqual(['emb-4/download', 'ext-51/download']);
    expect(stored.map((s) => s.trackKey)).toEqual(['emb-4', 'ext-51']);
  });

  it('skips bitmap tracks where the engine only draws them from the container', async () => {
    const { stored, fetched } = await fetchAssets(bitmaps, { traits: { supportsAbr: true, supportsImageSubtitles: true } });

    expect(fetched).toEqual([]);
    expect(stored).toEqual([]);
  });

  it("takes the server's position for a title never played here, and leaves the others", async () => {
    const state = { positionSeconds: 600, durationSeconds: 2700, completed: false, lastPlayedAt: '2026-01-02T00:00:00Z' };
    const expected = { mediaId: 1, mediaFileId: 9, positionSeconds: 600, durationSeconds: 2700, updatedAt: Date.parse('2026-01-02') };
    expect((await fetchAssets([], { state })).record).toHaveBeenCalledWith(expect.objectContaining(expected));
    for (const opts of [{ state, played: true }, { state: { ...state, completed: true } }]) {
      TestBed.resetTestingModule();
      expect((await fetchAssets([], opts)).record).not.toHaveBeenCalled();
    }
  });
});
