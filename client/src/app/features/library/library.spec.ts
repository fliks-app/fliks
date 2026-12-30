import { provideZonelessChangeDetection, signal, type WritableSignal } from '@angular/core';
import { ApplicationRef } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { CdkVirtualScrollViewport } from '@angular/cdk/scrolling';
import { ActivatedRoute, Router } from '@angular/router';
import { EMPTY, Subject } from 'rxjs';
import { describe, it, expect, vi, afterEach } from 'vitest';
import { TranslateService } from '@ngx-translate/core';
import { LibraryComponent } from './library';
import { RemoteService } from '../../core/services/remote.service';
import { Media, MediaService } from '../../core/services/api/media.service';
import { StreamingApiService } from '../../core/services/api/streaming-api.service';
import { OfflinePlaybackSyncService } from '../../core/services/offline-playback-sync.service';
import { PlayableMediaService } from '../../core/services/playable-media.service';
import { SocialApiService } from '../../core/services/api/social-api.service';
import { LikesApiService } from '../../core/services/api/likes-api.service';
import { ProfilesService } from '../../core/services/api/profiles.service';
import { LibrariesApiService, LibrarySummary } from '../../core/services/api/libraries-api.service';
import { SearchStateService } from '../../core/services/search-state.service';
import { BooksApiService } from '../../core/services/api/books-api.service';
import { bookListInfoFixture, collectionSummaryFixture, personListItemFixture } from '../../testing/books.fixtures';
import { BackgroundService } from '../../core/services/background.service';
import { DisplaySettingsService } from '../../core/services/display-settings.service';
import { ServerVersionService } from '../../core/services/server-version.service';
import { NavbarService } from '../../core/services/navbar.service';
import { CachingReuseStrategy } from '../../core/services/route-reuse.strategy';
import { ScrollMemoryService } from '../../core/services/scroll-memory.service';
import { AppResumeService } from '../../core/services/app-resume.service';
import { AddToPlaylistService } from '../../core/services/add-to-playlist.service';
import { WatchQueueService } from '../../core/services/watch-queue.service';
import { MediaStartService } from '../../core/services/media-start.service';

const OWN_KEY = 'library-route::name=films';

function media(id: number, title: string): Media {
  return {
    id,
    title,
    originalTitle: title,
    year: 2024,
    type: 'movie',
    tmdbId: id,
    overview: '',
    status: 'released',
    monitored: true,
    posterUrl: null,
    fanartUrl: null,
    logoUrl: null,
    additionalFanartUrls: [],
    rating: 0,
    runtime: 100,
    files: [],
  };
}

/** Six titles under A then six under B: with the default six columns, row 0 is
 *  the A section and row 1 the B one. */
function twoSections(): Media[] {
  return [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12].map((n) =>
    media(n, n <= 6 ? `Apple ${n}` : `Banana ${n}`),
  );
}

/** 420 titles: at six columns that is 70 rows, well past the 47-58 range the
 *  fake viewport reports, so a restored offset resolves to a real first row. */
function manyRows(): Media[] {
  return Array.from({ length: 420 }, (_, i) => media(i + 1, `Title ${i + 1}`));
}

function nextFrame(): Promise<void> {
  return new Promise((resolve) => requestAnimationFrame(() => resolve()));
}

/** jsdom lays nothing out, so every box the component measures is stubbed. */
function stubTop(el: HTMLElement, top: number): void {
  el.getBoundingClientRect = () => ({ top }) as unknown as DOMRect;
}

/** A fake `CdkVirtualScrollViewport`: a real DOM node (so scroll events can be
 *  dispatched on it) plus spies for the CDK methods the component calls. */
function fakeViewport() {
  const el = document.createElement('div');
  const wrapper = document.createElement('div');
  wrapper.className = 'cdk-virtual-scroll-content-wrapper';
  el.appendChild(wrapper);
  return {
    elementRef: { nativeElement: el },
    measureScrollOffset: vi.fn(() => 0),
    scrollToOffset: vi.fn(),
    checkViewportSize: vi.fn(),
    getRenderedRange: vi.fn(() => ({ start: 47, end: 58 })),
    setRenderedRange: vi.fn(),
    setRenderedContentOffset: vi.fn(),
  } as unknown as CdkVirtualScrollViewport & {
    elementRef: { nativeElement: HTMLElement };
    measureScrollOffset: ReturnType<typeof vi.fn>;
    scrollToOffset: ReturnType<typeof vi.fn>;
    checkViewportSize: ReturnType<typeof vi.fn>;
    getRenderedRange: ReturnType<typeof vi.fn>;
    setRenderedRange: ReturnType<typeof vi.fn>;
    setRenderedContentOffset: ReturnType<typeof vi.fn>;
  };
}

