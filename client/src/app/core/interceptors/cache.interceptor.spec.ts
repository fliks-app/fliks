import { HttpHandlerFn, HttpHeaders, HttpRequest, HttpResponse } from '@angular/common/http';
import { of, Subject, throwError } from 'rxjs';
import { vi } from 'vitest';
import {
  CacheEntry,
  CacheRead,
  cacheHeaders,
  cacheInterceptor,
  clearRequestCache,
  invalidatePrefix,
  invalidateResource,
  isCacheable,
  readPlan,
} from './cache.interceptor';

describe('cache.interceptor — what may be cached', () => {
  it('caches the core reads it was built for', () => {
    expect(isCacheable('/api/media/12')).toBe(true);
    expect(isCacheable('/api/libraries/mine')).toBe(true);
    expect(isCacheable('/api/profiles/quality')).toBe(true);
  });

  it('never caches a plugin route, whatever the cacheable list grows to', () => {
    expect(isCacheable('/api/plugins/fliks.acme/42/releases')).toBe(false);
    expect(isCacheable('/api/plugins/fliks.acme/queue')).toBe(false);
    expect(isCacheable('/api/plugins/ui')).toBe(false);
  });

  it('refuses the metadata lists that carry library state, keeps the pure reads', () => {
    expect(isCacheable('/api/metadata/trending/movie?window=week')).toBe(false);
    expect(isCacheable('/api/metadata/popular/tv')).toBe(false);
    expect(isCacheable('/api/metadata/discover/movie?genres=28')).toBe(false);
    expect(isCacheable('/api/metadata/search/movie?q=foo')).toBe(false);
    expect(isCacheable('/api/metadata/tmdb/movie/123')).toBe(true);
    expect(isCacheable('/api/metadata/genres/movie')).toBe(true);
  });

  it('caches the music, book, person and playlist pages, not their provider reads or exports', () => {
    expect(isCacheable('/api/persons/7/works?role=author')).toBe(true);
    expect(isCacheable('/api/tracks?libraryId=3')).toBe(true);
    expect(isCacheable('/api/collections/4')).toBe(true);
    expect(isCacheable('/api/playlists/2/items')).toBe(true);
    expect(isCacheable('/api/likes')).toBe(true);
    expect(isCacheable('/api/persons/7/discography')).toBe(false);
    expect(isCacheable('/api/metadata/musicbrainz/artist/abc')).toBe(false);
    expect(isCacheable('/api/metadata/tmdb/person/5')).toBe(false);
    expect(isCacheable('/api/playlists/2/export.m3u')).toBe(false);
    expect(isCacheable('/api/requests')).toBe(false);
    expect(isCacheable('/api/counts')).toBe(false);
  });

  it('refuses auth, streams and live subtitle searches', () => {
    expect(isCacheable('/api/auth/me')).toBe(false);
    expect(isCacheable('/api/stream/1')).toBe(false);
    expect(isCacheable('/api/media/42/subtitles/search')).toBe(false);
    expect(isCacheable('/api/libraries/3/optimize/summary')).toBe(false);
    expect(isCacheable('/api/media/42/music/candidates')).toBe(false);
  });
});

describe('cache.interceptor — mutations', () => {
  const post = new HttpRequest('POST', '/api/playback/progress', {});
  let open: ReturnType<typeof vi.fn>;

  // The connection is module state: a spec that ran earlier in the same worker may have opened it.
  beforeEach(async () => {
    open = vi.fn(() => ({}));
    vi.stubGlobal('indexedDB', { open });
    await clearRequestCache();
  });

  it('keeps the cache when the mutation never reaches the server', () => {
    cacheInterceptor(post, () => throwError(() => ({ status: 0 }))).subscribe({ error: () => undefined });
    expect(open).not.toHaveBeenCalled();
  });

  it('invalidates once the server accepted the mutation', () => {
    cacheInterceptor(post, () => of(new HttpResponse({ status: 204 }))).subscribe();
    expect(open).toHaveBeenCalled();
  });
});

