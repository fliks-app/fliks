import { MusicPeopleComponent } from '../music/music-people.component';
import { AuthService } from '../../core/services/auth.service';
import { TvService } from '../../core/services/tv.service';
import { DismissableStackService } from '../../core/services/dismissable-stack.service';
import { SoftKeyboardService } from '../../core/services/soft-keyboard.service';
import { KeyboardOverlayService } from '../../core/services/keyboard-overlay.service';
import { EmptyStateComponent } from '../../shared/components/empty-state/empty-state';
import { MusicTracksComponent } from '../music/music-tracks.component';
import type { ComicListInfo } from '../../core/services/api/comics.models';
import type { AlbumListInfo } from '../../core/services/api/music.models';
import type { MediaType } from '../../core/enums/media-type.enum';
import {
  Component,
  signal,
  computed,
  effect,
  linkedSignal,
  untracked,
  inject,
  Injector,
  OnInit,
  OnDestroy,
  ElementRef,
  ViewChild,
  afterNextRender,
  viewChild,
} from '@angular/core';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';
import { Subscription } from 'rxjs';
import { FormsModule } from '@angular/forms';
import { Capacitor } from '@capacitor/core';
import { Keyboard } from '@capacitor/keyboard';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { MediaService, Media, GenreSummary, CollectionSummary, SearchParams } from '../../core/services/api/media.service';
import { BooksApiService } from '../../core/services/api/books-api.service';
import type { BookListInfo, CollectionSummary as SeriesSummary, PersonListItem } from '../../core/services/api/books.models';
import { PersonAvatarCardComponent } from '../../shared/components/person-avatar-card/person-avatar-card';
import {
  SocialApiService,
  ReceivedRecommendation,
} from '../../core/services/api/social-api.service';
import { LikesApiService, LikedItem } from '../../core/services/api/likes-api.service';
import { StreamingApiService, featuredSupported, type FeaturedItem } from '../../core/services/api/streaming-api.service';
import { SERVER_SINCE, ServerVersionService } from '../../core/services/server-version.service';
import { OfflinePlaybackSyncService } from '../../core/services/offline-playback-sync.service';
import { OfflineViewService } from '../../core/services/offline-view.service';
import { injectCollectionActions } from '../../core/services/collection-actions';
import { DeviceLibraryComponent } from '../../shared/components/device-library/device-library';
import { ProfilesService, QualityProfile } from '../../core/services/api/profiles.service';
import { LibrariesApiService, LibrarySummary } from '../../core/services/api/libraries-api.service';
import { MediaCardComponent } from '../../shared/components/media-card/media-card';
import { TvSelectDirective } from '../../shared/directives/tv-select.directive';
import { MediaTabsDirective } from '../../shared/directives/media-tabs.directive';
import { ScrollHoldDirective } from '../../shared/directives/scroll-hold.directive';
import { HorizontalScrollerComponent } from '../../shared/components/horizontal-scroller';
import type {
  ContinueWatchingItem,
  RecommendationItem,
} from '../../core/services/api/streaming-api.service';
import { ScrollMemoryService } from '../../core/services/scroll-memory.service';
import { SearchStateService } from '../../core/services/search-state.service';
import { rememberLibrary } from '../../shared/components/add-dialog/add-plan';
import { DefaultFocusDirective } from '../../shared/directives/default-focus.directive';
import { HeroCarouselComponent } from '../../shared/components/hero-carousel/hero-carousel';
import { TvRowDirective } from '../../shared/directives/tv-row.directive';
import { HeroPage, NavbarService } from '../../core/services/navbar.service';
import type { CacheRead } from '../../core/interceptors/cache.interceptor';
import { LucideIconComponent } from '../../shared/components/lucide-icon';
import { libraryColorVar, libraryIcon } from '../../core/constants/library-appearance';
import { keepRouteFresh } from '../../core/services/keep-route-fresh';
import { InfiniteScrollList, VirtualGrid } from '../../shared/utils/infinite-scroll-list';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../shared/icons';
import { PopoverMenuComponent } from '../../shared/components/popover-menu';
import { MosaicCardComponent } from '../../shared/components/mosaic-card/mosaic-card';
import { CardSkeletonComponent } from '../../shared/components/card-skeleton';
import { ImportProgressBannerComponent } from '../../shared/components/import-progress-banner/import-progress-banner';
import { NgTemplateOutlet } from '@angular/common';
import { itemArtwork } from '../../shared/utils/media-artwork.util';
import { viewTransitionDone } from '../../shared/utils/view-transition';
import { MediaStartService } from '../../core/services/media-start.service';
import {
  CdkVirtualScrollViewport,
  CdkVirtualForOf,
} from '@angular/cdk/scrolling';
import { PageScrollWindowDirective } from '../../shared/directives/page-scroll-window.directive';
import { CardGridDirective } from '../../shared/directives/card-grid.directive';
import { MediaLinkPipe } from '../../core/pipes/media-link.pipe';
import { TranslatePluralPipe } from '../../core/pipes/translate-plural.pipe';
import { canMarkWatched, isVideoKind, mediaDetailLink, kindOf } from '../../core/media-kinds';
import { isAbort } from '../../core/utils/abortable';
import { LibraryFilterPanelComponent } from './library-filter-panel';
import { EMPTY_ADVANCED_FILTERS, advancedCount, advancedFromParams, advancedToParams, advancedToSearch, type LibraryAdvancedFilters } from './library-advanced-filters.model';

const ALPHABET = '#ABCDEFGHIJKLMNOPQRSTUVWXYZ'.split('');
const SEARCH_DEBOUNCE_MS = 250;

const FILTERS_SHOWN_KEY = 'fliks.library.filtersShown';
function readFiltersShown(): boolean {
  try {
    return localStorage.getItem(FILTERS_SHOWN_KEY) === 'true';
  } catch {
    return false;
  }
}

/** Top-bar tab — `all` is the existing library grid (label = library name),
 *  `suggestions` / `genres` are placeholders for upcoming views. */
export type LibraryViewMode = 'all' | 'suggestions' | 'genres' | 'collections' | 'likes' | 'series' | 'authors' | 'artists' | 'tracks' | 'composers';
export type SortOrder = 'ASC' | 'DESC';
type FilterMonitored = '' | 'true' | 'false';
type FilterWatched = '' | 'watched' | 'unwatched' | 'inProgress';
type BookMedia = Media & { book?: BookListInfo };
type ComicMedia = Media & { comic?: ComicListInfo };
type AlbumMedia = Media & { album?: AlbumListInfo };
/** Book-only list keys: the server answers 400 for them on another type. */
interface BookQuery { format?: string; language?: string; authorId?: number; narratorId?: number; inProgress?: true }
const BOOK_FILTER_KEYS = ['format', 'language', 'authorId', 'narratorId'] as const;

/** Footer counter of each kind: a new MediaType fails to compile until it declares one. */
const KIND_STATS: Record<MediaType, (m: Media) => { key: string; labelKey: string; done: number; total: number | null }> = {
  movie: (m) => ({ key: 'movie', labelKey: 'legend.movie_files', done: m.files?.length ? 1 : 0, total: null }),
  series: (m) => ({
    key: 'series',
    labelKey: 'legend.episodes',
    done: m.episodeStats?.downloadedEpisodes ?? 0,
    total: m.episodeStats?.totalEpisodes ?? 0,
  }),
  book: (m) => ({
    key: 'book',
    labelKey: 'books_library.legend_with_file',
    done: (m as BookMedia).book?.formats.length ? 1 : 0,
    total: null,
  }),
  comic: (m) => ({
    key: 'comic',
    labelKey: 'legend.comic_issues',
    done: (m as ComicMedia).comic?.readCount ?? 0,
    total: (m as ComicMedia).comic?.issueCount ?? 0,
  }),
  album: (m) => ({
    key: 'album',
    labelKey: 'legend.album_tracks',
    done: (m as AlbumMedia).album?.trackCount ?? 0,
    total: null,
  }),
  podcast: (m) => ({
    key: 'podcast',
    labelKey: 'legend.episodes',
    done: m.files?.length ?? 0,
    total: null,
  }),
};

