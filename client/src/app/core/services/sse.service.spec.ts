import { provideZonelessChangeDetection, signal } from '@angular/core';
import { HttpErrorResponse } from '@angular/common/http';
import { TestBed } from '@angular/core/testing';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { vi } from 'vitest';
import { ServerVersionService } from './server-version.service';
import { SseService } from './sse.service';
import { DownloadProgressService } from './download-progress.service';
import { ToastService } from './toast.service';
import { ServerConfigService } from './server-config.service';
import { AuthService } from './auth.service';
import { NetworkService, REACH_GRACE_MS } from './network.service';
import { DeviceService } from './device.service';
import { SystemInfoService } from './system-info.service';
import { AppResumeService } from './app-resume.service';

/**
 * The seam between the wire and the store. `download.progress` carries a media's whole set, so
 * this mapping decides what the badge shows and, just as much, what it stops showing.
 */
function handle(event: Record<string, unknown>): DownloadProgressService {
  TestBed.resetTestingModule();
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService({
        lang: 'en',
        loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } },
      }),
      { provide: ToastService, useValue: { info: () => {}, success: () => {}, error: () => {}, warning: () => {} } },
      { provide: ServerConfigService, useValue: { apiUrl: () => '' } },
      { provide: ServerVersionService, useValue: { supports: () => true, supportsWhenKnown: async () => true } },
      { provide: AuthService, useValue: { accessToken: () => null, isAuthenticated: () => false } },
    ],
  });
  const store = TestBed.inject(DownloadProgressService);
  const sse = TestBed.inject(SseService) as unknown as { handleEvent(e: unknown): void };
  sse.handleEvent(event);
  return store;
}

const progressEvent = (over: Record<string, unknown> = {}) => ({
  type: 'download.progress',
  mediaId: 1,
  mediaType: 'series',
  downloads: [{ ref: 'aaa', seasonNumber: 1, episodeNumber: 8, progress: 0.4, dlspeed: 10, eta: 60, state: 'paused' }],
  ...over,
});

describe('SseService — download.progress', () => {
  it('maps a snapshot onto the store, field for field', () => {
    const store = handle(progressEvent());
    const leaf = [...store.progress().get(1)!.seasons!.get(1)!.leaves.values()][0]!;
    expect(leaf).toMatchObject({ percent: 40, state: 'paused', episodeNumber: 8, dlspeed: 10, eta: 60 });
  });

  it("keeps a track download's items and size", () => {
    const store = handle(progressEvent({ mediaType: 'album', downloads: [{ ref: 't', itemIds: [7], size: 9, progress: 0, dlspeed: 0, eta: 0, state: 'active' }] }));
    expect(store.progress().get(1)!.leaves![0]).toMatchObject({ itemIds: [7], size: 9 });
  });

  it('an explicit empty set retires the media — that is what a removal looks like', () => {
    const store = handle(progressEvent());
    expect(store.progress().has(1)).toBe(true);

    const sse = TestBed.inject(SseService) as unknown as { handleEvent(e: unknown): void };
    sse.handleEvent(progressEvent({ downloads: [] }));
    expect(store.progress().has(1)).toBe(false);
  });

  it('VERDICT: an event carrying no downloads array is ignored, never read as an empty set', () => {
    const store = handle(progressEvent());
    const sse = TestBed.inject(SseService) as unknown as { handleEvent(e: unknown): void };

    // "Said nothing" and "said nothing is running" are opposite statements; only the second
    // may erase what is on screen.
    sse.handleEvent({ type: 'download.progress', mediaId: 1, mediaType: 'series' });
    sse.handleEvent({ type: 'download.progress', mediaId: 1, mediaType: 'series', downloads: null });

    expect(store.progress().has(1)).toBe(true);
  });
});

function setupStream(authenticated: boolean): SseService {
  // No EventSource here: the dial itself is not what these tests are about.
  vi.spyOn(SseService.prototype, 'connect').mockResolvedValue();
  TestBed.resetTestingModule();
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService({
        lang: 'en',
        loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } },
      }),
      { provide: ToastService, useValue: { info: () => {}, success: () => {}, error: () => {}, warning: () => {} } },
      { provide: ServerConfigService, useValue: { apiUrl: () => '' } },
      { provide: ServerVersionService, useValue: { supports: () => true, supportsWhenKnown: async () => true } },
      { provide: AuthService, useValue: { accessToken: () => null, isAuthenticated: () => authenticated, sessionEpoch: () => 0 } },
    ],
  });
  return TestBed.inject(SseService);
}

