import { HttpErrorResponse } from '@angular/common/http';
import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { heartbeatOutput } from '../../../testing/heartbeat-output.stub';
import { StreamingApiService } from '../api/streaming-api.service';
import { AuthService } from '../auth.service';
import { AutoDownloadService } from '../auto-download.service';
import { NetworkService, REACH_GRACE_MS } from '../network.service';
import { OfflinePlaybackSyncService } from '../offline-playback-sync.service';
import { QoeReporter } from '../qoe-reporter.service';
import { RemoteService } from '../remote.service';
import { ServerConfigService } from '../server-config.service';
import { SessionSyncService } from '../session-sync.service';
import { HEARTBEAT_MS, PlaybackHeartbeat, type HeartbeatSource } from './playback-heartbeat';
import { PlaybackSession } from './playback-session';

function setup(realNetwork = false) {
  const online = { value: true };
  const kind = { value: 'local' };
  const streamingApi = { updatePlaybackState: vi.fn(async (..._a: unknown[]): Promise<object | null> => ({})) };
  const offlineSync = { queue: vi.fn(), record: vi.fn(), owner: vi.fn(() => 'a'), now: vi.fn(() => Date.now()), owesWatched: vi.fn(() => false), flush: vi.fn(async () => {}) };
  const qoe = { flush: vi.fn() };
  const sessionSync = { handleSuperseded: vi.fn() };
  const autoDownload = { onItemCompleted: vi.fn() };
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      { provide: StreamingApiService, useValue: streamingApi },
      { provide: AuthService, useValue: { ensureStreamToken: vi.fn(async () => 'st'), accessToken: 'tok' } },
      realNetwork ? [] : { provide: NetworkService, useValue: { isOnline: () => online.value } },
      { provide: OfflinePlaybackSyncService, useValue: offlineSync },
      { provide: AutoDownloadService, useValue: autoDownload },
      { provide: SessionSyncService, useValue: sessionSync },
      { provide: RemoteService, useValue: { lastAppliedCmdId: () => 'c1', lastCmdRefused: () => 'busy' } },
      { provide: QoeReporter, useValue: qoe },
      { provide: ServerConfigService, useValue: { resolveUrl: (u: string) => u } },
      { provide: PlaybackSession, useValue: { kind: () => kind.value } },
    ],
  });
  return { hb: TestBed.inject(PlaybackHeartbeat), streamingApi, offlineSync, qoe, sessionSync, autoDownload, online, kind };
}

function source(mediaId: number, over: Partial<HeartbeatSource> & { out?: Record<string, unknown> } = {}): HeartbeatSource {
  const { out, ...hooks } = over;
  const output = heartbeatOutput({ sessionId: () => `s${mediaId}`, ...out });
  return {
    output: () => output,
    item: () => ({ mediaId, fileId: mediaId * 10, episodeId: undefined }),
    reportable: () => true,
    extras: () => ({}),
    onLostSession: vi.fn(),
    ...hooks,
  };
}

afterEach(() => {
  vi.useRealTimers();
  TestBed.resetTestingModule();
});

describe('PlaybackHeartbeat, a server that answers without a stream', () => {
  it('still beats once the grace is over, instead of queueing', async () => {
    vi.useFakeTimers();
    const { hb, streamingApi, offlineSync } = setup(true);
    TestBed.inject(NetworkService).server.set('answered');
    hb.register(source(1), 'page');
    await vi.advanceTimersByTimeAsync(HEARTBEAT_MS);
    expect(HEARTBEAT_MS).toBeGreaterThan(REACH_GRACE_MS);
    expect(streamingApi.updatePlaybackState).toHaveBeenCalledTimes(1);
    expect(offlineSync.queue).not.toHaveBeenCalled();
  });
});

