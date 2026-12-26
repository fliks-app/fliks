import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { TranslateService } from '@ngx-translate/core';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { CAST_BRIDGE, CastService } from './cast.service';
import { CastSettingsService } from './cast-settings.service';
import { LocalNetworkService } from './local-network.service';
import { ToastService } from './toast.service';

vi.mock('@capacitor/core', async () => ({
  Capacitor: { isNativePlatform: () => false, getPlatform: () => 'web' },
  registerPlugin: () => ({
    initialize: async () => ({ available: false }),
    getCastDevices: async () => ({ devices: [] }),
  }),
}));

const AUDIO = 'AUDIO';
const TEXT = 'TEXT';

class Stub {
  constructor(..._args: unknown[]) {}
}

/** The slice of the Cast web SDK the sender touches, with a media session that records its edits. */
function stubCastSdk(tracks: { trackId: number; type: string; name: string; language: string }[]) {
  const editTracksInfo = vi.fn();
  const mediaSession = { media: { tracks }, activeTrackIds: [] as number[], editTracksInfo };
  const session = { loadMedia: vi.fn(async (_req: unknown) => {}), getMediaSession: () => mediaSession };
  vi.stubGlobal('chrome', {
    cast: {
      Image: Stub,
      media: {
        MediaInfo: Stub,
        GenericMediaMetadata: Stub,
        Track: class { constructor(public trackId: number, public type: string) {} },
        TrackType: { TEXT, AUDIO },
        TextTrackType: { SUBTITLES: 'SUBTITLES' },
        StreamType: { BUFFERED: 'BUFFERED' },
        TextTrackStyle: Stub,
        TextTrackEdgeType: { NONE: 'NONE', DROP_SHADOW: 'DROP_SHADOW' },
        LoadRequest: class { constructor(public media: unknown) {} },
        EditTracksInfoRequest: class { constructor(public activeTrackIds: number[], public textTrackStyle?: unknown) {} },
      },
    },
  });
  vi.stubGlobal('cast', {
    framework: { CastContext: { getInstance: () => ({ getCurrentSession: () => session }) } },
  });
  return { session, editTracksInfo };
}

const lastActive = (edit: ReturnType<typeof vi.fn>): number[] =>
  edit.mock.calls.at(-1)![0].activeTrackIds;

const TEXT_TRACKS = [{ trackId: 1, type: TEXT, name: 'French', language: 'fr' }];

function make(session: unknown) {
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      // Provided, not module-mocked: another spec may have loaded the service with the real plugin.
      {
        provide: CAST_BRIDGE,
        useValue: {
          plugin: { initialize: async () => ({ available: false }), getCastDevices: async () => ({ devices: [] }) },
        },
      },
      { provide: TranslateService, useValue: { instant: (k: string) => k } },
      { provide: ToastService, useValue: { error: vi.fn() } },
      {
        provide: CastSettingsService,
        useValue: {
          get: () => ({ subtitleStyle: { size: 'normal', color: 'white', background: 'transparent', shadow: 'drop' } }),
        },
      },
    ],
  });
  const svc = TestBed.inject(CastService);
  (svc as unknown as { session: unknown }).session = session;
  return svc;
}

const load = (activeSubtitleTrackId?: number) => ({
  url: 'u',
  contentType: 'application/x-mpegURL',
  title: 't',
  subtitles: [{ url: 's', language: 'fr', label: 'French' }],
  activeSubtitleTrackId,
});

