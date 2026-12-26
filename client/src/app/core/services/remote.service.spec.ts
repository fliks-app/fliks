import { TestBed } from '@angular/core/testing';
import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { provideRouter, Router } from '@angular/router';
import { EMPTY, Subject } from 'rxjs';
import { computed, signal } from '@angular/core';
import { describe, expect, it, vi } from 'vitest';
import { TranslateService } from '@ngx-translate/core';
import { RemoteService, snapshotFromWire, snapshotToWire, targetCanLoad, targetSupports, type RemoteTarget } from './remote.service';
import { SseService, type RemoteCommand, type RemoteState } from './sse.service';
import { AuthService } from './auth.service';
import { ToastService } from './toast.service';
import { SessionSyncService } from './session-sync.service';
import { FullPlayerState } from './playback/full-player-state';
import { SKIP_ERROR_TOAST } from '../interceptors/error.interceptor';

const account = signal<{ id: number } | null>({ id: 1 });

function frame(over: Partial<RemoteState> = {}): RemoteState {
  return {
    type: 'remote.state',
    targetId: 'tv#1',
    sessionId: 'sid-1',
    mediaId: 1,
    mediaFileId: 2,
    mediaTitle: 'A series',
    episodeLabel: 'S1:E2 - An episode',
    posterUrl: null,
    positionSeconds: 30,
    durationSeconds: 100,
    state: 'playing',
    volume: 0.5,
    muted: false,
    supportsVolume: true,
    subtitleId: null,
    quality: '1080p',
    qualities: null,
    autoplayBlocked: false,
    hasNext: false,
    audioTrackIndex: 0,
    subtitleTrackIndex: null,
    lastCmdId: null,
    ...over,
  };
}

function setup(opts: { selected?: string | null; held?: { targetId: string; mediaFileId: number }; family?: string; castOn?: string } = {}) {
  const owner = signal<string | null>(null);
  /** A local player is busy: this device watches no owner. */
  const busy = signal(false);
  const watched = computed(() => (busy() ? null : owner()));
  const session = () => {
    if (opts.held) return { owner: { targetId: opts.held.targetId }, item: { mediaFileId: opts.held.mediaFileId, family: 'video' } };
    const face = opts.castOn ? { deviceName: opts.castOn, formFactor: 'cast' } : {};
    return owner() ? { owner: { targetId: owner(), ...face }, item: { mediaFileId: 2, family: opts.family ?? 'video' } } : null;
  };
  /** Kinds the account session covers; null = all. */
  const kinds = signal<string[] | null>(null);
  const remoteState = signal<RemoteState | null>(null);
  const connectionId = signal<string | null>(null);
  const acks = new Subject<Record<string, unknown>>();
  const screens = new Subject<Record<string, unknown>>();
  const sse = {
    acks,
    screens,
    commands: new Subject<RemoteCommand>(),
    stopped: new Subject<{ targetId: string; sessionId: string | null }>(),
    remoteState,
    remoteStates: new Subject<RemoteState>(),
    on: (type: string) => (type === 'remote.ack' ? acks : type === 'remote.screen' ? screens : EMPTY),
    connectionId,
    connected: computed(() => connectionId() !== null),
    targetId: signal<string | null>('phone#1'),
  };
  TestBed.configureTestingModule({
    providers: [
      RemoteService,
      provideHttpClient(),
      provideHttpClientTesting(),
      provideRouter([]),
      { provide: SseService, useValue: sse },
      { provide: AuthService, useValue: { user: account } },
      { provide: SessionSyncService, useValue: { observedOwnerTargetId: watched, observableOwner: owner, session, isReading: (s: { item: { family: string } }) => s.item.family === 'text', setLiveSource: vi.fn(), ownerReportAt: () => 0, covers: (k: string) => !kinds() || kinds()!.includes(k), claim: async (start: () => unknown) => void (await start()) } },
      { provide: ToastService, useValue: { error: vi.fn(), success: vi.fn(), info: vi.fn() } },
      { provide: TranslateService, useValue: { instant: (k: string) => k } },
    ],
  });
  const service = TestBed.inject(RemoteService);
  service.selectedTargetId.set(opts.selected === undefined ? 'tv#1' : opts.selected);
  return { service, remoteState, sse, owner, busy, kinds };
}

