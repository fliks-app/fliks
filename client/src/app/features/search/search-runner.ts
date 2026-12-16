import type { MediaType } from '../../core/enums/media-type.enum';
import type { BooksApiService } from '../../core/services/api/books-api.service';
import type { MediaService, SearchParams } from '../../core/services/api/media.service';
import { searchResultKey, type MetadataService, type SearchHit, type SearchOptions } from '../../core/services/api/metadata.service';
import type { MusicApiService, MusicSearchResult } from '../../core/services/api/music-api.service';
import type { MoreList, SearchScope, SearchSource, SearchStateService } from '../../core/services/search-state.service';
import type { SocialApiService } from '../../core/services/api/social-api.service';
import type { PersonsApiService } from '../../core/services/api/persons-api.service';
import { isAbort } from '../../core/utils/abortable';
import { splitYear } from './search-query';

/** What each scope asks of the library and the providers, and the library kinds it lists. */
export const SOURCES: Record<SearchScope, { local: SearchSource[]; provider: SearchSource[]; types?: MediaType[] }> = {
  all: { local: ['media', 'music', 'persons', 'people'], provider: ['movie', 'tv', 'book'] },
  video: { local: ['media', 'persons'], provider: ['movie', 'tv'], types: ['movie', 'series'] },
  movie: { local: ['media'], provider: ['movie'], types: ['movie'] },
  series: { local: ['media'], provider: ['tv'], types: ['series'] },
  book: { local: ['media', 'authors', 'series'], provider: ['book'], types: ['book'] },
  podcast: { local: ['media'], provider: ['podcast'], types: ['podcast'] },
  music: { local: ['music'], provider: [] },
  'music-tracks': { local: ['music'], provider: [] },
  'music-artists': { local: ['music'], provider: [] },
  'music-albums': { local: ['music'], provider: [] },
  people: { local: ['people'], provider: [] },
};

type MusicKind = 'tracks' | 'albums' | 'artists';

/** The order the catalog's kinds are asked and answer in: the best-result priority. */
const CATALOG_ORDER: MusicKind[] = ['artists', 'albums', 'tracks'];

/** The kinds of the music search a scope lists; the other kinds of the one response are dropped. */
export const MUSIC_KINDS: Partial<Record<SearchScope, MusicKind[]>> = {
  all: ['tracks', 'albums', 'artists'], music: ['tracks', 'albums', 'artists'],
  'music-tracks': ['tracks'], 'music-albums': ['albums'], 'music-artists': ['artists'],
};

/** A kind tab lists more rows than the music overview. */
const MUSIC_LIMIT = 10;
const MUSIC_TAB_LIMIT = 25;

/** The provider calls start from this many characters; the library from one. */
export const PROVIDER_MIN_CHARS = 2;

/** Extra wait of the provider calls, which spend rate-limited quotas; the library answers at once. */
export const PROVIDER_DELAY_MS = 350;

/** The scopes whose library query is video only, so a year in it is a release year. */
const VIDEO_SCOPES: SearchScope[] = ['video', 'movie', 'series'];

/** The library page size; a shorter page is the end of the list. */
export const MEDIA_PAGE_SIZE = 20;

type VideoKey = 'movie' | 'tv';
/** A provider video source still open: the query variant and provider that answered, and the last page loaded. */
interface VideoSource { kind: 'movie' | 'series'; q: string; opts: SearchOptions; provider: string; page: number }

const hitKey = (h: SearchHit) => `${h.mediaType}:${searchResultKey(h)}`;

export interface RunDeps {
  state: SearchStateService;
  media: MediaService;
  metadata: MetadataService;
  music: MusicApiService;
  books: BooksApiService;
  social: SocialApiService;
  persons: PersonsApiService;
  providerDelayMs?: number;
  /** The server answers the library and the catalog as two calls (`SERVER_SINCE.musicSearchSplit`). */
  splitMusic?: () => boolean;
}

/** Runs the sources of one query together: each lands in the state on its own, and a new run cancels the one before. */
export class SearchRunner {
  private ctl: AbortController | null = null;
  private mediaCtl: AbortController | null = null;
  private library: { params: SearchParams; page: number } | null = null;
  private readonly video = new Map<VideoKey, VideoSource>();