describe('CastService text track picks', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
    TestBed.resetTestingModule();
  });

  it('keeps an Off tapped right after the LOAD from being undone by the re-apply', async () => {
    const { session, editTracksInfo } = stubCastSdk(TEXT_TRACKS);
    const svc = make(session);
    await svc.loadMedia(load(1));

    await svc.setActiveSubtitle(0);
    await vi.advanceTimersByTimeAsync(3000);

    expect(lastActive(editTracksInfo)).toEqual([]);
    expect(editTracksInfo).toHaveBeenCalledTimes(1);
  });

  it('re-applies the LOAD subtitle when nothing else was asked for', async () => {
    const { session, editTracksInfo } = stubCastSdk(TEXT_TRACKS);
    const svc = make(session);
    await svc.loadMedia(load(1));
    await vi.advanceTimersByTimeAsync(3000);
    expect(lastActive(editTracksInfo)).toEqual([1]);
  });

  it('applies a pick made during a LOAD to the media session that LOAD creates', async () => {
    const { session, editTracksInfo } = stubCastSdk(TEXT_TRACKS);
    let finish!: () => void;
    session.loadMedia.mockImplementation(() => new Promise<void>((resolve) => (finish = resolve)));
    const svc = make(session);
    const loading = svc.loadMedia(load(1));

    const pick = svc.setActiveSubtitle(0);
    await Promise.resolve();
    expect(editTracksInfo).not.toHaveBeenCalled();

    finish();
    await loading;
    await pick;
    await vi.advanceTimersByTimeAsync(3000);
    expect(editTracksInfo).toHaveBeenCalledTimes(1);
    expect(lastActive(editTracksInfo)).toEqual([]);
  });

  it('shows the start time of a LOAD until the receiver reaches it', async () => {
    const { session } = stubCastSdk(TEXT_TRACKS);
    let finish!: () => void;
    session.loadMedia.mockImplementation(() => new Promise<void>((resolve) => (finish = resolve)));
    const svc = make(session);
    const loading = svc.loadMedia({ ...load(), currentTime: 62 });

    svc.applyMediaUpdate({ currentTime: 61.8 });
    svc.applyMediaUpdate({ currentTime: 0 });
    expect(svc.currentTime()).toBe(62);
    finish();
    await loading;
    svc.applyMediaUpdate({ currentTime: 0 });
    expect(svc.currentTime()).toBe(62);
    svc.applyMediaUpdate({ currentTime: 62.4 });
    expect(svc.currentTime()).toBe(62.4);
  });

  it('lets the latest of two picks made during a LOAD win', async () => {
    const { session, editTracksInfo } = stubCastSdk([
      ...TEXT_TRACKS,
      { trackId: 2, type: TEXT, name: 'English', language: 'en' },
    ]);
    let finish!: () => void;
    session.loadMedia.mockImplementation(() => new Promise<void>((resolve) => (finish = resolve)));
    const svc = make(session);
    const loading = svc.loadMedia(load());

    const first = svc.setActiveSubtitle(1);
    const second = svc.setActiveSubtitle(2);
    finish();
    await Promise.all([loading, first, second]);

    expect(editTracksInfo).toHaveBeenCalledTimes(1);
    expect(lastActive(editTracksInfo)).toEqual([2]);
  });
});

describe('CastService live text track style', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    TestBed.resetTestingModule();
  });

  it('restyles the media session and keeps the active subtitle', async () => {
    const { session, editTracksInfo } = stubCastSdk(TEXT_TRACKS);
    (session.getMediaSession() as { activeTrackIds: number[] }).activeTrackIds = [1];
    const svc = make(session);
    await svc.setTextTrackStyle({ size: 'large', color: 'yellow', shadow: 'none', background: 'semi', bottomMargin: 10 });
    const req = editTracksInfo.mock.calls.at(-1)![0];
    expect(req.activeTrackIds).toEqual([1]);
    expect(req.textTrackStyle).toMatchObject({ fontScale: 0.975, foregroundColor: '#FFFF00FF', backgroundColor: '#00000080', customData: { bottomMargin: 10 } });
  });
});

describe('CastService audio switch', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    TestBed.resetTestingModule();
  });

  const TWINS = [
    { trackId: 5, type: AUDIO, name: 'en', language: 'en' },
    { trackId: 6, type: AUDIO, name: 'en #2', language: 'en' },
    { trackId: 7, type: AUDIO, name: 'VF', language: 'fr' },
  ];

  it('picks the second same-language track by its unique name', async () => {
    const { session, editTracksInfo } = stubCastSdk(TWINS);
    const svc = make(session);
    expect(await svc.setActiveAudioLanguage('en', 'en #2')).toBe(true);
    expect(lastActive(editTracksInfo)).toEqual([6]);
  });

  it('does not guess between tracks of one language when the name is unknown', async () => {
    const { session, editTracksInfo } = stubCastSdk(TWINS);
    const svc = make(session);
    expect(await svc.setActiveAudioLanguage('en', 'Nonexistent')).toBe(false);
    expect(editTracksInfo).not.toHaveBeenCalled();
  });

  it('falls back to an unambiguous language when the name does not match', async () => {
    const { session, editTracksInfo } = stubCastSdk(TWINS);
    const svc = make(session);
    expect(await svc.setActiveAudioLanguage('fr', 'Nonexistent')).toBe(true);
    expect(lastActive(editTracksInfo)).toEqual([7]);
  });
});