/** Offered during a search only, and never sent: the server ranks a search that names no sort. */
const RELEVANCE_SORT = { value: 'relevance', labelKey: 'library.sort_relevance' };
const MEDIA_SORTS = [
  { value: 'title', labelKey: 'library.sort_title' },
  { value: 'year', labelKey: 'library.sort_year' },
  { value: 'added', labelKey: 'library.sort_added' },
  { value: 'rating', labelKey: 'library.sort_rating' },
];
const MUSIC_SORTS = [
  { value: 'title', labelKey: 'library.sort_title' },
  { value: 'author', labelKey: 'library.sort_artist' },
  { value: 'published', labelKey: 'library.sort_release_date' },
  { value: 'added', labelKey: 'library.sort_added' },
];
const BOOK_SORTS = [
  { value: 'title', labelKey: 'library.sort_title' },
  { value: 'author', labelKey: 'books_library.sort_author' },
  { value: 'series', labelKey: 'books_library.sort_series' },
  { value: 'added', labelKey: 'library.sort_added' },
  { value: 'published', labelKey: 'books_library.sort_published' },
  { value: 'progress', labelKey: 'books_library.sort_progress' },
];

/** Natural default order per sort field: Title A→Z, date/rating fields newest/best first. Applied when `sortBy` changes. */
const NATURAL_ORDER_BY_SORT: Record<string, SortOrder> = {
  title: 'ASC',
  year: 'DESC',
  added: 'DESC',
  rating: 'DESC',
  author: 'ASC',
  series: 'ASC',
  published: 'DESC',
  progress: 'DESC',
};

/** The longest the grid ignores the window after a return; the first user gesture ends it sooner. */
const GRID_HOLD_MS = 1000;
const GRID_HOLD_INPUT = ['touchstart', 'wheel', 'keydown'] as const;

@Component({
  selector: 'app-library',
  imports: [MediaTabsDirective, ScrollHoldDirective, PopoverMenuComponent, 
    LucideIconComponent,
    EmptyStateComponent,
    MediaLinkPipe,
    TranslatePluralPipe,
    MediaCardComponent,
    DefaultFocusDirective,
    DeviceLibraryComponent,
    TvRowDirective,
    HeroCarouselComponent,
    TvSelectDirective,
    HorizontalScrollerComponent,
    FormsModule,
    RouterLink,
    PersonAvatarCardComponent,
    TranslatePipe, TranslatePluralPipe,
    MosaicCardComponent,
    NgTemplateOutlet,
    CdkVirtualScrollViewport,
    CardGridDirective,
    CdkVirtualForOf,
    PageScrollWindowDirective,
    CardSkeletonComponent,
    ImportProgressBannerComponent,
    MusicPeopleComponent,
    MusicTracksComponent, LucideDynamicIcon, LibraryFilterPanelComponent,
  ],
  templateUrl: './library.html',
})
export class LibraryComponent implements OnInit, OnDestroy, HeroPage {
  protected readonly icons = icons;

  private readonly mediaService = inject(MediaService);
  private readonly auth = inject(AuthService);
  /** Monitoring is an admin notion: members get no filter for it. */
  protected readonly canFilterMonitoring = computed(() => this.auth.hasPermission('requests.manage') || this.auth.hasPermission('media.edit'));
  private readonly booksApi = inject(BooksApiService);
  private readonly streamingApi = inject(StreamingApiService);
  private readonly serverVersion = inject(ServerVersionService);
  private readonly offlineSync = inject(OfflinePlaybackSyncService);
  protected readonly offline = inject(OfflineViewService);
  protected readonly deviceOnly = this.offline.pageView(() => this.list.all().length > 0);
  private readonly mediaStart = inject(MediaStartService);
  private readonly socialApi = inject(SocialApiService);
  private readonly likesApi = inject(LikesApiService);
  private readonly profilesService = inject(ProfilesService);
  private readonly librariesApi = inject(LibrariesApiService);
  private readonly route = inject(ActivatedRoute);
  private readonly router = inject(Router);
  private readonly scrollMemory = inject(ScrollMemoryService);
  private readonly injector = inject(Injector);
  readonly navbar = inject(NavbarService);
  private readonly translate = inject(TranslateService);
  protected readonly itemArtwork = itemArtwork;
  private paramSub?: Subscription;
  /** Per-library scroll-memory key. */
  private scrollMemoryKey(): string | null {
    const name = this.libraryName();
    return name ? `library-${name}` : null;
  }
  /** Cached per library name: revalidate the grid on return and restore its
   *  saved offset. */
  protected readonly detached = keepRouteFresh({
    refresh: () => {
      this.refreshCurrentView();
      void this.loadFeatured({ force: true });
    },
    scrollKey: () => this.scrollMemoryKey(),
    onAttach: () => {
      this.bindLetterScroll();
      if (!this.navbar.navigatedBack()) this.enterAtTop();
      else {
        // The letter survives the trip in this component; the restore's own
        // scroll event must not recompute it off the row it lands on.
        this.holdLetter();
        this.renderRangeForRememberedOffset();
        this.holdGridUntilRestored();
      }
    },
    onDetach: () => {
      // The window keeps scrolling for the pages that follow, and a detached
      // page listening to it recomputes its letter off their offset.
      this.unbindLetterScroll();
    },
  });

  /** Past the attach, until the window is back at the grid's offset: following the interim offset rebuilt every row twice. */
  private readonly restoring = signal(false);
  protected readonly gridFrozen = computed(() => this.detached() || this.restoring());

  private holdGridUntilRestored(): void {
    const key = this.scrollMemoryKey();
    const offset = key ? this.scrollMemory.remembered(key) : undefined;
    if (!offset) return;
    this.restoring.set(true);
    const onScroll = () => Math.abs(window.scrollY - offset) < 2 && release();
    const timer = setTimeout(() => release(), GRID_HOLD_MS);
    const release = () => {
      clearTimeout(timer);
      window.removeEventListener('scroll', onScroll);
      for (const ev of GRID_HOLD_INPUT) window.removeEventListener(ev, release);
      this.restoring.set(false);
    };
    window.addEventListener('scroll', onScroll, { passive: true });
    for (const ev of GRID_HOLD_INPUT) window.addEventListener(ev, release, { passive: true });
  }

  private queryParamSub?: Subscription;
  /** Set while a state-driven `syncQueryParams` writes the URL, so the `queryParamMap` subscription ignores the round-trip. */
  private skipQueryParamSync = false;

  /** Resolved library (null while loading or if not found). */
  readonly library = signal<LibrarySummary | null>(null);
  protected readonly libraryIcon = libraryIcon;
  protected readonly libraryColor = (lib: LibrarySummary) => libraryColorVar(lib.color);
  /** The carousel above the tabs, the same on every view. */
  protected readonly featured = signal<FeaturedItem[]>([]);
  /** The library the picks answered for. Until then, the library itself included, the carousel keeps its place from the
   *  first frame, so the tabs never move down; an empty answer gives the place back once. */
  private readonly featuredOf = signal<number | undefined>(undefined);
  protected readonly showCarousel = computed(() => {
    if (!featuredSupported(this.serverVersion)) return false;
    const id = this.library()?.id;
    return this.featured().length > 0 || id === undefined || this.featuredOf() !== id;
  });
  /** Arrival lands on the carousel's first button, as on home; without a carousel, on the first card. */
  protected readonly defaultFocus = computed(() =>
    this.showCarousel() ? "[data-library-focus='hero']" : "[data-library-focus^='media:']",
  );
  private readonly featuredEffect = effect(() => {
    this.library()?.id;
    untracked(() => {
      this.featured.set([]);
      this.featuredOf.set(undefined);
      // Same path as home: what the cache holds now, then the network.
      const freshSince = Date.now();
      void this.loadFeatured({ known: true }).then(() => this.loadFeatured({ force: true, freshSince }));
    });
  });