  constructor(private readonly d: RunDeps) {}

  cancel(): void {
    this.ctl?.abort();
    this.mediaCtl?.abort();
    this.ctl = this.mediaCtl = null;
    this.library = null;
    this.video.clear();
    this.d.state.pending.set(new Set());
    this.d.state.musicPending.set(new Set());
  }

  private flag(list: 'canMore' | 'loadingMore', key: MoreList, on: boolean): void {
    this.d.state.setMore(this.d.state[list], key, on);
  }

  run(q: string, scope: SearchScope, opts: { external: boolean; people: boolean; mediaParams: SearchParams; year?: number | null }): void {
    this.ctl?.abort();
    this.mediaCtl?.abort();
    this.video.clear();
    this.d.state.moreVideoHits.set([]);
    for (const k of ['media', 'video'] as const) {
      this.flag('canMore', k, false);
      this.flag('loadingMore', k, false);
    }
    const { signal } = (this.ctl = new AbortController());
    const mediaSignal = (this.mediaCtl = new AbortController()).signal;
    const { state: s, media, metadata, music, books, social, persons } = this.d;
    const { title, year } = splitYear(q);
    // A year that is part of the title ("Blade Runner 2049") finds nothing as a filter: ask again with the whole query.
    const hits = async (key: VideoKey, kind: 'movie' | 'series') => {
      const yearOpts = year != null ? { year } : opts.year != null ? { year: opts.year } : {};
      let ask = { q: title, opts: yearOpts as SearchOptions };
      let found = await metadata.searchAnswer(kind, ask.q, ask.opts, signal);
      if (year != null && !found.hits.length) {
        ask = { q, opts: {} };
        found = await metadata.searchAnswer(kind, q, {}, signal);
      }
      if (found.provider && found.hits.length && !signal.aborted) {
        this.video.set(key, { kind, ...ask, provider: found.provider, page: 1 });
        this.flag('canMore', 'video', true);
      }
      return found.hits;
    };
    const wait = this.d.providerDelayMs ?? PROVIDER_DELAY_MS;
    const want = SOURCES[scope];
    const local = opts.people ? want.local : want.local.filter((k) => k !== 'people');
    const provider = opts.external && q.length >= PROVIDER_MIN_CHARS ? want.provider : [];
    s.failed.set(new Set());
    this.dropOthers([...local, ...provider]);

    const kinds = MUSIC_KINDS[scope] ?? [];
    const pick = <T>(kind: MusicKind, rows: T[]): T[] => (kinds.includes(kind) ? rows : []);
    const catalogOn = opts.external && q.length >= PROVIDER_MIN_CHARS && kinds.length > 0;
    const musicAsk = { limit: kinds.length === 3 ? MUSIC_LIMIT : MUSIC_TAB_LIMIT, kinds: kinds.join(',') };
    const split = this.d.splitMusic?.() ?? true;
    const setCatalog = (r: MusicSearchResult, of: MusicKind[] = kinds) => {
      if (of.includes('albums')) s.albumHits.set(r.catalog.albums);
      if (of.includes('tracks')) s.recordingHits.set(r.catalog.recordings);
      if (of.includes('artists')) s.artistHits.set(r.catalog.artists);
      if (r.catalogFailed) s.failed.update((f) => new Set(f).add('music-catalog'));
    };
    // The library's rows never wait for a provider; a server before the split answers both in one call.
    const musicJob = async () => {
      const r = await music.search(q, { ...musicAsk, catalog: catalogOn && !split }, signal);
      if (signal.aborted) return;
      s.localAlbums.set(pick('albums', r.library.albums));
      s.localTracks.set(pick('tracks', r.library.tracks));
      s.localArtists.set(pick('artists', r.library.artists));
      if (!split) setCatalog(r);
    };
    // Artists first, then albums, then tracks: each lands as its own walk answers, in best-result order.
    // A musicSearch provider answers every kind in one walk, so the rest go as one call once it shows.
    const catalogJob = async () => {
      const groups = CATALOG_ORDER.filter((k) => kinds.includes(k)).map((k) => [k]);
      while (groups.length) {
        const group = groups.shift()!;
        try {
          const r = await music.search(q, { ...musicAsk, kinds: group.join(','), catalog: true, library: false }, signal);
          if (signal.aborted) return;
          setCatalog(r, group);
          if (r.provider && groups.length) groups.splice(0, groups.length, groups.flat());
        } catch (e) {
          if (signal.aborted || isAbort(e)) return;
          s.failed.update((f) => new Set(f).add('music-catalog'));
        } finally {
          if (!signal.aborted) s.musicPending.update((p) => new Set([...p].filter((k) => !group.includes(k))));
        }
      }
    };
    s.musicPending.set(new Set(catalogOn && split ? kinds : []));
    if (!catalogOn) for (const l of [s.albumHits, s.recordingHits, s.artistHits]) l.set([]);
    const jobs: [SearchSource, (() => Promise<void>)][] = [
      ['media', async () => s.localResults.set(await this.libraryRows(q, scope, opts.mediaParams, mediaSignal))],
      ['music', musicJob],
      ['music-catalog', catalogJob],
      ['authors', async () => s.localAuthors.set(await books.persons({ role: 'author', q, limit: 12 }, signal))],
      ['series', async () => s.localSeries.set(await books.collections({ kind: 'book', q, limit: 12 }, signal))],
      ['persons', async () => s.localPersons.set(await persons.search(q, signal))],
      ['people', async () => s.peopleResults.set(await social.searchUsers(q, signal))],
      ['movie', async () => s.movieHits.set(await hits('movie', 'movie'))],
      ['tv', async () => s.seriesHits.set(await hits('tv', 'series'))],
      ['book', async () => s.bookHits.set(await metadata.search('book', q, {}, signal))],
      ['podcast', async () => s.podcastHits.set((await metadata.search('podcast', q, {}, signal)).map((h) => ({ ...h, mediaType: 'podcast' as const })))],
    ];
    const asked = jobs.filter(([k]) => local.includes(k) || provider.includes(k) || (k === 'music-catalog' && catalogOn && split));
    s.pending.set(new Set(asked.map(([k]) => k)));
    for (const [key, job] of asked) {
      const late = provider.includes(key) && wait > 0;
      const start = late ? async () => { await sleep(wait, signal); if (!signal.aborted) await job(); } : job;
      void this.settle(key, start, key === 'media' ? mediaSignal : signal);
    }
  }

