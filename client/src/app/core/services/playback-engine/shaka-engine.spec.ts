import { beforeEach, describe, expect, it, vi } from 'vitest';
import { ShakaEngine } from './shaka-engine';
import { LoadTimeoutError } from './playback-error';
import { SEGMENT_WAIT_MS } from './server-wait';

const player = vi.hoisted(() => {
  const defaults = {
    attach: () => Promise.resolve(),
    getVariantTracks: () => [] as unknown[],
    getTextTracks: () => [] as unknown[],
    load: () => Promise.resolve(),
    destroy: () => Promise.resolve(),
    getConfiguration: () => ({ cmcd: { enabled: true } }),
  };
  const p = {
    attach: vi.fn(),
    configure: vi.fn(),
    setVideoContainer: vi.fn(),
    getNetworkingEngine: () => ({ registerResponseFilter: vi.fn() }),
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
    getVariantTracks: vi.fn(),
    selectVariantTrack: vi.fn(),
    getStats: vi.fn(),
    getConfiguration: vi.fn(),
    getTextTracks: vi.fn(),
    addTextTrackAsync: vi.fn(),
    load: vi.fn(),
    destroy: vi.fn(),
    retryStreaming: vi.fn(),
  };
  /** Drops calls, queued `Once` values and per-test overrides, then reinstalls the defaults. */
  const reset = () => {
    for (const fn of Object.values(p)) if (vi.isMockFunction(fn)) fn.mockReset();
    for (const [k, impl] of Object.entries(defaults)) (p as any)[k].mockImplementation(impl);
  };
  return Object.assign(p, { reset });
});

vi.mock('shaka-player', () => ({
  default: {
    polyfill: { installAll: () => {} },
    Player: class {
      static isBrowserSupported = () => true;
      constructor() {
        return player;
      }
    },
    text: { UITextDisplayer: class {} },
    net: { NetworkingEngine: { RequestType: { MANIFEST: 0, SEGMENT: 1 } } },
    util: { Error: class {} },
  },
}));

async function initEngine(): Promise<ShakaEngine> {
  const container = document.createElement('div');
  const video = document.createElement('video');
  container.appendChild(video);
  const engine = new ShakaEngine();
  await engine.init(video);
  return engine;
}

beforeEach(() => player.reset());

describe('ShakaEngine request timeouts', () => {
  const configured = () => Object.assign({}, ...player.configure.mock.calls.map((c) => c[0]));

  it('configures segment and manifest timeouts above the server segment wait', async () => {
    await initEngine();
    for (const part of [configured().streaming, configured().manifest]) {
      expect(part.retryParameters.timeout).toBeGreaterThan(SEGMENT_WAIT_MS);
      expect(part.retryParameters.connectionTimeout).toBeGreaterThan(SEGMENT_WAIT_MS);
    }
  });
});

describe('ShakaEngine waiting for data', () => {
  const ranges = (...r: [number, number][]) => ({ length: r.length, start: (i: number) => r[i][0], end: (i: number) => r[i][1] });

  it.each<[string, [number, number][], boolean]>([
    ['nothing buffered', [], true],
    ['little ahead', [[0, 12]], true],
    ['plenty ahead', [[0, 40]], false],
    ['a gap with data just past it', [[12, 40]], false],
    ['data far past the playhead', [[60, 90]], true],
  ])('%s', async (_, buffered, waiting) => {
    const engine = await initEngine();
    Object.defineProperty(engine, 'video', { value: { currentTime: 10, buffered: ranges(...buffered) } });
    expect(engine.waitingForData).toBe(waiting);
  });
});

describe('ShakaEngine audio tracks', () => {
  it('lists one track per audio rendition and flags the one the active variant plays', async () => {
    const engine = await initEngine();
    player.getVariantTracks.mockReturnValue([
      { audioId: 4, videoId: 0, language: 'en', audioCodec: 'aac', active: false },
      { audioId: 7, videoId: 0, language: 'fr', audioCodec: 'aac', active: true },
      { audioId: 4, videoId: 1, language: 'en', audioCodec: 'aac', active: false },
      { audioId: 7, videoId: 1, language: 'fr', audioCodec: 'aac', active: false },
    ]);

    expect(engine.getAudioTracks().map((t) => [t.id, t.selected])).toEqual([
      ['shaka-4', false],
      ['shaka-7', true],
    ]);
  });

  it('holds an audio switch asked during load until the load resolves', async () => {
    const engine = await initEngine();
    let resolveLoad!: () => void;
    player.load.mockReturnValue(new Promise<void>((r) => (resolveLoad = r)));
    const commentary = { audioId: 9, videoId: 0, active: false };
    player.getVariantTracks.mockReturnValue([{ audioId: 3, videoId: 0, active: true }, commentary]);

    const loading = engine.load('master.m3u8');
    const switching = engine.selectAudioTrack('shaka-9');
    await Promise.resolve();
    expect(player.selectVariantTrack).not.toHaveBeenCalled();

    resolveLoad();
    await Promise.all([loading, switching]);
    expect(player.selectVariantTrack).toHaveBeenCalledWith(commentary, true);
  });
});