describe('CastService LOAD failure', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    TestBed.resetTestingModule();
  });

  it('rejects when the receiver refuses the LOAD and clears the pending load', async () => {
    const { session } = stubCastSdk(TEXT_TRACKS);
    session.loadMedia.mockRejectedValue(new Error('Invalid Request'));
    const svc = make(session);

    await expect(svc.loadMedia(load(1))).rejects.toThrow('Invalid Request');
    expect((svc as unknown as { pendingLoad: unknown }).pendingLoad).toBeNull();
    await expect(svc.setActiveSubtitle(0)).resolves.toBeUndefined();
  });

  it('rejects the native path too, without the success side effects', async () => {
    const svc = make(null);
    (svc as unknown as { hasCastBridge: boolean }).hasCastBridge = true;

    await expect(svc.loadMedia(load())).rejects.toBeDefined();
  });

  it('rejects when there is no session', async () => {
    const svc = make(null);
    await expect(svc.loadMedia(load())).rejects.toThrow('No Cast session');
  });
});

describe('CastService up next', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    TestBed.resetTestingModule();
  });

  it('sends the track to queue with the customData of a LOAD, and null to drop it', () => {
    const svc = make(null);
    const sent = vi.spyOn(svc, 'sendFliks').mockImplementation(() => {});
    svc.queueNext({ ...load(), itemId: 4, sid: 's4' });
    expect(sent).toHaveBeenCalledWith({
      kind: 'queue_next',
      media: expect.objectContaining({ url: load().url, customData: expect.objectContaining({ itemId: 4, sid: 's4', title: 't' }) }),
    });
    svc.queueNext(null);
    expect(sent).toHaveBeenLastCalledWith({ kind: 'queue_next', media: null });
  });
});

describe('CastService receiver mix', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    TestBed.resetTestingModule();
  });

  it('declares a mix on the Fliks namespace, settled once the bridge has sent it', async () => {
    const svc = make(null);
    const sendMessage = vi.fn(async () => {});
    (svc as unknown as { hasCastBridge: boolean; bridge: unknown }).hasCastBridge = true;
    (svc as unknown as { bridge: unknown }).bridge = { sendMessage };
    await svc.setMix('m1', [{ url: 'u', gain: 0.5 }]);
    expect(sendMessage).toHaveBeenCalledWith({ namespace: 'urn:x-cast:media.fliks.app', message: JSON.stringify({ kind: 'mix', id: 'm1', sources: [{ url: 'u', gain: 0.5 }] }) });
  });
});

describe('CastService receiver messages', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('stores a qoe sample and signals a recoverable player_error', () => {
    const svc = make(null);
    const handle = (m: unknown) =>
      (svc as unknown as { handleReceiverMessage(raw: string): void }).handleReceiverMessage(JSON.stringify(m));
    const errors: unknown[] = [];
    svc.playbackError$.subscribe((e) => errors.push(e));
    handle({ kind: 'qoe', at: 1, sample: { engine: 'cast', playbackId: 'p' } });
    expect(svc.receiverQoe()?.sample).toMatchObject({ engine: 'cast', playbackId: 'p' });
    handle({ kind: 'player_error', httpStatus: 410 });
    expect(errors).toEqual([{}]);
  });

  it('feeds castReceiverMessage window events through the namespace filter', async () => {
    const svc = make(null);
    vi.stubGlobal('chrome', { cast: {} });
    (svc as unknown as { hasCastBridge: boolean }).hasCastBridge = true;
    await (svc as unknown as { initNative(): Promise<void> }).initNative();
    const send = (namespace: string, sample: object) =>
      window.dispatchEvent(
        new CustomEvent('castReceiverMessage', {
          detail: { namespace, message: JSON.stringify({ kind: 'qoe', at: 1, sample }) },
        }),
      );
    send('urn:x-cast:other', { engine: 'x' });
    expect(svc.receiverQoe()).toBeNull();
    send('urn:x-cast:media.fliks.app', { engine: 'cast' });
    expect(svc.receiverQoe()?.sample).toMatchObject({ engine: 'cast' });
    window.dispatchEvent(new CustomEvent('castStateChanged', { detail: { connected: false } }));
    expect(svc.receiverQoe()).toBeNull();
  });
});