describe('RemoteService observation', () => {
  it('reads the session owner without selecting it', () => {
    const { service, remoteState, owner } = setup({ selected: null });
    owner.set('tv#1');
    remoteState.set(frame());
    service.ingestState();
    expect(service.observedTargetId()).toBe('tv#1');
    expect(service.isObserving()).toBe(true);
    expect(service.isRemoting()).toBe(false);
    expect(service.selectedTargetId()).toBeNull();
    expect(service.targetState()?.mediaTitle).toBe('A series');
  });

  it('keeps a selection that plays outside the session when another device starts one', () => {
    const { service, owner } = setup({ selected: 'tv#1' });
    owner.set('pc#1');
    TestBed.tick();
    expect(service.selectedTargetId()).toBe('tv#1');
  });

  it('follows the next owner once the session leaves a device it watches', () => {
    const { service, remoteState, owner } = setup({ selected: 'tv#1' });
    owner.set('tv#1');
    TestBed.tick();
    owner.set('pc#1');
    TestBed.tick();
    remoteState.set(frame({ targetId: 'pc#1' }));
    service.ingestState();
    expect(service.selectedTargetId()).toBeNull();
    expect(service.observedTargetId()).toBe('pc#1');
    expect(service.targetState()?.mediaTitle).toBe('A series');
  });

  it('keeps a restored selection while another device owns the session', async () => {
    localStorage.setItem('fliks.remote.target', '1:tv#1');
    try {
      const { service, owner } = setup({ selected: null });
      owner.set('pc#1');
      TestBed.tick();
      const http = TestBed.inject(HttpTestingController);
      const refreshing = service.refreshTargets();
      http.match((r) => r.url === '/api/remote/targets').forEach((r) => r.flush([{ targetId: 'tv#1', nowPlaying: null }]));
      await refreshing;
      TestBed.tick();
      expect(service.selectedTargetId()).toBe('tv#1');
    } finally {
      localStorage.removeItem('fliks.remote.target');
    }
  });

  it('watches a restored selection that owns the session', async () => {
    localStorage.setItem('fliks.remote.target', '1:tv#1');
    try {
      const { service, owner } = setup({ selected: null });
      owner.set('tv#1');
      TestBed.tick();
      const http = TestBed.inject(HttpTestingController);
      const refreshing = service.refreshTargets();
      http.match((r) => r.url === '/api/remote/targets').forEach((r) => r.flush([{ targetId: 'tv#1', nowPlaying: null }]));
      await refreshing;
      TestBed.tick();
      expect(service.selectedTargetId()).toBeNull();
      expect(service.observedTargetId()).toBe('tv#1');
    } finally {
      localStorage.removeItem('fliks.remote.target');
    }
  });

  it('keeps a selection made while another device owned the session', () => {
    const { service, owner } = setup({ selected: null });
    owner.set('pc#1');
    TestBed.tick();
    service.selectTarget('tv#1');
    owner.set('pc#2');
    TestBed.tick();
    expect(service.selectedTargetId()).toBe('tv#1');
  });

  it('watches a selected device once it owns the session, keeping its reading', () => {
    const { service, remoteState, owner } = setup({ selected: 'tv#1' });
    remoteState.set(frame());
    service.ingestState();
    owner.set('tv#1');
    TestBed.tick();
    expect(service.selectedTargetId()).toBeNull();
    expect(service.isRemoting()).toBe(false);
    expect(service.observedTargetId()).toBe('tv#1');
    expect(service.targetState()?.mediaTitle).toBe('A series');
    expect(localStorage.getItem('fliks.remote.target')).toBeNull();
  });

  it('keeps the load in flight to a selected device that takes the session', async () => {
    const { service, remoteState, owner } = setup({ selected: 'tv#1' });
    void service.send('tv#1', { action: 'load', mediaFileId: 9 });
    owner.set('tv#1');
    TestBed.tick();
    expect(service.pendingAction()).toBe('load');
    remoteState.set(frame({ mediaFileId: 2 }));
    service.ingestState();
    expect(service.targetState()).toBeNull();
    remoteState.set(frame({ mediaFileId: 9 }));
    service.ingestState();
    expect(service.targetState()?.mediaFileId).toBe(9);
  });

  it('turns the open video player of a selected device into the view of its session', () => {
    const { owner } = setup({ selected: 'tv#1' });
    const full = TestBed.inject(FullPlayerState);
    full.show('video', false);
    owner.set('tv#1');
    TestBed.tick();
    expect(full.open()).toBe('video');
    expect(full.remote()).toBe(true);
  });

  it('watches the session owner instead of selecting it, the native face included', () => {
    const { service, owner } = setup({ selected: null });
    owner.set('tv#native');
    TestBed.tick();
    service.selectTarget('tv#1');
    TestBed.tick();
    expect(service.selectedTargetId()).toBeNull();
    expect(service.watchable('tv#1')).toBe(true);
  });

  it('keeps a selected device that takes the session while a local player is busy, and watches it once that player stops', () => {
    const { service, owner, busy } = setup({ selected: 'tv#1' });
    busy.set(true);
    owner.set('tv#1');
    TestBed.tick();
    expect(service.selectedTargetId()).toBe('tv#1');
    expect(service.watchable('tv#1')).toBe(false);
    busy.set(false);
    TestBed.tick();
    expect(service.selectedTargetId()).toBeNull();
    expect(service.observedTargetId()).toBe('tv#1');
  });

  it('lends the account session the report of its owner only, never the one of a selected device', () => {
    const { service, remoteState, owner } = setup({ selected: 'tv#1' });
    const sync = TestBed.inject(SessionSyncService) as unknown as { setLiveSource: ReturnType<typeof vi.fn> };
    const report = sync.setLiveSource.mock.calls[0][0] as () => unknown;
    owner.set('pc#1');
    remoteState.set(frame());
    service.ingestState();
    expect(service.targetState()).not.toBeNull();
    expect(report()).toBeNull();
    service.selectTarget(null);
    remoteState.set(frame({ targetId: 'pc#1' }));
    service.ingestState();
    expect(report()).toEqual({ mediaFileId: 2, durationSeconds: 100 });
  });

  it('reads a picked device from its listing until it reports, the kind of its media included', () => {
    const { service, remoteState } = setup({ selected: null });
    const { type: _t, targetId: _id, lastCmdId: _c, ...nowPlaying } = frame({ targetId: 'tv#2', mediaTitle: 'Listed', mediaType: 'album' });
    service.targets.set([{ targetId: 'tv#2', userAgent: null, deviceName: null, systemName: null, formFactor: null, tvPlatform: null, nowPlaying }]);
    service.selectTarget('tv#2');
    expect(service.targetState()).toMatchObject({ mediaTitle: 'Listed', mediaType: 'album' });
    remoteState.set(frame({ targetId: 'tv#2', mediaTitle: 'Reported', mediaType: 'series' }));
    service.ingestState();
    expect(service.targetState()).toMatchObject({ mediaTitle: 'Reported', mediaType: 'series' });
  });

  it('keeps the selection of a device that holds a reading position', () => {
    const { service, owner } = setup({ selected: 'tv#1', family: 'text' });
    owner.set('tv#1');
    TestBed.tick();
    expect(service.selectedTargetId()).toBe('tv#1');
  });

  it('follows a new owner and drops the previous reading', async () => {
    const { service, remoteState, owner } = setup({ selected: null });
    owner.set('tv#1');
    remoteState.set(frame());
    service.ingestState();
    owner.set('pc#1');
    TestBed.tick();
    expect(service.targetState()).toBeNull();
    remoteState.set(frame({ targetId: 'pc#1', mediaTitle: 'Other' }));
    service.ingestState();
    expect(service.targetState()?.mediaTitle).toBe('Other');
  });

  it('reads the frame a new owner sent just before it became the observed target', () => {
    const { service, remoteState, owner } = setup({ selected: null });
    owner.set('tv#1');
    TestBed.tick();
    remoteState.set(frame({ targetId: 'pc#1', mediaTitle: 'Other' }));
    TestBed.tick();
    expect(service.targetState()).toBeNull();
    owner.set('pc#1');
    TestBed.tick();
    expect(service.targetState()?.mediaTitle).toBe('Other');
  });

  it('names the Cast receiver the observed owner plays on', () => {
    const { service, owner } = setup({ selected: null, castOn: 'Living room' });
    expect(service.observedCast()).toBeNull();
    owner.set('phone#2');
    expect(service.observedCast()).toBe('Living room');
  });

  it('observes nothing without a selection or an owner', () => {
    const { service, remoteState } = setup({ selected: null });
    remoteState.set(frame());
    service.ingestState();
    expect(service.isObserving()).toBe(false);
    expect(service.targetState()).toBeNull();
  });
});

describe('RemoteService frames', () => {
  const q = { itemIds: [11, 12, 13], index: 1, shuffle: true, repeat: 'off' as const };

  it('ingests every frame of one tick: a queue followed by a frame without one keeps the queue', () => {
    const { service, sse } = setup({ selected: 'tv#1' });
    sse.remoteStates.next(frame({ queue: q }));
    sse.remoteStates.next(frame({ positionSeconds: 31 }));
    TestBed.tick();
    expect(service.targetQueue()).toEqual(q);
    expect(service.targetState()?.positionSeconds).toBe(31);
  });

  it('takes an ack followed by another frame in the same tick', async () => {
    const { service, sse } = setup({ selected: 'tv#1' });
    const http = TestBed.inject(HttpTestingController);
    const sent = service.send('tv#1', { action: 'shuffle', shuffle: true });
    http.expectOne('/api/remote/tv%231/command').flush({ cmdId: 'c1' });
    await sent;
    expect(service.pendingAction()).toBe('shuffle');
    sse.remoteStates.next(frame({ lastCmdId: 'c1' }));
    sse.remoteStates.next(frame({ lastCmdId: null }));
    TestBed.tick();
    expect(service.pendingAction()).toBeNull();
  });
});