describe('cache.interceptor — read plan', () => {
  const entry = (url: string, ageMs: number): CacheEntry => ({ url, body: [], timestamp: Date.now() - ageMs });

  // The stubbed open never settles: only the synchronous, in-memory half of each call runs.
  beforeEach(async () => {
    vi.stubGlobal('indexedDB', { open: vi.fn(() => ({})) });
    await clearRequestCache();
  });

  it('serves a fresh entry and revalidates an expired one in background', () => {
    expect(readPlan(entry('/api/media?libraryId=1', 1_000), false)).toBe('cached');
    expect(readPlan(entry('/api/media?libraryId=1', 10 * 60_000), false)).toBe('revalidate');
    expect(readPlan(null, false)).toBe('network');
  });

  it('sends an invalidated entry to the network but keeps it for a known read', () => {
    const grid = entry('/api/media?libraryId=1', 1_000);
    const other = entry('/api/playback/watched-ids', 1_000);
    void invalidatePrefix('/api/media');
    expect(readPlan(grid, false)).toBe('network');
    expect(readPlan(grid, true)).toBe('cached');
    expect(readPlan(other, false)).toBe('cached');
  });

  it('marks stale the rows that embed what a mutation changed', () => {
    const tracks = entry('/api/tracks?libraryId=3', 1_000);
    const playlist = entry('/api/playlists/2/items', 1_000);
    void invalidateResource('/api/likes');
    expect(readPlan(tracks, false)).toBe('network');
    expect(readPlan(playlist, false)).toBe('cached');
    void invalidateResource('/api/playback');
    expect(readPlan(playlist, false)).toBe('network');
  });

  it('treats a body fetched after the invalidation as fresh', () => {
    void invalidatePrefix('/api/media');
    expect(readPlan(entry('/api/media/12', -1), false)).toBe('cached');
  });

  it('keeps a known body whatever its age', () => {
    expect(readPlan(entry('/api/media?libraryId=1', 90 * 24 * 60 * 60_000), true)).toBe('cached');
  });
});

describe('cache.interceptor — requests in flight', () => {
  const get = new HttpRequest('GET', '/api/counts');

  beforeEach(async () => {
    vi.stubGlobal('indexedDB', { open: vi.fn(() => ({})) });
    await clearRequestCache();
  });

  it('shares one request between identical reads, and sends a new one once it landed', () => {
    const wire = new Subject<HttpResponse<unknown>>();
    const next = vi.fn(() => wire);
    const bodies: unknown[] = [];
    cacheInterceptor(get, next).subscribe((e) => bodies.push((e as HttpResponse<unknown>).body));
    cacheInterceptor(get, next).subscribe((e) => bodies.push((e as HttpResponse<unknown>).body));
    expect(next).toHaveBeenCalledTimes(1);

    wire.next(new HttpResponse({ status: 200, body: [1] }));
    wire.complete();
    expect(bodies).toEqual([[1], [1]]);

    cacheInterceptor(get, next).subscribe();
    expect(next).toHaveBeenCalledTimes(2);
  });

  it('never hands a read sent before a change to a read sent after it', () => {
    const next = vi.fn(() => new Subject<HttpResponse<unknown>>());
    cacheInterceptor(get, next).subscribe();
    void invalidatePrefix('/api/counts');
    cacheInterceptor(get, next).subscribe();
    expect(next).toHaveBeenCalledTimes(2);
  });
});

describe('cache.interceptor: paint then revalidate', () => {
  // No IndexedDB: only the body awaiting its idle write can answer from cache.
  beforeEach(async () => {
    vi.stubGlobal('indexedDB', { open: vi.fn(() => { throw new Error('unavailable'); }) });
    await clearRequestCache();
  });

  const read = (opts: CacheRead, next: HttpHandlerFn) =>
    new Promise<unknown>((resolve) => {
      const req = new HttpRequest('GET', '/api/libraries/mine', { headers: new HttpHeaders(cacheHeaders(opts)) });
      cacheInterceptor(req, next).subscribe((e) => resolve((e as HttpResponse<unknown>).body));
    });

  it('skips the network for what the known pass just fetched, not for an older body', async () => {
    const next = vi.fn(() => of(new HttpResponse({ status: 200, body: [1] })));
    const since = Date.now();
    expect(await read({ known: true }, next)).toEqual([1]);
    expect(await read({ force: true, freshSince: since }, next)).toEqual([1]);
    expect(next).toHaveBeenCalledTimes(1);

    await read({ force: true, freshSince: Date.now() + 1 }, next);
    expect(next).toHaveBeenCalledTimes(2);
  });

  it('serves a body fetched a moment ago to a default read, before its idle write lands', async () => {
    const next = vi.fn(() => of(new HttpResponse({ status: 200, body: [1] })));
    await read({}, next);
    expect(await read({}, next)).toEqual([1]);
    expect(next).toHaveBeenCalledTimes(1);
  });
});

