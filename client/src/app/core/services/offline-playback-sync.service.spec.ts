import { computed, provideZonelessChangeDetection, signal, untracked } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { Subject } from 'rxjs';
import { OfflinePlaybackSyncService } from './offline-playback-sync.service';
import { AccountStreamingApi, StreamingApiService } from './api/streaming-api.service';
import { NetworkService } from './network.service';
import { StorageScopeService } from './storage-scope.service';
import { AppResumeService } from './app-resume.service';
import { AutoDownloadService } from './auto-download.service';
import { ClockService } from './party/clock.service';
import { DownloadCacheService, type DownloadTask } from './download-cache.service';
import { PlaybackAccess, type PlaybackSource } from './playback/playback-access';

/** Resolve every already-queued microtask, including chained flush passes. */
const settle = () => new Promise<void>((r) => setTimeout(r, 0));

function setup(opts: { online?: boolean; downloads?: Partial<DownloadTask>[]; watching?: object[] } = {}) {
  const online = signal(opts.online ?? false);
  const updatePlaybackState = vi.fn(async () => ({}));
  const getContinueWatching = vi.fn(async () => opts.watching ?? []);
  const getPlaybackState = vi.fn(async (..._a: unknown[]): Promise<object | null> => null);
  const resume$ = new Subject<void>();
  const reconcile = vi.fn(async () => {});
  const account = signal('srv::1');
  /** How far the server's clock is ahead of this device's. */
  const skew = { ms: 0 };
  localStorage.clear();

  TestBed.resetTestingModule();
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      { provide: AccountStreamingApi, useExisting: StreamingApiService },
      { provide: StreamingApiService, useValue: { updatePlaybackState, getContinueWatching, getPlaybackState } },
      { provide: DownloadCacheService, useValue: { load: () => opts.downloads ?? [] } },
      { provide: NetworkService, useValue: { isOnline: online } },
      { provide: StorageScopeService, useValue: { scope: account, suffix: () => untracked(account), canPersist: () => true } },
      { provide: AppResumeService, useValue: { resume$ } },
      { provide: AutoDownloadService, useValue: { reconcile } },
      { provide: ClockService, useValue: { serverNow: () => Date.now() + skew.ms, sync: vi.fn() } },
    ],
  });
  const svc = TestBed.inject(OfflinePlaybackSyncService);
  return { svc, online, account, skew, updatePlaybackState, getContinueWatching, getPlaybackState, reconcile };
}

const update = (positionSeconds: number) => ({
  mediaId: 7,
  mediaFileId: 70,
  positionSeconds,
  durationSeconds: 1000,
});

const elsewhere = (positionSeconds: number, lastPlayedAt: string, mediaId = 7) =>
  ({ mediaId, mediaFileId: 70, episodeId: null, positionSeconds, durationSeconds: 1000, lastPlayedAt });
const downloads = [{ mediaId: 7, status: 'ready' as const }];