describe('RemoteService acknowledgements', () => {
  async function sent() {
    const ctx = setup({ selected: 'tv#1' });
    const http = TestBed.inject(HttpTestingController);
    const toast = TestBed.inject(ToastService) as unknown as { error: ReturnType<typeof vi.fn> };
    const p = ctx.service.send('tv#1', { action: 'next' });
    http.expectOne('/api/remote/tv%231/command').flush({ cmdId: 'c1' });
    await p;
    return { ...ctx, toast };
  }

  it('settles the command on a sessionless ack from its target', async () => {
    const { service, sse, toast } = await sent();
    expect(service.pendingAction()).toBe('next');
    sse.acks.next({ type: 'remote.ack', targetId: 'tv#1', cmdId: 'c1', refused: null });
    expect(service.pendingAction()).toBeNull();
    expect(toast.error).not.toHaveBeenCalled();
  });

  it('reports a refused ack and settles', async () => {
    const { service, sse, toast } = await sent();
    sse.acks.next({ type: 'remote.ack', targetId: 'tv#1', cmdId: 'c1', refused: 'no_next' });
    expect(service.pendingAction()).toBeNull();
    expect(toast.error).toHaveBeenCalledWith('remote.error_refused');
  });

  it('reports a refusal carried by the target beat', async () => {
    const { service, sse, toast } = await sent();
    sse.remoteStates.next(frame({ lastCmdId: 'c1', lastCmdRefused: 'no_next' }));
    TestBed.tick();
    expect(service.pendingAction()).toBeNull();
    expect(toast.error).toHaveBeenCalledWith('remote.error_refused');
  });

  it('ignores an ack of another target or command', async () => {
    const { service, sse, toast } = await sent();
    sse.acks.next({ type: 'remote.ack', targetId: 'tv#2', cmdId: 'c1', refused: 'no_next' });
    sse.acks.next({ type: 'remote.ack', targetId: 'tv#1', cmdId: 'other', refused: 'no_next' });
    expect(service.pendingAction()).toBe('next');
    expect(toast.error).not.toHaveBeenCalled();
  });

  it('keeps an ack that beats the POST response', async () => {
    const { service, sse } = setup({ selected: 'tv#1' });
    const http = TestBed.inject(HttpTestingController);
    const toast = TestBed.inject(ToastService) as unknown as { error: ReturnType<typeof vi.fn> };
    const p = service.send('tv#1', { action: 'next' });
    sse.acks.next({ type: 'remote.ack', targetId: 'tv#1', cmdId: 'c1', refused: 'no_next' });
    http.expectOne('/api/remote/tv%231/command').flush({ cmdId: 'c1' });
    await p;
    expect(service.pendingAction()).toBeNull();
    expect(toast.error).toHaveBeenCalledWith('remote.error_refused');
  });
});

describe('RemoteService reported queue', () => {
  const q = (index: number) => ({ itemIds: [11, 12, 13], index, shuffle: false, repeat: 'off' as const });

  it('holds the queue a device reports through the frames that leave it out and the gap between two tracks', () => {
    const { service, remoteState } = setup({ selected: 'tv#1' });
    remoteState.set(frame({ queue: q(0) }));
    service.ingestState();
    remoteState.set(frame({ positionSeconds: 40 }));
    service.ingestState();
    expect(service.targetQueue()).toEqual(q(0));
    service.noteTargetStopped('tv#1', 'sid-1');
    expect(service.targetState()).toBeNull();
    expect(service.targetQueue()).toEqual(q(0));
    remoteState.set(frame({ sessionId: 'sid-2', mediaFileId: 3, queue: q(1) }));
    service.ingestState();
    expect(service.targetQueue()).toEqual(q(1));
  });

  it('drops the queue once the device starts a session without one, and shows none of another device', () => {
    const { service, remoteState } = setup({ selected: 'tv#1' });
    remoteState.set(frame({ queue: q(0) }));
    service.ingestState();
    remoteState.set(frame({ sessionId: 'sid-2' }));
    service.ingestState();
    expect(service.targetQueue()).toBeNull();
    remoteState.set(frame({ sessionId: 'sid-3', queue: q(2) }));
    service.ingestState();
    expect(service.targetQueue()).toEqual(q(2));
    service.selectTarget('pc#1');
    expect(service.targetQueue()).toBeNull();
  });

  it('reads the queue of a picked device from its listing', () => {
    const { service } = setup({ selected: null });
    const { type: _t, targetId: _id, lastCmdId: _c, ...nowPlaying } = frame({ targetId: 'tv#2' });
    service.targets.set([{ targetId: 'tv#2', userAgent: null, deviceName: null, systemName: null, formFactor: null, tvPlatform: null, nowPlaying: { ...nowPlaying, queue: q(1) } }]);
    service.selectTarget('tv#2');
    expect(service.targetQueue()).toEqual(q(1));
    expect(service.targetState()).not.toHaveProperty('queue', expect.anything());
  });
});

describe('RemoteService play target', () => {
  const row = (targetId: string, actions?: string[]): RemoteTarget => ({
    targetId, userAgent: null, deviceName: null, systemName: null, formFactor: null, tvPlatform: null, nowPlaying: null, ...(actions && { actions }),
  });

  function online(opts: { selected?: string | null; family?: string } = {}) {
    const ctx = setup({ selected: opts.selected ?? null, family: opts.family });
    ctx.sse.connectionId.set('conn-1');
    ctx.service.targets.set([row('pc#1'), row('tv#1')]);
    return ctx;
  }

  it('sends plays to the selected device, else to the online owner of the session', () => {
    const { service, owner } = online({ selected: 'pc#1' });
    owner.set('tv#1');
    TestBed.tick();
    expect(service.playTarget('movie')).toBe('pc#1');
    service.selectTarget(null);
    expect(service.playTarget('movie')).toBe('tv#1');
  });

  it('sends a kind outside the session scope to the selected device only, never to the owner', () => {
    const { service, owner, kinds } = online();
    owner.set('tv#1');
    kinds.set(['movie', 'series']);
    expect(service.playTarget('album')).toBeNull();
    expect(service.playTarget('movie')).toBe('tv#1');
    service.selectTarget('pc#1');
    expect(service.playTarget('album')).toBe('pc#1');
  });

  it('plays here when the owner is not listed or takes no load, or this device is offline', () => {
    const { service, owner, sse } = online();
    owner.set('tv#2');
    expect(service.playTarget('movie')).toBeNull();
    service.targets.set([row('tv#2', ['play', 'pause', 'resume'])]);
    expect(service.playTarget('movie')).toBeNull();
    service.targets.set([row('tv#2')]);
    expect(service.playTarget('movie')).toBe('tv#2');
    sse.connectionId.set(null);
    expect(service.playTarget('movie')).toBeNull();
  });

  it('plays here while the session is a reading position', () => {
    const { service, owner } = online({ family: 'text' });
    owner.set('tv#1');
    expect(service.playTarget('movie')).toBeNull();
  });

  it('drives the owner it started until another device takes the session', () => {
    const { service, owner } = online();
    owner.set('tv#1');
    TestBed.tick();
    expect(service.controlling()).toBe(false);
    void service.send('tv#1', { action: 'play' });
    TestBed.tick();
    expect(service.controlling()).toBe(true);
    owner.set('pc#1');
    TestBed.tick();
    expect(service.controlling()).toBe(false);
    owner.set('tv#1');
    TestBed.tick();
    expect(service.controlling()).toBe(false);
  });

  it('keeps driving a selected device once it takes the session it was sent', () => {
    const { service, owner } = online({ selected: 'tv#1' });
    void service.send('tv#1', { action: 'load', mediaFileId: 9 });
    expect(service.controlling()).toBe(true);
    owner.set('tv#1');
    TestBed.tick();
    expect(service.selectedTargetId()).toBeNull();
    expect(service.controlling()).toBe(true);
  });
});