describe('SseService: feeds the reach state', () => {
  it('reports the server as live, silent, or not expected', () => {
    const sse = setupStream(true);
    const network = TestBed.inject(NetworkService);
    TestBed.tick();
    expect(network.server()).toBe('silent');
    sse.connectionId.set('conn-1');
    TestBed.tick();
    expect(network.server()).toBe('live');

    setupStream(false);
    TestBed.tick();
    expect(TestBed.inject(NetworkService).server()).toBe('idle');
  });
});

describe('SseService: session change', () => {
  it('re-dials for the next account instead of staying closed', () => {
    const connect = vi.spyOn(SseService.prototype, 'connect').mockResolvedValue();
    const epoch = signal(0);
    TestBed.resetTestingModule();
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideTranslateService({
          lang: 'en',
          loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } },
        }),
        { provide: ToastService, useValue: { info: () => {}, success: () => {}, error: () => {}, warning: () => {} } },
        { provide: ServerConfigService, useValue: { apiUrl: () => '' } },
        { provide: ServerVersionService, useValue: { supports: () => true, supportsWhenKnown: async () => true } },
        { provide: AuthService, useValue: { accessToken: () => null, isAuthenticated: () => true, sessionEpoch: epoch } },
      ],
    });
    TestBed.inject(SseService);
    TestBed.tick();
    connect.mockClear();

    epoch.set(1);
    TestBed.tick();

    expect(connect).toHaveBeenCalledTimes(1);
    connect.mockRestore();
  });
});