describe('CastService receiver media', () => {
  const sync = (self: object) => (CastService.prototype as any).syncReceiverMedia.call(self);
  const web = (isConnected: boolean, mediaInfo: unknown, isPaused?: boolean) => ({ remotePlayer: { isConnected, mediaInfo, isPaused }, isPaused: { set: vi.fn() }, receiverMedia: { set: vi.fn() }, replaced: { set: vi.fn() } });

  it('exposes the receiver customData of a connected web session', () => {
    const data = { mediaFileId: 7, mediaId: 3 };
    const self = web(true, { customData: data });
    sync(self);
    expect(self.receiverMedia.set).toHaveBeenCalledWith(data);
  });

  it('reports media without customData as foreign, and nothing when disconnected', () => {
    const foreign = web(true, {});
    sync(foreign);
    expect(foreign.receiverMedia.set).toHaveBeenCalledWith({});
    const off = web(false, { customData: { mediaFileId: 1, mediaId: 2 } });
    sync(off);
    expect(off.receiverMedia.set).toHaveBeenCalledWith(null);
  });

  it.each([false, true])('reads the pause of media it joins (paused: %s)', (paused) => {
    const self = web(true, {}, paused);
    sync(self);
    expect(self.isPaused.set).toHaveBeenCalledWith(paused);
  });

  it('takes the customData of a native media update and tells whose media plays', () => {
    const svc = make(null);
    expect(svc.receiverPlays(7)).toBe(true);
    svc.applyMediaUpdate({ customData: { mediaId: 3, mediaFileId: 7 } });
    expect(svc.receiverPlays(7)).toBe(true);
    expect(svc.receiverPlays(8)).toBe(false);
    svc.applyMediaUpdate({ customData: {} });
    expect(svc.receiverPlays(7)).toBe(false);
  });

  it('does not trust the old media once another LOAD interrupted it', () => {
    const svc = make(null);
    svc.applyMediaUpdate({ customData: { mediaId: 3, mediaFileId: 7 } });
    svc.applyMediaUpdate({ interrupted: true, customData: { mediaId: 3, mediaFileId: 7 } });
    expect(svc.receiverPlays(7)).toBe(false);
    svc.applyMediaUpdate({ interrupted: false, customData: { mediaId: 3, mediaFileId: 7, sid: 'n' } });
    expect(svc.receiverPlays(7)).toBe(true);
  });
});

describe('CastService receiver state updates', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('leaves every media field the event does not carry unchanged', () => {
    const svc = make(null);
    svc.applyMediaUpdate({ currentTime: 30, duration: 3600, isPaused: false, buffering: false, ended: false });
    svc.applyMediaUpdate({ currentTime: 31 });
    expect([svc.currentTime(), svc.duration(), svc.isPaused(), svc.buffering(), svc.ended()]).toEqual([31, 3600, false, false, false]);
    svc.applyMediaUpdate({ isPaused: true });
    expect(svc.duration()).toBe(3600);
  });

  it('applies a device update to the level only, never to the media state', () => {
    const svc = make(null);
    svc.applyMediaUpdate({ currentTime: 30, duration: 3600, isPaused: false });
    svc.applyDeviceUpdate({ volume: 0.4 });
    expect([svc.volume(), svc.muted()]).toEqual([0.4, false]);
    svc.applyDeviceUpdate({ muted: true });
    expect([svc.volume(), svc.muted()]).toEqual([0.4, true]);
    expect([svc.currentTime(), svc.duration(), svc.isPaused()]).toEqual([30, 3600, false]);
  });

  it('ignores an empty event', () => {
    const svc = make(null);
    svc.applyMediaUpdate({ duration: 90 });
    svc.applyMediaUpdate(undefined);
    svc.applyDeviceUpdate(null);
    expect(svc.duration()).toBe(90);
  });
});

