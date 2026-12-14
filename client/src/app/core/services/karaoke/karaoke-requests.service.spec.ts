import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { TranslateService } from '@ngx-translate/core';
import { Subject } from 'rxjs';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { KaraokeApiService } from '../api/karaoke-api.service';
import type { KaraokeRequest } from '../api/karaoke.models';
import { LibrariesApiService } from '../api/libraries-api.service';
import { MusicApiService } from '../api/music-api.service';
import { RequestsService } from '../api/requests.service';
import { AudioPlayerService } from '../audio-player/audio-player.service';
import { AuthService } from '../auth.service';
import { PartyService } from '../party/party.service';
import { SseService } from '../sse.service';
import { ToastService } from '../toast.service';
import { KaraokeRequestsService } from './karaoke-requests.service';
import { KaraokeService } from './karaoke.service';

const row = (over: Partial<KaraokeRequest> = {}): KaraokeRequest => ({
  id: 1, partyId: null, itemId: null, mediaId: null, title: 'Song', artist: null, by: { userId: 1, username: 'me' }, state: 'searching', progress: null,
  error: null, warning: null, approvalId: null, source: { provider: 'deezer', externalId: 'x', title: 'Song' }, createdAt: '2026-12-12T10:00:00Z', ...over,
});

function setup(party: { id: number } | null = null, programme: object = {}, rows: KaraokeRequest[] = []) {
  const events = new Subject<{ type: string }>();
  const current = signal(party);
  const api = {
    createRequest: vi.fn(async (b: object) => row({ ...b } as Partial<KaraokeRequest>)),
    requests: vi.fn(async (_p?: number) => rows),
    cancelRequest: vi.fn(async () => undefined),
  };
  const player = { enqueueTracks: vi.fn() };
  const music = { trackRequests: vi.fn(async (ids: number[]) => ids.map((itemId) => ({ itemId }))) };
  const toast = { success: vi.fn(), warning: vi.fn() };
  const approve = vi.fn(async () => ({}));
  TestBed.configureTestingModule({
    providers: [
      { provide: KaraokeApiService, useValue: api },
      { provide: MusicApiService, useValue: music },
      { provide: LibrariesApiService, useValue: { listMine: vi.fn(async () => [{ id: 2, mediaTypes: ['album'], name: 'Music' }]) } },
      { provide: RequestsService, useValue: { approve } },
      { provide: AudioPlayerService, useValue: player },
      { provide: AuthService, useValue: { user: signal({ id: 1 }), hasPermission: () => true } },
      { provide: PartyService, useValue: { active: () => !!current(), party: () => current(), ...programme } },
      { provide: SseService, useValue: { karaokeEvents: events } },
      { provide: ToastService, useValue: toast },
      { provide: TranslateService, useValue: { instant: (k: string, p?: { title: string }) => (k.startsWith('karaoke.request.error.no_source') ? 'No source' : k.startsWith('karaoke.request.warning.') ? 'No lyrics' : `${k}${p?.title ?? ''}`) } },
      { provide: KaraokeService, useValue: { status: signal({ enabled: true }) } },
    ],
  });
  return { svc: TestBed.inject(KaraokeRequestsService), events, api, player, toast, approve, current };
}