/**
 * The target flushes one last heartbeat on its way out of the player, so a stop
 * that only cleared local state put the stopped playback straight back on
 * screen and left it there, since nothing follows it.
 */
describe('RemoteService stop handling', () => {
  it('takes a state frame while the target is playing', () => {
    const { service, remoteState } = setup();
    remoteState.set(frame());
    service.ingestState();
    expect(service.targetState()?.mediaTitle).toBe('A series');
  });

  it('ignores a frame that trails a stop', () => {
    const { service, remoteState } = setup();
    remoteState.set(frame());
    service.ingestState();

    service.noteStopSent();
    remoteState.set(frame({ positionSeconds: 31 }));
    service.ingestState();

    expect(service.targetState()).toBeNull();
  });

  it('clears on a stop the server announced', () => {
    const { service, remoteState, sse } = setup();
    remoteState.set(frame());
    service.ingestState();
    expect(service.targetState()).not.toBeNull();

    // Read from a subject, not the shared last-value signal: the server emits
    // `remote.targets_changed` immediately after, which replaced the stop
    // before any effect had run.
    sse.stopped.next({ targetId: 'tv#1', sessionId: null });

    expect(service.targetState()).toBeNull();
  });

  it('keeps the card while a quality change rebuilds the stream', () => {
    const { service, remoteState, sse } = setup();
    remoteState.set(frame());
    service.ingestState();

    // Same title at the same place: the stop is the old session leaving, so the
    // poster, title and position stay and the card only reads as loading.
    service.pendingAction.set('quality');
    sse.stopped.next({ targetId: 'tv#1', sessionId: null });

    expect(service.targetState()?.mediaTitle).toBe('A series');
    expect(service.restarting()).toBe(true);
  });

  it('takes the next session right away when the target switches episode', () => {
    const { service, remoteState } = setup();
    remoteState.set(frame({ sessionId: 'sid-1' }));
    service.ingestState();

    // The target retires one session and starts another within the same second,
    // so only the dead session's own farewell may be ignored.
    service.noteStopSent();
    remoteState.set(frame({ sessionId: 'sid-2', mediaFileId: 3, positionSeconds: 0 }));
    service.ingestState();

    expect(service.targetState()?.sessionId).toBe('sid-2');
  });

  it('holds a requested seek position until the target reports it', () => {
    const { service, remoteState } = setup();
    remoteState.set(frame({ positionSeconds: 30 }));
    service.ingestState();

    // The cue that triggers a skip is computed from this position, so it has to
    // move on the gesture rather than when the coalesced POST goes out.
    service.sendCoalesced('tv#1', { action: 'seek', positionSeconds: 90 });
    expect(service.interpolatedPosition()).toBeGreaterThanOrEqual(90);

    remoteState.set(frame({ positionSeconds: 91 }));
    service.ingestState();
    expect(service.interpolatedPosition()).toBeGreaterThanOrEqual(91);
  });

  it('leaves no timer running once it is destroyed', () => {
    vi.useFakeTimers();
    try {
      const { service, remoteState } = setup();
      remoteState.set(frame({ state: 'playing' }));
      service.ingestState();
      service.sendCoalesced('tv#1', { action: 'seek', positionSeconds: 5 });
      expect(vi.getTimerCount()).toBeGreaterThan(0);
      TestBed.resetTestingModule();
      expect(vi.getTimerCount()).toBe(0);
    } finally {
      vi.useRealTimers();
    }
  });

  it('advances the position between reports, and holds it when paused', () => {
    vi.useFakeTimers();
    try {
      const { service, remoteState } = setup();
      remoteState.set(frame({ positionSeconds: 30, state: 'playing' }));
      service.ingestState();
      expect(service.interpolatedPosition()).toBeCloseTo(30, 1);

      vi.advanceTimersByTime(4_000);
      expect(service.interpolatedPosition()).toBeCloseTo(34, 1);

      // A report resynchronises rather than adding to the estimate.
      remoteState.set(frame({ positionSeconds: 40, state: 'playing' }));
      service.ingestState();
      expect(service.interpolatedPosition()).toBeCloseTo(40, 1);

      remoteState.set(frame({ positionSeconds: 40, state: 'paused' }));
      service.ingestState();
      vi.advanceTimersByTime(4_000);
      expect(service.interpolatedPosition()).toBeCloseTo(40, 1);
    } finally {
      vi.useRealTimers();
    }
  });

  it('takes a picked target the listing shows idle as idle at once', () => {
    const { service } = setup();
    service.targets.set([{ targetId: 'tv#2', nowPlaying: null } as never]);
    service.selectTarget('tv#2');
    expect(service.awaitingFirstReport()).toBe(false);
  });

  it('stops ticking once a silent target leaves the grace window', () => {
    vi.useFakeTimers();
    try {
      const { service } = setup();
      TestBed.tick();
      expect(service.awaitingFirstReport()).toBe(true);
      const ticking = vi.getTimerCount();

      vi.advanceTimersByTime(13_000);

      expect(service.awaitingFirstReport()).toBe(false);
      expect(vi.getTimerCount()).toBe(ticking - 1);
    } finally {
      vi.useRealTimers();
    }
  });

  it('drops the previous title when a new load is sent', () => {
    const { service, remoteState } = setup();
    remoteState.set(frame({ mediaFileId: 2 }));
    service.ingestState();
    expect(service.targetState()).not.toBeNull();

    service.noteLoadSent(9);
    expect(service.targetState()).toBeNull();

    // The outgoing session flushes one last heartbeat for the old file.
    remoteState.set(frame({ mediaFileId: 2, positionSeconds: 31 }));
    service.ingestState();
    expect(service.targetState()).toBeNull();

    remoteState.set(frame({ mediaFileId: 9, mediaTitle: 'Another', positionSeconds: 0 }));
    service.ingestState();
    expect(service.targetState()?.mediaTitle).toBe('Another');
  });

  it('drops the reading when the target says it stopped playing', () => {
    const { service, remoteState } = setup();
    remoteState.set(frame());
    service.ingestState();
    expect(service.targetState()).not.toBeNull();

    service.noteTargetStopped('tv#1');
    expect(service.targetState()).toBeNull();

    // The player flushes one last heartbeat on its way out.
    remoteState.set(frame({ positionSeconds: 31 }));
    service.ingestState();
    expect(service.targetState()).toBeNull();
  });

  it('keeps the reading when the target stops another of its sessions', () => {
    const { service, remoteState, sse } = setup();
    remoteState.set(frame({ sessionId: 'sid-1' }));
    service.ingestState();

    sse.stopped.next({ targetId: 'tv#1', sessionId: 'preload' });
    remoteState.set(frame({ sessionId: 'sid-1', positionSeconds: 40 }));
    service.ingestState();

    expect(service.targetState()?.positionSeconds).toBe(40);
  });

  it('ignores a stop announced for another target', () => {
    const { service, remoteState } = setup();
    remoteState.set(frame());
    service.ingestState();

    service.noteTargetStopped('other#9');

    expect(service.targetState()).not.toBeNull();
  });

  it('pins the volume the user set until the target agrees', () => {
    const { service, remoteState } = setup();
    remoteState.set(frame({ volume: 0.5 }));
    service.ingestState();

    service.pinVolume(0.9);
    // A seek reliably provokes a frame still carrying the old level.
    remoteState.set(frame({ volume: 0.5, positionSeconds: 60 }));
    service.ingestState();
    expect(service.targetState()?.volume).toBe(0.9);

    remoteState.set(frame({ volume: 0.9, positionSeconds: 61 }));
    service.ingestState();
    expect(service.targetState()?.volume).toBe(0.9);
  });

  it('never invents a level for a device that reports none', () => {
    const { service, remoteState } = setup();
    remoteState.set(frame({ volume: null }));
    service.ingestState();
    service.pinVolume(0.9);
    expect(service.targetState()?.volume).toBeNull();
  });
});