  /** Wherever the top bar shows, the carousel picture runs under it: the page is a hero page. */
  private readonly heroHost: Element = inject(ElementRef).nativeElement;
  readonly heroChrome = computed(() =>
    this.showCarousel() && this.navbar.mobileNavbarVisible() ? { host: this.heroHost } : null,
  );

  private readonly barName = effect(() => {
    if (this.detached()) return;
    const lib = this.library();
    this.navbar.setPageTitle(this.libraryName(), lib ? { name: this.libraryIcon(lib), color: this.libraryColor(lib) } : null);
  });

  private async loadFeatured(opts: CacheRead): Promise<void> {
    const id = this.library()?.id;
    if (!id) return;
    const list = await this.streamingApi.getFeatured({ ...opts, libraryId: id }).catch(() => null);
    if (this.library()?.id !== id) return;
    // A failed network read gives the place back too, or an unreachable server holds it forever.
    if (!list) {
      if (opts.force) this.featuredOf.set(id);
      return;
    }
    this.featured.set(list);
    this.featuredOf.set(id);
  }
  readonly mixedLibrary = computed(() => (this.library()?.mediaTypes.length ?? 0) > 1);
  readonly hasMusic = computed(() => !!this.library()?.mediaTypes.includes('album'));
  readonly hasPodcasts = computed(() => !!this.library()?.mediaTypes.includes('podcast'));
  private readonly searchState = inject(SearchStateService);

  /** Adding lives in search, scoped to podcasts; this library is the one preselected. */
  protected addPodcast(): void {
    this.searchState.clear();
    this.searchState.resetDiscover();
    this.searchState.scope.set('podcast');
    const id = this.library()?.id;
    if (id != null) rememberLibrary('podcast', id);
    void this.router.navigate(['/search']);
  }
  protected readonly canAddPodcast = computed(() => this.hasPodcasts() && this.auth.hasPermission('media.create'));
  readonly hasBooks = computed(() => !!this.library()?.mediaTypes.includes('book'));
  /** Book filters and sorts need `type=book`, so only a library of books alone gets them. */
  readonly bookOnly = computed(() => {
    const kinds = this.library()?.mediaTypes;
    return !!kinds?.length && kinds.every((k) => k === 'book');
  });
  /** Advanced filters and TMDB collections only exist for movies and series. */
  private readonly hasMoviesOrSeries = computed(
    () => !!this.library()?.mediaTypes.some((k) => k === 'movie' || k === 'series'),
  );
  protected readonly canFilterAdvanced = computed(
    () => this.serverVersion.supports(SERVER_SINCE.libraryFacets) && this.hasMoviesOrSeries(),
  );
  /** Watched, cutoff and video quality profiles only mean something for a library holding video. */
  readonly hasVideo = computed(() => !!this.library()?.mediaTypes.some(isVideoKind));
  /** Only music (albums) in the library: the sorts name an artist and a release date. */
  private readonly musicOnly = computed(() => {
    const kinds = this.library()?.mediaTypes;
    return !!kinds?.length && kinds.every((k) => k === 'album');
  });
  readonly sortOptions = computed(() => {
    const sorts = this.bookOnly() ? BOOK_SORTS : this.musicOnly() ? MUSIC_SORTS : MEDIA_SORTS;
    return this.searching() ? [RELEVANCE_SORT, ...sorts] : sorts;
  });
  readonly tabs = computed(() => {
    const books = this.hasBooks();
    const bookOnly = this.bookOnly();
    const tab = (mode: LibraryViewMode, labelKey: string) => ({ mode, labelKey });
    return [
      tab('all', bookOnly ? 'books_library.tab_books' : 'library.view_all'),
      ...(bookOnly ? [] : [tab('suggestions', 'library.view_suggestions')]),
      ...(books ? [tab('series', 'books_library.tab_series'), tab('authors', 'books_library.tab_authors')] : []),
      ...(this.hasMusic()
        ? [tab('artists', 'music.tab_artists'), tab('tracks', 'music.tab_tracks'), tab('composers', 'music.tab_composers')]
        : []),
      tab('genres', 'library.view_genres'),
      ...(this.hasMoviesOrSeries() ? [tab('collections', 'library.view_collections')] : []),
      tab('likes', 'library.view_likes'),
    ];
  });
  readonly libraryName = signal('');

  readonly list = new InfiniteScrollList<Media>(520);
  readonly loading = signal(true);
  readonly searchQuery = signal('');
  private readonly searching = computed(() => !!this.searchQuery());
  readonly sortBy = signal('title');
  /** A sort was picked during this search; each new search starts by relevance. */
  private readonly searchSorted = linkedSignal({ source: this.searching, computation: () => false });
  protected readonly byRelevance = computed(() => this.searching() && !this.searchSorted());
  protected readonly activeSort = computed(() => (this.byRelevance() ? RELEVANCE_SORT.value : this.sortBy()));
  readonly sortOrder = signal<SortOrder>('ASC');
  readonly filterMonitored = signal<FilterMonitored>('');
  readonly filterStatus = signal('');
  readonly filterWatched = signal<FilterWatched>('');
  readonly advancedFilters = signal<LibraryAdvancedFilters>(EMPTY_ADVANCED_FILTERS);
  protected readonly advancedCount = computed(() => (this.canFilterAdvanced() ? advancedCount(this.advancedFilters()) : 0));
  readonly viewMode = signal<LibraryViewMode>('all');
  readonly bookFilters = signal<Record<string, string>>({});
  protected readonly filterValues = computed(() => ({
    ...this.bookFilters(),
    monitored: this.filterMonitored(),
    status: this.filterStatus(),
    watched: this.filterWatched(),
  }));

  // ── Series and Authors views (book libraries) ───────────────────────
  /** Bumped when the library changes, so an answer for the previous one is dropped. */
  private listsGen = 0;
  readonly seriesList = signal<SeriesSummary[]>([]);
  readonly seriesLoading = signal(true);
  /** Feeds the Authors tab and the author filter. */
  readonly authorsList = signal<PersonListItem[]>([]);
  readonly narratorsList = signal<PersonListItem[]>([]);
  readonly authorsLoading = signal(true);

  // ── Suggestions view ────────────────────────────────────────────────
  /** Continue-watching items, scoped to the active library. */
  private readonly suggestionsContinueRaw = signal<ContinueWatchingItem[]>([]);
  /** Server list with any position queued while offline layered on top — the
   *  API keeps returning the pre-offline progress until the queue flushes. */
  readonly suggestionsContinue = computed(() =>
    this.offlineSync.overlayProgress(this.suggestionsContinueRaw()),
  );
  /** History-based recommendations, scoped to the active library. */
  readonly suggestionsRecommendations = signal<RecommendationItem[]>([]);
  /** Popular among the members the user follows. */
  readonly suggestionsFromFollowing = signal<RecommendationItem[]>([]);
  /** Content other members have recommended to the viewer. */
  readonly recommendedForYou = signal<ReceivedRecommendation[]>([]);
  readonly suggestionsLoading = signal(true);
  /** A revalidation must not blank a panel that already has content (its skeleton would drop the card a back transition morphs into). */
  private readonly hasSuggestions = computed(
    () =>
      this.suggestionsContinueRaw().length > 0 ||
      this.suggestionsRecommendations().length > 0 ||
      this.suggestionsFromFollowing().length > 0 ||
      this.recommendedForYou().length > 0,
  );