describe('KaraokeRequestsService', () => {
  beforeEach(() => sessionStorage.clear());
  afterEach(() => vi.restoreAllMocks());

  it('lists the next programme rows with their singers, then the pending requests', async () => {
    const r = (itemId: number, title: string, addedBy: number) => ({ mediaId: 1, itemId, title, addedBy, hidden: false });
    const { svc } = setup({ id: 7 }, {
      isHost: () => true,
      item: () => ({ mediaId: 1, itemId: 1 }),
      programme: () => [r(1, 'Now', 5), r(2, 'Next', 6)],
      userName: (id: number) => (id === 6 ? 'Bo' : 'Ana'),
    });
    await svc.request({ itemId: 5 });
    svc.list.update((l) => l.map((x) => ({ ...x, partyId: 7, state: 'preparing' as const, progress: 30 })));
    expect(svc.upNext().map((x) => [x.title, x.singer])).toEqual([['Next', 'Bo'], ['Song', 'me']]);
  });

  it('sends the request with the party and lists it as pending', async () => {
    const { svc, api } = setup({ id: 7 });
    await svc.request({ itemId: 5 });
    svc.list.update((l) => l.map((r) => ({ ...r, itemId: 5, source: { itemId: 5 } })));
    expect(api.createRequest).toHaveBeenCalledWith({ itemId: 5, partyId: 7, libraryId: undefined });
    expect(svc.pending()).toHaveLength(1);
    expect(svc.activeFor({ itemId: 5 })).toBeDefined();
  });

  it('upserts the rows the event stream sends', () => {
    const { svc, events } = setup();
    events.next({ type: 'karaoke.request_changed', ...row({ state: 'downloading', progress: 10 }) } as never);
    events.next({ type: 'karaoke.request_changed', ...row({ state: 'downloading', progress: 40 }) } as never);
    expect(svc.list()).toHaveLength(1);
    expect(svc.list()[0].progress).toBe(40);
  });

  it('rereads on reconnect once loaded', async () => {
    const { svc, events, api } = setup();
    events.next({ type: 'sse.connected' });
    expect(api.requests).not.toHaveBeenCalled();
    await svc.refresh();
    events.next({ type: 'sse.connected' });
    expect(api.requests).toHaveBeenCalledTimes(2);
  });

  it('queues the track on this device when its own solo request is ready, once', async () => {
    const { svc, events, player, toast } = setup();
    await svc.request({ provider: 'deezer', externalId: 'x', title: 'Song' });
    const ready = { type: 'karaoke.request_changed', ...row({ state: 'ready', itemId: 9 }) } as never;
    events.next(ready);
    events.next(ready);
    await vi.waitFor(() => expect(player.enqueueTracks).toHaveBeenCalledWith([{ itemId: 9 }], 'last'));
    expect(player.enqueueTracks).toHaveBeenCalledTimes(1);
    expect(toast.success).toHaveBeenCalledTimes(1);
  });

  it('leaves the queue to the server in a party', async () => {
    const { svc, events, player, toast } = setup({ id: 7 });
    await svc.request({ itemId: 9 });
    events.next({ type: 'karaoke.request_changed', ...row({ state: 'ready', itemId: 9, partyId: 7 }) } as never);
    expect(toast.success).toHaveBeenCalled();
    expect(player.enqueueTracks).not.toHaveBeenCalled();
  });

  it('warns with a retry on a failure, and the retry sends a fresh request of the source', async () => {
    const { svc, events, toast, api } = setup();
    const failed = row({ state: 'failed', error: 'no_source' });
    events.next({ type: 'karaoke.request_changed', ...failed } as never);
    expect(toast.warning).toHaveBeenCalledWith('Song: No source', 8000, expect.objectContaining({ run: expect.any(Function) }));
    toast.warning.mock.calls[0][2].run();
    await vi.waitFor(() => expect(api.createRequest).toHaveBeenCalledWith(expect.objectContaining({ provider: 'deezer', externalId: 'x', libraryId: 2 })));
  });

  it('stays quiet about another user\'s request', () => {
    const { events, toast } = setup();
    events.next({ type: 'karaoke.request_changed', ...row({ state: 'ready', by: { userId: 2, username: 'Bo' } }) } as never);
    expect(toast.success).not.toHaveBeenCalled();
  });

  it('queues a stored solo request that got ready while offline, after a reload', async () => {
    sessionStorage.setItem('karaoke.requests.local', '[1]');
    const { player } = setup(null, {}, [row({ state: 'ready', itemId: 9 })]);
    await vi.waitFor(() => expect(player.enqueueTracks).toHaveBeenCalledWith([{ itemId: 9 }], 'last'));
  });

  it('does not queue on a device that did not create the request', async () => {
    const { svc, player } = setup(null, {}, [row({ state: 'ready', itemId: 9 })]);
    await svc.refresh();
    expect(player.enqueueTracks).not.toHaveBeenCalled();
  });

  it('keeps its list when the party reads 404', async () => {
    const { svc, api } = setup({ id: 7 }, {}, [row({ state: 'preparing' })]);
    await svc.refresh();
    api.requests.mockRejectedValueOnce({ status: 404 });
    await svc.refresh();
    expect(svc.list()).toHaveLength(1);
  });

  it('keeps an ended row over an older answer', async () => {
    const { svc, events } = setup();
    await svc.request({ provider: 'deezer', externalId: 'x', title: 'Song' });
    events.next({ type: 'karaoke.request_changed', ...row({ state: 'ready', itemId: 9 }) } as never);
    events.next({ type: 'karaoke.request_changed', ...row({ state: 'preparing' }) } as never);
    expect(svc.list()[0].state).toBe('ready');
  });

  it('warns about a missing part when ready', () => {
    const { events, toast } = setup();
    events.next({ type: 'karaoke.request_changed', ...row({ state: 'ready', warning: 'no_lyrics' }) } as never);
    expect(toast.warning).toHaveBeenCalledWith('karaoke.request.readySong No lyrics');
  });

  it('shows a percentage only when known, and cancels only its own requests', () => {
    const { svc } = setup();
    expect(svc.stateLabel(row({ state: 'downloading', progress: null }))).toBe('karaoke.request.state.downloading');
    expect(svc.stateLabel(row({ state: 'downloading', progress: 40 }))).toBe('karaoke.request.state.downloading 40 %');
    expect(svc.canCancel(row())).toBe(true);
    expect(svc.canCancel(row({ by: { userId: 2, username: 'Bo' } }))).toBe(false);
  });

  it('cancels and approves through their endpoints', async () => {
    const { svc, api, approve } = setup();
    svc.list.set([row({ state: 'approval', approvalId: 33 })]);
    await svc.approve(svc.list()[0]);
    expect(approve).toHaveBeenCalledWith(33, {});
    await svc.cancel(svc.list()[0]);
    expect(api.cancelRequest).toHaveBeenCalledWith(1);
    expect(svc.list()[0].state).toBe('cancelled');
  });

  it('lists at most three pending requests in Up next', () => {
    const { svc } = setup();
    svc.list.set([1, 2, 3, 4, 5].map((id) => row({ id, title: `S${id}` })));
    expect(svc.upNext().map((x) => x.title)).toEqual(['S1', 'S2', 'S3']);
  });

  it('rereads when the party changes once loaded', async () => {
    const { svc, api, current } = setup();
    await svc.refresh();
    current.set({ id: 7 });
    TestBed.tick();
    await vi.waitFor(() => expect(api.requests).toHaveBeenLastCalledWith(7));
  });

  it('rereads on reconnect for a solo request made from a stage never opened', async () => {
    const { svc, events, api } = setup();
    await svc.request({ provider: 'deezer', externalId: 'x', title: 'Song' });
    events.next({ type: 'sse.connected' });
    await vi.waitFor(() => expect(api.requests).toHaveBeenCalledTimes(1));
  });

  it('keeps a ready row over the answer of a late POST', async () => {
    const { svc, events, api } = setup();
    let answer!: (r: KaraokeRequest) => void;
    api.createRequest.mockReturnValueOnce(new Promise<KaraokeRequest>((r) => (answer = r)));
    const made = svc.request({ provider: 'deezer', externalId: 'x', title: 'Song' });
    await vi.waitFor(() => expect(api.createRequest).toHaveBeenCalled());
    events.next({ type: 'karaoke.request_changed', ...row({ state: 'ready', itemId: 9 }) } as never);
    answer(row({ state: 'searching' }));
    await made;
    expect(svc.list()[0].state).toBe('ready');
  });

  it('keeps an ended row over a refresh answer and drops an answer of another scope', async () => {
    const { svc, events, api, current } = setup(null, {}, [row({ state: 'preparing' })]);
    events.next({ type: 'karaoke.request_changed', ...row({ state: 'ready', itemId: 9 }) } as never);
    await svc.refresh();
    expect(svc.list()[0].state).toBe('ready');
    let slow!: (r: KaraokeRequest[]) => void;
    api.requests.mockReturnValueOnce(new Promise<KaraokeRequest[]>((r) => (slow = r)));
    const reading = svc.refresh();
    current.set({ id: 7 });
    slow([row({ id: 2, state: 'preparing' })]);
    await reading;
    expect(svc.list().some((r) => r.id === 2)).toBe(false);
  });
});
