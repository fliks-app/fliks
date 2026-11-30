import type { MediaType } from '../../core/enums/media-type.enum';
import type { BooksApiService } from '../../core/services/api/books-api.service';
import type { MediaService, SearchParams } from '../../core/services/api/media.service';
import { searchResultKey, type MetadataService, type SearchHit, type SearchOptions } from '../../core/services/api/metadata.service';
import type { MusicApiService } from '../../core/services/api/music-api.service';
import type { MoreList, SearchScope, SearchSource, SearchStateService } from '../../core/services/search-state.service';
import type { SocialApiService } from '../../core/services/api/social-api.service';
import type { PersonsApiService } from '../../core/services/api/persons-api.service';
import { isAbort } from '../../core/utils/abortable';
import { splitYear } from './search-query';

/** What each scope asks of the library and the providers, and the library kinds it lists. */
export const SOURCES: Record<SearchScope, { local: SearchSource[]; provider: SearchSource[]; types?: MediaType[] }> = {
  all: { local: ['media', 'tracks', 'artists', 'persons', 'people'], provider: ['movie', 'tv', 'book', 'album', 'artist', 'recording'] },
  video: { local: ['media', 'persons'], provider: ['movie', 'tv'], types: ['movie', 'series'] },
  movie: { local: ['media'], provider: ['movie'], types: ['movie'] },
  series: { local: ['media'], provider: ['tv'], types: ['series'] },
  book: { local: ['media', 'authors', 'series'], provider: ['book'], types: ['book'] },
  music: { local: ['media', 'tracks', 'artists'], provider: ['album', 'artist', 'recording'], types: ['album'] },
  'music-tracks': { local: ['tracks'], provider: ['recording'] },
  'music-artists': { local: ['artists'], provider: ['artist'] },
  'music-albums': { local: ['media'], provider: ['album'], types: ['album'] },
  people: { local: ['people'], provider: [] },
};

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

    const jobs: [SearchSource, (() => Promise<void>)][] = [
      ['media', async () => s.localResults.set(await this.libraryRows(q, scope, opts.mediaParams, mediaSignal))],
      ['tracks', async () => s.localTracks.set(await music.tracks({ q, limit: 12 }, signal))],
      ['artists', async () => s.localArtists.set(await music.people('artist', { q, limit: 12 }, signal))],
      ['authors', async () => s.localAuthors.set(await books.persons({ role: 'author', q, limit: 12 }, signal))],
      ['series', async () => s.localSeries.set(await books.collections({ kind: 'book', q, limit: 12 }, signal))],
      ['persons', async () => s.localPersons.set(await persons.search(q, signal))],
      ['people', async () => s.peopleResults.set(await social.searchUsers(q, signal))],
      ['movie', async () => s.movieHits.set(await hits('movie', 'movie'))],
      ['tv', async () => s.seriesHits.set(await hits('tv', 'series'))],
      ['book', async () => s.bookHits.set(await metadata.search('book', q, {}, signal))],
      ['album', async () => s.albumHits.set(await metadata.search('album', q, {}, signal))],
      ['artist', async () => s.artistHits.set(await metadata.searchArtists(q, {}, signal))],
      ['recording', async () => s.recordingHits.set(await metadata.searchRecordings(q, {}, signal))],
    ];
    const asked = jobs.filter(([k]) => local.includes(k) || provider.includes(k));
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
    const lists: Record<SearchSource, { set(v: never[]): void }> = {
      media: s.localResults, tracks: s.localTracks, artists: s.localArtists, authors: s.localAuthors, series: s.localSeries, persons: s.localPersons, people: s.peopleResults,
      movie: s.movieHits, tv: s.seriesHits, book: s.bookHits, album: s.albumHits, artist: s.artistHits, recording: s.recordingHits,
    };
    for (const [k, l] of Object.entries(lists)) if (!keep.includes(k as SearchSource)) l.set([]);
  }
}

/** Resolves after `ms`, or at once when `signal` aborts. */
function sleep(ms: number, signal: AbortSignal): Promise<void> {
  return new Promise((resolve) => {
    const t = setTimeout(resolve, ms);
    signal.addEventListener('abort', () => (clearTimeout(t), resolve()), { once: true });
  });
}
