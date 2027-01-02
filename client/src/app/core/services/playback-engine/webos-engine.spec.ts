import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { LoadTimeoutError } from './playback-error';
import { SEGMENT_WAIT_MS, SERVER_WAIT_TIMEOUT_MS } from './server-wait';
import { WebOsEngine, WebOsLoadError, webOsSourceType } from './webos-engine';
import { classifyPlaybackError, isUndecodableError } from './playback-error';

function engineWith(video: Record<string, unknown>) {
  const engine = new WebOsEngine();
  (engine as unknown as { frameBaseline: unknown }).frameBaseline = { dropped: 0, decoded: 0 };
  (engine as unknown as { video: unknown }).video = {
    currentTime: 10,
    videoWidth: 1920,
    videoHeight: 1080,
    buffered: { length: 1, start: () => 0, end: () => 25 },
    ...video,
  };
  return engine;
}

describe('WebOsEngine.getQoeSample', () => {
  it('uses getVideoPlaybackQuality and the buffered range around the playhead', async () => {
    const engine = engineWith({
      getVideoPlaybackQuality: () => ({ droppedVideoFrames: 3, totalVideoFrames: 100 }),
    });
    expect(await engine.getQoeSample()).toMatchObject({
      engine: 'webos',
      cmcd: false,
      droppedFrames: 3,
      decodedFrames: 100,
      bufferAheadS: 15,
      width: 1920,
      height: 1080,
    });
  });

  it('falls back to the webkit counters', async () => {
    const engine = engineWith({ webkitDroppedFrameCount: 2, webkitDecodedFrameCount: 50 });
    expect(await engine.getQoeSample()).toMatchObject({ droppedFrames: 2, decodedFrames: 50 });
  });

  it('reports counters relative to the baseline taken at load', async () => {
    const engine = engineWith({
      getVideoPlaybackQuality: () => ({ droppedVideoFrames: 7, totalVideoFrames: 260 }),
    });
    (engine as unknown as { frameBaseline: unknown }).frameBaseline = { dropped: 5, decoded: 200 };
    expect(await engine.getQoeSample()).toMatchObject({ droppedFrames: 2, decodedFrames: 60 });
  });

  it('drops the baseline when the counters restarted below it', async () => {
    const engine = engineWith({
      getVideoPlaybackQuality: () => ({ droppedVideoFrames: 1, totalVideoFrames: 40 }),
    });
    (engine as unknown as { frameBaseline: unknown }).frameBaseline = { dropped: 5, decoded: 200 };
    expect(await engine.getQoeSample()).toMatchObject({ droppedFrames: 1, decodedFrames: 40 });
  });

  it('takes the baseline at the first sample after a load, not at load time', async () => {
    let counts = { droppedVideoFrames: 9, totalVideoFrames: 500 };
    const engine = engineWith({ getVideoPlaybackQuality: () => counts });
    (engine as unknown as { frameBaseline: unknown }).frameBaseline = null;
    expect(await engine.getQoeSample()).toMatchObject({ droppedFrames: 0, decodedFrames: 0 });
    counts = { droppedVideoFrames: 11, totalVideoFrames: 560 };
    expect(await engine.getQoeSample()).toMatchObject({ droppedFrames: 2, decodedFrames: 60 });
  });

  it('has no buffer figure when the playhead is outside every range', async () => {
    const engine = engineWith({ currentTime: 99 });
    expect((await engine.getQoeSample())?.bufferAheadS).toBeNull();
  });
});

describe('webOsSourceType', () => {
  const typeOf = (url: string, mime?: string) => decodeURIComponent(webOsSourceType(url, 0, mime)).split(';')[0];

  it('tells the native pipeline the container of a raw file', () => {
    expect(typeOf('/api/stream/1/file', 'video/x-matroska')).toBe('video/x-matroska');
    expect(typeOf('/api/stream/1/file')).toBe('video/mp4');
  });

  it('keeps the HLS type for a manifest whatever the file type', () => {
    expect(typeOf('/hls/master.m3u8', 'video/x-matroska')).toBe('application/vnd.apple.mpegurl');
  });
});