  /** The library media alone, after a filter change; the provider calls go on. */
  runMedia(q: string, scope: SearchScope, mediaParams: SearchParams): void {
    this.mediaCtl?.abort();
    const { signal } = (this.mediaCtl = new AbortController());
    const s = this.d.state;
    this.flag('canMore', 'media', false);
    this.flag('loadingMore', 'media', false);
    s.pending.update((p) => new Set(p).add('media'));
    void this.settle(
      'media',
      async () => s.localResults.set(await this.libraryRows(q, scope, mediaParams, signal)),
      signal,
    );
  }

  /** A year typed in a video title filters the library by release year, unless that finds nothing. */
  private async libraryRows(q: string, scope: SearchScope, mediaParams: SearchParams, signal: AbortSignal) {
    const get = async (extra: { q: string; year?: number }) => {
      const params = { ...mediaParams, ...extra };
      const rows = await this.pageOf(params, signal);
      if (signal.aborted) return rows;
      this.library = { params, page: 1 };
      this.flag('canMore', 'media', rows.length >= MEDIA_PAGE_SIZE);
      return rows;
    };
    const { title, year } = splitYear(q);
    if (!VIDEO_SCOPES.includes(scope) || year == null) return get({ q });
    const rows = await get({ q: title, year });
    return rows.length ? rows : get({ q });
  }

  private pageOf(params: SearchParams, signal: AbortSignal) {
    return this.d.media.getAll({ ...params, limit: MEDIA_PAGE_SIZE, withTotal: false }, { force: true }, signal).then((r) => r.data);
  }

