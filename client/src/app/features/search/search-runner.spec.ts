import { TestBed } from '@angular/core/testing';
import { provideZonelessChangeDetection } from '@angular/core';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { MEDIA_PAGE_SIZE, SearchRunner, SOURCES } from './search-runner';
import { SearchStateService } from '../../core/services/search-state.service';
import type { SearchHit } from '../../core/services/api/metadata.service';

const hit = (id: string, extra: Partial<SearchHit> = {}): SearchHit =>
  ({ provider: 'tmdb', externalId: id, mediaType: 'movie', title: id, year: null, posterUrl: null, existingMediaId: null, ...extra }) as SearchHit;

/** A promise settled by the test, which also learns the signal it was asked with. */
function deferred<T>(signal?: AbortSignal) {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject, signal };
}

function setup(delay = 0) {
  TestBed.configureTestingModule({ providers: [provideZonelessChangeDetection()] });
  const state = TestBed.inject(SearchStateService);
  const asked: Record<string, ReturnType<typeof deferred<any>>[]> = {};
  const queries: Record<string, [string, unknown]> = {};
  const calls: Record<string, [string, unknown][]> = {};
  const ask = <T>(name: string, signal?: AbortSignal) => {
    const d = deferred<T>(signal);
    (asked[name] ??= []).push(d);
    return d.promise;
  };
  const getAll = vi.fn((p: unknown, o: unknown, s?: AbortSignal) => ask<{ data: unknown[] }>('media', s));
  const searchAnswer = (k: string, q: string, o: unknown, s?: AbortSignal) => {
    queries[k] = [q, o];
    (calls[k] ??= []).push([q, o]);
    return ask<unknown>(k, s).then((r) => (Array.isArray(r) ? { hits: r, provider: 'tmdb' } : r));
  };
  const runner = new SearchRunner({
    state,
    media: { getAll } as never,
    metadata: {
      searchAnswer,
      search: (k: string, q: string, o: unknown, s?: AbortSignal) => searchAnswer(k, q, o, s).then((a) => (a as { hits: unknown[] }).hits),
    } as never,
    music: {
      search: (q: string, o: { library?: boolean }, s?: AbortSignal) => {
        const name = o.library === false ? 'music-catalog' : 'music';
        (calls[name] ??= []).push([q, o]);
        return ask(name, s);
      },
    } as never,
    books: { persons: (_q: unknown, s?: AbortSignal) => ask('authors', s), collections: (_q: unknown, s?: AbortSignal) => ask('series', s) } as never,
    social: { searchUsers: (_q: string, s?: AbortSignal) => ask('people', s) } as never,
    persons: { search: (_q: string, s?: AbortSignal) => ask('persons', s) } as never,
    providerDelayMs: delay,
  });
  return { state, runner, asked, getAll, queries, calls };
}

