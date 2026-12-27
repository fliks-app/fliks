import { HttpErrorResponse } from '@angular/common/http';
import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { TranslateService } from '@ngx-translate/core';
import { Subject } from 'rxjs';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { PlaylistsApiService } from './api/playlists-api.service';
import { AppResumeService } from './app-resume.service';
import { AuthService } from './auth.service';
import { MediaStartService } from './media-start.service';
import { NetworkService } from './network.service';
import { PlaybackSession } from './playback/playback-session';
import { RemoteService } from './remote.service';
import { ServerVersionService } from './server-version.service';
import { SseService } from './sse.service';
import { ToastService } from './toast.service';
import { TvService } from './tv.service';
import { WatchQueueService } from './watch-queue.service';

const QUEUE = { id: 7, queue: 'video' };

function setup(over: { supported?: boolean; owner?: string; tv?: boolean; playing?: boolean } = {}) {
  let lists: unknown[] = [{ id: 1 }];
  const api = {
    list: vi.fn(async () => lists),
    items: vi.fn(async () => [{ itemId: 100 }]),
    create: vi.fn(async () => {
      lists = [{ id: 1 }, QUEUE];
      return QUEUE;
    }),
    addItem: vi.fn(async () => ({ added: 1 })),
  };
  const events = new Subject<{ type: string; playlistId: number }>();
  const toast = { success: vi.fn(), info: vi.fn(), error: vi.fn() };
  const playRow = vi.fn();
  TestBed.configureTestingModule({
    providers: [
      { provide: PlaylistsApiService, useValue: api },
      { provide: AuthService, useValue: { user: signal({ id: 1 }) } },
      { provide: NetworkService, useValue: { isOnline: signal(true) } },
      { provide: RemoteService, useValue: { observedTarget: signal(over.owner ? { ownerUsername: over.owner } : null) } },
      { provide: ServerVersionService, useValue: { supports: () => over.supported ?? true } },
      { provide: SseService, useValue: { on: () => events } },
      { provide: AppResumeService, useValue: { resume$: new Subject<void>() } },
      { provide: ToastService, useValue: toast },
      { provide: TvService, useValue: { isTv: () => over.tv ?? false } },
      { provide: PlaybackSession, useValue: { output: () => (over.playing ? { snapshot: () => ({}) } : null) } },
      { provide: MediaStartService, useValue: { playRow } },
      { provide: TranslateService, useValue: { instant: (k: string) => k } },
    ],
  });
  const queue = TestBed.inject(WatchQueueService);
  TestBed.tick();
  return { queue, api, events, toast, playRow, setLists: (next: unknown[]) => (lists = next) };
}

describe('WatchQueueService', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('creates the queue on the first add only, and reads its rows', async () => {
    const { queue, api, toast } = setup();
    await queue.add({ mediaId: 3 });
    await queue.add({ episodeId: 4 });
    expect(api.create).toHaveBeenCalledOnce();
    expect(api.addItem).toHaveBeenCalledTimes(2);
    expect(queue.playlist()?.id).toBe(7);
    expect(queue.rows()).toHaveLength(1);
    expect(toast.success.mock.calls[0][0]).toBe('queue.added');
  });

  it('offers to play the head of the queue, not on TV nor over a video', async () => {
    const idle = setup();
    await idle.queue.add({ mediaId: 3 });
    idle.toast.success.mock.calls[0][2].run();
    expect(idle.playRow).toHaveBeenCalledWith({ itemId: 100 });

    for (const over of [{ tv: true }, { playing: true }]) {
      TestBed.resetTestingModule();
      const h = setup(over);
      await h.queue.add({ mediaId: 3 });
      expect(h.toast.success.mock.calls[0]).toHaveLength(2);
    }
  });

  it('says a title is already queued, whether the server refuses it or skips it', async () => {
    const { queue, api, toast } = setup();
    api.addItem.mockRejectedValueOnce(new HttpErrorResponse({ status: 400, error: { message: 'errors.media_already_in_playlist' } }));
    await queue.add({ mediaId: 3 });
    api.addItem.mockResolvedValueOnce({ added: 0 });
    await queue.add({ seasonId: 3 });
    expect(toast.info.mock.calls).toEqual([['queue.already'], ['queue.already']]);
    expect(toast.error).not.toHaveBeenCalled();
  });

  it('refetches on an event for the queue or for an id it does not know, not for another playlist', async () => {
    const { queue, api, events, setLists } = setup();
    await vi.waitFor(() => expect(api.list).toHaveBeenCalledTimes(1));
    events.next({ type: 'playlist.changed', playlistId: 1 });
    expect(api.list).toHaveBeenCalledTimes(1);
    // Another device's first add.
    setLists([{ id: 1 }, QUEUE]);
    events.next({ type: 'playlist.changed', playlistId: 7 });
    await vi.waitFor(() => expect(queue.rows()).toHaveLength(1));
    events.next({ type: 'playlist.changed', playlistId: 7 });
    await vi.waitFor(() => expect(api.list).toHaveBeenCalledTimes(3));
  });

  it('asks nothing of a server without the queue', async () => {
    const { queue, api } = setup({ supported: false });
    await queue.refresh();
    expect(api.list).not.toHaveBeenCalled();
    expect(queue.offered()).toBe(false);
  });

  it('is not offered while a device of another account is selected', () => {
    expect(setup({ owner: 'bob' }).queue.offered()).toBe(false);
  });
});