describe('PlaybackHeartbeat, one beater while casting', () => {
  it('beats once per tick when a player page and a cast session are both registered, for the page', async () => {
    vi.useFakeTimers();
    const { hb, streamingApi } = setup();
    const receiver = source(2);
    const receiverOutput = vi.spyOn(receiver, 'output');
    hb.register(source(1), 'page');
    hb.register(receiver, 'receiver');
    await vi.advanceTimersByTimeAsync(HEARTBEAT_MS);
    expect(streamingApi.updatePlaybackState).toHaveBeenCalledTimes(1);
    expect(streamingApi.updatePlaybackState).toHaveBeenCalledWith(1, expect.objectContaining({ sessionId: 's1' }));
    expect(receiverOutput).not.toHaveBeenCalled();
  });

  it('beats for the receiver, not the page, while the session plays on Cast', async () => {
    vi.useFakeTimers();
    const { hb, streamingApi, kind } = setup();
    kind.value = 'cast';
    hb.register(source(1), 'page');
    hb.register(source(2), 'receiver');
    await vi.advanceTimersByTimeAsync(HEARTBEAT_MS);
    expect(streamingApi.updatePlaybackState).toHaveBeenCalledTimes(1);
    expect(streamingApi.updatePlaybackState).toHaveBeenCalledWith(2, expect.objectContaining({ sessionId: 's2' }));
  });

  it('beats once per tick for the cast session alone', async () => {
    vi.useFakeTimers();
    const { hb, streamingApi, kind } = setup();
    kind.value = 'cast';
    hb.register(source(2), 'receiver');
    await vi.advanceTimersByTimeAsync(HEARTBEAT_MS);
    expect(streamingApi.updatePlaybackState).toHaveBeenCalledTimes(1);
    expect(streamingApi.updatePlaybackState).toHaveBeenCalledWith(2, expect.objectContaining({ sessionId: 's2' }));
  });

  it('keeps the cast session beating once the page unregisters', async () => {
    vi.useFakeTimers();
    const { hb, streamingApi, kind } = setup();
    kind.value = 'cast';
    const unregisterPage = hb.register(source(1), 'page');
    hb.register(source(2), 'receiver');
    unregisterPage();
    await vi.advanceTimersByTimeAsync(HEARTBEAT_MS);
    expect(streamingApi.updatePlaybackState).toHaveBeenCalledTimes(1);
    expect(streamingApi.updatePlaybackState).toHaveBeenCalledWith(2, expect.anything());
  });

  it('does not stack ticks behind a beat whose PUT never settles', async () => {
    vi.useFakeTimers();
    const { hb, streamingApi } = setup();
    streamingApi.updatePlaybackState.mockImplementation(() => new Promise(() => {}));
    hb.register(source(1), 'page');
    await vi.advanceTimersByTimeAsync(HEARTBEAT_MS * 20);
    expect(streamingApi.updatePlaybackState).toHaveBeenCalledTimes(1);
  });

  it('stops its cadence with the last registration', async () => {
    vi.useFakeTimers();
    const { hb, streamingApi } = setup();
    hb.register(source(1), 'page')();
    await vi.advanceTimersByTimeAsync(HEARTBEAT_MS * 3);
    expect(streamingApi.updatePlaybackState).not.toHaveBeenCalled();
  });
});