  /** The next library page of the query that answered; the rows already listed are skipped. */
  async moreMedia(): Promise<void> {
    const s = this.d.state;
    const lib = this.library;
    const signal = this.mediaCtl?.signal;
    if (!lib || !signal || s.loadingMore().has('media')) return;
    this.flag('loadingMore', 'media', true);
    try {
      const rows = await this.pageOf({ ...lib.params, page: lib.page + 1 }, signal);
      if (signal.aborted) return;
      lib.page++;
      const have = new Set(s.localResults().map((m) => m.id));
      const fresh = rows.filter((m) => !have.has(m.id));
      s.localResults.update((l) => [...l, ...fresh]);
      this.flag('canMore', 'media', rows.length >= MEDIA_PAGE_SIZE && fresh.length > 0);
    } catch (e) {
      if (signal.aborted || isAbort(e)) return;
      this.flag('canMore', 'media', false);
    } finally {
      if (!signal.aborted) this.flag('loadingMore', 'media', false);
    }
  }

  /** The next provider page of each open source, pinned to the provider that answered; a source with nothing new closes. */
  async moreVideo(): Promise<void> {
    const s = this.d.state;
    const signal = this.ctl?.signal;
    if (!signal || !this.video.size || s.loadingMore().has('video')) return;
    this.flag('loadingMore', 'video', true);
    try {
      const answers = await Promise.all(
        [...this.video].map(async ([key, src]) => {
          try {
            const a = await this.d.metadata.searchAnswer(src.kind, src.q, { ...src.opts, page: src.page + 1, provider: src.provider }, signal);
            return { key, src, hits: a.hits };
          } catch (e) {
            if (signal.aborted || isAbort(e)) throw e;
            return { key, src, hits: [] as SearchHit[] };
          }
        }),
      );
      if (signal.aborted) return;
      const known = new Set([...s.movieHits(), ...s.seriesHits(), ...s.moreVideoHits()].map(hitKey));
      const added: SearchHit[] = [];
      for (const { key, src, hits } of answers) {
        const fresh = hits.filter((h) => !known.has(hitKey(h)) && !!known.add(hitKey(h)));
        if (fresh.length) {
          src.page++;
          added.push(...fresh);
        } else {
          this.video.delete(key);
        }
      }
      added.sort((a, b) => (b.rating ?? 0) - (a.rating ?? 0));
      s.moreVideoHits.update((l) => [...l, ...added]);
      this.flag('canMore', 'video', this.video.size > 0);
    } catch {
      // only an abort gets here: each source swallows its own failure
    } finally {
      if (!signal.aborted) this.flag('loadingMore', 'video', false);
    }
  }

  private async settle(key: SearchSource, job: () => Promise<void>, signal: AbortSignal): Promise<void> {
    try {
      await job();
    } catch (e) {
      if (signal.aborted || isAbort(e)) return;
      this.d.state.failed.update((f) => new Set(f).add(key));
    }
    if (signal.aborted) return;
    this.d.state.pending.update((p) => {
      const next = new Set(p);
      next.delete(key);
      return next;
    });
  }

  /** A scope change empties the sources the new scope does not ask. */
  private dropOthers(keep: SearchSource[]): void {
    const s = this.d.state;
    const lists: Partial<Record<SearchSource, { set(v: never[]): void }>> = {
      media: s.localResults, authors: s.localAuthors, series: s.localSeries, persons: s.localPersons, people: s.peopleResults,
      movie: s.movieHits, tv: s.seriesHits, book: s.bookHits, podcast: s.podcastHits,
    };
    for (const [k, l] of Object.entries(lists)) if (!keep.includes(k as SearchSource)) l.set([]);
    if (!keep.includes('music')) for (const l of [s.localAlbums, s.localTracks, s.localArtists, s.albumHits, s.artistHits, s.recordingHits]) l.set([]);
  }
}

/** Resolves after `ms`, or at once when `signal` aborts. */
function sleep(ms: number, signal: AbortSignal): Promise<void> {
  return new Promise((resolve) => {
    const t = setTimeout(resolve, ms);
    signal.addEventListener('abort', () => (clearTimeout(t), resolve()), { once: true });
  });
}