  // ── Genres view ─────────────────────────────────────────────────────
  /** Distinct genres in the library + sample posters for the mosaic. */
  readonly genresList = signal<GenreSummary[]>([]);
  readonly genresLoading = signal(true);
  /** When set, the `all` grid is filtered to this genre via the API's
   *  `genre=` param. Cleared with the chip's × button. */
  readonly selectedGenre = signal<string>('');

  // ── Collections view ────────────────────────────────────────────────
  readonly collectionsList = signal<CollectionSummary[]>([]);
  readonly collectionsLoading = signal(true);
  readonly selectedCollectionId = signal<number | null>(null);
  protected readonly collectionActions = injectCollectionActions();

  // ── Likes view ──────────────────────────────────────────────────────
  /** The viewer's liked content scoped to the active library. */
  readonly likesList = signal<LikedItem[]>([]);
  readonly likesLoading = signal(true);

  readonly monitoredCount = computed(() => this.list.all().filter((m) => m.monitored).length);
  readonly kindStats = computed(() => {
    const acc = new Map<string, { labelKey: string; done: number; total: number | null }>();
    for (const m of this.list.all()) {
      const s = KIND_STATS[m.type](m);
      const cur = acc.get(s.key) ?? { labelKey: s.labelKey, done: 0, total: s.total === null ? null : 0 };
      cur.done += s.done;
      if (cur.total !== null && s.total !== null) cur.total += s.total;
      acc.set(s.key, cur);
    }
    return [...acc.values()];
  });

  readonly alphabet = ALPHABET;
  protected readonly isTv = inject(TvService).isTv;
  protected readonly canAdminLibrary = computed(() => this.auth.canAccessSettings());
  /** No result for an active search or filter, as opposed to a library with nothing in it. */
  protected readonly noMatch = computed(() => !!this.searchQuery() || this.hasActiveFilters());
  protected readonly emptyIcon = computed(() => this.library()?.icon || 'library');
  protected readonly emptyFolder = computed(() => this.library()?.folders[0]?.name ?? null);

  protected clearSearchAndFilters() {
    this.searchQuery.set('');
    this.clearFilters();
  }

  protected clearFilters() {
    this.filterMonitored.set('');
    this.filterStatus.set('');
    this.filterWatched.set('');
    this.bookFilters.set(Object.fromEntries(BOOK_FILTER_KEYS.map((k) => [k, ''])));
    this.advancedFilters.set(EMPTY_ADVANCED_FILTERS);
    this.onFilterChange();
  }
  /** The chip bar's visibility, one choice for every library. */
  protected readonly filtersShown = signal(readFiltersShown());
  protected toggleFilters(): void {
    const shown = !this.filtersShown();
    this.filtersShown.set(shown);
    try {
      localStorage.setItem(FILTERS_SHOWN_KEY, String(shown));
    } catch {
      /* private mode: the choice lasts for the session */
    }
  }
  readonly hasActiveFilters = computed(() =>
    this.filterMonitored() !== '' ||
    this.filterStatus() !== '' ||
    this.filterWatched() !== '' ||
    BOOK_FILTER_KEYS.some((k) => !!this.bookFilters()[k]) ||
    this.advancedCount() > 0,
  );

  /** The genres, collections, series and authors tabs, windowed like the `all` grid; one is on screen at a time. */
  readonly genreGrid = new VirtualGrid<GenreSummary>(() => this.genresList());
  readonly collectionGrid = new VirtualGrid<CollectionSummary>(() => this.collectionsList());
  readonly seriesGrid = new VirtualGrid<SeriesSummary>(() => this.seriesList());
  readonly authorGrid = new VirtualGrid<PersonListItem>(() => this.authorsList());
  private readonly tabGrids = [this.genreGrid, this.collectionGrid, this.seriesGrid, this.authorGrid];
  @ViewChild('tabRow') set tabRowRef(ref: ElementRef<HTMLElement> | undefined) {
    const mode = this.viewMode();
    const current =
      /* eslint-disable no-restricted-syntax -- view modes, not media kinds */
      mode === 'genres' ? this.genreGrid
      : mode === 'collections' ? this.collectionGrid
      : mode === 'series' ? this.seriesGrid
      : mode === 'authors' ? this.authorGrid
      : null;
    /* eslint-enable no-restricted-syntax */
    // Unbinding the others makes their next layout measure afresh.
    for (const grid of this.tabGrids) grid.bindRow(grid === current ? ref?.nativeElement : undefined);
  }

  /** The page's scroll container in every view mode, so the claim and the
   *  scroll listener follow its lifetime, not the CDK viewport's. */

  /** Placeholder counts for the tab skeletons: a screenful for a grid, a row
   *  for a horizontal scroller. */
  protected readonly skeletonCards = Array.from({ length: 24 }, (_, i) => i);
  protected readonly skeletonRow = Array.from({ length: 6 }, (_, i) => i);

  // ── CDK virtual scroll ───────────────────────────────────────────────────
  /** The `all` grid's rows, columns and pitch, re-measured whenever the row's width changes. */
  readonly grid = this.list.grid;
  /** Alphabet highlight, derived from the scroll offset: few rows exist in the DOM and `scrolledIndexChange` stays 0 when the window scrolls. */
  private letterRaf: number | null = null;
  /** How long a deliberate jump outranks the scroll-driven recompute: the row
   *  it lands on usually opens with the tail of the previous letter. */
  private static readonly LETTER_HOLD_MS = 600;
  private letterHeldUntil = 0;
  private readonly onLetterScroll = () => {
    if (this.letterRaf !== null) return;
    this.letterRaf = requestAnimationFrame(() => {
      this.letterRaf = null;
      this.syncActiveLetter();
    });
  };
  /** The index tracks the row at the top of the scrollport, so it has to be
   *  derived once the grid exists and not only when the offset changes. */
  private syncActiveLetter(): void {
    if (!this.viewport || this.detached() || performance.now() < this.letterHeldUntil) return;
    const row = Math.max(0, Math.round(this.viewport.measureScrollOffset() / this.grid.rowHeight()));
    this.list.activeLetter.set(this.list.letterAt(row * this.grid.cols()));
  }
  /** Recreated whenever the `@if` block toggles (tab switch, loading state), so
   *  only what genuinely needs a viewport belongs here. */
  @ViewChild('allViewport', { read: CdkVirtualScrollViewport }) private set viewportRef(ref: CdkVirtualScrollViewport | undefined) {
    // Set again with the same viewport on every row it recycles: measuring each time forced a layout per row.
    if (ref === this.viewport) return;
    this.viewport = ref;
    if (!ref) return;
    queueMicrotask(() => {
      ref.checkViewportSize();
      this.syncActiveLetter();
    });
  }
  /** Where the rows start in the document, since a scroll offset is measured
   *  from the scroller's top. */
  private rowsOffset(): number {
    const vp = this.viewport?.elementRef.nativeElement;
    if (!vp) return 0;
    return vp.getBoundingClientRect().top + window.scrollY;
  }
  /** The rows an offset lands on, rendered now: CDK would only get there on the
   *  next change detection, too late for a poster morph or the default focus. */
  private renderRangeForOffset(offset: number): void {
    const vp = this.viewport;
    if (!vp) return;
    const range = vp.getRenderedRange();
    const span = Math.max(1, range.end - range.start);
    const rows = this.grid.rows().length;
    const first = Math.max(0, Math.min(
      Math.floor(Math.max(0, offset - this.rowsOffset()) / this.grid.rowHeight()),
      Math.max(0, rows - span),
    ));
    const wrapper = vp.elementRef.nativeElement.querySelector<HTMLElement>(
      '.cdk-virtual-scroll-content-wrapper',
    );
    // The range held through the trip, drawn at its own offset, already has these rows: re-ranging rebuilds them all.
    const drawnAt = Number(/translateY\(([\d.]+)px\)/.exec(wrapper?.style.transform ?? '')?.[1] ?? NaN);
    const covers = first >= range.start && first + Math.ceil(window.innerHeight / this.grid.rowHeight()) <= range.end;
    if (covers && Math.abs(drawnAt - range.start * this.grid.rowHeight()) < 1) return;
    const top = first * this.grid.rowHeight();
    if (first !== range.start) vp.setRenderedRange({ start: first, end: first + span });
    vp.setRenderedContentOffset(top);
    // The rows only sit where that offset says once CDK's own pass writes their
    // wrapper transform, and a poster morph is captured before it.
    if (wrapper) wrapper.style.transform = `translateY(${top}px)`;
  }
  /** The offset lives in the shared memory, whose sticky restore lands after
   *  this: range from the value it is about to write. */
  private renderRangeForRememberedOffset(): void {
    const key = this.scrollMemoryKey();
    const offset = key ? this.scrollMemory.remembered(key) : undefined;
    if (offset) this.renderRangeForOffset(offset);
  }
  private enterAtTop(): void {
    this.renderRangeForOffset(0);
    this.list.activeLetter.set(this.list.letterAt(0));
    this.scrollOwnTo(0);
  }
  @ViewChild('viewTabs') private viewTabs?: ElementRef<HTMLElement>;
  /** A new view starts at its top: the tabs stay put, or come up under the top bar when the user was below them. */
  private scrollToViewStart(): void {
    const tabs = this.viewTabs?.nativeElement;
    if (!tabs) return this.scrollOwnTo(0);
    const over = tabs.getBoundingClientRect().top - parseFloat(getComputedStyle(tabs).scrollMarginTop);
    if (over < 0) this.scrollOwnTo(window.scrollY + over);
  }
  /** Instant: TV scrolls the document smoothly for the D-pad. */
  private scrollOwnTo(top: number): void {
    window.scrollTo({ top, left: 0, behavior: 'instant' });
  }
  /** Bound only while the page is on screen: the offset it would see once
   *  detached is another page's. */
  private letterScrollBound = false;
  private bindLetterScroll(): void {
    if (this.letterScrollBound) return;
    window.addEventListener('scroll', this.onLetterScroll, { passive: true });
    this.letterScrollBound = true;
  }
  private unbindLetterScroll(): void {
    window.removeEventListener('scroll', this.onLetterScroll);
    this.letterScrollBound = false;
    if (this.letterRaf !== null) {
      cancelAnimationFrame(this.letterRaf);
      this.letterRaf = null;
    }
  }
  private holdLetter(): void {
    this.letterHeldUntil = performance.now() + LibraryComponent.LETTER_HOLD_MS;
  }
  private viewport?: CdkVirtualScrollViewport;
  @ViewChild('cardRow') set cardRowRef(ref: ElementRef<HTMLElement> | undefined) {
    this.grid.bindRow(ref?.nativeElement);
  }