describe('OfflinePlaybackSyncService', () => {
  it('takes where a download never played here was left, and nothing for other titles', async () => {
    const { svc } = setup({ downloads, watching: [elsewhere(600, '2026-01-02'), elsewhere(50, '2026-01-02', 8)] });
    await svc.pullResumePoints();
    expect(svc.resumePositionFor(7)?.positionSeconds).toBe(600);
    expect(svc.resumePositionFor(8)).toBeNull();
    expect(svc.pending()).toEqual([]);
  });

  it('moves to a title continued elsewhere since, not to an older position', async () => {
    const { svc } = setup({ downloads, watching: [elsewhere(600, '2026-01-02')] });
    svc.record({ ...update(100), updatedAt: Date.parse('2026-01-01') });
    await svc.pullResumePoints();
    expect(svc.resumePositionFor(7)?.positionSeconds).toBe(600);
    svc.record({ ...update(900), updatedAt: Date.parse('2026-01-03') });
    await svc.pullResumePoints();
    expect(svc.resumePositionFor(7)?.positionSeconds).toBe(900);
  });

  it('never replaces a position still queued', async () => {
    const { svc } = setup({ downloads, watching: [elsewhere(600, '2999-01-01')] });
    svc.queue(update(120));
    await svc.pullResumePoints();
    expect(svc.resumePositionFor(7)?.positionSeconds).toBe(120);
    expect(svc.pending()).toHaveLength(1);
  });

  it('dates positions in server time, so a late device clock does not lose them', () => {
    const { svc, skew } = setup();
    skew.ms = 30 * 60_000;
    svc.record({ ...update(100), updatedAt: Date.now() + skew.ms - 5 * 60_000 });
    svc.queue(update(300));
    expect(svc.resumePositionFor(7)?.positionSeconds).toBe(300);
    expect(svc.pending()[0].updatedAt).toBeGreaterThanOrEqual(Date.now() + skew.ms - 1000);
  });

  it('keeps a newer position over an older read that failed late', () => {
    const { svc } = setup();
    const before = Date.now() - 20_000;
    svc.record(update(3000));
    svc.queue({ ...update(100), updatedAt: before });
    expect(svc.pending()).toEqual([]);
    expect(svc.resumePositionFor(7)?.positionSeconds).toBe(3000);
  });

  it('lets a position dated by a fast clock be replaced', () => {
    const { svc } = setup();
    svc.record({ ...update(100), updatedAt: Date.now() + 3600_000 });
    svc.queue(update(300));
    expect(svc.resumePositionFor(7)?.positionSeconds).toBe(300);
  });

  it('reads them on reconnection, once the queue is sent', async () => {
    const { online, svc, updatePlaybackState, getContinueWatching } = setup({ downloads });
    svc.queue(update(10));
    online.set(true);
    await settle();
    expect(getContinueWatching).toHaveBeenCalledTimes(1);
    expect(updatePlaybackState.mock.invocationCallOrder[0]).toBeLessThan(getContinueWatching.mock.invocationCallOrder[0]);
  });

  it('stops sending once the account changes, and keeps each queue its own', async () => {
    const { svc, account, updatePlaybackState } = setup();
    svc.queue(update(10));
    svc.queue({ ...update(20), mediaId: 8 });
    let answer!: () => void;
    updatePlaybackState.mockImplementationOnce(() => new Promise((r) => (answer = () => r({}))));
    const flushed = svc.flush();
    account.set('srv::2');
    expect(svc.pending()).toEqual([]);
    answer();
    await flushed;
    expect(updatePlaybackState).toHaveBeenCalledTimes(1);
    expect(localStorage.getItem('fliks.offline.pendingPlayback.srv::2')).toBeNull();
    account.set('srv::1');
    expect(svc.pending().map((p) => p.mediaId)).toEqual([8]);
  });

  it('writes a save that ends after a switch under the account that made it', async () => {
    const { svc, online, account, updatePlaybackState } = setup();
    const owner = svc.owner();
    account.set('srv::2');
    online.set(true);
    svc.queue(update(30), owner);
    await settle();
    expect(svc.pending()).toEqual([]);
    expect(svc.resumePositionFor(7)).toBeNull();
    expect(updatePlaybackState).not.toHaveBeenCalled();
    online.set(false);
    account.set('srv::1');
    expect(svc.pending().map((p) => p.positionSeconds)).toEqual([30]);
    expect(svc.resumePositionFor(7)?.positionSeconds).toBe(30);
  });

  it('sends nothing for a save queued under the account that was left', async () => {
    const { svc, account, updatePlaybackState } = setup({ online: true });
    await settle();
    const owner = svc.owner();
    account.set('srv::2');
    await settle();
    svc.queue(update(20), svc.owner(), false);
    svc.queue(update(30), owner);
    await settle();
    expect(updatePlaybackState).not.toHaveBeenCalled();
  });

  it('keeps the newer resume point when an earlier save is accepted late', () => {
    const { svc } = setup();
    svc.record({ ...update(50), updatedAt: 2000 });
    svc.record({ ...update(10), updatedAt: 1000 });
    expect(svc.resumePositionFor(7)?.positionSeconds).toBe(50);
  });

  it('drops resume points read for the account that was left', async () => {
    const { svc, account, getContinueWatching } = setup({ downloads });
    let answer!: (items: object[]) => void;
    getContinueWatching.mockImplementationOnce(() => new Promise((r) => (answer = r)));
    const pulled = svc.pullResumePoints();
    account.set('srv::2');
    answer([elsewhere(600, '2026-01-02')]);
    await pulled;
    expect(svc.resumePositionFor(7)).toBeNull();
  });

  it('reads the last positions from storage once, however many rows ask', () => {
    const { svc } = setup();
    svc.record(update(100));
    const read = vi.spyOn(Storage.prototype, 'getItem');
    for (let i = 0; i < 50; i++) svc.progressFor({ mediaId: 7 } as DownloadTask);
    expect(read).not.toHaveBeenCalled();
    read.mockRestore();
  });

  it('serves the queued position while it is still unsynced', () => {
    const { svc } = setup();
    svc.queue(update(120));
    expect(svc.queuedPositionFor(7)?.positionSeconds).toBe(120);
  });

  it('overlays the queue on a server progress list', () => {
    const { svc } = setup();
    svc.queue(update(500));
    const [row] = svc.overlayProgress([
      {
        mediaId: 7,
        episodeId: null,
        positionSeconds: 10,
        durationSeconds: 1000,
        progressPercent: 1,
      },
    ]);
    expect(row.positionSeconds).toBe(500);
    expect(row.progressPercent).toBe(50);
  });

  it('keeps the resume point after the queue has drained', async () => {
    const { svc, online, reconcile } = setup();
    svc.queue(update(300));
    online.set(true);
    await settle();
    expect(svc.queuedPositionFor(7)).toBeNull();
    expect(svc.resumePositionFor(7)?.positionSeconds).toBe(300);
    expect(reconcile).toHaveBeenCalledWith('offline-sync');
  });

  it('stops the pass at the first failure instead of walking the queue into it', async () => {
    const { svc, online, updatePlaybackState, reconcile } = setup();
    updatePlaybackState.mockRejectedValue({ status: 0 });
    svc.queue(update(10));
    svc.queue({ ...update(20), mediaId: 8 });
    online.set(true);
    await settle();
    expect(updatePlaybackState).toHaveBeenCalledTimes(1);
    expect(svc.pending()).toHaveLength(2);
    expect(reconcile).not.toHaveBeenCalled();
  });

  it('does not drop a position queued while its own PUT was in flight', async () => {
    const { svc, online } = setup({ online: true });
    let release!: () => void;
    const api = TestBed.inject(StreamingApiService) as unknown as {
      updatePlaybackState: ReturnType<typeof vi.fn>;
    };
    api.updatePlaybackState.mockImplementation(
      () => new Promise((r) => (release = () => r({}))),
    );

    svc.queue(update(100));
    await settle();
    // Newer position recorded before the first one is acknowledged.
    svc.queue(update(400));
    release();
    await settle();

    expect(svc.resumePositionFor(7)?.positionSeconds).toBe(400);
    expect(online()).toBe(true);
  });

  it('keeps one entry per book item and replays a text beat with its locator', async () => {
    const { svc, online, updatePlaybackState } = setup();
    const beat = (itemId: number, extra?: Record<string, unknown>) => ({ ...update(0), itemId, extra });
    svc.queue(beat(1, { progression: 0.4, locator: { href: 'c1' } }));
    svc.queue(beat(2));
    svc.queue(beat(1, { progression: 0.5, locator: { href: 'c2' } }));
    expect(svc.pending().map((p) => p.itemId)).toEqual([2, 1]);
    expect(svc.resumePositionFor(7, undefined, 1)?.extra).toEqual({ progression: 0.5, locator: { href: 'c2' } });
    expect(svc.resumePositionFor(7)).toBeNull();
    online.set(true);
    await settle();
    expect(updatePlaybackState).toHaveBeenCalledWith(7, expect.objectContaining({ itemId: 1, progression: 0.5, locator: { href: 'c2' }, positionSeconds: 0 }));
    expect(svc.pending()).toEqual([]);
  });

  it('reads where a download was left, on each new position', () => {
    const { svc } = setup();
    const task = { mediaId: 7, durationS: 1000 } as DownloadTask;
    const progress = computed(() => svc.progressFor(task));
    expect(progress()).toEqual({ positionS: 0, percent: 0, watched: false });
    svc.record({ ...update(250), durationSeconds: 0 });
    expect(progress()).toMatchObject({ positionS: 250, percent: 25, watched: false });
    svc.record(update(990));
    expect(progress().watched).toBe(true);
  });

  it('drops an older queued position once a newer one is recorded', () => {
    const { svc } = setup();
    svc.queue({ ...update(0), itemId: 3, extra: { progression: 0.1 } });
    svc.record({ ...update(0), itemId: 3, extra: { progression: 0.9 } });
    expect(svc.queuedPositionFor(7, undefined, 3)).toBeNull();
    expect(svc.resumePositionFor(7, undefined, 3)?.extra).toEqual({ progression: 0.9 });
  });

  it('drops an entry the server refuses and still sends the rest', async () => {
    const { svc, online, updatePlaybackState } = setup();
    vi.spyOn(console, 'warn').mockImplementation(() => {});
    updatePlaybackState.mockRejectedValueOnce({ status: 422 });
    svc.queue({ ...update(10), mediaId: 1 });
    svc.queue({ ...update(20), mediaId: 2 });
    online.set(true);
    await settle();
    expect(updatePlaybackState).toHaveBeenCalledTimes(2);
    expect(svc.pending()).toEqual([]);
  });

  it('keeps the queue on a server error', async () => {
    const { svc, online, updatePlaybackState } = setup();
    updatePlaybackState.mockRejectedValue({ status: 503 });
    svc.queue(update(10));
    online.set(true);
    await settle();
    expect(svc.pending()).toHaveLength(1);
  });
});