describe('SearchRunner', () => {
  beforeEach(() => TestBed.resetTestingModule());

  it('starts the library and the provider calls of the All chip together', () => {
    const { runner, asked } = setup();
    runner.run('matrix', 'all', { external: true, people: false, mediaParams: {} });
    expect(Object.keys(asked).sort()).toEqual(['book', 'media', 'movie', 'music', 'music-catalog', 'persons', 'series']);
  });

  it('asks the podcast providers for the podcast scope and tags the hits', async () => {
    const { runner, asked, state } = setup();
    runner.run('show', 'podcast', { external: true, people: false, mediaParams: {} });
    expect(Object.keys(asked).sort()).toEqual(['media', 'podcast']);
    asked['podcast']![0]!.resolve([{ provider: 'p', externalId: '1', title: 'S' }]);
    await new Promise((r) => setTimeout(r));
    expect(state.podcastHits().map((h) => h.mediaType)).toEqual(['podcast']);
  });

  it('lets each section land on its own while the others are pending', async () => {
    const { runner, asked, state } = setup();
    runner.run('matrix', 'all', { external: true, people: false, mediaParams: {} });
    asked['movie']![0]!.resolve([hit('1')]);
    await vi.waitFor(() => expect(state.movieHits()).toHaveLength(1));
    expect(state.pending().has('movie')).toBe(false);
    expect(state.pending().has('book')).toBe(true);
    expect(state.localLoading()).toBe(true);
  });

  it('cancels the calls of the query before and drops what they answer late', async () => {
    const { runner, asked, state } = setup();
    runner.run('ma', 'movie', { external: true, people: false, mediaParams: {} });
    const first = asked['movie']![0]!;
    runner.run('mat', 'movie', { external: true, people: false, mediaParams: {} });
    expect(first.signal!.aborted).toBe(true);
    expect(asked['movie']![1]!.signal!.aborted).toBe(false);
    first.resolve([hit('old')]);
    asked['movie']![1]!.resolve([hit('new')]);
    await new Promise((r) => setTimeout(r));
    expect(state.movieHits().map((h) => h.externalId)).toEqual(['new']);
  });

  const answer = (extra: object = {}) => ({
    library: { albums: [{ id: 1, title: 'Sample Album' }], tracks: [{ itemId: 2 }], artists: [{ id: 3, name: 'Sample Artist' }] },
    catalog: { albums: [hit('a')], artists: [{ provider: 'p', externalId: 'x' }], recordings: [{ provider: 'p', externalId: 'r' }] },
    provider: 'p',
    catalogFailed: false,
    ...extra,
  });

  it('asks the library, then the catalog one kind at a time, artists first', async () => {
    const { runner, asked, calls, state } = setup(350);
    runner.run('sample', 'music', { external: true, people: false, mediaParams: {} });
    expect(Object.keys(asked).sort()).toEqual(['music', 'music-catalog']);
    expect(calls['music']).toEqual([['sample', { limit: 10, catalog: false, kinds: 'tracks,albums,artists' }]]);
    expect(calls['music-catalog']).toEqual([['sample', { limit: 10, catalog: true, library: false, kinds: 'artists' }]]);
    expect([...state.musicPending()].sort()).toEqual(['albums', 'artists', 'tracks']);
    asked['music']![0]!.resolve(answer());
    await vi.waitFor(() => expect(state.localAlbums()).toHaveLength(1));
    expect(state.localTracks()).toHaveLength(1);
    expect(state.localArtists()).toHaveLength(1);
    expect(state.albumHits()).toEqual([]);
    asked['music-catalog']![0]!.resolve(answer({ provider: null }));
    await vi.waitFor(() => expect(state.artistHits()).toHaveLength(1));
    expect(state.albumHits()).toEqual([]);
    expect([...state.musicPending()].sort()).toEqual(['albums', 'tracks']);
    expect(calls['music-catalog']![1]![1]).toMatchObject({ kinds: 'albums' });
    asked['music-catalog']![1]!.resolve(answer({ provider: null }));
    await vi.waitFor(() => expect(state.albumHits()).toHaveLength(1));
    expect(state.recordingHits()).toEqual([]);
    asked['music-catalog']![2]!.resolve(answer({ provider: null }));
    await vi.waitFor(() => expect(state.recordingHits()).toHaveLength(1));
    expect(state.musicPending().size).toBe(0);
    expect(state.pending().size).toBe(0);
    expect(state.failed().size).toBe(0);
  });

  it('asks the other kinds in one call once a provider answers the first', async () => {
    const { runner, asked, calls, state } = setup();
    runner.run('sample', 'music', { external: true, people: false, mediaParams: {} });
    asked['music-catalog']![0]!.resolve(answer());
    await vi.waitFor(() => expect(calls['music-catalog']).toHaveLength(2));
    expect(calls['music-catalog']![1]![1]).toMatchObject({ kinds: 'albums,tracks' });
    asked['music-catalog']![1]!.resolve(answer());
    await vi.waitFor(() => expect(state.recordingHits()).toHaveLength(1));
    expect(state.albumHits()).toHaveLength(1);
    expect(state.musicPending().size).toBe(0);
  });

  it('skips the catalog when external search is off or the query is short, and widens a kind tab', () => {
    const a = setup();
    a.runner.run('sample', 'music-tracks', { external: false, people: false, mediaParams: {} });
    expect(a.calls['music']).toEqual([['sample', { limit: 25, catalog: false, kinds: 'tracks' }]]);
    expect(a.calls['music-catalog']).toBeUndefined();
    TestBed.resetTestingModule();
    const b = setup();
    b.runner.run('s', 'music', { external: true, people: false, mediaParams: {} });
    expect(b.calls['music-catalog']).toBeUndefined();
  });

  it('lists only the kind of a tab, and flags a catalog that failed', async () => {
    const { runner, asked, state } = setup();
    runner.run('sample', 'music-artists', { external: true, people: false, mediaParams: {} });
    asked['music']![0]!.resolve(answer());
    asked['music-catalog']![0]!.resolve(answer({ catalogFailed: true, provider: null }));
    await vi.waitFor(() => expect(state.artistHits()).toHaveLength(1));
    expect(state.albumHits()).toEqual([]);
    expect(state.localTracks()).toEqual([]);
    expect(state.failed().has('music-catalog')).toBe(true);
  });

  it('asks the providers from two characters and never when external search is off', () => {
    const one = setup();
    one.runner.run('a', 'all', { external: true, people: false, mediaParams: {} });
    expect(Object.keys(one.asked).sort()).toEqual(['media', 'music', 'persons']);
    TestBed.resetTestingModule();
    const off = setup();
    off.runner.run('matrix', 'movie', { external: false, people: false, mediaParams: {} });
    expect(Object.keys(off.asked)).toEqual(['media']);
  });

  it('asks the library once, from the network, with the filters', () => {
    const { runner, getAll } = setup();
    runner.run('matrix', 'movie', { external: false, people: false, mediaParams: { type: 'movie', yearMin: 1999 } });
    expect(getAll).toHaveBeenCalledTimes(1);
    expect(getAll.mock.calls[0]!.slice(0, 2)).toEqual([{ type: 'movie', yearMin: 1999, q: 'matrix', limit: 20, withTotal: false }, { force: true }]);
  });

  it('marks a failed source and keeps the others', async () => {
    const { runner, asked, state } = setup();
    runner.run('matrix', 'book', { external: true, people: false, mediaParams: {} });
    asked['book']![0]!.reject(new Error('503'));
    asked['authors']![0]!.resolve([{ id: 1 }]);
    await new Promise((r) => setTimeout(r));
    expect(state.failed().has('book')).toBe(true);
    expect(state.externalFailed()).toBe(true);
    expect(state.localAuthors()).toEqual([{ id: 1 }]);
    expect(state.pending().has('book')).toBe(false);
  });

  it('empties the sources the new chip does not ask', async () => {
    const { runner, asked, state } = setup();
    runner.run('matrix', 'all', { external: true, people: false, mediaParams: {} });
    asked['book']![0]!.resolve([hit('b', { mediaType: 'book' })]);
    await new Promise((r) => setTimeout(r));
    expect(state.bookHits()).toHaveLength(1);
    runner.run('matrix', 'movie', { external: true, people: false, mediaParams: {} });
    expect(state.bookHits()).toEqual([]);
  });

  it('re-runs the library alone after a filter change', async () => {
    const { runner, asked } = setup();
    runner.run('matrix', 'movie', { external: true, people: false, mediaParams: {} });
    const movie = asked['movie']![0]!;
    runner.runMedia('matrix', 'movie', { yearMin: 2000 });
    expect(asked['media']).toHaveLength(2);
    expect(asked['media']![0]!.signal!.aborted).toBe(true);
    expect(movie.signal!.aborted).toBe(false);
  });

  it('asks each scope its own sources', () => {
    const video = setup();
    video.runner.run('matrix', 'video', { external: true, people: true, mediaParams: {} });
    expect(Object.keys(video.asked).sort()).toEqual(['media', 'movie', 'persons', 'series']);
    TestBed.resetTestingModule();
    const people = setup();
    people.runner.run('', 'people', { external: true, people: true, mediaParams: {} });
    expect(Object.keys(people.asked)).toEqual(['people']);
    TestBed.resetTestingModule();
    const all = setup();
    all.runner.run('matrix', 'all', { external: true, people: true, mediaParams: {} });
    expect(Object.keys(all.asked)).toContain('people');
    expect(SOURCES.video.types).toEqual(['movie', 'series']);
  });

  it('searches the providers for the title and the library by release year when a year follows it', () => {
    const { runner, getAll, queries } = setup();
    runner.run('the matrix 1999', 'movie', { external: true, people: false, mediaParams: { type: 'movie' } });
    expect(queries['movie']).toEqual(['the matrix', { year: 1999 }]);
    expect(getAll.mock.calls[0]![0]).toMatchObject({ q: 'the matrix', year: 1999 });
    runner.runMedia('the matrix 1999', 'movie', {});
    expect(getAll.mock.calls[1]![0]).toMatchObject({ q: 'the matrix', year: 1999 });
  });

  it('asks again with the whole query when a year in the title finds nothing', async () => {
    const { runner, asked, getAll, queries } = setup();
    runner.run('blade runner 2049', 'movie', { external: true, people: false, mediaParams: {} });
    asked['media']![0]!.resolve({ data: [] });
    asked['movie']![0]!.resolve([]);
    await vi.waitFor(() => expect(getAll).toHaveBeenCalledTimes(2));
    expect(getAll.mock.calls[1]![0]).toMatchObject({ q: 'blade runner 2049' });
    expect(getAll.mock.calls[1]![0]).not.toHaveProperty('year');
    await vi.waitFor(() => expect(queries['movie']).toEqual(['blade runner 2049', {}]));
  });

  it('leaves the library query whole outside the video scopes and when the query is only a year', () => {
    const { runner, getAll, queries } = setup();
    runner.run('the matrix 1999', 'all', { external: true, people: false, mediaParams: {} });
    expect(getAll.mock.calls[0]![0]).toMatchObject({ q: 'the matrix 1999' });
    expect(getAll.mock.calls[0]![0]).not.toHaveProperty('year');
    expect(queries['movie']).toEqual(['the matrix', { year: 1999 }]);
    expect(queries['book']).toEqual(['the matrix 1999', {}]);
    runner.run('1984', 'movie', { external: true, people: false, mediaParams: {} });
    expect(queries['movie']).toEqual(['1984', {}]);
  });

  it('starts the provider calls after their own delay and drops them when a new query comes first', async () => {
    vi.useFakeTimers();
    try {
      const { runner, asked } = setup(350);
      runner.run('ma', 'movie', { external: true, people: false, mediaParams: {} });
      expect(Object.keys(asked)).toEqual(['media']);
      await vi.advanceTimersByTimeAsync(300);
      runner.run('mat', 'movie', { external: true, people: false, mediaParams: {} });
      await vi.advanceTimersByTimeAsync(300);
      expect(asked['movie']).toBeUndefined();
      await vi.advanceTimersByTimeAsync(60);
      expect(asked['movie']).toHaveLength(1);
    } finally {
      vi.useRealTimers();
    }
  });

  describe('paging', () => {
    const opts = { external: true, people: false, mediaParams: {} };

    it('asks page 2 of each open source with the pin and the query variant that answered', async () => {
      const { runner, asked, state, calls } = setup();
      runner.run('blade runner 2049', 'video', opts);
      asked['movie']![0]!.resolve({ hits: [], provider: 'tmdb' });
      await vi.waitFor(() => expect(calls['movie']).toHaveLength(2));
      asked['movie']![1]!.resolve({ hits: [hit('1')], provider: 'tmdb' });
      asked['series']![0]!.resolve({ hits: [hit('s1', { mediaType: 'series' })], provider: 'tvdb' });
      await vi.waitFor(() => expect(state.canMore().has('video')).toBe(true));
      await vi.waitFor(() => expect(state.pending().has('tv')).toBe(false));
      void runner.moreVideo();
      expect(calls['movie']![2]).toEqual(['blade runner 2049', { page: 2, provider: 'tmdb' }]);
      expect(calls['series']![1]).toEqual(['blade runner', { year: 2049, page: 2, provider: 'tvdb' }]);
    });

    it('appends the fresh hits by rating and closes a source with none', async () => {
      const { runner, asked, state } = setup();
      runner.run('matrix', 'video', opts);
      asked['movie']![0]!.resolve([hit('1')]);
      asked['series']![0]!.resolve([hit('s1', { mediaType: 'series' })]);
      await vi.waitFor(() => expect(state.pending().has('tv')).toBe(false));
      const more = runner.moreVideo();
      asked['movie']![1]!.resolve([hit('1'), hit('2', { rating: 3 }), hit('3', { rating: 9 })]);
      asked['series']![1]!.resolve([hit('s1', { mediaType: 'series' })]);
      await more;
      expect(state.moreVideoHits().map((h) => h.externalId)).toEqual(['3', '2']);
      expect(state.canMore().has('video')).toBe(true);
      const last = runner.moreVideo();
      asked['movie']![2]!.resolve([hit('2')]);
      await last;
      expect(state.canMore().has('video')).toBe(false);
      expect(state.loadingMore().has('video')).toBe(false);
    });

    it('opens no source when the provider is unknown or the answer empty, and a new run clears the pages', async () => {
      const { runner, asked, state } = setup();
      runner.run('matrix', 'movie', opts);
      asked['movie']![0]!.resolve({ hits: [hit('1')], provider: null });
      await vi.waitFor(() => expect(state.pending().has('movie')).toBe(false));
      expect(state.canMore().has('video')).toBe(false);
      state.moreVideoHits.set([hit('x')]);
      runner.run('matrix', 'movie', opts);
      expect(state.moreVideoHits()).toEqual([]);
    });

    it('pins the filter year on the provider search when the query has none', () => {
      const { runner, queries } = setup();
      runner.run('matrix', 'movie', { ...opts, year: 1999 });
      expect(queries['movie']).toEqual(['matrix', { year: 1999 }]);
    });

    it('pages the library with the same query and closes on a short page', async () => {
      const { runner, asked, getAll, state } = setup();
      const full = (from: number) => Array.from({ length: MEDIA_PAGE_SIZE }, (_, i) => ({ id: from + i }));
      runner.run('matrix', 'movie', { external: false, people: false, mediaParams: { type: 'movie' } });
      asked['media']![0]!.resolve({ data: full(0) });
      await vi.waitFor(() => expect(state.canMore().has('media')).toBe(true));
      const next = runner.moreMedia();
      expect(getAll.mock.calls[1]![0]).toMatchObject({ type: 'movie', q: 'matrix', page: 2 });
      asked['media']![1]!.resolve({ data: [...full(MEDIA_PAGE_SIZE - 1).slice(0, 3)] });
      await next;
      expect(state.localResults()).toHaveLength(MEDIA_PAGE_SIZE + 2);
      expect(state.canMore().has('media')).toBe(false);
    });
  });
});