  // Bulk editing
  readonly selectedIds = signal<Set<number>>(new Set());
  readonly bulkMode = signal(false);
  readonly bulkSaving = signal(false);
  readonly bulkQualityProfileId = signal<number | null>(null);
  readonly bulkMonitored = signal<FilterMonitored>('');
  readonly qualityProfiles = signal<QualityProfile[]>([]);

  private allLibraries: LibrarySummary[] = [];
  /** Bumped on every `load()` so a stale background revalidation kicked off
   *  for the previous library can't overwrite the current view. */
  private loadGen = 0;
  /** Cancels the grid requests of the load a newer one replaced. */
  private loadCtl: AbortController | null = null;
  private searchTimer: ReturnType<typeof setTimeout> | undefined;

  ngOnInit() {
    this.bindLetterScroll();
    // Subscribe to route param changes (handles initial load + sidebar nav).
    this.paramSub = this.route.params.subscribe((params) => {
      const raw = params['libraryName'] as string | undefined;
      if (raw) void this.openLibrary(decodeURIComponent(raw));
    });

    // Re-apply state on browser back/forward; the `skipQueryParamSync` flag skips initial load and our own writes.
    this.queryParamSub = this.route.queryParamMap.subscribe((qp) => {
      if (this.skipQueryParamSync) {
        this.skipQueryParamSync = false;
        return;
      }
      if (!this.library()) return;
      this.searchQuery.set(qp.get('q') ?? '');
      this.filterMonitored.set((qp.get('monitored') ?? '') as FilterMonitored);
      this.setStatusAndWatched(qp.get('status') ?? '', qp.get('watched') ?? '');
      this.sortBy.set(qp.get('sortBy') ?? 'title');
      this.sortOrder.set((qp.get('sortOrder') ?? 'ASC') as SortOrder);
      this.bookFilters.set(Object.fromEntries(BOOK_FILTER_KEYS.map((k) => [k, qp.get(k) ?? ''])));
      this.advancedFilters.set(advancedFromParams((k) => qp.get(k)));
      this.viewMode.set((qp.get('view') ?? 'all') as LibraryViewMode);
      this.selectedGenre.set(qp.get('genre') ?? '');
      const collId = qp.get('collectionId');
      this.selectedCollectionId.set(collId ? Number(collId) : null);
      const lib = this.library();
      if (lib) {
        // `silent` only suppresses the spinner, so the swap still needs the reset.
        this.scrollToViewStart();
        void this.load(lib.id, true);
        void this.loadLikes();
        if (this.viewMode() === 'genres') void this.loadGenres();
        else if (this.viewMode() === 'collections') void this.loadCollections();
        else if (this.viewMode() === 'suggestions') void this.loadSuggestions();
        else if (this.viewMode() === 'series') void this.loadSeries();
      }
    });
  }

  private async openLibrary(name: string): Promise<void> {
    this.libraryName.set(name);

    // Resolve library by name
    if (!this.allLibraries.length) {
      this.allLibraries = await this.librariesApi.listMine({ known: true }).catch(() => []);
    }

    let lib = this.allLibraries.find((l) => l.name === name);
    if (!lib) {
      this.allLibraries = await this.librariesApi.listMine({ force: true }).catch(() => this.allLibraries);
      lib = this.allLibraries.find((l) => l.name === name);
    }
    this.library.set(lib ?? null);
    if (!lib) {
      this.stopLoading();
      return;
    }

    this.listsGen++;
    this.seriesList.set([]);
    this.authorsList.set([]);
    this.narratorsList.set([]);
    this.genresList.set([]);
    this.collectionsList.set([]);
    this.likesList.set([]);
    this.suggestionsContinueRaw.set([]);
    this.suggestionsRecommendations.set([]);
    this.suggestionsFromFollowing.set([]);
    // A fresh instance (never cached, or evicted from the reuse cache) has
    // no attach$ event to trigger keepRouteFresh's own restoreSticky.
    const scrollKey = this.scrollMemoryKey();
    if (scrollKey) this.scrollMemory.activate(scrollKey);

    // Restore filters
    const qp = this.route.snapshot.queryParamMap;
    const stored = this.loadFilters(lib.name);
    this.searchQuery.set(qp.get('q') ?? stored['q'] ?? '');
    this.filterMonitored.set(
      (qp.get('monitored') ?? stored['monitored'] ?? '') as FilterMonitored,
    );
    this.setStatusAndWatched(qp.get('status') ?? stored['status'] ?? '', qp.get('watched') ?? stored['watched'] ?? '');
    const sortBy = qp.get('sortBy') ?? stored['sortBy'] ?? 'title';
    this.sortBy.set(this.sortOptions().some((o) => o.value === sortBy) ? sortBy : 'title');
    this.sortOrder.set(
      (qp.get('sortOrder') ?? stored['sortOrder'] ?? 'ASC') as SortOrder,
    );
    this.bookFilters.set(Object.fromEntries(BOOK_FILTER_KEYS.map((k) => [k, qp.get(k) ?? stored[k] ?? ''])));
    this.advancedFilters.set(advancedFromParams((k) => qp.get(k) ?? stored[k]));
    // View / genre / collection are navigation state read only from the URL, never persisted filters, so a fresh open lands on `all`.
    this.viewMode.set((qp.get('view') ?? 'all') as LibraryViewMode);
    this.selectedGenre.set(qp.get('genre') ?? '');
    const collId = qp.get('collectionId');
    this.selectedCollectionId.set(collId ? Number(collId) : null);

    // Navigating now would skip the slide that is bringing this page in.
    const path = this.router.url.split('?')[0];
    void viewTransitionDone().then(() => {
      if (this.router.url.split('?')[0] === path) this.syncQueryParams();
    });
    await this.load(lib.id);
    if (scrollKey) this.scrollMemory.restore(scrollKey, this.injector);
    void this.loadLikes();
    if (this.hasBooks()) void this.loadBookPeople(lib.id);
    if (this.viewMode() === 'series') {
      void this.loadSeries();
    } else if (this.viewMode() === 'suggestions') {
      // Deep-link `?view=suggestions` or back-nav with the persisted mode: fetch suggestions alongside the grid.
      void this.loadSuggestions();
    } else if (this.viewMode() === 'genres') {
      void this.loadGenres();
    } else if (this.viewMode() === 'collections') {
      void this.loadCollections();
    } else if (this.viewMode() === 'likes') {
      void this.loadLikes();
    }
  }