describe('OfflinePlaybackSyncService watched items', () => {
  it('sends the watched write before a later beat of the same item', async () => {
    const { svc, online, updatePlaybackState } = setup();
    svc.queue(update(1000));
    svc.queue(update(850));
    online.set(true);
    await svc.flush();
    expect(updatePlaybackState.mock.calls.map((c: any[]) => c[1].positionSeconds)).toEqual([1000, 850]);
    expect(svc.pending()).toEqual([]);
  });
});

describe('OfflinePlaybackSyncService, an unsent "watched"', () => {
  it('survives a later position the server accepted', () => {
    const { svc } = setup();
    svc.queue(update(1000));
    svc.queue(update(20));
    svc.record(update(30));
    expect(svc.queuedPositionFor(7)?.watchedAt).toBeDefined();
  });

  it('is owed until the queue has drained', async () => {
    const { svc, online, updatePlaybackState } = setup();
    svc.queue(update(1000));
    updatePlaybackState.mockRejectedValueOnce({ status: 500 });
    online.set(true);
    await svc.flush();
    expect(svc.owesWatched(7)).toBe(true);
    await svc.flush();
    expect(svc.owesWatched(7)).toBe(false);
  });

  it('is dated by the server when sent as it is made', async () => {
    const { svc, updatePlaybackState } = setup({ online: true });
    svc.queue(update(1000));
    await settle();
    expect(updatePlaybackState).toHaveBeenCalledExactlyOnceWith(7, expect.objectContaining({ playedAt: undefined }));
  });
});