/** Whether the mocked server is recent enough to pick the carousel's titles. */
const serverHasFeatured = signal(true);

function createHarness(remembered?: number) {
  const navigatedBack = signal(false);
  const attached$ = new Subject<string>();
  const detached$ = new Subject<string>();

  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      { provide: RemoteService, useValue: { registerLoader: vi.fn(), validated: new Subject(), markApplied: vi.fn(), lastAppliedCmdId: signal<string | null>(null) } },
      {
        provide: ActivatedRoute,
        useValue: {
          params: EMPTY,
          queryParamMap: EMPTY,
          snapshot: { queryParamMap: { get: () => null } },
        },
      },
      { provide: Router, useValue: { navigate: vi.fn(), events: EMPTY, url: '/libraries/lib' } },
      { provide: MediaService, useValue: { getAll: vi.fn(async () => ({ data: [], total: 0 })) } },
      { provide: StreamingApiService, useValue: { getFeatured: vi.fn(async () => []), toggleWatched: vi.fn(async () => {}), toggleSeriesWatched: vi.fn(async () => {}) } },
      { provide: OfflinePlaybackSyncService, useValue: {} },
      { provide: PlayableMediaService, useValue: {} },
      { provide: SocialApiService, useValue: {} },
      { provide: LikesApiService, useValue: { mine: vi.fn(async () => []) } },
      { provide: ProfilesService, useValue: {} },
      { provide: LibrariesApiService, useValue: { listMine: vi.fn(async () => []) } },
      {
        provide: BooksApiService,
        useValue: {
          collections: vi.fn(async () => [collectionSummaryFixture]),
          persons: vi.fn(async () => [personListItemFixture]),
        },
      },
      { provide: BackgroundService, useValue: { set: vi.fn(), release: vi.fn(), url: signal(null) } },
      { provide: DisplaySettingsService, useValue: { settings: signal({ homeBackground: false }) } },
      {
        provide: NavbarService,
        useValue: {
          setPageTitle: vi.fn(),
          mobileNavbarVisible: signal(true),
          navigatedBack,
        },
      },
      { provide: TranslateService, useValue: { instant: (key: string) => key } },
      { provide: CachingReuseStrategy, useValue: { attached$, detached$, keyFor: () => OWN_KEY } },
      {
        provide: ScrollMemoryService,
        useValue: { activate: vi.fn(), deactivate: vi.fn(), deactivateIf: vi.fn(), restore: vi.fn(), restoreSticky: vi.fn(), remembered: () => remembered },
      },
      { provide: AppResumeService, useValue: { resume$: EMPTY } },
      { provide: MediaStartService, useValue: { resume: vi.fn() } },
      { provide: WatchQueueService, useValue: { offered: () => false } },
      { provide: AddToPlaylistService, useValue: { open: vi.fn() } },
      { provide: ServerVersionService, useValue: { supports: () => serverHasFeatured() } },
    ],
  });

  TestBed.overrideComponent(LibraryComponent, { set: { template: '', imports: [] } });

  const fixture = TestBed.createComponent(LibraryComponent);
  fixture.detectChanges(); // runs ngOnInit

  return {
    fixture,
    component: fixture.componentInstance,
    attached$,
    detached$,
    navigatedBack,
  };
}

/** jsdom's `window.scrollTo` is a stub that warns; the component's own resets
 *  are asserted through this spy. */
function spyWindowScrollTo() {
  return vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
}

/** Simulates Angular resolving the `@ViewChild(CdkVirtualScrollViewport)` query. */
function attachViewport(component: LibraryComponent) {
  const viewport = fakeViewport();
  (component as unknown as { viewportRef: CdkVirtualScrollViewport }).viewportRef = viewport;
  return viewport;
}

/** A filter change and a background revalidation reach the private `load()`
 *  through the same call, differing only by its flag. */
function load(component: LibraryComponent, silent: boolean): Promise<void> {
  return (component as unknown as { load(id: number, silent: boolean): Promise<void> }).load(
    1,
    silent,
  );
}

