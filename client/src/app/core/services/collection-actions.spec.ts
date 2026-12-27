import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { describe, expect, it, vi } from 'vitest';
import { AddToPlaylistService } from './add-to-playlist.service';
import { injectCollectionActions } from './collection-actions';
import { ServerVersionService } from './server-version.service';
import { WatchQueueService } from './watch-queue.service';

function setup(supported = true) {
  const queue = { offered: signal(true), add: vi.fn() };
  const playlists = { open: vi.fn() };
  TestBed.resetTestingModule();
  TestBed.configureTestingModule({
    providers: [
      { provide: WatchQueueService, useValue: queue },
      { provide: AddToPlaylistService, useValue: playlists },
      { provide: ServerVersionService, useValue: { supports: () => supported } },
    ],
  });
  return { actions: TestBed.runInInjectionContext(() => injectCollectionActions()), queue, playlists };
}

describe('collection actions', () => {
  it('adds the whole collection to the queue or to a list, with stable rows', () => {
    const { actions, queue, playlists } = setup();
    expect(actions(4)).toBe(actions(4));
    for (const a of actions(4)) a.run();
    expect(queue.add).toHaveBeenCalledWith({ collectionId: 4 });
    expect(playlists.open).toHaveBeenCalledWith({ collectionId: 4 });
  });

  it('keeps only the list where the queue is not offered, nothing on an older server', () => {
    const { actions, queue } = setup();
    queue.offered.set(false);
    expect(actions(4).map((a) => a.labelKey)).toEqual(['media_detail.add_to_list']);
    expect(setup(false).actions(4)).toEqual([]);
  });
});