describe('WebOsEngine load failures', () => {
  function loading(fire?: (listeners: Record<string, () => void>) => void) {
    const listeners: Record<string, () => void> = {};
    return {
      error: { code: 4, message: '' },
      firstChild: null,
      appendChild: () => undefined,
      removeChild: () => undefined,
      removeAttribute: () => undefined,
      addEventListener: (e: string, fn: () => void) => (listeners[e] = fn),
      removeEventListener: () => undefined,
      load: vi.fn(() => queueMicrotask(() => fire?.(listeners))),
    };
  }

  it('rejects a native open failure as a media error the copy fallback treats as undecodable', async () => {
    const engine = new WebOsEngine();
    (engine as unknown as { video: unknown }).video = loading((l) => l['error']?.());
    const e = await engine.load('/api/stream/1/direct', 0).then(() => null, (err) => err);
    expect(e).toBeInstanceOf(WebOsLoadError);
    expect(classifyPlaybackError(e)).toEqual({ source: 'media', code: 4 });
    expect(isUndecodableError({ ...classifyPlaybackError(e), message: e.message })).toBe(true);
  });

  it('retries a <source> the browser skips with a plain src at once', async () => {
    const listeners: Record<string, () => void> = {};
    const v = {
      ...loading(),
      src: '',
      play: () => Promise.resolve(),
      addEventListener: (e: string, fn: () => void) => (listeners[e] = fn),
      appendChild: (s: HTMLSourceElement) => queueMicrotask(() => s.dispatchEvent(new Event('error'))),
      load: vi.fn(() => v.src && queueMicrotask(() => listeners['loadedmetadata']())),
    };
    const engine = new WebOsEngine();
    (engine as unknown as { video: unknown }).video = v;
    await engine.load('/api/stream/1/direct', 0, 'video/x-matroska');
    expect(v.src).toBe('/api/stream/1/direct');
    expect(v.load).toHaveBeenCalledTimes(2);
  });

  it('reports a load timeout as a timeout, past the server wait and without a second attempt', async () => {
    vi.useFakeTimers();
    try {
      const engine = new WebOsEngine();
      const v = loading();
      (engine as unknown as { video: unknown }).video = v;
      const pending = engine.load('/api/stream/1/direct', 0).then(() => null, (err) => err);
      await vi.advanceTimersByTimeAsync(SEGMENT_WAIT_MS);
      expect(v.load).toHaveBeenCalledTimes(1);
      await vi.advanceTimersByTimeAsync(SERVER_WAIT_TIMEOUT_MS - SEGMENT_WAIT_MS);
      const e = await pending;
      expect(e).toBeInstanceOf(LoadTimeoutError);
      expect(e).not.toHaveProperty('code');
      expect(v.load).toHaveBeenCalledTimes(1);
    } finally {
      vi.useRealTimers();
    }
  });

  it('settles a pending load as cancelled on unload, with no second attempt and no listener left', async () => {
    const removed: string[] = [];
    const v = { ...loading(), removeEventListener: (e: string) => removed.push(e) };
    const engine = new WebOsEngine();
    (engine as unknown as { video: unknown }).video = v;
    const pending = engine.load('/api/stream/1/direct', 0).then(() => null, (err) => err);
    await engine.unload();
    expect(await pending).toMatchObject({ name: 'WebOsLoadCancelled' });
    expect(v.load).toHaveBeenCalledTimes(1);
    expect(removed).toEqual(expect.arrayContaining(['loadedmetadata', 'error']));
  });

  it('keeps suppressing <video> errors while a newer load runs after the one it cancelled', async () => {
    const engine = new WebOsEngine();
    (engine as unknown as { video: unknown }).video = loading();
    const first = engine.load('/api/stream/1/direct', 0).then(() => null, (err) => err);
    const second = engine.load('/api/stream/2/direct', 0).then(() => null, (err) => err);
    expect(await first).toMatchObject({ name: 'WebOsLoadCancelled' });
    expect((engine as unknown as { loadingPhase: boolean }).loadingPhase).toBe(true);
    await engine.unload();
    await second;
    expect((engine as unknown as { loadingPhase: boolean }).loadingPhase).toBe(false);
  });
});

describe('WebOsEngine audio tracks', () => {
  it('names a track by its language, so the DEFAULT-first reorder of a reload keeps its id', () => {
    const before = engineWith({ audioTracks: [{ language: 'eng', enabled: true }, { language: 'ita', enabled: false }] });
    const after = engineWith({ audioTracks: [{ language: 'ita', enabled: true }, { language: 'eng', enabled: false }] });
    const idOf = (e: WebOsEngine, lang: string) => e.getAudioTracks().find((t) => t.language === lang)?.id;
    expect(idOf(after, 'ita')).toBe(idOf(before, 'ita'));
    expect(idOf(after, 'ita')).not.toBe(idOf(after, 'eng'));
  });

  it('tells apart two tracks of the same language', () => {
    const engine = engineWith({ audioTracks: [{ language: 'eng' }, { language: 'eng' }, { language: 'fra' }] });
    const ids = engine.getAudioTracks().map((t) => t.id);
    expect(new Set(ids).size).toBe(3);
  });
});