describe('ShakaEngine subtitle authority', () => {
  it('leaves forced subtitles to the app, so an explicit Off survives every load', async () => {
    await initEngine();
    expect(player.configure).toHaveBeenCalledWith(
      expect.objectContaining({ accessibility: { handleForcedSubtitlesAutomatically: false } }),
    );
  });
});

describe('ShakaEngine.configure', () => {
  it('maps the preferred audio language onto preferredAudio', async () => {
    const engine = await initEngine();
    engine.configure({ preferredAudioLanguage: 'fr' });
    expect(player.configure).toHaveBeenLastCalledWith({ preferredAudio: [{ language: 'fr' }] });
    engine.configure({ preferredAudioLanguage: '' });
    expect(player.configure).toHaveBeenLastCalledWith({ preferredAudio: [] });
  });
});

describe('ShakaEngine.addTextTrack', () => {
  const rendition = (id: number, language: string, forced = false) => ({ id, language, forced });

  it('matches the HLS rendition of the picked language, forced-ness and ordinal', async () => {
    const engine = await initEngine();
    const tracks = [rendition(1, 'en'), rendition(2, 'fr'), rendition(3, 'fr'), rendition(4, 'fr', true)];
    player.getTextTracks.mockReturnValue(tracks);

    expect(await engine.addTextTrack('u', 'fre', 'Français', false, 1)).toBe(tracks[2]);
    expect(await engine.addTextTrack('u', 'fre', 'Français', true, 0)).toBe(tracks[3]);
    expect(player.addTextTrackAsync).not.toHaveBeenCalled();
  });

  it('sideloads the WebVTT when the stream carries no rendition (DirectPlay)', async () => {
    const engine = await initEngine();
    const added = { id: 9, language: 'fr', forced: false };
    player.addTextTrackAsync.mockResolvedValue(added);

    expect(await engine.addTextTrack('https://x/subtitles/5', 'fr', 'Français', false)).toBe(added);
    expect(player.addTextTrackAsync).toHaveBeenCalledWith(
      'https://x/subtitles/5', 'fr', 'subtitles', 'text/vtt', undefined, 'Français', false,
    );
  });

  it('sideloads once per URL, and never matches a sideloaded track as a rendition', async () => {
    const engine = await initEngine();
    const first = { id: 9, language: 'fr', forced: false };
    const second = { id: 10, language: 'fr', forced: false };
    player.addTextTrackAsync.mockResolvedValueOnce(first).mockResolvedValueOnce(second);

    expect(await engine.addTextTrack('u1', 'fr', 'A')).toBe(first);
    player.getTextTracks.mockReturnValue([first]);
    expect(await engine.addTextTrack('u1', 'fr', 'A')).toBe(first);
    expect(await engine.addTextTrack('u2', 'fr', 'B', false, 1)).toBe(second);
    expect(player.addTextTrackAsync).toHaveBeenCalledTimes(2);
  });

  it('forgets the sideloaded tracks with the manifest', async () => {
    const engine = await initEngine();
    player.addTextTrackAsync.mockResolvedValue({ id: 9, language: 'fr' });
    await engine.addTextTrack('u1', 'fr', 'A');
    await engine.load('https://x/video.mp4');
    await engine.addTextTrack('u1', 'fr', 'A');
    expect(player.addTextTrackAsync).toHaveBeenCalledTimes(2);
  });

  it('rejects rather than show another language', async () => {
    const engine = await initEngine();
    player.getTextTracks.mockReturnValue([rendition(1, 'en')]);
    await expect(engine.addTextTrack('', 'fr', 'Français')).rejects.toThrow();
    expect(player.addTextTrackAsync).not.toHaveBeenCalled();
  });
});