describe('SseService: dial credential', () => {
  const urls: string[] = [];
  const sources: { onmessage: (e: { data: string }) => void }[] = [];

  async function dial(ticket: string | null | Error | HttpErrorResponse, deviceName = '', isNative = true): Promise<string> {
    vi.restoreAllMocks();
    urls.length = 0;
    vi.stubGlobal(
      'EventSource',
      class {
        static CONNECTING = 0;
        static OPEN = 1;
        readyState = 0;
        onmessage: (e: { data: string }) => void = () => {};
        constructor(url: string) {
          urls.push(url);
          sources.push(this);
        }
        addEventListener() {}
        close() {}
      },
    );
    TestBed.resetTestingModule();
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideTranslateService({
          lang: 'en',
          loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } },
        }),
        { provide: ToastService, useValue: {} },
        { provide: ServerConfigService, useValue: { isNative, resolveUrl: (p: string) => `https://srv${p}` } },
        { provide: ServerVersionService, useValue: { supports: () => true, supportsWhenKnown: async () => true } },
        {
          provide: AuthService,
          useValue: {
            accessToken: 'at',
            refreshToken: null,
            isAuthenticated: () => true,
            sessionEpoch: () => 0,
            mintEventTicket: async () => {
              if (ticket !== null && typeof ticket === 'object') throw ticket;
              return ticket;
            },
          },
        },
        { provide: DeviceService, useValue: { formFactor: () => 'phone', tvPlatform: () => null } },
        { provide: SystemInfoService, useValue: { ready: async () => {}, deviceName: () => deviceName, systemName: () => 'Linux' } },
      ],
    });
    // The session effect would dial on its own: each case dials by hand.
    const auto = vi.spyOn(SseService.prototype, 'connect').mockResolvedValue();
    const sse = TestBed.inject(SseService);
    TestBed.tick();
    auto.mockRestore();
    Object.assign(sse, { deviceIdPromise: Promise.resolve('dev'), tabNoncePromise: Promise.resolve('tab') });
    await sse.connect();
    sse.close();
    dialled = sse;
    return urls[0]!;
  }
  let dialled: SseService;

  it('stays closed while suspended, and dials again once it is not', async () => {
    await dial('t1');
    urls.length = 0;
    dialled.suspend(true);
    await dialled.connect();
    expect(urls).toHaveLength(0);
    dialled.suspend(false);
    await vi.waitFor(() => expect(urls).toHaveLength(1));
    dialled.close();
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it('carries the ticket and never the access token', async () => {
    const url = await dial('tk1');
    expect(url).toContain('https://srv/api/system/events?');
    expect(url).toContain('ticket=tk1');
    expect(url).not.toContain('token=');
  });

  it('names the device after its own name, else after its browser and system', async () => {
    expect(new URL(await dial('tk', 'Desk')).searchParams.get('name')).toBe('Desk');
    // The translation key stands in for the label: no catalogue is loaded here.
    expect(new URL(await dial('tk')).searchParams.get('name')).toBe('system.device_browser_on_os');
  });

  it('hands on every remote.state frame of a burst, not only the last', async () => {
    sources.length = 0;
    await dial('tk');
    const sse = TestBed.inject(SseService);
    const acks: (string | null)[] = [];
    sse.remoteStates.subscribe((s) => acks.push(s.lastCmdId));
    const frame = (lastCmdId: string | null) => ({ data: JSON.stringify({ type: 'remote.state', targetId: 'tv#1', lastCmdId }) });
    sources[0].onmessage(frame('c1'));
    sources[0].onmessage(frame(null));
    expect(acks).toEqual(['c1', null]);
    expect(sse.remoteState()?.lastCmdId).toBeNull();
  });

  it('falls back to the access token only for a server without the ticket route', async () => {
    const url = await dial(null);
    expect(url).toContain('token=at');
    expect(url).not.toContain('ticket=');
  });

  it('mints a ticket on the web too, so an expired cookie is refreshed before the dial', async () => {
    expect(await dial('tk2', '', false)).toMatch(/^\/api\/system\/events\?.*ticket=tk2/);
    expect(await dial(null, '', false)).not.toContain('token=');
  });

  it.each([
    ['a ticket with no stream behind it', 'tk', 'online'],
    ['a refused ticket', new HttpErrorResponse({ status: 500 }), 'online'],
    ['a ticket call with no answer', new HttpErrorResponse({ status: 0 }), 'server_down'],
  ])('after the grace: %s', async (_, ticket, reach) => {
    vi.useFakeTimers();
    await dial(ticket);
    const network = TestBed.inject(NetworkService);
    vi.advanceTimersByTime(REACH_GRACE_MS);
    expect(network.reach()).toBe(reach);
    expect(network.isOnline()).toBe(reach === 'online');
  });

  it.each([
    ['a silent server on screen', 'visible', 0, 12, 16],
    ['a silent server behind a hidden page', 'hidden', 0, 2, 3],
    ['a server that answers without a stream', 'visible', 429, 2, 3],
  ] as const)('keeps dialling %s at its own pace', async (_, visibility, status, atLeast, atMost) => {
    vi.useFakeTimers();
    await dial(new HttpErrorResponse({ status }));
    vi.spyOn(document, 'visibilityState', 'get').mockReturnValue(visibility);
    const sse = TestBed.inject(SseService);
    const auth = TestBed.inject(AuthService);
    const mint = vi.spyOn(auth, 'mintEventTicket');
    await sse.connect();
    await vi.advanceTimersByTimeAsync(100_000);
    mint.mockClear();
    await vi.advanceTimersByTimeAsync(60_000);
    expect(mint.mock.calls.length).toBeGreaterThanOrEqual(atLeast);
    expect(mint.mock.calls.length).toBeLessThanOrEqual(atMost);
    sse.close();
  });

  it('opens no stream and keeps the access token out of a URL when the ticket call fails', async () => {
    await dial(new Error('503'));
    expect(urls).toEqual([]);
  });
});

describe('SseService: tab nonce', () => {
  const KEY = 'fliks.remote.tabNonce';

  async function resolve(held: boolean, stored: string | null): Promise<string[]> {
    sessionStorage.clear();
    if (stored) sessionStorage.setItem(KEY, stored);
    vi.stubGlobal('navigator', {
      userAgent: '',
      locks: {
        request: (_: string, __: unknown, cb: () => unknown) =>
          held ? Promise.reject(new DOMException('', 'AbortError')) : Promise.resolve(cb()),
      },
    });
    TestBed.resetTestingModule();
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideTranslateService({
          lang: 'en',
          loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } },
        }),
        { provide: ToastService, useValue: {} },
        { provide: ServerConfigService, useValue: { apiUrl: () => '', isNative: false } },
        { provide: ServerVersionService, useValue: { supports: () => true, supportsWhenKnown: async () => true } },
        { provide: AuthService, useValue: { accessToken: () => null, isAuthenticated: () => false } },
      ],
    });
    const sse = TestBed.inject(SseService) as unknown as { deviceIdPromise: Promise<string>; resolveTargetId(): Promise<string> };
    sse.deviceIdPromise = Promise.resolve('dev');
    return [await sse.resolveTargetId(), await sse.resolveTargetId()];
  }

  afterEach(() => vi.unstubAllGlobals());

  it('keeps the stored nonce of a tab that nobody else holds, for the whole page load', async () => {
    expect(await resolve(false, 'abc12345')).toEqual(['dev#abc12345', 'dev#abc12345']);
  });

  it('mints and stores a new nonce when a live tab holds the stored one', async () => {
    const [first, second] = await resolve(true, 'abc12345');
    expect(first).not.toBe('dev#abc12345');
    expect(second).toBe(first);
    expect(sessionStorage.getItem(KEY)).toBe(first.split('#')[1]);
  });
});