describe('LibraryComponent — grid request', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
    vi.restoreAllMocks();
  });

  it('asks the server for the slim grid view', async () => {
    const { component } = createHarness();
    await load(component, false);
    const getAll = TestBed.inject(MediaService).getAll as ReturnType<typeof vi.fn>;
    expect(getAll.mock.calls[0][0]).toMatchObject({ limit: 0, view: 'grid' });
  });

  it('searches once the typing pauses, aborting the load a newer one replaces', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    try {
      const { component } = createHarness();
      component.library.set(library(['movie']));
      const getAll = TestBed.inject(MediaService).getAll as ReturnType<typeof vi.fn>;
      component.onSearch('a');
      component.onSearch('ab');
      expect(getAll).not.toHaveBeenCalled();
      await vi.advanceTimersByTimeAsync(300);
      expect([...new Set(getAll.mock.calls.map((c) => c[0].q))]).toEqual(['ab']);

      getAll.mockClear();
      void load(component, false);
      void load(component, false);
      expect((getAll.mock.calls[0][2] as AbortSignal).aborted).toBe(true);
      expect((getAll.mock.calls[1][2] as AbortSignal).aborted).toBe(false);
    } finally {
      vi.useRealTimers();
    }
  });
});

describe('LibraryComponent: watched badge', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
    vi.restoreAllMocks();
  });

  const movie = { id: 7, type: 'movie', title: 'Alpha', watched: false, files: [{ id: 70 }] } as unknown as Media;

  it('flips the item watched flag and keeps it once the request succeeds', async () => {
    const { component } = createHarness();
    component.list.setItems([movie], (m) => m.title);
    await component.toggleMediaWatched(movie, true);
    expect(component.list.getAll()[0].watched).toBe(true);
    expect(TestBed.inject(StreamingApiService).toggleWatched).toHaveBeenCalledWith(7, 70);
  });

  it('restores the flag when the request fails', async () => {
    const { component } = createHarness();
    component.list.setItems([movie], (m) => m.title);
    vi.mocked(TestBed.inject(StreamingApiService).toggleWatched).mockRejectedValueOnce(new Error('x'));
    await component.toggleMediaWatched(movie, true);
    expect(component.list.getAll()[0].watched).toBe(false);
  });
});

