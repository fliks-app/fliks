import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { TranslateService } from '@ngx-translate/core';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { Media, MediaService } from './api/media.service';
import { DeviceLibraryService } from './device-library.service';
import { NetworkService } from './network.service';
import { WatchQueueService } from './watch-queue.service';
import { PlaybackQueueService } from './playback-queue.service';
import { PartyService } from './party/party.service';
import { PlayerSettingsService } from './player-settings.service';
import { ToastService } from './toast.service';

const series = {
  id: 1,
  type: 'series',
  title: 'T',
  seasons: [{ seasonNumber: 1, episodes: [{ id: 10, episodeNumber: 1 }, { id: 11, episodeNumber: 2 }] }],
  files: [{ id: 5, episodeId: 10 }, { id: 6, episodeId: 11 }],
} as unknown as Media;

function setup(downloads: unknown[] = [], partyActive = true) {
  const media = { getOne: vi.fn(async (id: number) => (id === 1 ? series : ({ id, files: [] } as unknown as Media))) };
  const toast = { error: vi.fn() };
  const rows = signal<unknown[]>([]);
  const online = signal(true);
  const driven = signal(false);
  const remove = vi.fn();
  TestBed.configureTestingModule({
    providers: [
      { provide: MediaService, useValue: media },
      { provide: ToastService, useValue: toast },
      { provide: TranslateService, useValue: { instant: (k: string) => k } },
      { provide: DeviceLibraryService, useValue: { episodeQueue: () => downloads } },
      { provide: PartyService, useValue: { active: () => partyActive, drives: () => driven() } },
      { provide: NetworkService, useValue: { isOnline: online } },
      { provide: WatchQueueService, useValue: { rows, remove } },
      { provide: PlayerSettingsService, useValue: { settings: () => ({ autoPlayNext: true }) } },
    ],
  });
  return { queue: TestBed.inject(PlaybackQueueService), media, toast, rows, online, driven, remove };
}

const episode = (episodeId: number) => ({ mediaId: 1, episodeId });
const playlist = { source: 'playlist' as const, sourceId: 3, autoplay: false };