describe('OfflinePlaybackSyncService, an entry the server answers with an error', () => {
  it('stays queued and lets the ones behind it through', async () => {
    const { svc, online, updatePlaybackState } = setup();
    updatePlaybackState.mockRejectedValueOnce({ status: 403 });
    svc.queue({ ...update(10), mediaId: 1 });
    svc.queue(update(1000));
    online.set(true);
    await svc.flush();
    expect(svc.owesWatched(7)).toBe(false);
    expect(svc.pending().map((p) => p.mediaId)).toEqual([1]);
  });

  describe('downloaded books', () => {
    const book = (itemId: number) => ({ mediaId: 3, mediaFileId: 300, status: 'ready' as const, book: { itemId } as never });
    const at = (progression: number, lastPlayedAt: string) =>
      ({ mediaFileId: 300, positionSeconds: 0, durationSeconds: null, progression, locator: { p: progression }, lastPlayedAt });
    const extra = (svc: OfflinePlaybackSyncService) => svc.resumePositionFor(3, undefined, 30)?.extra;

    it('takes where each one was left, with the date of the server', async () => {
      const { svc, getPlaybackState } = setup({ downloads: [book(30)] });
      getPlaybackState.mockResolvedValue(at(0.6, '2026-01-02'));
      await svc.pullResumePoints();
      expect(getPlaybackState).toHaveBeenCalledWith(3, undefined, 30, { silent: true });
      expect(svc.resumePositionFor(3, undefined, 30)?.updatedAt).toBe(Date.parse('2026-01-02'));
      expect(extra(svc)).toEqual({ progression: 0.6, locator: { p: 0.6 } });
      expect(svc.pending()).toEqual([]);
    });

    it('leaves a page read on this device since', async () => {
      const { svc, getPlaybackState } = setup({ downloads: [book(30)] });
      svc.record({ mediaId: 3, mediaFileId: 300, itemId: 30, positionSeconds: 0, durationSeconds: 0, extra: { progression: 0.8 }, updatedAt: Date.parse('2026-01-03') });
      getPlaybackState.mockResolvedValue(at(0.6, '2026-01-02'));
      await svc.pullResumePoints();
      expect(extra(svc)).toEqual({ progression: 0.8 });
    });

    it('asks one book at a time, and not again at the next reconnection', async () => {
      const { svc, getPlaybackState } = setup({ downloads: [book(30), book(31)] });
      let answer!: () => void;
      getPlaybackState.mockImplementationOnce(() => new Promise((r) => (answer = () => r(null))));
      const pulled = svc.pullResumePoints();
      await settle();
      expect(getPlaybackState).toHaveBeenCalledTimes(1);
      answer();
      await pulled;
      await svc.pullResumePoints();
      expect(getPlaybackState).toHaveBeenCalledTimes(2);
    });

    it('stops at the first one the server does not answer', async () => {
      const { svc, getPlaybackState } = setup({ downloads: [book(30), book(31)] });
      getPlaybackState.mockRejectedValue({ status: 0 });
      await svc.pullResumePoints();
      expect(getPlaybackState).toHaveBeenCalledTimes(1);
    });

    it('asks again for one the server did not answer', async () => {
      const { svc, getPlaybackState } = setup({ downloads: [book(30)] });
      getPlaybackState.mockRejectedValueOnce({ status: 0 }).mockResolvedValueOnce(at(0.6, '2026-01-02'));
      await svc.pullResumePoints();
      await svc.pullResumePoints();
      expect(extra(svc)).toMatchObject({ progression: 0.6 });
    });

    it('goes on to the next book after one the server fails on', async () => {
      const { svc, getPlaybackState } = setup({ downloads: [book(30), book(31)] });
      getPlaybackState.mockRejectedValueOnce({ status: 500 });
      await svc.pullResumePoints();
      expect(getPlaybackState).toHaveBeenCalledTimes(2);
    });

    it('records nothing answered after an account switch', async () => {
      const { svc, account, getPlaybackState } = setup({ downloads: [book(30)] });
      getPlaybackState.mockImplementationOnce(async () => (account.set('srv::2'), at(0.6, '2026-01-02')));
      await svc.pullResumePoints();
      expect(extra(svc)).toBeUndefined();
    });
  });
});

describe('OfflinePlaybackSyncService, a source without history', () => {
  it('keeps nothing, reads nothing back and sends nothing', async () => {
    const { svc, online, updatePlaybackState } = setup();
    svc.queue(update(100));
    await TestBed.inject(PlaybackAccess).use({ allows: () => ({ history: false, downloads: false, remote: false, sync: false, qoe: false, queue: false, marks: false }) } as unknown as PlaybackSource);
    expect(svc.queuedPositionFor(7)).toBeNull();
    svc.queue(update(300));
    online.set(true);
    await svc.flush();
    expect(updatePlaybackState).not.toHaveBeenCalled();
    expect(svc.pending().map((p) => p.positionSeconds)).toEqual([100]);
  });

  it('sends what it owes once a source with history is back', async () => {
    const { svc, updatePlaybackState } = setup({ online: true });
    const players = TestBed.inject(PlaybackAccess);
    const account = players.current();
    await players.use({ allows: () => ({ history: false }) } as unknown as PlaybackSource);
    TestBed.tick();
    svc.queue(update(100), 'srv::1');
    await players.use(account);
    TestBed.tick();
    await vi.waitFor(() => expect(updatePlaybackState).toHaveBeenCalled());
  });
});