describe('LibraryComponent — page scroll', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
    vi.restoreAllMocks();
  });

  it("derives the active letter from the viewport's own measureScrollOffset()", async () => {
    const { component } = createHarness();
    component.list.setItems(twoSections(), (m) => m.title);
    const viewport = attachViewport(component);

    viewport.measureScrollOffset.mockReturnValue(0);
    window.dispatchEvent(new Event('scroll'));
    await nextFrame();
    expect(component.list.activeLetter()).toBe('A');

    viewport.measureScrollOffset.mockReturnValue(component.grid.rowHeight());
    window.dispatchEvent(new Event('scroll'));
    await nextFrame();
    expect(component.list.activeLetter()).toBe('B');
  });

  it('does not restore, nor reset the letter, on a cached re-attach with nothing saved', () => {
    const scrollTo = spyWindowScrollTo();
    const { component, attached$, detached$, navigatedBack } = createHarness();
    navigatedBack.set(true);
    attachViewport(component);

    detached$.next(OWN_KEY);
    attached$.next(OWN_KEY);

    expect(scrollTo).not.toHaveBeenCalled();
    // A cached re-attach is not a content swap: a reset here would land the
    // return from a media detail back at the top of the library.
    expect(component.list.activeLetter()).toBe('');
  });

  it('returns to the top on a forward entry, re-ranging the viewport with it', () => {
    const scrollTo = spyWindowScrollTo();
    const { component, attached$, detached$, navigatedBack } = createHarness();
    const viewport = attachViewport(component);

    detached$.next(OWN_KEY);
    navigatedBack.set(false);
    attached$.next(OWN_KEY);

    expect(scrollTo).toHaveBeenCalledWith({ top: 0, left: 0, behavior: 'instant' });
    // The document is shared with every page and may already be at the top, so
    // no scroll event will correct the range the page left with. Re-ranged
    // synchronously and without a measure, so the DOM holds the list's first
    // card before the default focus resolves onto it.
    expect(viewport.setRenderedRange).toHaveBeenCalledWith({ start: 0, end: 11 });
    expect(viewport.setRenderedContentOffset).toHaveBeenCalledWith(0);
    expect(viewport.checkViewportSize).not.toHaveBeenCalled();
  });

  it('re-ranges onto the restored row, not just onto the top', () => {
    const offset = 520 * 8;
    const { component, attached$, detached$, navigatedBack } = createHarness(offset);
    navigatedBack.set(true);
    component.libraryName.set('films'); // the memory key is per library
    component.list.setItems(manyRows(), (m) => m.title);
    const viewport = attachViewport(component);

    detached$.next(OWN_KEY);
    attached$.next(OWN_KEY);

    // The page has no offset of its own — the shared scroll memory holds it,
    // and its sticky restore only lands after the re-attach. Without this the
    // range is whatever the page left with, and the poster morph coming back
    // from a media detail has no card to land on.
    expect(viewport.setRenderedRange).toHaveBeenCalledWith({ start: 8, end: 19 });
    expect(viewport.setRenderedContentOffset).toHaveBeenCalledWith(offset);
  });

  it('VERDICT: puts the restored row at the top of the range, offset painted now', () => {
    const offset = 520 * 50;
    const { component, attached$, detached$, navigatedBack } = createHarness(offset);
    navigatedBack.set(true);
    component.libraryName.set('films'); // the memory key is per library
    component.list.setItems(manyRows(), (m) => m.title);
    const viewport = attachViewport(component);

    detached$.next(OWN_KEY);
    attached$.next(OWN_KEY);

    // A window-scrolling viewport re-ranges off whatever page scrolls while this
    // one is detached, so the range it comes back with can hold the restored row
    // and still be drawn at another page's offset.
    expect(viewport.setRenderedRange).toHaveBeenCalledWith({ start: 50, end: 61 });
    expect(viewport.setRenderedContentOffset).toHaveBeenCalledWith(offset);
    expect(
      viewport.elementRef.nativeElement.querySelector<HTMLElement>(
        '.cdk-virtual-scroll-content-wrapper',
      )!.style.transform,
    ).toBe(`translateY(${offset}px)`);
  });

  it('keeps the range held through the trip when it already holds the row, so no row is rebuilt', () => {
    const offset = 520 * 50;
    const { component, attached$, detached$, navigatedBack } = createHarness(offset);
    navigatedBack.set(true);
    component.libraryName.set('films');
    component.list.setItems(manyRows(), (m) => m.title);
    const viewport = attachViewport(component);
    viewport.elementRef.nativeElement.querySelector<HTMLElement>('.cdk-virtual-scroll-content-wrapper')!.style.transform =
      `translateY(${47 * component.grid.rowHeight()}px)`;

    detached$.next(OWN_KEY);
    attached$.next(OWN_KEY);

    expect(viewport.setRenderedRange).not.toHaveBeenCalled();
    expect(viewport.setRenderedContentOffset).not.toHaveBeenCalled();
  });

  it("keeps the active letter through the restore's own scroll event", async () => {
    const { component, attached$, detached$, navigatedBack } = createHarness();
    navigatedBack.set(true);
    component.list.setItems(twoSections(), (m) => m.title);
    const viewport = attachViewport(component);

    viewport.measureScrollOffset.mockReturnValue(component.grid.rowHeight());
    window.dispatchEvent(new Event('scroll'));
    await nextFrame();
    expect(component.list.activeLetter()).toBe('B');

    // What the re-attached viewport reads before CDK re-renders its range: the
    // restore's scroll event must not take the letter back to the top.
    viewport.measureScrollOffset.mockReturnValue(0);
    detached$.next(OWN_KEY);
    attached$.next(OWN_KEY);
    await nextFrame();

    expect(component.list.activeLetter()).toBe('B');
  });

  it('stops reading the window once detached, so the letter survives the trip', async () => {
    const { component, detached$ } = createHarness();
    component.list.setItems(twoSections(), (m) => m.title);
    const viewport = attachViewport(component);
    viewport.measureScrollOffset.mockReturnValue(component.grid.rowHeight());
    window.dispatchEvent(new Event('scroll'));
    await nextFrame();
    expect(component.list.activeLetter()).toBe('B');

    detached$.next(OWN_KEY);
    // The page the user moved on to scrolls the same window back to the top.
    viewport.measureScrollOffset.mockReturnValue(0);
    window.dispatchEvent(new Event('scroll'));
    await nextFrame();

    expect(component.list.activeLetter()).toBe('B');
  });

  it('reads the window again once reattached', async () => {
    const { component, attached$, detached$, navigatedBack } = createHarness();
    component.list.setItems(twoSections(), (m) => m.title);
    const viewport = attachViewport(component);
    navigatedBack.set(true);

    detached$.next(OWN_KEY);
    attached$.next(OWN_KEY);
    // Past the hold that protects the restore's own scroll event.
    vi.spyOn(performance, 'now').mockReturnValue(performance.now() + 1000);
    viewport.measureScrollOffset.mockReturnValue(component.grid.rowHeight());
    window.dispatchEvent(new Event('scroll'));
    await nextFrame();

    expect(component.list.activeLetter()).toBe('B');
  });

  it('resets the scroll on a content swap, but not on a silent revalidation', async () => {
    const scrollTo = spyWindowScrollTo();
    const { component } = createHarness();

    await load(component, true);
    expect(scrollTo).not.toHaveBeenCalled();

    await load(component, false);
    expect(scrollTo).toHaveBeenCalledWith({ top: 0, left: 0, behavior: 'instant' });
  });

  it('resets the scroll on a view-mode change', () => {
    const scrollTo = spyWindowScrollTo();
    const { component } = createHarness();
    // `setViewMode` no-ops on the mode already active, so start off the target.
    component.viewMode.set('genres');

    component.setViewMode('all');

    expect(scrollTo).toHaveBeenCalledWith({ top: 0, left: 0, behavior: 'instant' });
  });

  it('lands a letter jump on the row measured from the document', () => {
    const original = Object.getOwnPropertyDescriptor(window, 'scrollY');
    Object.defineProperty(window, 'scrollY', { value: 50, configurable: true });
    try {
      const { component } = createHarness();
      component.list.setItems(twoSections(), (m) => m.title);
      component.grid.rowHeight.set(200);
      const viewport = attachViewport(component);
      stubTop(viewport.elementRef.nativeElement, 400);

      component.scrollToLetter('B');

      // The first B opens row 1, so 200px of rows, plus the grid's 450px
      // absolute offset in the document (400 viewport-relative + 50 scrolled).
      expect(viewport.scrollToOffset).toHaveBeenCalledWith(650, 'instant');
    } finally {
      if (original) Object.defineProperty(window, 'scrollY', original);
    }
  });
});