  /** Bring the visible library up to date: the grid always, plus whichever tab
   *  is on screen so its SWR cache gets a chance to bring in fresh data. */
  private refreshCurrentView(): void {
    const lib = this.library();
    // A page first opened without the server never resolved its library.
    if (!lib) {
      if (this.libraryName()) void this.openLibrary(this.libraryName());
      return;
    }
    void this.load(lib.id, true);
    void this.loadLikes();
    if (this.viewMode() === 'suggestions') void this.loadSuggestions();
    else if (this.viewMode() === 'genres') void this.loadGenres();
    else if (this.viewMode() === 'series') void this.loadSeries();
  }

  ngOnDestroy() {
    this.list.destroy();
    for (const grid of this.tabGrids) grid.bindRow(undefined);
    const scrollKey = this.scrollMemoryKey();
    if (scrollKey) this.scrollMemory.deactivateIf(scrollKey);
    this.unbindLetterScroll();
    this.paramSub?.unsubscribe();
    clearTimeout(this.searchTimer);
    this.loadCtl?.abort();
    this.queryParamSub?.unsubscribe();
  }

  scrollToLetter(letter: string) {
    if (this.viewport) {
      const index = this.list.getAll().findIndex((item) => {
        const first = (item.title || '').charAt(0).toUpperCase();
        return letter === '#' ? !/[A-Z]/.test(first) : first === letter;
      });
      if (index < 0) return;
      this.list.activeLetter.set(letter);
      this.holdLetter();
      const row = Math.floor(index / this.grid.cols());
      // Instant: the rows in between are not rendered, so an animated jump
      // would spend its whole duration crossing blank space.
      this.viewport.scrollToOffset(row * this.grid.rowHeight() + this.rowsOffset(), 'instant');
    }
  }

  /** Live measurements of the `all` grid for windowing, read together so a webOS `zoom` scales them consistently; null until laid out. */
  onSearch(query: string) {
    this.searchQuery.set(query);
    clearTimeout(this.searchTimer);
    this.searchTimer = setTimeout(() => {
      this.syncQueryParams();
      void this.load(this.library()?.id);
    }, SEARCH_DEBOUNCE_MS);
  }

  protected readonly sortOpen = signal(false);
  protected readonly sortLabelKey = computed(() => this.sortOptions().find((o) => o.value === this.activeSort())?.labelKey ?? '');
  protected readonly sortOrders = [
    { value: 'ASC', labelKey: 'library.order_asc', icon: icons.ArrowUp },
    { value: 'DESC', labelKey: 'library.order_desc', icon: icons.ArrowDown },
  ] as const;

  /** The search field shows once asked for, and stays while it holds a query. */
  private readonly searchOpen = signal(false);
  protected readonly searchShown = computed(() => this.searchOpen() || !!this.searchQuery());
  private readonly searchInput = viewChild<ElementRef<HTMLInputElement>>('searchInput');

  /** On a phone an open search takes the page: no hero, no tabs. */
  protected readonly searchTakeover = computed(() => this.searchShown() && this.navbar.mobileNavbarVisible());
  protected readonly heroShown = computed(() => this.showCarousel() && !this.searchTakeover());
  /** The alphabet goes with the library's own title sort: a search only hides its letters, so the grid keeps its width. */
  protected readonly alphaShown = computed(() => this.sortBy() === 'title' && this.sortOrder() === 'ASC' && !this.searchTakeover());

  protected openSearch(): void {
    const takeover = this.navbar.mobileNavbarVisible();
    const overlay = takeover && !this.overlayHeld ? ((this.overlayHeld = true), this.keyboardOverlay.enter()) : null;
    afterNextRender(() => {
      const focus = () => this.searchInput()?.nativeElement.focus();
      if (overlay) void overlay.then(focus);
      else focus();
    }, { injector: this.injector });
    this.searchOpen.set(true);
    if (takeover) window.scrollTo({ top: 0 });
  }

  protected closeSearch(): void {
    const input = this.searchInput()?.nativeElement;
    if (input) this.dismissKeyboard(input);
    this.endSearch(true);
  }

  private readonly keyboardOpen = inject(SoftKeyboardService).open;
  /** The page comes back once the keyboard is gone: laid out over it, the hero would jump as it closes. */
  private readonly pendingEnd = signal<{ clear: boolean } | null>(null);
  private endSearch(clear: boolean): void {
    this.pendingEnd.set({ clear: clear || !!this.pendingEnd()?.clear });
  }
  private readonly endAfterKeyboard = effect(() => {
    const end = this.pendingEnd();
    if (!end || this.keyboardOpen()) return;
    untracked(() => {
      this.pendingEnd.set(null);
      if (end.clear) this.onSearch('');
      this.searchOpen.set(false);
    });
  });

  /** While the search holds the page, back closes it and the keyboard covers the page instead of resizing it. */
  private readonly dismissStack = inject(DismissableStackService);
  private readonly keyboardOverlay = inject(KeyboardOverlayService);
  private readonly searchLayer = () => this.closeSearch();
  /** Taken in openSearch, before the field's focus brings the keyboard up. */
  private overlayHeld = false;
  private readonly searchTakeoverEffects = effect((onCleanup) => {
    if (!this.searchTakeover()) return;
    this.dismissStack.push(this.searchLayer);
    onCleanup(() => {
      this.dismissStack.remove(this.searchLayer);
      if (!this.overlayHeld) return;
      this.overlayHeld = false;
      this.keyboardOverlay.leave();
    });
  });

  protected closeSearchIfEmpty(): void {
    if (!this.searchQuery()) this.endSearch(false);
  }

  dismissKeyboard(input: HTMLInputElement) {
    input.blur();
    // Capacitor's WebView can keep the soft keyboard up after a JS blur.
    if (Capacitor.isNativePlatform()) {
      Keyboard.hide().catch(() => {});
    }
  }

  onFilterChange() {
    this.syncQueryParams();
    this.load(this.library()?.id);
  }

  toggleSortOrder() {
    this.sortOpen.set(false);
    this.sortOrder.update((o) => (o === 'ASC' ? 'DESC' : 'ASC'));
    this.onFilterChange();
  }

  onSortByChange(field: string) {
    this.sortOpen.set(false);
    const relevance = field === RELEVANCE_SORT.value;
    this.searchSorted.set(!relevance);
    if (!relevance) {
      this.sortBy.set(field);
      // Snap to the field's natural order; the arrow button still flips it.
      this.sortOrder.set(NATURAL_ORDER_BY_SORT[field] ?? 'ASC');
    }
    this.onFilterChange();
  }