describe('RemoteService applyLoad', () => {
  function loadCmd(): RemoteCommand {
    return {
      type: 'remote.command',
      cmdId: 'cmd-load',
      expiresAt: Date.now() + 10_000,
      byTargetId: null,
      action: 'load',
      mediaFileId: 42,
      positionSeconds: 0,
    };
  }

  /** A load from a detail page went home first, so the target flashed the home
   *  page before the film instead of opening it. */
  it('goes straight to the player from anywhere but a player', async () => {
    setup();
    const router = TestBed.inject(Router);
    const navigateSpy = vi.spyOn(router, 'navigate').mockResolvedValue(true);
    const bounceSpy = vi.spyOn(router, 'navigateByUrl').mockResolvedValue(true);
    vi.spyOn(router, 'url', 'get').mockReturnValue('/movies/7');

    TestBed.inject(SseService).commands.next(loadCmd());

    await vi.waitFor(() => expect(navigateSpy).toHaveBeenCalled());
    expect(bounceSpy).not.toHaveBeenCalled();
  });

  it('stops controlling another device once it plays the load itself', async () => {
    const { service } = setup({ selected: 'tv#1' });
    const router = TestBed.inject(Router);
    const navigateSpy = vi.spyOn(router, 'navigate').mockResolvedValue(true);
    vi.spyOn(router, 'navigateByUrl').mockResolvedValue(true);

    TestBed.inject(SseService).commands.next(loadCmd());

    await vi.waitFor(() => expect(navigateSpy).toHaveBeenCalled());
    expect(service.selectedTargetId()).toBeNull();
  });

  it('remounts a player already on screen', async () => {
    setup();
    const router = TestBed.inject(Router);
    const navigateSpy = vi.spyOn(router, 'navigate').mockResolvedValue(true);
    const bounceSpy = vi.spyOn(router, 'navigateByUrl').mockResolvedValue(true);
    vi.spyOn(router, 'url', 'get').mockReturnValue('/watch/3');

    TestBed.inject(SseService).commands.next(loadCmd());

    await vi.waitFor(() => expect(navigateSpy).toHaveBeenCalled());
    expect(bounceSpy).toHaveBeenCalledWith('/', { skipLocationChange: true });
  });

  it('puts t=0 on the load url when the position is exactly zero', async () => {
    const { service } = setup();
    const router = TestBed.inject(Router);
    const navigateSpy = vi.spyOn(router, 'navigate').mockResolvedValue(true);
    vi.spyOn(router, 'navigateByUrl').mockResolvedValue(true);
    const sse = TestBed.inject(SseService);

    sse.commands.next({
      type: 'remote.command',
      cmdId: 'cmd-load',
      expiresAt: Date.now() + 10_000,
      byTargetId: null,
      action: 'load',
      mediaFileId: 42,
      positionSeconds: 0,
    });

    await vi.waitFor(() => expect(navigateSpy).toHaveBeenCalled());
    expect(navigateSpy).toHaveBeenCalledWith(['/watch', 42], expect.objectContaining({ queryParams: { t: 0 }, replaceUrl: false }));
  });

  async function loadedWith(extra: Partial<RemoteCommand>) {
    setup();
    const router = TestBed.inject(Router);
    const navigateSpy = vi.spyOn(router, 'navigate').mockResolvedValue(true);
    vi.spyOn(router, 'navigateByUrl').mockResolvedValue(true);
    TestBed.inject(SseService).commands.next({ ...loadCmd(), ...extra });
    await vi.waitFor(() => expect(navigateSpy).toHaveBeenCalled());
    return navigateSpy.mock.calls[0][1];
  }

  it('hands the sender\'s picks to the player as a launch intent bound to the loaded file', async () => {
    const extras = await loadedWith({ trackId: 'audio-2', subtitleId: 'ext-5' });
    expect(extras?.state).toMatchObject({ snapshot: { tracks: { fileId: 42, audioStreamIndex: 2, subtitleId: 'ext-5' } } });
  });

  it('keeps an explicit Off, and leaves the audio to the rules when only the subtitle was picked', async () => {
    const extras = await loadedWith({ subtitleId: null });
    expect(extras?.state).toMatchObject({ snapshot: { tracks: { fileId: 42, audioStreamIndex: undefined, subtitleId: null } } });
  });

  it('hands the whole snapshot, pause included, to the player', async () => {
    const extras = await loadedWith({ paused: true, mediaId: 7, episodeId: 3, positionSeconds: 12 });
    expect(extras?.state).toEqual({
      snapshot: {
        item: { fileId: 42, mediaId: 7, episodeId: 3 },
        position: 12,
        paused: true,
        tracks: { fileId: 42, audioStreamIndex: undefined, subtitleId: undefined },
      },
    });
  });

  it('opens playing when the sender did not pause', async () => {
    expect(((await loadedWith({}))?.state as any).snapshot.paused).toBe(false);
  });

  it('hands an audio load to the audio loader and never opens the player', async () => {
    const { service } = setup();
    const loader = vi.fn().mockResolvedValue(undefined);
    service.registerLoader('audio', loader);
    const router = TestBed.inject(Router);
    const navigateSpy = vi.spyOn(router, 'navigate').mockResolvedValue(true);
    const cmd = { ...loadCmd(), kind: 'album', itemId: 4, queue: { itemIds: [4], index: 0 } } as RemoteCommand;
    TestBed.inject(SseService).commands.next(cmd);
    await vi.waitFor(() => expect(loader).toHaveBeenCalledWith(cmd));
    expect(navigateSpy).not.toHaveBeenCalled();
    expect(service.lastAppliedCmdId()).toBe('cmd-load');
  });

  it('treats a load with no kind, or a video kind, as video', async () => {
    const { service } = setup();
    const loader = vi.fn();
    service.registerLoader('audio', loader);
    const navigateSpy = vi.spyOn(TestBed.inject(Router), 'navigate').mockResolvedValue(true);
    TestBed.inject(SseService).commands.next(loadCmd());
    TestBed.inject(SseService).commands.next({ ...loadCmd(), kind: 'movie' });
    await vi.waitFor(() => expect(navigateSpy).toHaveBeenCalledTimes(2));
    expect(loader).not.toHaveBeenCalled();
  });

  it('passes the new audio actions to the player as validated commands', () => {
    const { service } = setup();
    const seen: string[] = [];
    service.validated.subscribe((c) => seen.push(c.action));
    for (const action of ['prev', 'shuffle', 'repeat', 'queue'] as const) {
      TestBed.inject(SseService).commands.next({ ...loadCmd(), action });
    }
    expect(seen).toEqual(['prev', 'shuffle', 'repeat', 'queue']);
  });

  it('round-trips a snapshot through the wire', () => {
    const snapshot = {
      item: { fileId: 42, mediaId: 7, episodeId: 3 },
      position: 12,
      paused: true,
      tracks: { fileId: 42, audioStreamIndex: 2, subtitleId: null },
    };
    const { action: _a, ...wire } = snapshotToWire(snapshot);
    expect(snapshotFromWire({ ...loadCmd(), ...wire } as RemoteCommand)).toEqual(snapshot);
  });
});