describe('PlaybackHeartbeat payload and handling', () => {
  let t: ReturnType<typeof setup>;
  beforeEach(() => {
    t = setup();
  });

  it('builds the body from the output and the source extras', async () => {
    t.hb.register(source(1, { extras: () => ({ castDevice: 'TV', episodeLabel: 'E1' }) }), 'page');
    await t.hb.beat();
    expect(t.streamingApi.updatePlaybackState).toHaveBeenCalledWith(1, {
      positionSeconds: 30,
      durationSeconds: 100,
      mediaFileId: 10,
      episodeId: undefined,
      castDevice: 'TV',
      episodeLabel: 'E1',
      sessionId: 's1',
      state: 'playing',
      volume: 1,
      muted: false,
      lastCmdId: 'c1',
      lastCmdRefused: 'busy',
      quality: 'auto',
      qualities: [],
      audioTrackIndex: null,
      supportsVolume: true,
      subtitleId: null,
      autoplayBlocked: false,
      hasNext: false,
    });
  });

  it('beats at playhead 0 and carries no session fields without a session id', async () => {
    t.hb.register(source(1, { out: { position: () => 0, sessionId: () => undefined } }), 'page');
    await t.hb.beat();
    expect(t.streamingApi.updatePlaybackState).toHaveBeenCalledWith(1, { positionSeconds: 0, durationSeconds: 100, mediaFileId: 10, episodeId: undefined });
  });

  it('skips an output that another device reports for, and a source with nothing to report', async () => {
    t.hb.register(source(1, { out: { reportsHere: () => false } }), 'page');
    await t.hb.beat();
    t.hb.register(source(2, { reportable: () => false }), 'page');
    await t.hb.beat();
    expect(t.streamingApi.updatePlaybackState).not.toHaveBeenCalled();
  });

  it('lets the source correct the reading, and drops a non-finite one', async () => {
    const unregister = t.hb.register(source(1, { out: { position: () => 0 }, reading: ({ duration }) => ({ position: 42, duration }) }), 'page');
    await t.hb.beat();
    expect(t.streamingApi.updatePlaybackState).toHaveBeenCalledWith(1, expect.objectContaining({ positionSeconds: 42 }));
    t.streamingApi.updatePlaybackState.mockClear();
    unregister();
    t.hb.register(source(2, { out: { position: () => NaN } }), 'page');
    await t.hb.beat(true);
    expect(t.streamingApi.updatePlaybackState).not.toHaveBeenCalled();
  });

  it('throttles to one beat per 2 s unless forced', async () => {
    t.hb.register(source(1), 'page');
    await t.hb.beat();
    await t.hb.beat();
    expect(t.streamingApi.updatePlaybackState).toHaveBeenCalledTimes(1);
    await t.hb.bank();
    expect(t.streamingApi.updatePlaybackState).toHaveBeenCalledTimes(2);
  });

  it('reports an item being left as paused, so the server saves its position at once', async () => {
    t.hb.register(source(1), 'page');
    await t.hb.beat();
    await t.hb.bank();
    const states = t.streamingApi.updatePlaybackState.mock.calls.map((c) => (c[1] as { state: string }).state);
    expect(states).toEqual(['playing', 'paused']);
  });

  it('coalesces forced beats fired together into one trailing beat, never dropping the last', async () => {
    vi.useFakeTimers();
    t.hb.register(source(1), 'page');
    await t.hb.beat(true);
    await t.hb.beat(true);
    await t.hb.beat(true);
    expect(t.streamingApi.updatePlaybackState).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(300);
    expect(t.streamingApi.updatePlaybackState).toHaveBeenCalledTimes(2);
  });

  it('beatIfDue waits for the cadence since the last beat', async () => {
    t.hb.register(source(1), 'page');
    t.hb.lastSaveAt = Date.now() - 4_000;
    t.hb.beatIfDue();
    expect(t.streamingApi.updatePlaybackState).not.toHaveBeenCalled();
    t.hb.lastSaveAt = Date.now() - HEARTBEAT_MS - 500;
    t.hb.beatIfDue();
    expect(t.streamingApi.updatePlaybackState).toHaveBeenCalledTimes(1);
  });

  it('hands the background hook the body without the QoE sample, and a token', async () => {
    const background = vi.fn(async ({ token }: { token: () => Promise<string | null> }) => void (await token()));
    t.hb.register(source(1, { background, extras: () => ({ qoe: { engine: 'x' } as never }) }), 'page');
    await t.hb.beat();
    const beat = background.mock.calls[0][0] as unknown as { url: string; body: { qoe?: unknown } };
    expect(beat.url).toBe('/api/playback/media/1/state');
    expect(beat.body.qoe).toBeUndefined();
    expect(t.streamingApi.updatePlaybackState).toHaveBeenCalledWith(1, expect.objectContaining({ qoe: { engine: 'x' } }));
  });

  it('flushes the session events after each beat', async () => {
    t.hb.register(source(1), 'page');
    await t.hb.beat();
    expect(t.qoe.flush).toHaveBeenCalledWith('s1');
  });

  it('records the beat on the happy path and reports a completed item', async () => {
    t.streamingApi.updatePlaybackState.mockResolvedValueOnce({ state: { completed: true } });
    t.hb.register(source(1), 'page');
    await t.hb.beat();
    expect(t.offlineSync.record).toHaveBeenCalledWith({ mediaId: 1, mediaFileId: 10, episodeId: undefined, positionSeconds: 30, durationSeconds: 100, updatedAt: expect.any(Number) }, 'a');
    expect(t.autoDownload.onItemCompleted).toHaveBeenCalledWith(10);
  });

  it('hands a lost session to the source, unless the output has moved to another session', async () => {
    let current = 's1';
    const onLostSession = vi.fn();
    t.hb.register(source(1, { out: { sessionId: () => current }, onLostSession }), 'page');
    t.streamingApi.updatePlaybackState.mockResolvedValueOnce({ sessionLost: true });
    await t.hb.beat();
    expect(onLostSession).toHaveBeenCalledWith(30);
    t.streamingApi.updatePlaybackState.mockImplementationOnce(async () => ((current = 's2'), { sessionLost: true }));
    await t.hb.bank();
    expect(onLostSession).toHaveBeenCalledTimes(1);
  });

  it('stops for a takeover instead of recovering the session', async () => {
    const onLostSession = vi.fn();
    t.hb.register(source(1, { onLostSession }), 'page');
    t.streamingApi.updatePlaybackState.mockResolvedValueOnce({ sessionLost: true, superseded: true });
    await t.hb.beat();
    expect(t.sessionSync.handleSuperseded).toHaveBeenCalledWith('s1');
    expect(onLostSession).not.toHaveBeenCalled();
  });

  it('queues the position and tells the source when the beat fails or the device is offline', async () => {
    const onBeatFailed = vi.fn();
    t.hb.register(source(1, { onBeatFailed }), 'page');
    t.streamingApi.updatePlaybackState.mockRejectedValueOnce(new Error('network'));
    await t.hb.beat();
    expect(t.offlineSync.queue).toHaveBeenCalledTimes(1);
    expect(onBeatFailed).toHaveBeenCalledTimes(1);
    t.online.value = false;
    await t.hb.bank();
    expect(t.offlineSync.queue).toHaveBeenCalledTimes(2);
    expect(onBeatFailed).toHaveBeenCalledTimes(2);
  });

  it('queues a beat that fails after a switch for the account that sent it', async () => {
    t.hb.register(source(1), 'page');
    let fail!: (e: unknown) => void;
    t.streamingApi.updatePlaybackState.mockImplementationOnce(() => new Promise((_, reject) => (fail = reject)));
    const beat = t.hb.beat();
    await new Promise((r) => setTimeout(r));
    t.offlineSync.owner.mockReturnValue('b');
    fail(new Error('switched'));
    await beat;
    expect(t.offlineSync.queue).toHaveBeenCalledWith(expect.anything(), 'a');
  });

  it('drops a beat the server refused instead of queueing it', async () => {
    const onBeatFailed = vi.fn();
    t.hb.register(source(1, { onBeatFailed }), 'page');
    t.streamingApi.updatePlaybackState.mockRejectedValueOnce(new HttpErrorResponse({ status: 409 }));
    await t.hb.beat();
    expect(t.offlineSync.queue).not.toHaveBeenCalled();
    expect(onBeatFailed).not.toHaveBeenCalled();
  });
});