  applyAdvancedFilters(filters: LibraryAdvancedFilters) {
    this.advancedFilters.set(filters);
    this.onFilterChange();
  }

  setFilter(key: string, value: string) {
    if (key === 'monitored') this.filterMonitored.set(value as FilterMonitored);
    else if (key === 'status') this.filterStatus.set(value);
    else if (key === 'watched') this.filterWatched.set(value as FilterWatched);
    else this.bookFilters.update((f) => ({ ...f, [key]: value }));
    this.onFilterChange();
  }

  openSeries(id: number) {
    void this.router.navigate(['/collections', id]);
  }

  /** The tab a picked genre or collection belongs to: its grid shows under that tab, not under "All". */
  protected readonly pickedFrom = computed<LibraryViewMode | null>(() =>
    this.viewMode() !== 'all' ? null : this.selectedGenre() ? 'genres' : this.selectedCollectionId() ? 'collections' : null,
  );
  protected readonly activeTab = computed(() => this.pickedFrom() ?? this.viewMode());
  protected readonly selectedCollectionName = computed(
    () => this.collectionsList().find((c) => c.id === this.selectedCollectionId())?.name ?? '',
  );

  setViewMode(mode: LibraryViewMode) {
    if (this.viewMode() === mode && !this.pickedFrom()) return;
    if (this.pickedFrom()) {
      this.selectedGenre.set('');
      this.selectedCollectionId.set(null);
      // The grid drops the pick at once, whichever tab shows next.
      void this.load(this.library()?.id);
    }
    this.viewMode.set(mode);
    this.scrollToViewStart();
    // Tab switches stay on one history entry so back returns to the previous page, not through every tab.
    this.syncQueryParams(false);
    if (mode === 'series') {
      void this.loadSeries();
    } else if (mode === 'suggestions') {
      void this.loadSuggestions();
    } else if (mode === 'genres') {
      void this.loadGenres();
    } else if (mode === 'collections') {
      void this.loadCollections();
    } else if (mode === 'likes') {
      void this.loadLikes();
    }
  }

  /** Click handler on a genre card — set the genre filter and pivot
   *  back to the main `all` grid where it's actually applied. */
  pickGenre(genre: string) {
    this.selectedGenre.set(genre);
    this.viewMode.set('all');
    this.syncQueryParams(false);
    void this.load(this.library()?.id);
  }

  pickCollection(id: number) {
    this.selectedCollectionId.set(id);
    this.viewMode.set('all');
    this.syncQueryParams(false);
    void this.load(this.library()?.id);
  }

  private async loadSeries(): Promise<void> {
    const lib = this.library();
    if (!lib) return;
    const gen = this.listsGen;
    if (!this.seriesList().length) this.seriesLoading.set(true);
    try {
      const rows = await this.booksApi.collections({ libraryId: lib.id, kind: 'book' }).catch(() => null);
      if (rows && gen === this.listsGen) this.seriesList.set(rows);
    } finally {
      if (gen === this.listsGen) this.seriesLoading.set(false);
    }
  }

  private async loadBookPeople(libraryId: number): Promise<void> {
    const gen = this.listsGen;
    try {
      const [authors, narrators] = await Promise.all(
        (['author', 'narrator'] as const).map((role) =>
          this.booksApi.persons({ role, libraryId, sortBy: 'name' }).catch(() => null),
        ),
      );
      if (gen !== this.listsGen) return;
      if (authors) this.authorsList.set(authors);
      if (narrators) this.narratorsList.set(narrators);
    } finally {
      if (gen === this.listsGen) this.authorsLoading.set(false);
    }
  }

  private async loadCollections(): Promise<void> {
    const lib = this.library();
    if (!lib) return;
    const gen = this.listsGen;
    if (!this.collectionsList().length) this.collectionsLoading.set(true);
    try {
      const rows = await this.mediaService.getCollections(lib.id, {}, lib.mediaTypes.filter((k): k is 'movie' | 'series' => k === 'movie' || k === 'series')).catch(() => null);
      if (rows && gen === this.listsGen) this.collectionsList.set(rows);
    } finally {
      if (gen === this.listsGen) this.collectionsLoading.set(false);
    }
  }

  async playContinueWatching(item: ContinueWatchingItem) {
    await this.mediaStart.resume(item);
  }

  /** Fetches the viewer's liked content scoped to the active library. */
  private async loadLikes(): Promise<void> {
    const lib = this.library();
    if (!lib) return;
    const gen = this.listsGen;
    if (!this.likesList().length) this.likesLoading.set(true);
    try {
      const rows = await this.likesApi.mine(lib.id, { force: true }).catch(() => null);
      if (rows && gen === this.listsGen) this.likesList.set(rows);
    } finally {
      if (gen === this.listsGen) this.likesLoading.set(false);
    }
  }

  /** Fetches the genres aggregate (count + sample posters) for the
   *  current library. Same SWR pattern as `loadSuggestions`. */
  private async loadGenres(): Promise<void> {
    const lib = this.library();
    if (!lib) return;
    const gen = this.listsGen;
    if (!this.genresList().length) this.genresLoading.set(true);
    try {
      const rows = await this.mediaService.getGenres(lib.id).catch(() => null);
      if (rows && gen === this.listsGen) this.genresList.set(rows);
    } finally {
      if (gen === this.listsGen) this.genresLoading.set(false);
    }
  }

  /** Fetches continue-watching + recommendations. No in-memory dedup: the SWR HTTP cache handles fresh entries,
   *  and signals keep their value until each response lands, so tab flips never blank the panel. */
  private async loadSuggestions(): Promise<void> {
    const lib = this.library();
    if (!lib) return;
    const gen = this.listsGen;
    if (!this.hasSuggestions()) this.suggestionsLoading.set(true);
    try {
      const [cw, recs, following, forYou] = await Promise.all([
        this.streamingApi.getContinueWatching(lib.id).catch(() => null),
        this.streamingApi
          .getRecommendations({ libraryId: lib.id, limit: 30 })
          .catch(() => null),
        this.socialApi.followingRecommendations(lib.id).catch(() => null),
        this.socialApi.receivedRecommendations().catch(() => null),
      ]);
      if (gen !== this.listsGen) return;
      if (cw) this.suggestionsContinueRaw.set(cw);
      if (recs) this.suggestionsRecommendations.set(recs);
      if (following) this.suggestionsFromFollowing.set(following);
      if (forYou) this.recommendedForYou.set(forYou);
    } finally {
      if (gen === this.listsGen) this.suggestionsLoading.set(false);
    }
  }