describe('RemoteService browse', () => {
  function browseCmd(over: Partial<RemoteCommand> = {}): RemoteCommand {
    return {
      type: 'remote.command',
      cmdId: 'cmd-browse',
      expiresAt: Date.now() + 10_000,
      byTargetId: null,
      action: 'browse',
      mediaId: 7,
      mediaType: 'series',
      episodeId: 12,
      ...over,
    };
  }

  it('opens the browsed detail page on the target', async () => {
    const { service } = setup();
    const router = TestBed.inject(Router);
    const navigateSpy = vi.spyOn(router, 'navigate').mockResolvedValue(true);

    TestBed.inject(SseService).commands.next(browseCmd());

    await vi.waitFor(() => expect(navigateSpy).toHaveBeenCalled());
    expect(navigateSpy).toHaveBeenCalledWith(['/series', 7, 'episode', 12]);
    expect(service.pendingAction()).toBeNull();
  });

  it('never leaves a playing player for a browse', async () => {
    setup();
    const router = TestBed.inject(Router);
    vi.spyOn(router, 'url', 'get').mockReturnValue('/watch/3');
    const navigateSpy = vi.spyOn(router, 'navigate').mockResolvedValue(true);

    TestBed.inject(SseService).commands.next(browseCmd({ mediaType: 'movie', episodeId: undefined }));

    await Promise.resolve();
    expect(navigateSpy).not.toHaveBeenCalled();
  });

  it('does not mirror a browse it just applied back to its own target', async () => {
    const { service } = setup();
    const http = TestBed.inject(HttpTestingController);
    const router = TestBed.inject(Router);
    vi.spyOn(router, 'navigate').mockResolvedValue(true);

    TestBed.inject(SseService).commands.next(browseCmd());
    await Promise.resolve();
    service.browse({ mediaId: 7, mediaType: 'series', episodeId: 12 });
    http.expectNone('/api/remote/tv%231/command');

    service.browse({ mediaId: 8, mediaType: 'movie' });
    const req = http.expectOne('/api/remote/tv%231/command');
    expect(req.request.body).toMatchObject({ action: 'browse', mediaId: 8, mediaType: 'movie' });
    expect(service.pendingAction()).toBeNull();
  });
});

describe('RemoteService mirrors navigation to a target', () => {
  async function routerSetup() {
    const remoteState = signal<RemoteState | null>(null);
    const sse = { commands: new Subject<RemoteCommand>(), stopped: new Subject<{ targetId: string; sessionId: string | null }>(), remoteState, remoteStates: new Subject<RemoteState>(), on: () => EMPTY, connectionId: signal<string | null>(null), targetId: signal<string | null>('phone#1') };
    TestBed.configureTestingModule({
      providers: [
        RemoteService,
        provideHttpClient(),
        provideHttpClientTesting(),
        provideRouter([
          { path: 'movies/:id', children: [] },
          { path: 'series/:id', children: [] },
          { path: 'series/:id/episode/:ep', children: [] },
          { path: 'settings', children: [] },
        ]),
        { provide: SseService, useValue: sse },
        { provide: AuthService, useValue: { user: account } },
        { provide: SessionSyncService, useValue: { observedOwnerTargetId: signal(null), observableOwner: signal(null), session: () => null, setLiveSource: vi.fn(), ownerReportAt: () => 0, covers: () => true, claim: async (start: () => unknown) => void (await start()) } },
        { provide: ToastService, useValue: { error: vi.fn(), success: vi.fn(), info: vi.fn() } },
        { provide: TranslateService, useValue: { instant: (k: string) => k } },
      ],
    });
    const service = TestBed.inject(RemoteService);
    const router = TestBed.inject(Router);
    const http = TestBed.inject(HttpTestingController);
    await router.navigateByUrl('/settings');
    return { service, router, http };
  }

  it('sends a browse when the controller opens a movie from anywhere', async () => {
    const { service, router, http } = await routerSetup();
    service.selectedTargetId.set('tv#1');
    await router.navigateByUrl('/movies/42');
    const req = http.expectOne('/api/remote/tv%231/command');
    expect(req.request.body).toMatchObject({ action: 'browse', mediaId: 42, mediaType: 'movie' });
    req.flush({ cmdId: 'c' });
  });

  it('carries the episode id for an episode route', async () => {
    const { service, router, http } = await routerSetup();
    service.selectedTargetId.set('tv#1');
    await router.navigateByUrl('/series/7/episode/12');
    const req = http.expectOne('/api/remote/tv%231/command');
    expect(req.request.body).toMatchObject({ action: 'browse', mediaId: 7, mediaType: 'series', episodeId: 12 });
    req.flush({ cmdId: 'c' });
  });

  it('mirrors nothing without a selected target', async () => {
    const { router, http } = await routerSetup();
    await router.navigateByUrl('/movies/42');
    http.expectNone('/api/remote/tv%231/command');
  });
});

describe('RemoteService load race: a frame that beats the POST response', () => {
  it('keeps the reading when the target reports before the command POST resolves', async () => {
    const { service, remoteState } = setup();
    const http = TestBed.inject(HttpTestingController);
    // Warm target: it renders and heartbeats the new file within the round-trip.
    void service.send('tv#1', { action: 'load', mediaFileId: 9 });
    remoteState.set(frame({ mediaFileId: 9, sessionId: 'sid-new', positionSeconds: 2 }));
    service.ingestState();
    expect(service.targetState()?.mediaFileId).toBe(9);
    // The POST resolves only now; it must not wipe the frame already applied.
    http.expectOne('/api/remote/tv%231/command').flush({ cmdId: 'cmd-load' });
    await Promise.resolve();
    expect(service.targetState()?.mediaFileId).toBe(9);
  });
});

describe('RemoteService recovers from an unlanded load', () => {
  it('accepts a later frame for another file once an unacked load times out', async () => {
    vi.useFakeTimers();
    try {
      const { service, remoteState } = setup();
      const httpMock = TestBed.inject(HttpTestingController);

      const sendPromise = service.send('tv#1', { action: 'load', mediaFileId: 9 });
      httpMock.expectOne('/api/remote/tv%231/command').flush({ cmdId: 'cmd-1' });
      await sendPromise;

      // Nothing has landed for file 9 yet, so a stale report is ignored.
      remoteState.set(frame({ mediaFileId: 2, positionSeconds: 5 }));
      service.ingestState();
      expect(service.targetState()).toBeNull();

      vi.advanceTimersByTime(20_000);

      remoteState.set(frame({ mediaFileId: 2, mediaTitle: 'Something else' }));
      service.ingestState();
      expect(service.targetState()?.mediaTitle).toBe('Something else');
    } finally {
      vi.useRealTimers();
    }
  });

  it('accepts a later frame after selecting another target mid-load', () => {
    const { service, remoteState } = setup();
    service.noteLoadSent(9);
    expect(service.targetState()).toBeNull();

    service.selectTarget('tv#2');

    remoteState.set(frame({ targetId: 'tv#2', mediaFileId: 2, mediaTitle: 'Elsewhere' }));
    service.ingestState();
    expect(service.targetState()?.mediaTitle).toBe('Elsewhere');
  });
});

