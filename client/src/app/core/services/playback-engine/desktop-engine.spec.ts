import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { DesktopEngine } from './desktop-engine';
import type { DesktopEvent, DesktopSubtitleTrack } from '../../plugins/desktop-player.bridge';

const SRV = 'https://srv/api/streaming';
const url = (id: number) => `${SRV}/media/1/subtitles/${id}?token=t`;
const downloaded = (id: number) => `${SRV}/media/1/subtitles/${id}/download?token=t`;

let nextId = 0;
const embedded = (over: Partial<DesktopSubtitleTrack> = {}): DesktopSubtitleTrack => ({
  id: String(++nextId),
  language: 'fre',
  label: '',
  forced: false,
  selected: false,
  image: false,
  external: false,
  source: null,
  ffIndex: null,
  ...over,
});
const sidecar = (id: number, over: Partial<DesktopSubtitleTrack> = {}) =>
  embedded({ language: 'fr', external: true, source: downloaded(id), ...over });

interface Bridge {
  load: ReturnType<typeof vi.fn>;
  subAdd: ReturnType<typeof vi.fn>;
  getSubtitleTracks: ReturnType<typeof vi.fn>;
  selectSubtitleTrack: ReturnType<typeof vi.fn>;
  selectAudioTrack: ReturnType<typeof vi.fn>;
  stop: ReturnType<typeof vi.fn>;
  getQoe: ReturnType<typeof vi.fn>;
  emit: (event: DesktopEvent) => void;
}

function installBridge(): Bridge {
  let handler: (event: DesktopEvent) => void = () => {};
  const ok = () => vi.fn(() => Promise.resolve());
  const bridge: Bridge = {
    load: ok(),
    subAdd: ok(),
    getSubtitleTracks: vi.fn(() => Promise.resolve([] as DesktopSubtitleTrack[])),
    selectSubtitleTrack: ok(),
    selectAudioTrack: ok(),
    stop: ok(),
    getQoe: vi.fn(),
    emit: (e) => handler(e),
  };
  (window as any).fliksDesktop = {
    ...bridge,
    setSubtitleStyle: ok(),
    setFillScreen: ok(),
    on: (h: (event: DesktopEvent) => void) => {
      handler = h;
      return () => {};
    },
  };
  return bridge;
}

