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
import { ConfirmationService } from './confirmation.service';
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
    remove: vi.fn(async () => {
      lists = [{ id: 1 }];
    }),
  };
  const events = new Subject<{ type: string; playlistId: number }>();
  const toast = { success: vi.fn(), info: vi.fn(), error: vi.fn() };
  const playFirst = vi.fn();
  const connected = signal(false);
  const resume$ = new Subject<void>();
  const stopped = new Subject<{ targetId: string }>();
  const confirm = vi.fn(async () => true);
  const user = signal<{ id: number } | null>({ id: 1 });
  const online = signal(true);
  TestBed.configureTestingModule({
    providers: [
      { provide: PlaylistsApiService, useValue: api },
      { provide: AuthService, useValue: { user } },
      { provide: NetworkService, useValue: { isOnline: online } },
      { provide: RemoteService, useValue: { observedTarget: signal(over.owner ? { ownerUsername: over.owner } : null), targets: () => [{ targetId: 'theirs', ownerUsername: 'bob' }] } },
      { provide: ConfirmationService, useValue: { confirm } },
      { provide: ServerVersionService, useValue: { supports: () => over.supported ?? true } },
      { provide: SseService, useValue: { on: () => events, connected, stopped } },
      { provide: AppResumeService, useValue: { resume$ } },
      { provide: ToastService, useValue: toast },
      { provide: TvService, useValue: { isTv: () => over.tv ?? false } },
      { provide: PlaybackSession, useValue: { videoPlaying: () => !!over.playing } },
      { provide: MediaStartService, useValue: { playFirst } },
      { provide: TranslateService, useValue: { instant: (k: string) => k } },
    ],
  });
  const queue = TestBed.inject(WatchQueueService);
  TestBed.tick();
  return { queue, api, events, toast, playFirst, connected, stopped, confirm, resume$, user, online, setLists: (next: unknown[]) => (lists = next) };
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
    expect(idle.playFirst).toHaveBeenCalledWith([{ itemId: 100 }]);

    for (const over of [{ tv: true }, { playing: true }]) {
      TestBed.resetTestingModule();
      const h = setup(over);
      await h.queue.add({ mediaId: 3 });
      expect(h.toast.success.mock.calls[0]).toHaveLength(2);
    }
  });

  it('plays nothing from a toast once a video has started', async () => {
    const over = { playing: false };
    const h = setup(over);
    await h.queue.add({ mediaId: 3 });
    over.playing = true;
    h.toast.success.mock.calls[0][2].run();
    expect(h.playFirst).not.toHaveBeenCalled();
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

  it('says there is nothing to play when no added title has a file', async () => {
    const { queue, api, toast } = setup();
    api.addItem.mockResolvedValueOnce({ added: 0, playable: 0 } as any);
    await queue.add({ collectionId: 1 });
    expect(toast.info.mock.calls).toEqual([['queue.nothing']]);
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
    await vi.waitFor(() => expect(api.items).toHaveBeenCalledTimes(2));
    expect(api.list).toHaveBeenCalledTimes(2);
  });

  it('serves a write and its event with one read of the rows', async () => {
    const { queue, api, events } = setup();
    await queue.add({ mediaId: 3 });
    const [lists, items] = [api.list.mock.calls.length, api.items.mock.calls.length];
    const added = queue.add({ mediaId: 4 });
    events.next({ type: 'playlist.changed', playlistId: 7 });
    await added;
    expect([api.list.mock.calls.length, api.items.mock.calls.length]).toEqual([lists, items + 1]);
  });

  it('reads again on each stream connection, merged with the resume it raises', async () => {
    const { api, connected, resume$ } = setup();
    await vi.waitFor(() => expect(api.list).toHaveBeenCalledTimes(1));
    connected.set(true);
    await vi.waitFor(() => expect(api.list).toHaveBeenCalledTimes(2));
    connected.set(false);
    TestBed.tick();
    connected.set(true);
    TestBed.tick();
    resume$.next();
    await vi.waitFor(() => expect(api.list).toHaveBeenCalledTimes(3));
    expect(api.list).toHaveBeenCalledTimes(3);
  });

  it('drops an answer that lands after a logout, and reads the next account', async () => {
    const { queue, api, user, setLists } = setup();
    setLists([QUEUE]);
    let answer!: (rows: { itemId: number }[]) => void;
    api.items.mockImplementationOnce(() => new Promise((resolve) => (answer = resolve)));
    const read = queue.refresh();
    await vi.waitFor(() => expect(api.items).toHaveBeenCalled());
    user.set(null);
    TestBed.tick();
    answer([{ itemId: 1 }]);
    await read;
    expect(queue.playlist()).toBeNull();
    user.set({ id: 2 });
    TestBed.tick();
    await vi.waitFor(() => expect(queue.rows()).toHaveLength(1));
  });

  it('publishes a new list when a reorder fails, so the page drops its own order', async () => {
    const { queue, api } = setup();
    await queue.add({ mediaId: 3 });
    const before = queue.rows();
    api.items.mockRejectedValue(new Error('offline'));
    (api as Record<string, unknown>)['reorder'] = vi.fn(async () => Promise.reject(new Error('offline')));
    await queue.reorder([100]);
    expect(queue.rows()).not.toBe(before);
    expect(queue.rows()).toEqual(before);
  });

  it('rereads the rows when a playback stops, for their progress', async () => {
    const { queue, api, stopped } = setup();
    await queue.add({ mediaId: 3 });
    const reads = api.items.mock.calls.length;
    stopped.next({ targetId: 'theirs' });
    stopped.next({ targetId: 'mine' });
    await vi.waitFor(() => expect(api.items).toHaveBeenCalledTimes(reads + 1));
  });

  it('ignores a stop of another account', async () => {
    const { queue, api, stopped } = setup();
    await queue.add({ mediaId: 3 });
    const reads = api.items.mock.calls.length;
    stopped.next({ targetId: 'theirs' });
    await new Promise((resolve) => setTimeout(resolve, 150));
    expect(api.items).toHaveBeenCalledTimes(reads);
  });

  it('keeps the queue when the clear is declined', async () => {
    const { queue, api, confirm } = setup();
    await queue.add({ mediaId: 3 });
    confirm.mockResolvedValueOnce(false);
    expect(await queue.clear()).toBe(false);
    expect(api.remove).not.toHaveBeenCalled();
  });

  it('paints from the cache before the stream is up, and asks the network once it is', async () => {
    const { api, connected } = setup();
    await vi.waitFor(() => expect(api.list).toHaveBeenCalledWith({ known: true }));
    connected.set(true);
    await vi.waitFor(() => expect(api.list).toHaveBeenLastCalledWith({ force: true }));
  });

  it('is not offered offline', () => {
    const { queue, online } = setup();
    online.set(false);
    expect(queue.offered()).toBe(false);
  });

  it('empties as soon as a clear succeeds', async () => {
    const { queue } = setup();
    await queue.add({ mediaId: 3 });
    const cleared = queue.clear();
    await Promise.resolve();
    await Promise.resolve();
    expect([queue.playlist(), queue.rows()]).toEqual([null, []]);
    await cleared;
  });

  it('adds to a new queue when the known one was just cleared', async () => {
    const { queue, api, toast } = setup();
    await queue.add({ mediaId: 3 });
    api.addItem.mockRejectedValueOnce(new HttpErrorResponse({ status: 404 }));
    await queue.add({ mediaId: 4 });
    expect(api.create).toHaveBeenCalledTimes(2);
    expect(api.addItem).toHaveBeenCalledTimes(3);
    expect(toast.error).not.toHaveBeenCalled();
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