function bookMedia(id: number, withFile: boolean): Media {
  return { ...media(id, `Book ${id}`), type: 'book', book: { ...bookListInfoFixture, formats: withFile ? ['text'] : [] } } as Media;
}

function library(mediaTypes: LibrarySummary['mediaTypes']): LibrarySummary {
  return { id: 1, name: 'lib', mediaTypes } as LibrarySummary;
}

describe('LibraryComponent: album library', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
    vi.restoreAllMocks();
  });

  it('counts the tracks of its albums in the footer', () => {
    const { component } = createHarness();
    const album = (id: number, trackCount: number) => ({ id, type: 'album', album: { trackCount, playCount: 0 } }) as never;
    component.list.all.set([album(1, 5), album(2, 3)]);
    expect(component.kindStats()).toEqual([{ labelKey: 'legend.album_tracks', done: 8, total: null }]);
  });
});

describe('LibraryComponent: restored filters', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
    vi.restoreAllMocks();
  });

  it.each([
    [['album'], '', ''],
    [['movie'], 'cutoffUnmet', 'watched'],
  ])('keeps the restored status and watched values the %s library can filter on', (kinds, status, watched) => {
    const { component } = createHarness();
    component.library.set(library(kinds as LibrarySummary['mediaTypes']));
    (component as unknown as { setStatusAndWatched(s: string, w: string): void }).setStatusAndWatched('cutoffUnmet', 'watched');
    expect([component.filterStatus(), component.filterWatched()]).toEqual([status, watched]);
  });
});

