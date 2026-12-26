import { TestBed } from '@angular/core/testing';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { WebDownloadTransport } from './web-download-transport';
import { StreamingApiService } from '../api/streaming-api.service';
import { AuthService } from '../auth.service';
import { BrowserDeviceProfileService } from '../browser-device-profile.service';
import { DownloadCacheService, type DownloadTask } from '../download-cache.service';
import { DownloadSettingsService } from '../download-settings.service';
import { scopeHash } from '../../utils/scope-hash';

const shakaMock = vi.hoisted(() => ({ listener: null as null | ((e: unknown) => void), store: vi.fn() }));
vi.mock('shaka-player', () => ({
  default: {
    Player: class {
      attach = async () => {};
      destroy = async () => {};
      configure = () => {};
      getNetworkingEngine = () => ({
        addEventListener: (_: string, l: (e: unknown) => void) => (shakaMock.listener = l),
        registerRequestFilter: () => {},
      });
    },
    offline: {
      Storage: class {
        configure = () => {};
        destroy = async () => {};
        store = shakaMock.store;
      },
    },
  },
}));

const store = new Map<string, string>();
const fakeCaches = {
  open: async () => ({
    put: async (k: string, r: Response) => void store.set(k, await r.text()),
    match: async (k: string) => (store.has(k) ? new Response(store.get(k)) : undefined),
    delete: async (k: string) => store.delete(k),
  }),
};

function service(scope: string | (() => string)) {
  TestBed.resetTestingModule();
  TestBed.configureTestingModule({
    providers: [
      { provide: AuthService, useValue: { accessToken: 't' } },
      { provide: StreamingApiService, useValue: {} },
      { provide: BrowserDeviceProfileService, useValue: {} },
      { provide: DownloadSettingsService, useValue: { maxConcurrent: () => 1 } },
      { provide: DownloadCacheService, useValue: { scopeSuffix: typeof scope === 'string' ? () => scope : scope } },
    ],
  });
  return TestBed.inject(WebDownloadTransport);
}

const task = { id: 1, mediaFileId: 1, hlsUrl: 'http://x/m.m3u8', media: { title: 't' } } as DownloadTask;

describe('WebDownloadTransport sidecar scoping', () => {
  beforeEach(() => {
    store.clear();
    vi.stubGlobal('caches', fakeCaches);
    vi.stubGlobal('fetch', async () => new Response('WEBVTT'));
    vi.stubGlobal('URL', Object.assign(URL, { createObjectURL: () => 'blob:x' }));
  });

  it('writes under a scope-prefixed key so two servers do not collide', async () => {
    await service('a::1').sidecars.save('http://x/s.vtt?token=t', 'sub-1-2');
    await service('b::1').sidecars.save('http://x/s.vtt?token=t', 'sub-1-2');
    expect([...store.keys()]).toEqual([`${scopeHash('a::1')}-sub-1-2`, `${scopeHash('b::1')}-sub-1-2`]);
  });

  it('deleting on one server leaves the other copy', async () => {
    await service('a::1').sidecars.save('http://x/s.vtt?token=t', 'sub-1-2');
    await service('b::1').sidecars.save('http://x/s.vtt?token=t', 'sub-1-2');
    await service('a::1').sidecars.remove('sub-1-2');
    expect([...store.keys()]).toEqual([`${scopeHash('b::1')}-sub-1-2`]);
  });

  it('still reads a file saved before names carried the scope', async () => {
    store.set('sub-1-2', 'WEBVTT');
    expect(await service('a::1').sidecars.playerUrl('sub-1-2')).toBe('blob:x');
    expect(await service('a::1').sidecars.playerUrl('sub-9-9')).toBeNull();
  });
});

describe('WebDownloadTransport across accounts', () => {
  beforeEach(() => {
    store.clear();
    localStorage.clear();
    shakaMock.store.mockReset();
    vi.stubGlobal('caches', fakeCaches);
  });

  it('indexes a store under the account that asked for it', async () => {
    let scope = 'a::1';
    const transport = service(() => scope);
    let finish!: () => void;
    shakaMock.store.mockImplementation(() => ({ promise: new Promise((r) => (finish = () => r({ offlineUri: 'offline:1' }))) }));
    await transport.start(task);
    await vi.waitFor(() => expect(shakaMock.store).toHaveBeenCalled());
    scope = 'b::1';
    finish();
    await vi.waitFor(() => expect(localStorage.getItem('fliks.shakaOfflineUris.a::1')).toBe('{"1":"offline:1"}'));
    expect(localStorage.getItem('fliks.shakaOfflineUris.b::1')).toBeNull();
  });

  it('keeps one blob URL per file and releases it with the file', async () => {
    let made = 0;
    const revoke = vi.fn();
    vi.stubGlobal('URL', Object.assign(URL, { createObjectURL: () => `blob:${++made}`, revokeObjectURL: revoke }));
    store.set('sub-1-2', 'WEBVTT');
    const { sidecars } = service('a::1');
    expect(await sidecars.playerUrl('sub-1-2')).toBe(await sidecars.playerUrl('sub-1-2'));
    await sidecars.remove('sub-1-2');
    expect(revoke).toHaveBeenCalledWith('blob:1');
  });
});

describe('WebDownloadTransport.shakaStore relocation', () => {
  const restartEvent = (body: string | Uint8Array = '{"code":"download_restart"}') => ({
    preventDefault: vi.fn(),
    error: { data: ['u', 409, body, {}] },
  });

  beforeEach(() => {
    vi.stubGlobal('localStorage', { getItem: () => null, setItem: () => {} });
    shakaMock.store.mockReset();
  });

  it('restarts the store on the same URL after download_restart', async () => {
    const ev = restartEvent();
    shakaMock.store
      .mockImplementationOnce(() => ({ promise: (shakaMock.listener!(ev), Promise.reject(new Error('409'))) }))
      .mockImplementationOnce(() => ({ promise: Promise.resolve({ offlineUri: 'offline:1' }) }));
    const uri = await service('a::1').shakaStore(task, () => undefined);
    expect(uri).toBe('offline:1');
    expect(ev.preventDefault).toHaveBeenCalled();
    expect(shakaMock.store.mock.calls.map((c) => c[0])).toEqual(['http://x/m.m3u8', 'http://x/m.m3u8']);
  });

  it('detects download_restart in a bytes body too', async () => {
    const ev = restartEvent(new TextEncoder().encode('{"code":"download_restart"}'));
    shakaMock.store
      .mockImplementationOnce(() => ({ promise: (shakaMock.listener!(ev), Promise.reject(new Error('409'))) }))
      .mockImplementationOnce(() => ({ promise: Promise.resolve({ offlineUri: 'offline:1' }) }));
    await service('a::1').shakaStore(task, () => undefined);
    expect(ev.preventDefault).toHaveBeenCalled();
  });

  it('does not restart on another failure', async () => {
    shakaMock.store.mockImplementation(() => ({ promise: Promise.reject(new Error('boom')) }));
    await expect(service('a::1').shakaStore(task, () => undefined)).rejects.toThrow('boom');
    expect(shakaMock.store).toHaveBeenCalledTimes(1);
  });
});