describe('ShakaEngine.getQoeSample', () => {
  it('maps shaka stats, the active variant and the buffer ahead of the playhead', async () => {
    const container = document.createElement('div');
    const video = document.createElement('video');
    container.appendChild(video);
    Object.defineProperty(video, 'currentTime', { value: 10 });
    Object.defineProperty(video, 'buffered', {
      value: { length: 1, start: () => 0, end: () => 14.5 },
    });
    const engine = new ShakaEngine();
    await engine.init(video);
    player.getStats.mockReturnValue({ droppedFrames: 3, decodedFrames: 900, estimatedBandwidth: 8e6 });
    player.getVariantTracks.mockReturnValue([
      { active: false, bandwidth: 1 },
      { active: true, bandwidth: 5e6, width: 1920, height: 1080, videoCodec: 'hvc1' },
    ]);

    expect(await engine.getQoeSample()).toEqual({
      engine: 'shaka',
      cmcd: true,
      droppedFrames: 3,
      decodedFrames: 900,
      bandwidthBps: 8e6,
      bufferAheadS: 4.5,
      variantBitrate: 5e6,
      width: 1920,
      height: 1080,
      videoCodec: 'hvc1',
      decoderName: null,
      hwDecoder: null,
    });
  });

  it('enables CMCD in query mode', async () => {
    await initEngine();
    expect(player.configure).toHaveBeenCalledWith(
      expect.objectContaining({ cmcd: { enabled: true, useHeaders: false } }),
    );
  });

  it('turns CMCD off for a stored copy and back on for a stream', async () => {
    const engine = await initEngine();
    await engine.load('offline:manifest/idb/v5/2');
    expect(player.configure).toHaveBeenLastCalledWith({ cmcd: { enabled: false } });
    await engine.load('/api/stream/1/master.m3u8');
    expect(player.configure).toHaveBeenLastCalledWith({ cmcd: { enabled: true } });
  });

  it('keeps the segment timestamps instead of realigning them on the playlist', async () => {
    await initEngine();
    expect(player.configure).toHaveBeenCalledWith(
      expect.objectContaining({ manifest: expect.objectContaining({ hls: { ignoreManifestTimestampsInSegmentsMode: true } }) }),
    );
  });
});

describe('ShakaEngine.getQoeSample unknowns', () => {
  it('reports null rather than 0 for nothing buffered and an unknown bitrate', async () => {
    const container = document.createElement('div');
    const video = document.createElement('video');
    container.appendChild(video);
    const engine = new ShakaEngine();
    await engine.init(video);
    player.getStats.mockReturnValue({});
    player.getVariantTracks.mockReturnValue([{ active: true, bandwidth: 0 }]);
    expect(await engine.getQoeSample()).toMatchObject({ bufferAheadS: null, variantBitrate: null });
  });
});

describe('ShakaEngine buffering bridge', () => {
  async function setup(paused: boolean) {
    const container = document.createElement('div');
    const video = document.createElement('video');
    container.appendChild(video);
    Object.defineProperty(video, 'paused', { value: paused });
    const engine = new ShakaEngine();
    await engine.init(video);
    const states: string[] = [];
    engine.on('stateChanged', (e) => states.push(e.state));
    const fire = (buffering: boolean) =>
      player.addEventListener.mock.calls.find((c) => c[0] === 'buffering')![1]({ buffering });
    return { video, states, fire };
  }

  it("maps shaka's own buffering event, once per episode", async () => {
    const { video, states, fire } = await setup(false);
    fire(true);
    video.dispatchEvent(new Event('waiting'));
    fire(true);
    expect(states).toEqual(['buffering']);
    fire(false);
    expect(states).toEqual(['buffering', 'playing']);
  });

  it('does not report buffering while paused and resumes to paused', async () => {
    const { states, fire } = await setup(true);
    fire(true);
    fire(false);
    expect(states).toEqual(['paused']);
  });

  it('re-asserts buffering when canplay fires inside an open shaka episode', async () => {
    const { video, states, fire } = await setup(false);
    fire(true);
    video.dispatchEvent(new Event('canplay'));
    video.dispatchEvent(new Event('playing'));
    video.dispatchEvent(new Event('waiting'));
    expect(states).toEqual(['buffering']);
    fire(false);
    video.dispatchEvent(new Event('waiting'));
    expect(states).toEqual(['buffering', 'playing', 'buffering']);
  });

  it('a play after a pause inside an open shaka episode reports playing, then buffering', async () => {
    const { video, states, fire } = await setup(false);
    fire(true);
    video.dispatchEvent(new Event('pause'));
    video.dispatchEvent(new Event('play'));
    expect(states).toEqual(['buffering', 'paused', 'playing', 'buffering']);
  });
});