describe('DesktopEngine subtitle selection', () => {
  let bridge: Bridge;
  let engine: DesktopEngine;

  const tracksChanged = (subtitleTracks: DesktopSubtitleTrack[], audioTracks = []) =>
    bridge.emit({ type: 'tracksChanged', payload: { audioTracks, subtitleTracks } });
  /** The id the engine last told mpv to select (null = off). */
  const lastSelected = () => bridge.selectSubtitleTrack.mock.lastCall?.[0];

  beforeEach(async () => {
    nextId = 0;
    bridge = installBridge();
    engine = new DesktopEngine();
    await engine.init(document.createElement('div'));
  });

  afterEach(() => {
    delete (window as any).fliksDesktop;
  });

  /** Mimics the player: add the sidecar, then select its handle. */
  async function pick(
    sub: { id: number; language?: string; forced?: boolean; index?: number },
    list: DesktopSubtitleTrack[],
  ) {
    bridge.getSubtitleTracks.mockResolvedValue(list);
    const handle = await engine.addTextTrack(
      url(sub.id),
      sub.language ?? 'fr',
      '',
      sub.forced ?? false,
      sub.index ?? 0,
    );
    engine.selectTextTrack({ ...handle, embIndex: null, image: false });
  }

  it('picks the sidecar it added, not the first track of the same language', async () => {
    const full = sidecar(1);
    const sdh = sidecar(2);
    await pick({ id: 2 }, [full, sdh]);
    expect(lastSelected()).toBe(sdh.id);
    expect(bridge.subAdd).toHaveBeenCalledWith(downloaded(2), '', 'fr');
  });

  it('keeps that pick when mpv later reports an unchanged track list', async () => {
    const full = sidecar(1);
    const sdh = sidecar(2);
    await pick({ id: 2 }, [full, sdh]);
    tracksChanged([full, sdh]);
    expect(lastSelected()).toBe(sdh.id);
  });

  it('prefers an external sidecar over an embedded track of the same language', async () => {
    const container = embedded({ language: 'fre', ffIndex: 3 });
    const srt = sidecar(7);
    await pick({ id: 7, language: 'fr' }, [container, srt]);
    expect(lastSelected()).toBe(srt.id);
  });

  it('keeps an external forced sub forced', async () => {
    const full = sidecar(1);
    const forced = sidecar(2, { forced: true });
    await pick({ id: 2, forced: true }, [full, forced]);
    expect(lastSelected()).toBe(forced.id);
  });

  it('matches an embedded pick by container stream index, not list position', async () => {
    const first = embedded({ language: 'eng', ffIndex: 2 });
    const second = embedded({ language: 'und', ffIndex: 5 });
    tracksChanged([first, second]);
    engine.selectTextTrack({ language: 'fr', forced: false, embIndex: 5, image: false });
    expect(lastSelected()).toBe(second.id);
  });

  it('draws an embedded track from the container when the player passes no sidecar', async () => {
    const container = embedded({ language: 'en', ffIndex: 2 });
    bridge.getSubtitleTracks.mockResolvedValue([container]);
    const handle = await engine.addTextTrack('', 'en', '', false, 0);
    tracksChanged([container]);
    engine.selectTextTrack({ ...handle, embIndex: 2, image: false });
    expect(bridge.subAdd).not.toHaveBeenCalled();
    expect(lastSelected()).toBe(container.id);
  });

  it.each([true, false])('tells the player whether the pick keeps its ASS styling (styled=%s)', (styled) => {
    tracksChanged([embedded({ language: 'en', ffIndex: 2 })]);
    engine.selectTextTrack({ language: 'en', forced: false, embIndex: 2, image: false, styled });
    expect(bridge.selectSubtitleTrack.mock.lastCall?.[1]).toBe(styled);
  });

  it('selects an image subtitle by stream index', () => {
    const text = embedded({ language: 'en', ffIndex: 2 });
    const pgs = embedded({ language: 'en', ffIndex: 4, image: true });
    tracksChanged([text, pgs]);
    engine.selectTextTrack({ language: 'en', forced: false, embIndex: 4, image: true });
    expect(lastSelected()).toBe(pgs.id);
  });

  it('uses the ordinal for a pick with no other identity, within image-ness', () => {
    const text = embedded({ language: 'en' });
    const pgsA = embedded({ language: 'en', image: true });
    const pgsB = embedded({ language: 'en', image: true });
    tracksChanged([text, pgsA, pgsB]);
    engine.selectTextTrack({ language: 'en', forced: false, index: 1, image: true });
    expect(lastSelected()).toBe(pgsB.id);
  });

  it('never shows another language when the pick cannot be resolved', () => {
    tracksChanged([embedded({ language: 'eng', ffIndex: 1 })]);
    engine.selectTextTrack({ language: 'fr', forced: false, image: false });
    expect(lastSelected()).toBeNull();
  });

  it('never lands on a sibling when the picked source is gone', async () => {
    const other = sidecar(1);
    await pick({ id: 2 }, [other]);
    expect(lastSelected()).toBeNull();
  });

  it('resolves a pick that arrives before its track', async () => {
    await pick({ id: 2 }, []);
    expect(lastSelected()).toBeNull();
    const added = sidecar(2);
    tracksChanged([added]);
    expect(lastSelected()).toBe(added.id);
  });

  it('asserts subtitles off when nothing is desired and the new track list arrives', () => {
    const auto = embedded({ selected: true });
    tracksChanged([auto]);
    expect(lastSelected()).toBeNull();
  });

  it('turning subtitles off clears the pick so a later list does not revive it', async () => {
    const sdh = sidecar(2);
    await pick({ id: 2 }, [sdh]);
    engine.setTextVisibility(false);
    tracksChanged([sdh]);
    expect(lastSelected()).toBeNull();
  });

  it('reports 1x after a load, as mpv restarts at normal speed', async () => {
    (engine as unknown as { _playbackRate: number })._playbackRate = 1.05;
    await engine.load('https://srv/next.m3u8');
    expect(engine.playbackRate).toBe(1);
  });

  it('does not carry the previous item track list into the next load', async () => {
    const old = sidecar(2);
    await pick({ id: 2 }, [old]);
    await engine.load('https://srv/next.m3u8');
    bridge.selectSubtitleTrack.mockClear();
    engine.selectTextTrack({ language: 'fr', forced: false, image: false });
    expect(lastSelected()).toBeNull();
  });

  it('shows nothing of the previous pick on the next item', async () => {
    const old = sidecar(2);
    await pick({ id: 2 }, [old]);
    await engine.load('https://srv/next.m3u8');
    tracksChanged([embedded({ language: 'fre', ffIndex: 1, selected: true })]);
    expect(lastSelected()).toBeNull();
  });

  it('keeps the new item track list that arrives while load() is pending', async () => {
    const next = sidecar(9);
    bridge.load.mockImplementation(async () => tracksChanged([next]));
    await engine.load('https://srv/next.m3u8');
    bridge.getSubtitleTracks.mockResolvedValue([next]);
    const handle = await engine.addTextTrack(url(9), 'fr', '', false, 0);
    engine.selectTextTrack({ ...handle, embIndex: null, image: false });
    expect(lastSelected()).toBe(next.id);
  });
});