describe('WebOsEngine reload-seek', () => {
  it('lands once the reload has, not when it is asked for', async () => {
    vi.useFakeTimers();
    try {
      const engine = new WebOsEngine();
      let loaded!: () => void;
      const reload = vi.fn(() => new Promise<void>((r) => (loaded = r)));
      Object.assign(engine as object, {
        video: { currentTime: 100, buffered: { length: 0 } },
        loadedUrl: '/api/stream/1/master.m3u8',
        loadInternal: reload,
      });
      let landed = false;
      void engine.seek(10).then(() => (landed = true));
      await vi.advanceTimersByTimeAsync(1_000);
      expect([reload.mock.calls.length, landed]).toEqual([1, false]);
      loaded();
      await vi.advanceTimersByTimeAsync(0);
      expect(landed).toBe(true);
    } finally {
      vi.useRealTimers();
    }
  });
});

describe('WebOsEngine failed reload-seek', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.stubGlobal('MediaError', { MEDIA_ERR_NETWORK: 2, MEDIA_ERR_SRC_NOT_SUPPORTED: 4 });
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  function seekable() {
    const listeners: Record<string, () => void> = {};
    const engine = new WebOsEngine();
    const video = {
      currentTime: 100,
      buffered: { length: 0 },
      error: { code: 2, message: 'gone' },
      firstChild: null,
      appendChild: () => undefined,
      removeAttribute: () => undefined,
      addEventListener: (e: string, fn: () => void) => (listeners[e] = fn),
      removeEventListener: () => undefined,
      load: () => undefined,
    };
    Object.assign(engine as object, { video, loadedUrl: '/api/stream/1/master.m3u8' });
    const events: string[] = [];
    engine.on('error', (e) => events.push(`error ${e.code}`));
    engine.on('stateChanged', (e) => events.push(e.state));
    engine.on('sessionExpired', () => events.push('expired'));
    /** The open with mediaOption fails, then its plain-src retry. */
    const fail = async () => {
      for (let i = 0; i < 2; i++) {
        listeners['error']();
        await vi.advanceTimersByTimeAsync(0);
      }
    };
    return { engine, events, fail };
  }

  it('reports the failure and keeps the target as the position to recover from', async () => {
    const { engine, events, fail } = seekable();
    void engine.seek(900);
    await vi.advanceTimersByTimeAsync(1_000);
    await fail();
    expect(events).toEqual(['error 2', 'error']);
    expect(engine.currentTime).toBe(900);
  });

  it('asks for a new session first when the stream had been playing', async () => {
    const { engine, events, fail } = seekable();
    (engine as unknown as { firstFrameEmitted: boolean }).firstFrameEmitted = true;
    void engine.seek(900);
    await vi.advanceTimersByTimeAsync(1_000);
    await fail();
    expect(events).toEqual(['expired']);
  });

  it('leaves the position to a load that replaces it', async () => {
    const { engine, events } = seekable();
    void engine.seek(900);
    await vi.advanceTimersByTimeAsync(1_000);
    void engine.load('/api/stream/2/master.m3u8', 100).catch(() => {});
    await vi.advanceTimersByTimeAsync(0);
    expect(engine.currentTime).toBe(100);
    expect(events).toEqual([]);
  });
});

describe('WebOsEngine waiting for data', () => {
  it.each<[string, [number, number][], boolean]>([
    ['cannot tell with no buffered range', [], false],
    ['waits with little ahead', [[0, 12]], true],
  ])('%s', (_, ranges, waiting) => {
    const engine = new WebOsEngine();
    const buffered = { length: ranges.length, start: (i: number) => ranges[i][0], end: (i: number) => ranges[i][1] };
    Object.defineProperty(engine, 'video', { value: { currentTime: 10, buffered } });
    expect(engine.waitingForData).toBe(waiting);
  });

  it('waits for data while its own out-of-buffer seek is in flight', async () => {
    const engine = new WebOsEngine();
    const video = { currentTime: 10, buffered: { length: 0 } };
    Object.defineProperty(engine, 'video', { value: video });
    expect(engine.waitingForData).toBe(false);
    void engine.seek(500);
    expect(engine.waitingForData).toBe(true);
    await engine.unload();
    expect(engine.waitingForData).toBe(false);
  });
});