describe('ShakaEngine streaming network errors', () => {
  const fire = (event: string, detail?: unknown) => {
    for (const [name, handler] of player.addEventListener.mock.calls) {
      if (name === event) handler({ detail });
    }
  };

  it('retries streaming on a transient network error instead of failing, then gives up', async () => {
    const engine = await initEngine();
    const errors = vi.fn();
    engine.on('error', errors);
    player.retryStreaming.mockReturnValue(true);
    const failure = { category: 1, code: 1002, severity: 2 };
    for (let i = 0; i < 10; i++) fire('error', failure);
    expect(player.retryStreaming).toHaveBeenCalledTimes(10);
    expect(errors).not.toHaveBeenCalled();
    fire('error', failure);
    expect(errors).toHaveBeenCalledTimes(1);
  });

  it('fails at once on a 4xx', async () => {
    const engine = await initEngine();
    const errors = vi.fn();
    engine.on('error', errors);
    player.retryStreaming.mockReturnValue(true);
    fire('error', { category: 1, code: 1001, severity: 2, data: ['url', 404] });
    expect(player.retryStreaming).not.toHaveBeenCalled();
    expect(errors).toHaveBeenCalledTimes(1);
  });
});

describe('ShakaEngine load and element errors', () => {
  it('names the src= load timeout, which Shaka rejects with no value', async () => {
    const engine = await initEngine();
    player.load.mockReturnValueOnce(Promise.reject(undefined));
    await expect(engine.load('https://x/video.mp4')).rejects.toBeInstanceOf(LoadTimeoutError);
  });

  it('rethrows a load VIDEO_ERROR as the element error it wraps', async () => {
    const engine = await initEngine();
    player.load.mockReturnValueOnce(Promise.reject({ code: 3016, category: 3, data: [2, null, 'PIPELINE_ERROR_READ'] }));
    await expect(engine.load('https://x/video.mp4')).rejects.toMatchObject({
      source: 'media',
      code: 2,
      message: 'PIPELINE_ERROR_READ',
    });
  });

  it('leaves a VIDEO_ERROR event to the element listener, so its MediaError code survives', async () => {
    const engine = await initEngine();
    const errors: unknown[] = [];
    engine.on('error', (e) => errors.push(e));
    const onShakaError = player.addEventListener.mock.calls.find(([name]) => name === 'error')![1];
    onShakaError({ detail: { code: 3016, category: 3, severity: 2, data: [2, null, 'PIPELINE_ERROR_READ'] } });
    expect(errors).toEqual([]);
    onShakaError({ detail: { code: 4032, category: 4, severity: 2, data: [] } });
    expect(errors).toEqual([expect.objectContaining({ source: 'shaka', code: 4032 })]);
  });
});

describe('ShakaEngine clock around a load', () => {
  async function reloading() {
    const video = document.createElement('video');
    let raw = 0;
    Object.defineProperty(video, 'currentTime', { get: () => raw, set: (t: number) => (raw = t), configurable: true });
    document.createElement('div').appendChild(video);
    const engine = new ShakaEngine();
    await engine.init(video);
    const positions: number[] = [];
    engine.on('timeUpdate', (e) => positions.push(e.position));
    return { engine, positions, tick: (t: number) => ((raw = t), video.dispatchEvent(new Event('timeupdate'))) };
  }

  it('reads the start position until the stream has a clock of its own, then follows it', async () => {
    const { engine, positions, tick } = await reloading();
    let land!: () => void;
    player.load.mockReturnValue(new Promise<void>((r) => (land = r)));
    const loading = engine.load('master.m3u8', 2700);
    tick(0);
    expect(engine.currentTime).toBe(2700);

    land();
    await loading;
    tick(0);
    tick(2700.4);
    tick(2701);
    expect(positions).toEqual([2700, 2700, 2700.4, 2701]);
  });

  it('follows a stream that ignored the start position instead of freezing on it', async () => {
    const { engine, tick } = await reloading();
    await engine.load('master.m3u8', 2700);
    tick(0.5);
    expect(engine.currentTime).toBe(0.5);
  });

  it('keeps the start position of a load that failed, for the retry', async () => {
    const { engine } = await reloading();
    player.load.mockRejectedValue(new Error('x'));
    await engine.load('master.m3u8', 2700).catch(() => {});
    expect(engine.currentTime).toBe(2700);
  });

  it('forgets it on a seek to 0', async () => {
    const { engine } = await reloading();
    await engine.load('master.m3u8', 2700);
    void engine.seek(0);
    expect(engine.currentTime).toBe(0);
  });
});
