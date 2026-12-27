import { TestBed } from '@angular/core/testing';
import { TranslateService } from '@ngx-translate/core';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { Media, MediaService } from './api/media.service';
import { DeviceLibraryService } from './device-library.service';
import { PlaybackQueueService } from './playback-queue.service';
import { PlayerSettingsService } from './player-settings.service';
import { ToastService } from './toast.service';

const series = {
  id: 1,
  type: 'series',
  title: 'T',
  seasons: [{ seasonNumber: 1, episodes: [{ id: 10, episodeNumber: 1 }, { id: 11, episodeNumber: 2 }] }],
  files: [{ id: 5, episodeId: 10 }, { id: 6, episodeId: 11 }],
} as unknown as Media;

function setup(downloads: unknown[] = []) {
  const media = { getOne: vi.fn(async (id: number) => (id === 1 ? series : ({ id, files: [] } as unknown as Media))) };
  const toast = { error: vi.fn() };
  TestBed.configureTestingModule({
    providers: [
      { provide: MediaService, useValue: media },
      { provide: ToastService, useValue: toast },
      { provide: TranslateService, useValue: { instant: (k: string) => k } },
      { provide: DeviceLibraryService, useValue: { episodeQueue: () => downloads } },
      { provide: PlayerSettingsService, useValue: { settings: () => ({ autoPlayNext: true }) } },
    ],
  });
  return { queue: TestBed.inject(PlaybackQueueService), media, toast };
}

const episode = (episodeId: number) => ({ mediaId: 1, episodeId });
const playlist = { source: 'playlist' as const, sourceId: 3, autoplay: false };

describe('PlaybackQueueService', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('builds the series context of a started episode without a mounted player', async () => {
    const { queue } = setup();
    await queue.itemStartsUnloaded(episode(10), () => true);
    expect(queue.upNextFor(episode(10))?.episodeId).toBe(11);
    expect(queue.upNextFor(episode(11))).toBeNull();
    expect(queue.autoplayNext()).toBe(true);
  });

  it('drops the answer of an item that no longer plays', async () => {
    const { queue } = setup();
    await queue.itemStartsUnloaded(episode(10), () => false);
    expect(queue.active()).toBe(false);
  });

  it('keeps a playlist that holds the started item, and replaces one that does not', () => {
    const { queue } = setup();
    queue.start([{ mediaId: 2, title: 'a' }, { ...episode(10), title: 'b' }], 0, playlist);
    queue.itemStarts(episode(10), series);
    expect([queue.source(), queue.index()]).toEqual(['playlist', 1]);
    expect(queue.autoplayNext()).toBe(false);
    queue.itemStarts(episode(11), series);
    expect([queue.source(), queue.index()]).toEqual(['series', 1]);
  });

  it('keeps a party programme whatever starts', () => {
    const { queue } = setup();
    queue.start([{ mediaId: 2, title: 'a' }], -1, { source: 'party', sourceId: 3, autoplay: false });
    queue.itemStarts(episode(10), series);
    expect(queue.source()).toBe('party');
  });

  it('builds the series context from the downloads when the server gave no record', () => {
    const rows = [{ ...episode(10), title: 'a' }, { ...episode(11), title: 'b' }];
    const { queue } = setup(rows);
    queue.itemStarts(episode(10), null, false);
    expect(queue.upNext()?.episodeId).toBe(11);
    queue.itemStarts(episode(10), null, true);
    expect(queue.active()).toBe(false);
  });

  it('opens on a launch: only the context the launcher named survives', () => {
    const { queue } = setup();
    queue.start([{ mediaId: 2, title: 'a' }, { mediaId: 4, title: 'b' }], 0, playlist);
    queue.open({ mediaId: 4 }, { playlistId: 3 });
    expect(queue.index()).toBe(1);
    queue.open({ mediaId: 4 });
    expect(queue.active()).toBe(false);
  });

  it('skips the rows with no playable file, and says so when none is left', async () => {
    const { queue, toast } = setup();
    queue.start([{ mediaId: 2, title: 'a' }, { mediaId: 9, title: 'gone' }, { ...episode(11), title: 'b' }], 0, playlist);
    expect(await queue.nextPlayable()).toMatchObject({ index: 2, mediaFileId: 6 });
    expect(queue.index()).toBe(0);
    expect(toast.error).not.toHaveBeenCalled();

    queue.start([{ mediaId: 2, title: 'a' }, { mediaId: 9, title: 'gone' }], 0, playlist);
    expect(await queue.nextPlayable()).toBeNull();
    expect(toast.error).toHaveBeenCalledWith('player.next_unavailable');
  });
});
