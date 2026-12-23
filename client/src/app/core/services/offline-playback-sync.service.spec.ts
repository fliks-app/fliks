import { computed, provideZonelessChangeDetection, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { Subject } from 'rxjs';
import { OfflinePlaybackSyncService } from './offline-playback-sync.service';
import { StreamingApiService } from './api/streaming-api.service';
import { NetworkService } from './network.service';
import { StorageScopeService } from './storage-scope.service';
import { AppResumeService } from './app-resume.service';
import { AutoDownloadService } from './auto-download.service';
import type { DownloadTask } from './download-cache.service';

/** Resolve every already-queued microtask, including chained flush passes. */
const settle = () => new Promise<void>((r) => setTimeout(r, 0));

function setup(opts: { online?: boolean } = {}) {
  const online = signal(opts.online ?? false);
  const updatePlaybackState = vi.fn(async () => ({}));
  const resume$ = new Subject<void>();
  const reconcile = vi.fn(async () => {});
  localStorage.clear();

  TestBed.resetTestingModule();
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      { provide: StreamingApiService, useValue: { updatePlaybackState } },
      { provide: NetworkService, useValue: { isOnline: online } },
      { provide: StorageScopeService, useValue: { scope: () => 'srv::1', suffix: () => 'srv::1', canPersist: () => true } },
      { provide: AppResumeService, useValue: { resume$ } },
      { provide: AutoDownloadService, useValue: { reconcile } },
    ],
  });
  const svc = TestBed.inject(OfflinePlaybackSyncService);
  return { svc, online, updatePlaybackState, reconcile };
}

const update = (positionSeconds: number) => ({
  mediaId: 7,
  mediaFileId: 70,
  positionSeconds,
  durationSeconds: 1000,
});

describe('OfflinePlaybackSyncService', () => {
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
});