describe('PlaybackQueueService', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('builds the series context of a started episode without a mounted player', async () => {
    const { queue } = setup();
    await queue.itemStartsUnloaded(episode(10), () => true);
    expect(queue.upNext()?.episodeId).toBe(11);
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

  it('keeps a live party programme whatever starts', () => {
    const { queue } = setup();
    queue.start([{ mediaId: 2, title: 'a' }], -1, { source: 'party', sourceId: 3, autoplay: false });
    queue.itemStarts(episode(10), series);
    expect(queue.source()).toBe('party');
  });

  it('lets a finished party programme go once it no longer holds the item', () => {
    const { queue } = setup([], false);
    queue.start([{ mediaId: 2, title: 'a' }, { mediaId: 4, title: 'b' }], 0, { source: 'party', sourceId: 3, autoplay: false });
    queue.itemStarts({ mediaId: 4 }, null);
    expect([queue.source(), queue.index()]).toEqual(['party', 1]);
    queue.itemStarts(episode(10), series);
    expect(queue.source()).toBe('series');
  });

  it('says nothing follows while a list waits for its first item to start', () => {
    const { queue } = setup();
    queue.itemStarts(episode(10), series);
    queue.start([{ mediaId: 2, title: 'a' }, { mediaId: 4, title: 'b' }], 0, playlist);
    expect(queue.upNext()).toBeNull();
    queue.itemStarts({ mediaId: 2 }, null);
    expect(queue.upNext()?.mediaId).toBe(4);
  });

  it('walks past a title a programme repeats instead of jumping back to it', () => {
    const { queue } = setup([], false);
    const rows = [2, 4, 2, 9].map((mediaId) => ({ mediaId, title: 'r' }));
    queue.start(rows, 1, { source: 'party', sourceId: 3, autoplay: false });
    queue.itemStarts({ mediaId: 2 }, null);
    expect(queue.index()).toBe(2);
  });

  it('drops a series answer that arrives after another launch', async () => {
    const { queue } = setup();
    const lookup = queue.itemStartsUnloaded(episode(10), () => true);
    queue.start([{ mediaId: 2, title: 'a' }], 0, playlist);
    await lookup;
    expect(queue.source()).toBe('playlist');
  });

  it('puts the list back when the launch that changed it throws', async () => {
    const { queue } = setup();
    queue.itemStarts(episode(10), series);
    const failed = queue.launching(() => queue.clear(), () => Promise.reject(new Error('refused')));
    await expect(failed).rejects.toThrow('refused');
    expect(queue.upNext()?.episodeId).toBe(11);
  });

  it('tells a next that was taken over apart from one with nothing to play', async () => {
    const { queue, toast } = setup();
    queue.start([{ mediaId: 2, title: 'a' }, { mediaId: 9, title: 'gone' }], 0, playlist);
    const pending = queue.nextPlayable();
    queue.open({ mediaId: 5 });
    expect(await pending).toBe('superseded');
    expect(toast.error).not.toHaveBeenCalled();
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
    expect(await queue.nextPlayable()).toMatchObject({ item: { episodeId: 11 }, mediaFileId: 6 });
    expect(queue.index()).toBe(0);
    expect(toast.error).not.toHaveBeenCalled();

    queue.start([{ mediaId: 2, title: 'a' }, { mediaId: 9, title: 'gone' }], 0, playlist);
    expect(await queue.nextPlayable()).toBeNull();
    expect(toast.error).toHaveBeenCalledWith('player.next_unavailable');
  });
});

/** A row of the account queue: a film, or an episode of series `mediaId`. */
const queued = (itemId: number, mediaId: number, episodeId?: number) => ({
  itemId,
  media: { id: mediaId, title: 'q', fanartUrl: null },
  episode: episodeId ? { id: episodeId, episodeNumber: 1, season: { seasonNumber: 1 } } : null,
});

const threeEpisodes = {
  ...series,
  seasons: [{ seasonNumber: 1, episodes: [10, 11, 12].map((id, i) => ({ id, episodeNumber: i + 1 })) }],
  files: [10, 11, 12].map((episodeId) => ({ id: episodeId + 100, episodeId })),
} as unknown as Media;

describe('PlaybackQueueService with the account queue', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('plays the queue head after a film, once a row arrives', () => {
    const { queue, rows } = setup();
    queue.itemStarts({ mediaId: 2 }, null);
    expect(queue.upNext()).toBeNull();
    rows.set([queued(1, 4)]);
    expect(queue.upNext()).toMatchObject({ mediaId: 4, queueRow: 1 });
    expect(queue.autoplayNext()).toBe(true);
  });

  it('plays the queue over a series, then resumes it at the following episode', () => {
    const { queue, rows } = setup();
    queue.itemStarts(episode(10), threeEpisodes);
    rows.set([queued(1, 4)]);
    expect(queue.upNext()?.mediaId).toBe(4);

    queue.itemStarts({ mediaId: 4 }, null);
    expect([queue.source(), queue.onContext()]).toEqual(['series', false]);
    // Its row is removed as it finishes: the series still follows.
    rows.set([]);
    expect(queue.upNext()?.episodeId).toBe(11);
  });

  it('keeps the suspended series through a remount on the queue row', () => {
    const { queue, rows } = setup();
    queue.itemStarts(episode(10), threeEpisodes);
    rows.set([queued(1, 4)]);
    queue.open({ mediaId: 4 });
    queue.itemStarts({ mediaId: 4 }, null);
    rows.set([]);
    expect(queue.upNext()?.episodeId).toBe(11);
  });

  it('resumes a playlist after the queue', () => {
    const { queue, rows } = setup();
    queue.start([{ mediaId: 2, title: 'a' }, { mediaId: 6, title: 'b' }], 0, playlist);
    queue.itemStarts({ mediaId: 2 }, null);
    rows.set([queued(1, 4)]);
    queue.open({ mediaId: 4 }, { playlistId: 3 });
    queue.itemStarts({ mediaId: 4 }, null);
    expect([queue.source(), queue.upNext()?.mediaId]).toEqual(['playlist', 6]);
  });

  it('moves a series forward to a queued episode further ahead', () => {
    const { queue, rows } = setup();
    queue.itemStarts(episode(10), threeEpisodes);
    rows.set([queued(1, 1, 11)]);
    queue.itemStarts(episode(11), threeEpisodes);
    expect([queue.onContext(), queue.index()]).toEqual([true, 1]);
    rows.set([]);
    expect(queue.upNext()?.episodeId).toBe(12);
  });

  it('leaves the queue out while a party drives, and offline', () => {
    const { queue, rows, driven, online } = setup();
    queue.itemStarts(episode(10), series);
    rows.set([queued(1, 4)]);
    driven.set(true);
    expect(queue.upNext()?.episodeId).toBe(11);
    driven.set(false);
    online.set(false);
    expect(queue.upNext()?.episodeId).toBe(11);
  });

  it('keeps the context of a queued title whose row is already gone on a remount', () => {
    const { queue, rows } = setup();
    queue.itemStarts(episode(10), threeEpisodes);
    rows.set([queued(1, 4)]);
    queue.itemStarts({ mediaId: 4 }, null);
    rows.set([]);
    queue.open({ mediaId: 4 });
    queue.itemStarts({ mediaId: 4 }, null);
    expect(queue.upNext()?.episodeId).toBe(11);
  });

  it('keeps its position for a queued episode behind it', () => {
    const { queue, rows } = setup();
    queue.itemStarts(episode(11), threeEpisodes);
    rows.set([queued(1, 1, 10)]);
    queue.itemStarts(episode(10), threeEpisodes);
    expect([queue.onContext(), queue.index()]).toEqual([false, 1]);
  });

  it('forgets the context once the viewer closes the player', () => {
    const { queue, rows } = setup();
    queue.itemStarts(episode(10), threeEpisodes);
    queue.playerClosed();
    rows.set([queued(1, 4)]);
    queue.open({ mediaId: 4 });
    expect(queue.active()).toBe(false);
  });

  it('looks past a queue row with no playable file, with a word about it, once', async () => {
    const { queue, rows, toast } = setup();
    queue.itemStarts(episode(10), series);
    rows.set([queued(1, 9)]);
    expect(await queue.nextPlayable()).toMatchObject({ item: { episodeId: 11 } });
    expect(toast.error).toHaveBeenCalledOnce();
    expect(queue.upNext()?.episodeId).toBe(11);
  });

  it('puts a skipped row out of the rule before the load ends, and back if nothing loaded', () => {
    const { queue, rows, remove } = setup();
    const row = queued(1, 4);
    rows.set([row]);
    queue.itemStarts({ mediaId: 4 }, null);
    queue.leaving({ mediaId: 2 })(true);
    const failed = queue.leaving({ mediaId: 4 });
    expect(queue.upNext()).toBeNull();
    failed(false);
    queue.itemStarts({ mediaId: 8 }, null);
    expect(queue.waiting().map((r) => r.mediaId)).toEqual([4]);
    queue.leaving({ mediaId: 4 })(true);
    expect([queue.upNext(), remove.mock.calls]).toEqual([null, [[row, { silent: true }]]]);
  });

  it('hides a row the server says has no file, not one it did not answer for', async () => {
    const { queue, rows, media } = setup();
    queue.itemStarts(episode(10), series);
    rows.set([queued(1, 4)]);
    media.getOne.mockRejectedValueOnce({ status: 500 });
    await queue.nextPlayable();
    expect(queue.upNext()?.mediaId).toBe(4);
    media.getOne.mockRejectedValueOnce({ status: 404 });
    await queue.nextPlayable();
    expect(queue.upNext()?.episodeId).toBe(11);
  });

  it('moves a playlist past the next row once the queue has played it', () => {
    const { queue, rows } = setup();
    queue.start([{ mediaId: 2, title: 'a' }, { mediaId: 6, title: 'b' }, { mediaId: 7, title: 'c' }], 0, playlist);
    queue.itemStarts({ mediaId: 2 }, null);
    rows.set([queued(1, 6)]);
    queue.open({ mediaId: 6 });
    queue.itemStarts({ mediaId: 6 }, null);
    rows.set([]);
    queue.open({ mediaId: 6 });
    queue.itemStarts({ mediaId: 6 }, null);
    expect(queue.upNext()?.mediaId).toBe(7);
  });

  it('keeps a row left for another title listed, without chaining back to it until the player closes', () => {
    const { queue, rows } = setup();
    rows.set([queued(1, 4)]);
    queue.itemStarts({ mediaId: 4 }, null);
    queue.itemStarts({ mediaId: 8 }, null);
    expect([queue.upNext(), queue.waiting().map((r) => r.mediaId)]).toEqual([null, [4]]);
    queue.playerClosed();
    expect(queue.upNext()?.mediaId).toBe(4);
  });

  it('does not put a skipped row back once another title took over', () => {
    const { queue, rows } = setup();
    rows.set([queued(1, 4)]);
    queue.itemStarts({ mediaId: 4 }, null);
    const settle = queue.leaving({ mediaId: 4 });
    queue.itemStarts({ mediaId: 8 }, null);
    settle(false);
    expect(queue.waiting()).toEqual([]);
  });

  it('does not come back to the title the queue just played past a row with no file', async () => {
    const { queue, rows } = setup();
    const film = (mediaId: number, mediaFileId?: number) => ({ mediaId, mediaFileId, title: 'x' });
    queue.start([film(2, 20), film(9), film(6, 60), film(7, 70)], 0, playlist);
    queue.itemStarts({ mediaId: 2 }, null);
    rows.set([queued(1, 6)]);
    queue.itemStarts({ mediaId: 6 }, null);
    expect(await queue.nextPlayable()).toMatchObject({ item: { mediaId: 7 } });
  });
});