describe('RemoteService refreshTargets', () => {
  const target: RemoteTarget = {
    targetId: 'tv#1',
    userAgent: null,
    deviceName: null,
    systemName: null,
    formFactor: null,
    tvPlatform: null,
    nowPlaying: null,
  };

  it('keeps the previous target list when a refresh fails', async () => {
    const { service } = setup();
    const httpMock = TestBed.inject(HttpTestingController);

    const first = service.refreshTargets();
    httpMock.expectOne((req) => req.url === '/api/remote/targets').flush([target]);
    await first;
    expect(service.targets()).toEqual([target]);

    const second = service.refreshTargets();
    httpMock
      .expectOne((req) => req.url === '/api/remote/targets')
      .flush(null, { status: 500, statusText: 'Server Error' });
    await second;

    expect(service.targets()).toEqual([target]);
  });
});

/**
 * A selection persisted by an earlier run routed playback the moment the app
 * booted, so opening a title landed on the remote surface with "not reachable"
 * while the topbar — which reads the live listing — showed no device at all.
 */
describe('RemoteService restored selection', () => {
  const target: RemoteTarget = {
    targetId: 'tv#1',
    userAgent: null,
    deviceName: null,
    systemName: null,
    formFactor: null,
    tvPlatform: null,
    nowPlaying: null,
  };

  function bootWith(stored: string) {
    localStorage.setItem('fliks.remote.target', `1:${stored}`);
    const { service } = setup();
    service.selectedTargetId.set(null);
    return service;
  }

  it('does not route playback before a listing confirms the stored target', () => {
    const service = bootWith('tv#1');
    expect(service.selectedTargetId()).toBeNull();
  });

  it('promotes the stored target once it is listed', async () => {
    const service = bootWith('tv#1');
    const httpMock = TestBed.inject(HttpTestingController);
    const done = service.refreshTargets();
    httpMock.expectOne((req) => req.url === '/api/remote/targets').flush([target]);
    await done;

    expect(service.selectedTargetId()).toBe('tv#1');
    expect(service.targetOffline()).toBe(false);
  });

  it('leaves alone a target stored by another account', async () => {
    const service = bootWith('tv#1');
    localStorage.setItem('fliks.remote.target', '2:tv#1');
    const done = service.refreshTargets();
    TestBed.inject(HttpTestingController).expectOne((req) => req.url === '/api/remote/targets').flush([target]);
    await done;

    expect(service.selectedTargetId()).toBeNull();
  });

  it('forgets the chosen device when another account takes the app', () => {
    const { service, remoteState } = setup({ selected: null });
    service.selectTarget('tv#1');
    TestBed.tick();
    remoteState.set(frame());
    service.ingestState();
    expect(localStorage.getItem('fliks.remote.target')).toBe('1:tv#1');
    try {
      account.set({ id: 2 });
      TestBed.tick();
      expect(service.selectedTargetId()).toBeNull();
      expect(service.targetState()).toBeNull();
      expect(localStorage.getItem('fliks.remote.target')).toBeNull();
    } finally {
      account.set({ id: 1 });
    }
  });

  it('forgets a stored target the listing does not have', async () => {
    const service = bootWith('tv#gone');
    const httpMock = TestBed.inject(HttpTestingController);
    const done = service.refreshTargets();
    httpMock.expectOne((req) => req.url === '/api/remote/targets').flush([target]);
    await done;

    expect(service.selectedTargetId()).toBeNull();
    expect(service.targetOffline()).toBe(false);
    expect(localStorage.getItem('fliks.remote.target')).toBeNull();
  });
});

/**
 * Powering the target off stranded the controller: the chip that opens its
 * control card reads the live listing, so the only way to release the device
 * went away with the device, while every mirrored navigation kept POSTing a
 * browse that toasted "not reachable".
 */