describe('DesktopEngine audio', () => {
  afterEach(() => {
    delete (window as any).fliksDesktop;
  });

  it('passes the preferred language to load and maps audio-<i> back to mpv ids', async () => {
    const bridge = installBridge();
    const engine = new DesktopEngine();
    await engine.init(document.createElement('div'));
    engine.configure({ preferredAudioLanguage: 'fr' });
    await engine.load('https://srv/m.m3u8');
    expect(bridge.load).toHaveBeenCalledWith(expect.objectContaining({ audioLanguage: 'fr' }));

    bridge.emit({
      type: 'tracksChanged',
      payload: {
        audioTracks: [
          { id: '3', language: 'en', label: '', selected: true },
          { id: '4', language: 'fr', label: '', selected: false },
        ],
        subtitleTracks: [],
      },
    });
    await engine.selectAudioTrack('audio-1');
    expect(bridge.selectAudioTrack).toHaveBeenCalledWith('4');
  });
});

describe('DesktopEngine read-ahead across loads', () => {
  it("drops the previous stream's buffer on the next open", async () => {
    nextId = 0;
    const bridge = installBridge();
    const engine = new DesktopEngine();
    await engine.init(document.createElement('div'));
    bridge.emit({ type: 'timeUpdate', payload: { position: 5, duration: 100, buffered: 60 } });
    expect(engine.waitingForData).toBe(false);
    await engine.load('https://srv/next.m3u8');
    expect(engine.waitingForData).toBe(true);
    delete (window as any).fliksDesktop;
  });
});

describe('DesktopEngine open retry', () => {
  const transportError: DesktopEvent = { type: 'error', payload: { code: 2, message: 'loading failed' } };
  let bridge: Bridge;
  let engine: DesktopEngine;
  let errors: unknown[];

  beforeEach(async () => {
    vi.useFakeTimers();
    bridge = installBridge();
    engine = new DesktopEngine();
    await engine.init(document.createElement('div'));
    errors = [];
    engine.on('error', (e) => errors.push(e));
    await engine.load('https://srv/api/stream/1?token=t', 0);
  });

  afterEach(() => {
    vi.useRealTimers();
    delete (window as any).fliksDesktop;
  });

  it('reopens the same load on a transport error, then reports the third one', async () => {
    for (let i = 0; i < 2; i++) {
      bridge.emit(transportError);
      await vi.runAllTimersAsync();
    }
    expect(bridge.load).toHaveBeenCalledTimes(3);
    expect(bridge.load.mock.calls[2][0]).toEqual(bridge.load.mock.calls[0][0]);
    expect(errors).toHaveLength(0);

    bridge.emit(transportError);
    expect(errors).toHaveLength(1);
  });

  it('reports a decode error at once', () => {
    bridge.emit({ type: 'error', payload: { code: -1, message: 'loading failed' } });
    expect(errors).toHaveLength(1);
  });

  it('drops a pending retry once another item loads', async () => {
    bridge.emit(transportError);
    await engine.load('https://srv/api/stream/2?token=t', 0);
    await vi.runAllTimersAsync();
    expect(bridge.load).toHaveBeenCalledTimes(2);
  });
});

describe('DesktopEngine getQoeSample', () => {
  const qoe = {
    droppedFrames: 4,
    decodedFrames: 900,
    bandwidthBps: 8_000_000,
    bufferAheadS: 12,
    variantBitrate: 5_000_000,
    width: 1920,
    height: 1080,
    videoCodec: 'hevc',
    decoderName: 'vaapi',
    hwDecoder: true,
  };

  afterEach(() => {
    vi.useRealTimers();
    delete (window as any).fliksDesktop;
  });

  it('adds the engine name and cmcd flag to what main reports', async () => {
    const bridge = installBridge();
    bridge.getQoe.mockResolvedValue(qoe);
    expect(await new DesktopEngine().getQoeSample()).toEqual({ engine: 'mpv', cmcd: false, ...qoe });
  });

  it('is null when the bridge fails', async () => {
    const bridge = installBridge();
    bridge.getQoe.mockRejectedValue(new Error('boom'));
    expect(await new DesktopEngine().getQoeSample()).toBeNull();
  });
});

describe('DesktopEngine window events', () => {
  afterEach(() => {
    delete (window as any).fliksDesktop;
  });

  it('tells the player when the shell hides the window', async () => {
    const bridge = installBridge();
    const engine = new DesktopEngine();
    await engine.init(document.createElement('div'));
    const hidden = vi.fn();
    engine.on('windowHidden', hidden);
    bridge.emit({ type: 'windowHidden' });
    expect(hidden).toHaveBeenCalledTimes(1);
  });
});