describe('PlaybackHeartbeat, an item held as watched', () => {
  it('reports the end for its remaining beats, then the next item as it reads', async () => {
    const { hb, streamingApi } = setup();
    let fileId = 10;
    const out = { position: () => 850, duration: () => 1000 };
    hb.register(source(1, { out, item: () => ({ mediaId: 1, fileId, episodeId: undefined }) }), 'page');
    hb.holdWatched(10, undefined, 1000);
    await hb.bank();
    expect(streamingApi.updatePlaybackState).toHaveBeenLastCalledWith(1, expect.objectContaining({ positionSeconds: 1000 }));
    fileId = 20;
    await hb.bank();
    fileId = 10;
    await hb.bank();
    expect(streamingApi.updatePlaybackState).toHaveBeenLastCalledWith(1, expect.objectContaining({ positionSeconds: 850 }));
  });

  it('queues a beat instead of sending it ahead of an unsent "watched"', async () => {
    const { hb, streamingApi, offlineSync } = setup();
    offlineSync.owesWatched.mockReturnValue(true);
    hb.register(source(1), 'page');
    await hb.bank();
    expect(streamingApi.updatePlaybackState).not.toHaveBeenCalled();
    expect(offlineSync.queue).toHaveBeenCalledTimes(1);
  });
});

describe('PlaybackHeartbeat, an item of its own source', () => {
  it('beats for the source the item was opened from, and keeps nothing on the device for one without history', async () => {
    const { hb, streamingApi, offlineSync } = setup();
    const writePosition = vi.fn(async () => null);
    const access = { allows: () => ({ history: false, downloads: false }), ensureStreamToken: vi.fn(), backgroundBeat: () => null, writePosition };
    hb.register(source(1, { access: access as never }), 'page');
    await hb.bank();
    expect(writePosition).toHaveBeenCalled();
    expect(streamingApi.updatePlaybackState).not.toHaveBeenCalled();
    expect(offlineSync.queue).not.toHaveBeenCalled();
  });
});