  toggleSelect(id: number) {
    this.selectedIds.update((set) => {
      const next = new Set(set);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
    // Lazy-load quality profiles on first selection (for bulk edit panel).
    if (!this.qualityProfiles().length) {
      this.profilesService.getQualityProfiles().then((p) => this.qualityProfiles.set(p)).catch(() => {});
    }
  }

  selectAll() {
    this.selectedIds.set(new Set(this.list.all().map((m) => m.id)));
  }

  deselectAll() {
    this.selectedIds.set(new Set());
  }

  toggleBulkMode() {
    this.bulkMode.update((v) => !v);
    if (!this.bulkMode()) {
      this.selectedIds.set(new Set());
      this.bulkQualityProfileId.set(null);
      this.bulkMonitored.set('');
    }
  }

  async applyBulk() {
    const ids = [...this.selectedIds()];
    if (!ids.length) return;

    const body: Parameters<MediaService['bulkUpdate']>[0] = { ids };
    if (this.bulkQualityProfileId() !== null) {
      body.qualityProfileId = this.bulkQualityProfileId()!;
    }
    if (this.bulkMonitored() !== '') {
      body.monitored = this.bulkMonitored() === 'true';
    }

    this.bulkSaving.set(true);
    try {
      await this.mediaService.bulkUpdate(body);
      this.selectedIds.set(new Set());
      this.bulkQualityProfileId.set(null);
      this.bulkMonitored.set('');
      this.bulkMode.set(false);
      await this.load(this.library()?.id);
    } finally {
      this.bulkSaving.set(false);
    }
  }

  /** Restored values the library can't filter on (cutoff and watched without video) are dropped. */
  private setStatusAndWatched(status: string, watched: string) {
    const video = this.hasVideo();
    this.filterStatus.set(status === 'cutoffUnmet' && !video ? '' : status);
    this.filterWatched.set((video || this.bookOnly() ? watched : '') as FilterWatched);
  }

  /** Filter/sort preferences persisted to localStorage; excludes the active tab and its selection (navigation state). */
  private buildStoredParams(): Record<string, string> {
    const p: Record<string, string> = {};
    if (this.searchQuery()) p['q'] = this.searchQuery();
    if (this.filterMonitored()) p['monitored'] = this.filterMonitored();
    if (this.filterStatus()) p['status'] = this.filterStatus();
    if (this.filterWatched()) p['watched'] = this.filterWatched();
    if (this.sortBy() !== 'title') p['sortBy'] = this.sortBy();
    if (this.sortOrder() !== 'ASC') p['sortOrder'] = this.sortOrder();
    for (const k of BOOK_FILTER_KEYS) if (this.bookFilters()[k]) p[k] = this.bookFilters()[k];
    return { ...p, ...advancedToParams(this.advancedFilters()) };
  }

  /** The full state mirrored into the URL (preferences plus active tab and selection) so back/forward and deep links restore the view. */
  private buildUrlParams(): Record<string, string> {
    const p = this.buildStoredParams();
    if (this.viewMode() !== 'all') p['view'] = this.viewMode();
    if (this.selectedGenre()) p['genre'] = this.selectedGenre();
    if (this.selectedCollectionId()) p['collectionId'] = String(this.selectedCollectionId());
    return p;
  }

  /** Reflect the state in the URL; `push` adds a history entry (genres list → genre filter) so back returns to the list. */
  private syncQueryParams(push = false) {
    this.skipQueryParamSync = true;
    void this.router.navigate([], { queryParams: this.buildUrlParams(), replaceUrl: !push });
    this.saveFilters();
  }

  private get storageKey(): string {
    return `fliks.filters.library.${this.libraryName()}`;
  }

  private saveFilters() {
    localStorage.setItem(this.storageKey, JSON.stringify(this.buildStoredParams()));
  }

  private loadFilters(name: string): Record<string, string> {
    try {
      return JSON.parse(localStorage.getItem(`fliks.filters.library.${name}`) ?? '{}');
    } catch {
      return {};
    }
  }

  /** Drop every tab out of its initial loading state — for the dead ends where
   *  no fetch will follow, which would otherwise leave a skeleton up for good. */
  private stopLoading() {
    this.loading.set(false);
    this.suggestionsLoading.set(false);
    this.genresLoading.set(false);
    this.collectionsLoading.set(false);
    this.likesLoading.set(false);
    this.seriesLoading.set(false);
    this.authorsLoading.set(false);
  }

  private async load(libraryId?: number, silent = false) {
    // Filters, search and sort all reflow the header above the grid.
    if (!libraryId) {
      if (!silent) this.loading.set(false);
      return;
    }
    if (!silent) {
      this.loading.set(true);
      // The scroller keeps its offset across a content swap, which a filter
      // that returns a screenful would leave parked in blank space.
      this.scrollToViewStart();
    }
    const monitored = this.filterMonitored();
    const fs = this.filterStatus();
    const fw = this.filterWatched();
    const bookFilters = this.bookFilters();
    const params: SearchParams & BookQuery = {
      ...(this.bookOnly()
        ? {
            type: 'book' as const,
            format: bookFilters['format'] || undefined,
            language: bookFilters['language'] || undefined,
            authorId: Number(bookFilters['authorId']) || undefined,
            narratorId: Number(bookFilters['narratorId']) || undefined,
            inProgress: fw === 'inProgress' ? true : undefined,
          }
        : this.canFilterAdvanced()
        ? advancedToSearch(this.advancedFilters())
        : {}),
      libraryId,
      q: this.searchQuery() || undefined,
      ...(this.byRelevance() ? {} : { sortBy: this.sortBy(), sortOrder: this.sortOrder() }),
      genre: this.selectedGenre() || undefined,
      collectionId: this.selectedCollectionId() ?? undefined,
      monitored: monitored ? monitored === 'true' : undefined,
      missing: fs === 'missing' ? true : fs === 'downloaded' ? false : undefined,
      cutoffUnmet: fs === 'cutoffUnmet' ? true : undefined,
      onlyWatched: fw === 'watched' ? true : undefined,
      excludeWatched: fw === 'unwatched' ? true : undefined,
      limit: 0,
      view: 'grid',
    };
    const gen = ++this.loadGen;
    this.loadCtl?.abort();
    const { signal } = (this.loadCtl = new AbortController());
    const freshSince = Date.now();
    try {
      const res = await this.mediaService.getAll(params, { known: true }, signal);
      // A slower answer to an earlier query must not replace a later one.
      if (gen !== this.loadGen) return;
      this.list.setItems(res.data, (m) => m.title);
      this.syncActiveLetter();
    } catch (e) {
      if (isAbort(e)) return;
      throw e;
    } finally {
      if (gen === this.loadGen) this.loading.set(false);
    }
    queueMicrotask(() => {
      // Known lists paint instantly, however old; this pass brings in what changed. The generation check drops stale results.
      if (gen !== this.loadGen) return;
      void this.mediaService
        .getAll(params, { force: true, freshSince }, signal)
        .catch(() => null)
        .then((res) => {
          if (gen !== this.loadGen) return;
          if (!res) return;
          this.list.setItems(res.data, (m) => m.title);
          this.syncActiveLetter();
        });
    });
  }

  /** Series always toggleable (bulk endpoint); movies need a local file, else `toggleWatched` has nothing to reference. */
  canMarkMediaWatched(m: Media): boolean {
    return canMarkWatched(m);
  }

  private readonly likedMediaIds = computed(
    () => new Set(this.likesList().filter((l) => !l.seasonId && !l.episodeId).map((l) => l.mediaId)),
  );

  isLiked(mediaId: number): boolean {
    return this.likedMediaIds().has(mediaId);
  }

  /** Flips the likes list first from the card's media; a failed request restores it. */
  async toggleLike(m: Media, liked: boolean) {
    const prev = this.likesList();
    const others = prev.filter((l) => !(l.mediaId === m.id && !l.seasonId && !l.episodeId));
    const item: LikedItem = {
      mediaId: m.id,
      mediaType: m.type,
      title: m.title,
      posterUrl: m.posterUrl,
      fanartUrl: m.fanartUrl,
      seasonId: null,
      episodeId: null,
      label: null,
      stillUrl: null,
    };
    this.likesList.set(liked ? [item, ...others] : others);
    try {
      await (liked ? this.likesApi.like({ mediaId: m.id }) : this.likesApi.unlike({ mediaId: m.id }));
    } catch {
      this.likesList.set(prev);
    }
  }

  /** The item's `watched` drives the card's badge: flipped first, restored if the request fails. */
  async toggleMediaWatched(m: Media, watched: boolean) {
    const fileId = m.files?.[0]?.id;
    const hasSeasons = kindOf(m.type).hasSeasons;
    if (!hasSeasons && !fileId) return;
    const prev = !!m.watched;
    this.list.patch(m.id, { watched });
    try {
      await (hasSeasons
        ? this.streamingApi.toggleSeriesWatched(m.id, watched)
        : this.streamingApi.toggleWatched(m.id, fileId!));
    } catch {
      this.list.patch(m.id, { watched: prev });
    }
  }
}
