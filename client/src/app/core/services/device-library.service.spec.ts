import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { afterEach, describe, expect, it } from 'vitest';
import { DeviceLibraryService } from './device-library.service';
import { DownloadCacheService, type DownloadTask } from './download-cache.service';
import { DownloadManagerService } from './download-manager.service';
import { OfflinePlaybackSyncService } from './offline-playback-sync.service';
import type { ShowGroup } from './downloads-grouping';

const dl = (id: number, over: Partial<DownloadTask>): DownloadTask =>
  ({ id, mediaId: 7, mediaFileId: id, status: 'ready', media: { title: 'A series' }, ...over }) as DownloadTask;

function setup(tasks: DownloadTask[], watched: number[] = []) {
  TestBed.configureTestingModule({
    providers: [
      { provide: DownloadCacheService, useValue: { load: () => tasks } },
      { provide: DownloadManagerService, useValue: { tasks: signal(tasks) } },
      { provide: OfflinePlaybackSyncService, useValue: { progressFor: (t: DownloadTask) => ({ watched: watched.includes(t.id) }) } },
    ],
  });
  return TestBed.inject(DeviceLibraryService);
}

describe('DeviceLibraryService', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('orders the ready episodes of a series, old labels included, without specials', () => {
    const items = setup([
      dl(3, { episodeId: 21, seasonNumber: 2, episodeNumber: 1 }),
      dl(2, { episodeId: 13, episodeLabel: 'S01E03 Second' }),
      dl(1, { episodeId: 11, seasonNumber: 1, episodeNumber: 1, episodeLabel: 'S01E01 First' }),
      dl(4, { episodeId: 12, seasonNumber: 1, episodeNumber: 2, status: 'downloading' }),
      dl(5, { episodeId: 90, seasonNumber: 0, episodeNumber: 1 }),
      dl(6, { mediaId: 8, episodeId: 31, seasonNumber: 1, episodeNumber: 1 }),
    ]).episodeQueue(7);
    expect(items.map((i) => [i.episodeId, i.mediaFileId])).toEqual([[11, 1], [13, 2], [21, 3]]);
    expect(items[1]).toMatchObject({ mediaId: 7, title: 'A series', episodeTitle: 'S1:E3 - Second' });
  });

  it('puts next the first finished episode after the last watched one', () => {
    const tasks = [dl(1, {}), dl(2, {}), dl(3, { status: 'downloading' }), dl(4, {})];
    const show = { tasks } as ShowGroup;
    expect(setup(tasks).nextUp(show)?.id).toBe(1);
    TestBed.resetTestingModule();
    expect(setup(tasks, [2]).nextUp(show)?.id).toBe(4);
    TestBed.resetTestingModule();
    expect(setup(tasks, [4]).nextUp(show)).toBeNull();
  });
});
