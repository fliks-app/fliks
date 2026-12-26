import { Capacitor } from '@capacitor/core';
import { Subject } from 'rxjs';
import { TestBed } from '@angular/core/testing';
import { TranslateService } from '@ngx-translate/core';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { MusicTrackRequest } from './audio-player/music-queue';
import { DownloadManagerService } from './download-manager.service';
import { FilesDownloadTransport, type BookDownloadTarget } from './download-transport/files-download-transport';
import { VIDEO_TRANSPORT } from './download-transport/video-transport';
import { PushService } from './push.service';
import { StreamingApiService } from './api/streaming-api.service';
import { SubtitlesApiService } from './api/subtitles-api.service';
import { MediaService } from './api/media.service';
import { OfflineBookStoreService } from './offline-book-store.service';
import { DownloadCacheService, DownloadTask } from './download-cache.service';
import { DownloadNotificationService } from './download-notification.service';
import { AuthService } from './auth.service';
import { BrowserDeviceProfileService } from './browser-device-profile.service';
import { AppSettingsService } from './app-settings.service';
import { DownloadSettingsService } from './download-settings.service';
import { ImageCacheService } from './image-cache.service';
import { ServerConfigService } from './server-config.service';
import { NetworkService } from './network.service';
import { OfflinePlaybackSyncService } from './offline-playback-sync.service';
import { ImageUrls } from '../pipes/resolve-url.pipe';

const text: BookDownloadTarget = {
  mediaId: 3, itemId: 30, family: 'text', format: 'epub', fileIds: [300], title: 'Book', posterUrl: null,
};

function setup(initial: DownloadTask[] = [], opts: { wifiOnly?: boolean; connection?: string } = {}) {
  let saved = initial;
  const books = {
    storeEpub: vi.fn(async (..._a: unknown[]) => 1234),
    storeFile: vi.fn(async (..._a: unknown[]) => 50),
    remove: vi.fn(async (..._a: unknown[]) => undefined),
    has: vi.fn(async (..._a: unknown[]) => true),
  };
  const streaming = {
    getOriginalDownloadUrl: (id: number) => `/api/stream/${id}?download=1`,
    buildPlayUrl: ({ playUrl }: { playUrl: string }) => `${playUrl}?token=t`,
    getItemPlaybackInfo: vi.fn(async () => ({
      mediaFileId: 400, playMethod: 'DirectPlay', playUrl: '/api/stream/400/parts/0', contentType: 'audio/mpeg', durationSeconds: 30, sessionId: 'sid', chapters: [{ startSeconds: 0, endSeconds: 30 }],
      parts: [
        { index: 0, playUrl: '/api/stream/400/parts/0', offsetS: 0, durationS: 10 },
        { index: 1, playUrl: '/api/stream/400/parts/1', offsetS: 10, durationS: 20 },
      ],
    })),
    stopSession: vi.fn(async () => undefined),
  };
  TestBed.configureTestingModule({
    providers: [
      DownloadManagerService,
      { provide: StreamingApiService, useValue: streaming },
      { provide: SubtitlesApiService, useValue: {} },
      { provide: MediaService, useValue: {} },
      { provide: VIDEO_TRANSPORT, useValue: { events: new Subject(), reconcile: async () => async () => ({ kind: 'lost' }) } },
      { provide: OfflineBookStoreService, useValue: books },
      {
        provide: DownloadCacheService,
        useValue: {
          load: () => saved,
          allIds: () => new Set(saved.map((t) => t.id)),
          scopeSuffix: () => '',
          save: (t: DownloadTask[]) => (saved = t),
          remove: (id: number) => (saved = saved.filter((t) => t.id !== id)),
        },
      },
      { provide: DownloadNotificationService, useValue: { nativeEvents: new Subject(), setNotificationCopy: vi.fn(), dismissActivity: vi.fn(), removeDownload: vi.fn() } },
      { provide: AuthService, useValue: { ensureStreamToken: () => Promise.resolve(), mintDownloadToken: () => Promise.resolve(null), sessionEpoch: () => 0, isAuthenticated: () => false } },
      { provide: BrowserDeviceProfileService, useValue: { getProfile: () => ({}) } },
      { provide: TranslateService, useValue: { instant: (k: string) => k } },
      { provide: AppSettingsService, useValue: {} },
      { provide: ImageCacheService, useValue: { prefetch: () => Promise.resolve(), pin: vi.fn(), unpin: vi.fn() } },
      { provide: DownloadSettingsService, useValue: { maxConcurrent: () => 3, wifiOnly: () => !!opts.wifiOnly } },
      { provide: ServerConfigService, useValue: { isNative: false, resolveUrl: (u: string) => u } },
      { provide: ImageUrls, useValue: { resolve: (u: string) => u } },
      { provide: NetworkService, useValue: { isOnline: () => true, reach: () => 'online', linkChanges: () => 0, connectionType: () => opts.connection ?? 'unknown' } },
      { provide: PushService, useValue: { askInContext: vi.fn() } },
      { provide: OfflinePlaybackSyncService, useValue: { pullResumePoints: vi.fn() } },
    ],
  });
  const service = TestBed.inject(DownloadManagerService);
  const settled = () => new Promise<void>((r) => setTimeout(r, 0));
  return { service, books, streaming, saved: () => saved, settled };
}