describe('CastService web sender script', () => {
  const sender = () => document.head.querySelectorAll('script[src*="cast_sender.js"]');
  beforeEach(() => sender().forEach((s) => s.remove()));
  afterEach(() => {
    sender().forEach((s) => s.remove());
    localStorage.removeItem('fliks.deviceOverride');
    vi.restoreAllMocks();
    TestBed.resetTestingModule();
  });

  const withUserAgent = (ua: string) => vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue(ua);

  it('loads the Cast sender in a Chromium browser', () => {
    withUserAgent('Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 Chrome/130.0 Safari/537.36');
    make(null);
    expect(sender().length).toBe(1);
  });

  it.each([
    ['Firefox', 'Mozilla/5.0 (X11; Linux x86_64; rv:130.0) Gecko/20100101 Firefox/130.0'],
    ['iOS Chrome', 'Mozilla/5.0 (iPhone) AppleWebKit/605.1.15 CriOS/130.0 Mobile/15E148 Safari/604.1'],
  ])('never loads it on %s', (_n, ua) => {
    withUserAgent(ua);
    make(null);
    expect(sender().length).toBe(0);
  });

  it('never loads it on a TV', () => {
    localStorage.setItem('fliks.deviceOverride', 'tv');
    make(null);
    expect(sender().length).toBe(0);
  });
});

describe('CastService resume state', () => {
  afterEach(() => TestBed.resetTestingModule());

  const withBridge = () => {
    const svc = make(null);
    const setResumeState = vi.fn(async (_o: { state: unknown }) => {});
    Object.assign(svc, { hasCastBridge: true, bridge: { setResumeState } });
    return { svc, setResumeState };
  };

  it('tags a saved state with its kind and reads an untagged one as video', () => {
    const { svc, setResumeState } = withBridge();
    (svc as unknown as { resumed(r: object): void }).resumed({ mediaFileId: 4 });
    expect(svc.resumedState()).toEqual({ mediaFileId: 4, kind: 'video' });
    svc.saveResumeState('music', { itemId: 2 });
    expect(setResumeState).toHaveBeenCalledWith({ state: { itemId: 2, kind: 'music' } });
  });

  it('clears the slot only for the kind that saved it last', () => {
    const { svc, setResumeState } = withBridge();
    svc.saveResumeState('video', { a: 1 });
    svc.saveResumeState('music', { b: 1 });
    setResumeState.mockClear();
    svc.clearResumeState('video');
    expect(setResumeState).not.toHaveBeenCalled();
    svc.clearResumeState('music');
    expect(setResumeState).toHaveBeenCalledWith({ state: null });
  });
});

describe('CastService web session request', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('refuses without the Cast SDK instead of waiting out the connect deadline', () => {
    const svc = make(null);
    expect(svc.canRequestSession()).toBe(false);
    svc.requestSession();
    expect(svc.connecting()).toBe(false);
  });

  it('reports no blocked discovery where Cast is not native', () => {
    expect(make(null).discoveryBlocked()).toBe(false);
  });
});

describe('CastService discovery warning', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('hides on request and comes back when discovery is enabled again', async () => {
    const svc = make(null);
    const net = TestBed.inject(LocalNetworkService);
    svc.hideDiscoveryWarning();
    expect(net.warningHidden()).toBe(true);
    await svc.enableDiscovery();
    expect(net.warningHidden()).toBe(false);
    expect(localStorage.getItem('fliks.localNetwork.warningHidden')).toBeNull();
  });
});

describe('CastService cancelled connect', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('ends a session that lands after the attempt was cancelled, once', async () => {
    const svc = make(null);
    vi.stubGlobal('chrome', { cast: {} });
    const internals = svc as unknown as {
      hasCastBridge: boolean;
      bridge: { disconnect: () => void };
      initNative(): Promise<void>;
      beginConnecting(): void;
    };
    internals.hasCastBridge = true;
    const disconnect = vi.fn();
    internals.bridge.disconnect = disconnect;
    await internals.initNative();
    internals.beginConnecting();
    svc.cancelConnecting();
    expect(disconnect).toHaveBeenCalledTimes(1);
    const connect = () => window.dispatchEvent(new CustomEvent('castStateChanged', { detail: { connected: true } }));
    connect();
    expect(svc.isConnected()).toBe(false);
    expect(disconnect).toHaveBeenCalledTimes(2);
    connect();
    expect(svc.isConnected()).toBe(true);
    expect(disconnect).toHaveBeenCalledTimes(2);
  });
});