describe('LibraryComponent: book library', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
    vi.restoreAllMocks();
  });

  it('offers Books, Series and Authors and drops the video-only tabs', () => {
    const { component } = createHarness();
    component.library.set(library(['book']));
    expect(component.tabs().map((t) => t.mode)).toEqual(['all', 'series', 'authors', 'genres', 'likes']);
    expect(component.sortOptions().map((o) => o.value)).toEqual(['title', 'author', 'series', 'added', 'published', 'progress']);
  });

  it('keeps the video tabs and sorts in a mixed library and adds Series and Authors', () => {
    const { component } = createHarness();
    component.library.set(library(['movie', 'book']));
    expect(component.tabs().map((t) => t.mode)).toEqual(['all', 'suggestions', 'series', 'authors', 'genres', 'collections', 'likes']);
    expect(component.sortOptions().map((o) => o.value)).toEqual(['title', 'year', 'added', 'rating']);
  });

  it('drops Collections from a library without movies or series', () => {
    const { component } = createHarness();
    component.library.set(library(['album']));
    expect(component.tabs().map((t) => t.mode)).not.toContain('collections');
  });

  it('shows no book tab in a video library', () => {
    const { component } = createHarness();
    component.library.set(library(['movie']));
    expect(component.tabs().map((t) => t.mode)).not.toContain('series');
  });

  it('sends the book filters with type=book, and not for a mixed library', async () => {
    const { component } = createHarness();
    const getAll = TestBed.inject(MediaService).getAll as ReturnType<typeof vi.fn>;
    component.library.set(library(['book']));
    component.bookFilters.set({ format: 'audio', language: 'fr', authorId: '1', narratorId: '2' });
    component.filterWatched.set('inProgress');
    component.sortBy.set('author');
    await load(component, false);
    expect(getAll.mock.calls[0][0]).toMatchObject({
      type: 'book', format: 'audio', language: 'fr', authorId: 1, narratorId: 2, inProgress: true, sortBy: 'author',
    });

    getAll.mockClear();
    component.library.set(library(['movie', 'book']));
    await load(component, false);
    const sent = getAll.mock.calls[0][0];
    expect(sent.type).toBeUndefined();
    expect(sent.format).toBeUndefined();
    expect(sent.inProgress).toBeUndefined();
  });

  it('ranks a search by relevance until a sort is picked, and goes back to the library sort after it', async () => {
    const { component } = createHarness();
    spyWindowScrollTo();
    const getAll = TestBed.inject(MediaService).getAll as ReturnType<typeof vi.fn>;
    const sent = async () => {
      getAll.mockClear();
      await load(component, false);
      return getAll.mock.calls[0][0];
    };
    component.library.set(library(['movie']));
    component.sortBy.set('year');
    expect((await sent()).sortBy).toBe('year');

    component.searchQuery.set('alpha');
    expect(component.sortOptions()[0].value).toBe('relevance');
    expect(await sent()).not.toHaveProperty('sortBy');

    component.onSortByChange('rating');
    expect(await sent()).toMatchObject({ sortBy: 'rating', sortOrder: 'DESC' });
    component.onSortByChange('relevance');
    expect(await sent()).not.toHaveProperty('sortBy');

    component.searchQuery.set('');
    expect(component.sortOptions().map((o) => o.value)).not.toContain('relevance');
    expect((await sent()).sortBy).toBe('rating');
  });

  it('keeps the alphabet column while a search is ranked by relevance, so the grid keeps its width', () => {
    const { component } = createHarness();
    (TestBed.inject(NavbarService).mobileNavbarVisible as WritableSignal<boolean>).set(false);
    const alphaShown = () => (component as unknown as { alphaShown(): boolean }).alphaShown();
    component.library.set(library(['movie']));
    expect(alphaShown()).toBe(true);
    component.searchQuery.set('alpha');
    expect(alphaShown()).toBe(true);
    component.sortBy.set('year');
    expect(alphaShown()).toBe(false);
  });

  it('reloads when a book filter changes', async () => {
    const { component } = createHarness();
    component.library.set(library(['book']));
    spyWindowScrollTo();
    const getAll = TestBed.inject(MediaService).getAll as ReturnType<typeof vi.fn>;
    component.setFilter('format', 'text');
    expect(component.hasActiveFilters()).toBe(true);
    await vi.waitFor(() => expect(getAll.mock.calls[0][0]).toMatchObject({ type: 'book', format: 'text' }));
  });

  it('hides the filter chips until the filter button shows them, and remembers it', () => {
    localStorage.removeItem('fliks.library.filtersShown');
    const { component } = createHarness();
    const c = component as unknown as { filtersShown: () => boolean; toggleFilters: () => void };
    expect(c.filtersShown()).toBe(false);
    c.toggleFilters();
    expect(c.filtersShown()).toBe(true);
    expect(localStorage.getItem('fliks.library.filtersShown')).toBe('true');
    c.toggleFilters();
    expect(localStorage.getItem('fliks.library.filtersShown')).toBe('false');
  });

  it('loads the series of the library and opens one', async () => {
    const { component } = createHarness();
    component.library.set(library(['book']));
    spyWindowScrollTo();
    component.setViewMode('series');
    await vi.waitFor(() => expect(component.seriesList()).toEqual([collectionSummaryFixture]));
    const books = TestBed.inject(BooksApiService).collections as ReturnType<typeof vi.fn>;
    expect(books).toHaveBeenCalledWith({ libraryId: 1, kind: 'book' });
    component.openSeries(10);
    expect(TestBed.inject(Router).navigate).toHaveBeenCalledWith(['/collections', 10]);
  });

  it('opens search scoped to podcasts to add one', () => {
    const { component } = createHarness();
    component.library.set(library(['podcast']));
    (component as unknown as { addPodcast(): void }).addPodcast();
    expect(TestBed.inject(SearchStateService).scope()).toBe('podcast');
    expect(TestBed.inject(Router).navigate).toHaveBeenCalledWith(['/search']);
    expect(localStorage.getItem('fliks-add-library-podcast')).toBe('1');
  });

  it('folds the footer counters per kind', () => {
    const { component } = createHarness();
    component.list.setItems([bookMedia(1, true), bookMedia(2, false), media(3, 'Movie')], (m) => m.title);
    expect(component.kindStats()).toEqual([
      { labelKey: 'books_library.legend_with_file', done: 1, total: null },
      { labelKey: 'legend.movie_files', done: 0, total: null },
    ]);
  });
});