describe('cache.interceptor: ETag', () => {
  beforeEach(async () => {
    vi.stubGlobal('indexedDB', { open: vi.fn(() => { throw new Error('unavailable'); }) });
    await clearRequestCache();
  });

  const read = (next: HttpHandlerFn) =>
    new Promise<unknown>((resolve) => {
      const req = new HttpRequest('GET', '/api/libraries/mine', { headers: new HttpHeaders(cacheHeaders({ force: true })) });
      cacheInterceptor(req, next).subscribe((e) => resolve((e as HttpResponse<unknown>).body));
    });
  const answer = (etag: string | null, body: unknown) => () =>
    of(new HttpResponse({ status: 200, body, headers: new HttpHeaders(etag ? { ETag: etag } : {}) }));

  it('hands back the same body object while the server answers the same ETag', async () => {
    const first = await read(answer('W/"a"', [{ id: 1 }]));
    expect(await read(answer('W/"a"', [{ id: 1 }]))).toBe(first);
    expect(await read(answer('W/"b"', [{ id: 1 }]))).not.toBe(first);
  });

  it('restarts the entry TTL when a revalidation answers the same ETag', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    try {
      const next = vi.fn(answer('W/"a"', [1]));
      const get = () =>
        new Promise<void>((resolve) =>
          cacheInterceptor(new HttpRequest('GET', '/api/libraries/mine'), next).subscribe({ complete: resolve }),
        );
      await get();
      vi.advanceTimersByTime(6 * 60_000);
      await get();
      expect(next).toHaveBeenCalledTimes(2);
      vi.advanceTimersByTime(60_000);
      await get();
      expect(next).toHaveBeenCalledTimes(2);
    } finally {
      vi.useRealTimers();
    }
  });

  it('keeps the new body for an answer without ETag', async () => {
    const first = await read(answer(null, [1]));
    expect(await read(answer(null, [1]))).not.toBe(first);
  });
});

describe('cache.interceptor: connection', () => {
  type Req = { result?: unknown; onsuccess?: () => void };
  const fakeDb = () => ({
    close: vi.fn(),
    onversionchange: null as (() => void) | null,
    transaction: () => {
      throw new Error('unused');
    },
  });
  const never = () => vi.fn(() => ({}));

  afterEach(() => vi.useRealTimers());

  it('closes itself when another page wipes the database, and reopens on the next read', async () => {
    const db = fakeDb();
    const open = vi.fn(() => {
      const req: Req = {};
      queueMicrotask(() => {
        req.result = db;
        req.onsuccess?.();
      });
      return req;
    });
    vi.stubGlobal('indexedDB', { open });
    await clearRequestCache();

    await invalidatePrefix('/api/media');
    expect(open).toHaveBeenCalledTimes(1);
    db.onversionchange?.();
    expect(db.close).toHaveBeenCalled();

    await invalidatePrefix('/api/media');
    expect(open).toHaveBeenCalledTimes(2);
  });

  it('forgets in-flight reads when another page wipes the database', async () => {
    const db = fakeDb();
    const open = vi.fn(() => {
      const req: Req = {};
      queueMicrotask(() => {
        req.result = db;
        req.onsuccess?.();
      });
      return req;
    });
    vi.stubGlobal('indexedDB', { open });
    await clearRequestCache();
    await invalidatePrefix('/api/media');

    const get = new HttpRequest('GET', '/api/counts');
    const next = vi.fn(() => new Subject<HttpResponse<unknown>>());
    cacheInterceptor(get, next).subscribe();
    db.onversionchange?.();
    cacheInterceptor(get, next).subscribe();
    expect(next).toHaveBeenCalledTimes(2);
  });

  it('wipes without waiting for an open that never settles', async () => {
    vi.stubGlobal('indexedDB', { open: never(), deleteDatabase: vi.fn(() => ({})) });
    vi.useFakeTimers();
    void invalidatePrefix('/api/media');

    const wiped = clearRequestCache();
    await vi.advanceTimersByTimeAsync(500);
    await expect(wiped).resolves.toBeUndefined();
  });

  it('reads from the network once the open exceeds its bound', async () => {
    vi.stubGlobal('indexedDB', { open: never() });
    vi.useFakeTimers();
    await clearRequestCache();

    const next = vi.fn(() => of(new HttpResponse({ status: 200, body: [1] })));
    const bodies: unknown[] = [];
    cacheInterceptor(new HttpRequest('GET', '/api/libraries/mine'), next).subscribe((e) =>
      bodies.push((e as HttpResponse<unknown>).body),
    );
    expect(next).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(2000);
    expect(next).toHaveBeenCalledTimes(1);
    expect(bodies).toEqual([[1]]);
  });

  it('closes an open that lands after a wipe replaced it', async () => {
    const db = fakeDb();
    const req: Req = {};
    vi.stubGlobal('indexedDB', { open: vi.fn(() => req), deleteDatabase: vi.fn(() => ({})) });
    await clearRequestCache();

    void invalidatePrefix('/api/media');
    void clearRequestCache();
    req.result = db;
    req.onsuccess?.();
    expect(db.close).toHaveBeenCalled();
  });
});