describe('RemoteService offline target', () => {
  const target: RemoteTarget = {
    targetId: 'tv#1',
    userAgent: null,
    deviceName: null,
    systemName: null,
    formFactor: null,
    tvPlatform: null,
    nowPlaying: null,
  };

  async function goOffline(service: RemoteService) {
    const httpMock = TestBed.inject(HttpTestingController);
    let done = service.refreshTargets();
    httpMock.expectOne((req) => req.url === '/api/remote/targets').flush([target]);
    await done;
    done = service.refreshTargets();
    httpMock.expectOne((req) => req.url === '/api/remote/targets').flush([]);
    await done;
  }

  it('keeps the chip on an offline target, then releases it', async () => {
    vi.useFakeTimers();
    try {
      const { service } = setup();
      await goOffline(service);

      expect(service.targetOffline()).toBe(true);
      expect(service.selectedTarget()?.targetId).toBe('tv#1');

      vi.advanceTimersByTime(46_000);
      expect(service.selectedTargetId()).toBeNull();
      expect(service.selectedTarget()).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it('holds the selection while the target answers again in time', async () => {
    vi.useFakeTimers();
    try {
      const { service, remoteState } = setup();
      await goOffline(service);

      vi.advanceTimersByTime(30_000);
      remoteState.set(frame());
      service.ingestState();
      vi.advanceTimersByTime(30_000);

      expect(service.targetOffline()).toBe(false);
      expect(service.selectedTargetId()).toBe('tv#1');
    } finally {
      vi.useRealTimers();
    }
  });

  it('reports a failed browse itself instead of letting the interceptor toast it', async () => {
    const { service } = setup();
    const httpMock = TestBed.inject(HttpTestingController);
    const done = service.browse({ mediaId: 7, mediaType: 'movie' }, false);
    const req = httpMock.expectOne((r) => r.url === '/api/remote/tv%231/command');
    expect(req.request.context.get(SKIP_ERROR_TOAST)).toBe(true);
    req.flush({ message: 'remote.error_device_offline' }, { status: 404, statusText: 'Not Found' });
    await done;
  });
});

describe('RemoteService rows', () => {
  it('follow what a TV that is not watched plays, until it stops', () => {
    const { service, sse } = setup({ selected: null });
    service.targets.set([{ targetId: 'tv#1', nowPlaying: null }, { targetId: 'tv#2', nowPlaying: null }] as RemoteTarget[]);
    const row = () => service.targets()[0].nowPlaying;
    sse.remoteStates.next(frame({ queue: { itemIds: [1], index: 0, shuffle: false, repeat: 'off' } }));
    expect(row()).toMatchObject({ mediaTitle: 'A series', state: 'playing' });
    sse.remoteStates.next(frame({ state: 'paused' }));
    expect(row()?.state).toBe('paused');
    expect(row()?.queue?.itemIds).toEqual([1]);
    sse.stopped.next({ targetId: 'tv#1', sessionId: 'a-preload' });
    expect(row()).not.toBeNull();
    sse.stopped.next({ targetId: 'tv#1', sessionId: 'sid-1' });
    sse.remoteStates.next(frame());
    expect(row()).toBeNull();
    expect(service.targets()[1].nowPlaying).toBeNull();
  });
});

describe('RemoteService late commands', () => {
  const HOUR = 3_600_000;
  const play = (expiresAt: number): RemoteCommand => ({ type: 'remote.command', cmdId: 'c', expiresAt, byTargetId: null, action: 'play' });

  /** The server's clock runs `behind` this device's. */
  async function received(cmd: RemoteCommand, behind: number): Promise<number> {
    const { service, sse } = setup({ selected: null });
    const applied = vi.fn();
    service.validated.subscribe(applied);
    sse.commands.next(cmd);
    const t = Date.now() - behind;
    TestBed.inject(HttpTestingController).match('/api/time').forEach((r) => r.flush({ t1: t, t2: t }));
    await new Promise((done) => setTimeout(done));
    return applied.mock.calls.length;
  }

  it('applies a live command on a device whose clock is ahead', async () => {
    expect(await received(play(Date.now() - HOUR + 10_000), HOUR)).toBe(1);
  });

  it('drops a command that is late for the server too', async () => {
    expect(await received(play(Date.now() - 60_000), 0)).toBe(0);
  });

  it('asks nothing for a command in time', () => {
    const { service, sse } = setup({ selected: null });
    const applied = vi.fn();
    service.validated.subscribe(applied);
    sse.commands.next(play(Date.now() + 10_000));
    expect(applied).toHaveBeenCalledOnce();
    TestBed.inject(HttpTestingController).expectNone('/api/time');
  });
});

describe('RemoteService screen', () => {
  const idle = { active: false, nearby: true, field: null };

  it('keeps a screen event newer than the listing in flight, and forgets the list of another account', async () => {
    const { service, sse } = setup();
    const http = TestBed.inject(HttpTestingController);
    const idle = { active: true, nearby: false, field: null };
    const field = { id: '1', kind: 'search', secret: false, text: '' };
    service.targets.set([{ targetId: 'tv#1', screen: idle } as RemoteTarget]);
    void service.refreshTargets();
    sse.screens.next({ targetId: 'tv#1', active: true, field });
    http.expectOne((r) => r.url === '/api/remote/targets').flush([{ targetId: 'tv#1', nowPlaying: null, screen: { ...idle, nearby: true } }]);
    await vi.waitFor(() => expect(service.targets()[0].screen).toEqual({ active: true, nearby: true, field }));
    account.set({ id: 2 });
    expect(service.targets()).toEqual([]);
    account.set({ id: 1 });
  });

  it('writes remote.screen on the row and lists again when the TV wakes', () => {
    const { service, sse } = setup({ selected: null });
    const http = TestBed.inject(HttpTestingController);
    service.targets.set([{ targetId: 'tv#1', screen: idle } as RemoteTarget]);
    const field = { id: 'f1', kind: 'search', secret: false, text: 'a' };
    sse.screens.next({ targetId: 'tv#1', active: true, field });
    expect(service.targets()[0].screen).toEqual({ active: true, nearby: true, field });
    expect(http.match((r) => r.url === '/api/remote/targets')).toHaveLength(1);
    sse.screens.next({ targetId: 'tv#1', active: true, field: null });
    expect(service.targets()[0].screen?.field).toBeNull();
    http.expectNone((r) => r.url === '/api/remote/targets');
  });
});

describe('RemoteService target actions', () => {
  const row = (actions?: string[]): RemoteTarget => ({
    targetId: 'tv#1', userAgent: null, deviceName: null, systemName: null, formFactor: null, tvPlatform: null, nowPlaying: null, actions,
  });

  it('takes everything without a declaration and only what is declared otherwise', () => {
    expect(targetSupports(row(), 'volume')).toBe(true);
    expect(targetSupports(row(['play', 'resume']), 'volume')).toBe(false);
    expect(targetSupports(row(['play', 'resume']), 'play')).toBe(true);
  });

  it('takes a load of the file it holds when it declares resume, as the server does', () => {
    expect(targetCanLoad(row(['play', 'resume']), true)).toBe(true);
    expect(targetCanLoad(row(['play', 'resume']), false)).toBe(false);
    expect(targetCanLoad(row(['play']), true)).toBe(false);
    expect(targetCanLoad(row(['load']), false)).toBe(true);
  });

  it('keeps the target online when a command is refused as unsupported', async () => {
    const { service } = setup();
    const httpMock = TestBed.inject(HttpTestingController);
    const done = service.send('tv#1', { action: 'volume', level: 0.5 });
    httpMock
      .expectOne((r) => r.url === '/api/remote/tv%231/command')
      .flush({ message: 'remote.error_unsupported_action' }, { status: 409, statusText: 'Conflict' });
    await done;
    expect(service.targetOffline()).toBe(false);
    expect(service.pendingAction()).toBeNull();
  });

  const sent = (http: HttpTestingController, action: string) =>
    http.expectOne((r) => r.url === '/api/remote/tv%231/command' && r.body.action === action);

  it('gives back a refused load even when a later command was sent before the refusal', async () => {
    const { service, remoteState } = setup();
    const http = TestBed.inject(HttpTestingController);
    const load = service.send('tv#1', { action: 'load', mediaFileId: 9 });
    const pause = service.send('tv#1', { action: 'pause' });
    sent(http, 'pause').flush({ cmdId: 'c2' });
    sent(http, 'load').flush({ message: 'x' }, { status: 409, statusText: 'Conflict' });
    await Promise.all([load, pause]);
    http.match('/api/remote/targets').forEach((r) => r.flush([]));

    remoteState.set(frame({ mediaFileId: 2 }));
    service.ingestState();
    expect(service.targetState()?.mediaFileId).toBe(2);
  });

  it('leaves the reading to a later load when an earlier one is refused', async () => {
    const { service, remoteState } = setup();
    const http = TestBed.inject(HttpTestingController);
    const first = service.send('tv#1', { action: 'load', mediaFileId: 8 });
    const second = service.send('tv#1', { action: 'load', mediaFileId: 9 });
    const [a, b] = http.match((r) => r.url === '/api/remote/tv%231/command');
    a.flush({ message: 'x' }, { status: 409, statusText: 'Conflict' });
    b.flush({ cmdId: 'c2' });
    await Promise.all([first, second]);

    remoteState.set(frame({ mediaFileId: 2 }));
    service.ingestState();
    expect(service.targetState()).toBeNull();
    remoteState.set(frame({ mediaFileId: 9 }));
    service.ingestState();
    expect(service.targetState()?.mediaFileId).toBe(9);
  });

  it('takes a load of the file the account row holds on another target of the same device', () => {
    const { service } = setup({ held: { targetId: 'tv#tab', mediaFileId: 5 } });
    service.targets.set([{ ...row(['play', 'resume']), targetId: 'tv#native' }]);
    expect(service.canLoad('tv#native', 5)).toBe(true);
    expect(service.canLoad('tv#native', 6)).toBe(false);
  });
});