describe('SseService: resume refresh', () => {
  const OPEN = 1;
  const CLOSED = 2;

  /** The service after its first `sse.connected`, so the next one is a re-dial. */
  function dialled() {
    TestBed.resetTestingModule();
    const refresh = vi.fn();
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideTranslateService({
          lang: 'en',
          loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } },
        }),
        { provide: ToastService, useValue: {} },
        { provide: ServerConfigService, useValue: { apiUrl: () => '', resolveUrl: (p: string) => p } },
        { provide: ServerVersionService, useValue: { supports: () => true, supportsWhenKnown: async () => true } },
        { provide: AuthService, useValue: { accessToken: () => null, isAuthenticated: () => false, sessionEpoch: () => 0 } },
        { provide: AppResumeService, useValue: { refresh } },
      ],
    });
    vi.stubGlobal('EventSource', { CONNECTING: 0, OPEN, CLOSED });
    const sse = TestBed.inject(SseService);
    vi.spyOn(sse, 'reconnect').mockImplementation(() => {});
    const raw = sse as unknown as { eventSource: unknown; lastMessageAt: number; ingest(raw: string): void };
    raw.ingest('{"type":"sse.connected","connectionId":"a"}');
    return { sse, raw, refresh };
  }

  const redial = (h: ReturnType<typeof dialled>, stream: { readyState: number }, lastMessageAt: number) => {
    h.raw.eventSource = { ...stream, close: () => {} };
    h.raw.lastMessageAt = lastMessageAt;
    h.sse.resume();
    h.raw.ingest('{"type":"sse.connected","connectionId":"b"}');
  };

  afterEach(() => vi.unstubAllGlobals());

  it('rereads nothing when the stream was healthy', () => {
    const h = dialled();
    h.sse.activeProgress.set(new Map([['1', {}]]) as never);
    redial(h, { readyState: OPEN }, Date.now());
    expect(h.refresh).not.toHaveBeenCalled();
    expect(h.sse.activeProgress().size).toBe(1);
  });

  it('dials again on a resume even when the stream was healthy', () => {
    const h = dialled();
    redial(h, { readyState: OPEN }, Date.now());
    expect(h.sse.reconnect).toHaveBeenCalledTimes(1);
  });

  /** A slow request raised the doubt while a stream is up. */
  async function doubt(h: ReturnType<typeof dialled>, answer: () => Promise<unknown>) {
    const probe = vi.fn(answer);
    vi.stubGlobal('fetch', probe);
    // The first pass of the constructor effects closes the stream.
    TestBed.tick();
    h.sse.connectionId.set('a');
    TestBed.inject(NetworkService).reportDoubt();
    TestBed.tick();
    await new Promise((r) => setTimeout(r));
    expect(probe).toHaveBeenCalledWith('/api/system/liveness', expect.anything());
  }

  it('keeps the stream when the server still answers after a slow request', async () => {
    const h = dialled();
    await doubt(h, async () => ({ status: 200 }));
    expect(h.sse.reconnect).not.toHaveBeenCalled();
  });

  it('re-dials when nothing answers the probe', async () => {
    const h = dialled();
    await doubt(h, () => Promise.reject(new TypeError('no route')));
    expect(h.sse.reconnect).toHaveBeenCalledTimes(1);
  });

  it('dials nothing while signed out', async () => {
    const h = dialled();
    const mint = vi.fn();
    Object.assign(TestBed.inject(AuthService), { mintEventTicket: mint });
    Object.assign(h.sse, { deviceIdPromise: Promise.resolve('dev'), tabNoncePromise: Promise.resolve('tab'), ownName: async () => '' });
    await h.sse.connect();
    expect(mint).not.toHaveBeenCalled();
  });

  it('refreshes when the stream died while the app was away', () => {
    const h = dialled();
    redial(h, { readyState: CLOSED }, Date.now());
    expect(h.refresh).toHaveBeenCalledTimes(1);
  });

  it('refreshes when an open stream was silent past the liveness limit', () => {
    const h = dialled();
    redial(h, { readyState: OPEN }, Date.now() - 3_600_000);
    expect(h.refresh).toHaveBeenCalledTimes(1);
  });
});