describe('LibraryComponent: featured carousel', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
    vi.restoreAllMocks();
  });

  it('loads the featured titles of the library and keeps them on every view', async () => {
    const { component } = createHarness();
    const featured = { id: 5, title: 'F' } as unknown as Media;
    vi.mocked(TestBed.inject(StreamingApiService).getFeatured).mockResolvedValue([{ media: featured, reason: 'recent', becauseTitle: null }]);
    component.library.set({ id: 3, name: 'Movies', mediaTypes: ['movie'] } as never);
    await TestBed.inject(ApplicationRef).whenStable();
    await new Promise((r) => setTimeout(r));
    expect(TestBed.inject(StreamingApiService).getFeatured).toHaveBeenCalledWith({ known: true, libraryId: 3 });
    expect(TestBed.inject(StreamingApiService).getFeatured).toHaveBeenCalledWith({ force: true, freshSince: expect.any(Number), libraryId: 3 });
    component.viewMode.set('all');
    expect(component['showCarousel']()).toBe(true);
    component.viewMode.set('genres');
    expect(component['showCarousel']()).toBe(true);
  });

  it('keeps the carousel slot until the library picks answer, and gives it back when there are none', async () => {
    const { component } = createHarness();
    let answer!: (v: unknown) => void;
    vi.mocked(TestBed.inject(StreamingApiService).getFeatured).mockReturnValue(new Promise((r) => (answer = r)) as never);
    component.library.set({ id: 3, name: 'Movies', mediaTypes: ['movie'] } as never);
    await TestBed.inject(ApplicationRef).whenStable();
    expect(component['showCarousel']()).toBe(true);
    answer([]);
    await new Promise((r) => setTimeout(r));
    expect(component['showCarousel']()).toBe(false);
  });
  it('has no carousel slot nor hero claim on a server older than the carousel', async () => {
    serverHasFeatured.set(false);
    try {
      const { component } = createHarness();
      expect(component['showCarousel']()).toBe(false);
      component.library.set({ id: 3, name: 'Movies', mediaTypes: ['movie'] } as never);
      await TestBed.inject(ApplicationRef).whenStable();
      expect(component['showCarousel']()).toBe(false);
      expect(component.heroChrome()).toBeNull();
    } finally {
      serverHasFeatured.set(true);
    }
  });
});

describe('LibraryComponent, first opened without the server', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('resolves the library once the server is back', async () => {
    const h = createHarness();
    const listMine = vi.mocked(TestBed.inject(LibrariesApiService).listMine);
    h.component.libraryName.set('lib');
    listMine.mockRejectedValue({ status: 0 });
    h.attached$.next(OWN_KEY);
    await vi.waitFor(() => expect(listMine).toHaveBeenCalledTimes(2));
    expect(h.component.library()).toBeNull();

    listMine.mockResolvedValue([library(['movie'])]);
    h.attached$.next(OWN_KEY);
    await vi.waitFor(() => expect(h.component.library()?.id).toBe(1));
  });
});