const track = (itemId: number): MusicTrackRequest => ({
  itemId, mediaId: 7, title: `T${itemId}`, artists: 'A', albumTitle: 'Album', coverUrl: '/c.jpg', durationSeconds: 200, gain: null, peak: null, albumGain: null, albumPeak: null,
});

describe('DownloadManagerService, book downloads', () => {
  afterEach(() => {
    vi.restoreAllMocks();
    TestBed.resetTestingModule();
  });

  it('keeps an EPUB publication and marks the task ready with its size', async () => {
    const { service, books, saved, settled } = setup();
    await service.createBookDownload(text);
    await settled();
    expect(books.storeEpub).toHaveBeenCalledWith(30, expect.any(Function), expect.any(AbortSignal));
    expect(saved()[0]).toMatchObject({ status: 'ready', progress: 100, sizeBytes: 1234, mediaFileId: 300, quality: 'epub', media: { type: 'book' } });
    expect(saved().some((t) => t.book?.itemId === 30)).toBe(true);
  });

  it('stores each audio part under its own key and records the timeline', async () => {
    const { service, books, streaming, saved, settled } = setup();
    await service.createBookDownload({ ...text, itemId: 40, family: 'audio', format: 'm4b', fileIds: [400, 401] });
    await settled();
    expect(streaming.stopSession).toHaveBeenCalledWith('sid');
    expect(books.storeFile.mock.calls.map((c) => [c[1], c[2]])).toEqual([
      [`${saved()[0].id}-40-0.mp3`, '/api/stream/400/parts/0?token=t'],
      [`${saved()[0].id}-40-1.mp3`, '/api/stream/400/parts/1?token=t'],
    ]);
    expect(saved()[0].book).toMatchObject({
      durationSeconds: 30,
      files: [{ key: `${saved()[0].id}-40-0.mp3`, offsetS: 0, durationS: 10 }, { key: `${saved()[0].id}-40-1.mp3`, offsetS: 10, durationS: 20 }],
    });
    expect(saved()[0]).toMatchObject({ status: 'ready', sizeBytes: 100, mediaFileId: 400 });
  });

  it('keeps the original file of each track under one album and skips the ones already there', async () => {
    const { service, books, streaming, saved, settled } = setup();
    const first = await service.createTracks([track(1), track(2)]);
    await settled();
    const again = await service.createTracks([track(2), track(3)]);
    await settled();
    expect(first).toEqual({ started: 2, failed: 0, skipped: 0 });
    expect(again).toEqual({ started: 1, failed: 0, skipped: 1 });
    expect(streaming.stopSession).toHaveBeenCalledTimes(3);
    expect(books.storeFile.mock.calls[0][2]).toBe('/api/stream/400?download=1');
    expect(saved().map((t) => t.book?.itemId)).toEqual([1, 2, 3]);
    expect(saved()[0]).toMatchObject({
      status: 'ready', mediaId: 7, mediaFileId: 400, quality: 'original', episodeLabel: 'T1',
      media: { type: 'album', title: 'Album' },
      book: { family: 'audio', track: { itemId: 1 }, files: [{ offsetS: 0, durationS: 30 }] },
    });
  });

  it('replaces a failed track download instead of stacking a second one', async () => {
    const { service, saved, settled } = setup();
    await service.createTracks([track(1)]);
    await settled();
    saved()[0].status = 'failed';
    await service.createTracks([track(1)]);
    await settled();
    expect(saved()).toHaveLength(1);
    expect(saved()[0].status).toBe('ready');
  });

  it('flags a failed transfer and drops what was stored', async () => {
    const { service, books, saved, settled } = setup();
    books.storeEpub.mockRejectedValueOnce(new Error('quota'));
    vi.spyOn(console, 'error').mockImplementation(() => undefined);
    await service.createBookDownload(text);
    await settled();
    expect(saved()[0].status).toBe('failed');
    expect(books.remove).toHaveBeenCalled();
  });

  it('on start-up, holds the interrupted downloads for a new run, automatic ones included', async () => {
    const task = (id: number, auto: boolean): DownloadTask => ({
      id, mediaId: 3, mediaFileId: 300, quality: 'epub', status: 'downloading', progress: 40, createdAt: '', auto,
      book: { itemId: 30 + id, family: 'text' as const, format: 'epub', files: [{ key: '300', offsetS: 0, durationS: 0 }] },
    });
    const { service, saved, books } = setup([task(1, false), task(2, true)]);
    await (service as unknown as { recover(s: boolean): Promise<void> }).recover(true);
    expect(saved().map((t) => [t.id, t.status])).toEqual([[1, 'waiting_network'], [2, 'waiting_network']]);
    expect(books.remove).not.toHaveBeenCalled();
  });

  it('drops a ready download whose files are gone', async () => {
    const book = { itemId: 30, family: 'text' as const, format: 'epub', files: [{ key: '300', offsetS: 0, durationS: 0 }] };
    const { service, saved, books } = setup([
      { id: 1, mediaId: 3, mediaFileId: 300, quality: 'epub', status: 'ready', progress: 100, createdAt: '', book },
    ]);
    books.has.mockResolvedValueOnce(false);
    await (service as unknown as { recover(): Promise<void> }).recover();
    expect(saved()).toEqual([]);
  });

  it('refuses an audiobook the device would not play as is', async () => {
    const { service, streaming, saved } = setup();
    streaming.getItemPlaybackInfo.mockResolvedValueOnce({ playMethod: 'Transcode' } as never);
    await expect(service.createBookDownload({ ...text, family: 'audio', format: 'm4b' })).rejects.toThrow('books_work.offline_audio_unplayable');
    expect(saved()).toEqual([]);
  });

  it('refuses a book on a cellular link when downloads are Wi-Fi only', async () => {
    vi.spyOn(Capacitor, 'isNativePlatform').mockReturnValue(true);
    const { service, saved } = setup([], { wifiOnly: true, connection: 'cellular' });
    await expect(service.createBookDownload(text)).rejects.toThrow('books_work.offline_wifi_only');
    expect(saved()).toEqual([]);
  });

  it('deleting a running download aborts it and leaves nothing stored', async () => {
    const { service, books, saved, settled } = setup();
    books.storeEpub.mockImplementationOnce((...a: unknown[]) => new Promise<number>((_, reject) => (a[2] as AbortSignal).addEventListener('abort', () => reject(new Error('aborted')))));
    const task = await service.createBookDownload(text);
    await settled();
    await service.deleteDownload(task);
    await settled();
    expect(saved()).toEqual([]);
    expect(books.remove).toHaveBeenCalledTimes(2);
  });

  it('a deleted run that ends late never removes the files of a newer task for the same item', async () => {
    const { service, books, saved, settled } = setup();
    const audio = { ...text, itemId: 40, family: 'audio' as const, format: 'm4b', fileIds: [400] };
    let late!: () => void;
    books.storeFile.mockImplementationOnce(() => new Promise<number>((_, reject) => (late = () => reject(new Error('ended')))));
    vi.spyOn(console, 'error').mockImplementation(() => undefined);
    const first = await service.createBookDownload(audio);
    await settled();
    await service.deleteDownload(first);
    const second = await service.createBookDownload(audio);
    await settled();
    books.remove.mockClear();
    late();
    await settled();
    const removed = books.remove.mock.calls.flatMap((c) => (c[0] as { files: { key: string }[] }).files.map((f) => f.key));
    expect(removed.every((k) => k.startsWith(`${first.id}-`))).toBe(true);
    expect(removed.length).toBeGreaterThan(0);
    expect(saved().find((t) => t.id === second.id)?.book?.files[0].key).toBe(`${second.id}-40-0.mp3`);
  });

  it('starts a resumed run once the aborted one let go, and keeps its files', async () => {
    const { service, books, saved, settled } = setup();
    let finish!: () => void;
    // The native and desktop writes take no abort: the first run goes on after the pause.
    books.storeFile.mockImplementationOnce((...a: unknown[]) => new Promise<number>((ok) => (finish = () => ((a[3] as (p: number) => void)(1), ok(50)))));
    const task = await service.createBookDownload({ ...text, itemId: 40, family: 'audio', format: 'm4b', fileIds: [400] });
    await settled();
    await service.pauseDownload(task);
    await service.resumeDownload(saved()[0]);
    await service.pauseDownload(saved()[0]);
    expect(books.storeFile).toHaveBeenCalledTimes(1);
    await service.resumeDownload(saved()[0]);
    books.remove.mockClear();
    finish();
    await settled();
    await settled();
    // Two parts for the run that goes on, after the single one the aborted run had started.
    expect(books.storeFile).toHaveBeenCalledTimes(3);
    expect(books.remove).toHaveBeenCalledTimes(1);
    expect(books.remove.mock.invocationCallOrder[0]).toBeLessThan(books.storeFile.mock.invocationCallOrder[1]);
    expect(saved()[0].status).toBe('ready');
  });

  it('deleting a failed task keeps the EPUB a ready task of the same item still uses', async () => {
    const { service, books, settled } = setup();
    vi.spyOn(console, 'error').mockImplementation(() => undefined);
    books.storeEpub.mockRejectedValueOnce(new Error('network'));
    const failed = await service.createBookDownload(text);
    await settled();
    await service.createBookDownload(text);
    await settled();
    books.remove.mockClear();
    await service.deleteDownload(failed);
    expect(books.remove).not.toHaveBeenCalled();
  });

  const ready: DownloadTask = {
    id: 1, mediaId: 3, mediaFileId: 300, quality: 'epub', status: 'ready', progress: 100, createdAt: '',
    book: { itemId: 30, family: 'text', format: 'epub', files: [] } as unknown as DownloadTask['book'],
  };

  it('keeps a ready book when the device store cannot be read', async () => {
    const { service, books, saved } = setup([ready]);
    books.has.mockRejectedValue(new Error('closed'));
    await (service as unknown as { recover(): Promise<void> }).recover();
    expect(saved().map((t) => t.status)).toEqual(['ready']);
    expect(books.remove).not.toHaveBeenCalled();
  });

  it('a failed run keeps the EPUB a ready task of the same item uses', async () => {
    const { service, books, saved, settled } = setup([ready]);
    books.storeEpub.mockRejectedValue(new Error('boom'));
    vi.spyOn(console, 'error').mockImplementation(() => undefined);
    await service.retryDownload({ ...ready, id: 2, status: 'failed' });
    await settled();
    expect(saved().find((t) => t.id === 1)?.status).toBe('ready');
    expect(books.storeEpub).toHaveBeenCalled();
    expect(books.remove).not.toHaveBeenCalled();
  });

  it('keeps a downloaded audiobook whose files cannot be looked for', async () => {
    const audio: DownloadTask = { ...ready, book: { itemId: 30, family: 'audio', format: 'm4b', files: [{ key: '30-0' }] } as unknown as DownloadTask['book'] };
    const { service, books, saved } = setup([audio]);
    const store = Object.assign(Object.create(OfflineBookStoreService.prototype), {
      desktop: { fileUrl: () => Promise.reject(new Error('ipc')) },
      cache: { scopeSuffix: () => 's' },
    }) as OfflineBookStoreService;
    books.has.mockImplementation((...args) => store.has(args[0] as never));
    await (service as unknown as { recover(): Promise<void> }).recover();
    expect(saved().map((t) => t.status)).toEqual(['ready']);
    expect(books.remove).not.toHaveBeenCalled();
  });

  it('keeps a book asked for before a switch out of the next account list', async () => {
    const { service, books, saved } = setup();
    const cache = TestBed.inject(DownloadCacheService);
    const restore = vi.fn();
    cache.restore = restore;
    let account = 'a';
    cache.scopeSuffix = () => account;
    const describe_ = vi.spyOn(TestBed.inject(FilesDownloadTransport), 'describe');
    let answer!: (v: never) => void;
    describe_.mockImplementationOnce(() => new Promise((r) => (answer = r)));
    const asked = service.createBookDownload({ mediaId: 3, itemId: 30, title: 'T', posterUrl: null } as never);
    account = 'b';
    answer({ book: { itemId: 30, files: [] }, mediaFileId: 300 } as never);
    await asked;
    expect(saved()).toEqual([]);
    expect(restore).toHaveBeenCalledWith('a', expect.objectContaining({ mediaFileId: 300, status: 'failed' }));
    expect(books.storeEpub).not.toHaveBeenCalled();
  });

  it('asks where a book was left as it is downloaded', async () => {
    const { service } = setup();
    const pull = vi.mocked(TestBed.inject(OfflinePlaybackSyncService).pullResumePoints);
    pull.mockClear();
    await service.createBookDownload(text);
    expect(pull).toHaveBeenCalled();
  });
});
