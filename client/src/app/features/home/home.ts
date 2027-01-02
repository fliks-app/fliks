import { Component, afterNextRender, inject, signal, computed, effect, OnInit, OnDestroy, Injector, viewChild, ElementRef } from '@angular/core';
import { RecentlyPlayedRowComponent, type AlbumRow } from '../music/recently-played-row.component';
import { HomeEditorComponent, ZONE_LABELS } from './home-editor/home-editor';
import { MusicApiService } from '../../core/services/api/music-api.service';
import { NgTemplateOutlet } from '@angular/common';
import { CdkDrag, CdkDragHandle, CdkDropList } from '@angular/cdk/drag-drop';
import { LucideDynamicIcon } from '@lucide/angular';
import { DropListSettleDirective } from '../../shared/directives/drop-list-settle.directive';
import { KeyboardReorderDirective } from '../../shared/directives/keyboard-reorder.directive';
import { icons } from '../../shared/icons';
import { FOCUSABLE_SELECTOR, wantsFocusRestore } from '../../core/services/focusable.constants';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { debounceTime } from 'rxjs';
import { leavingLabel } from '../../shared/utils/cleanup.util';
import { keepRouteFresh, onParked } from '../../core/services/keep-route-fresh';
import { LocaleDatePipe } from '../../core/pipes/locale-date.pipe';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { MediaService, Media, CalendarEntry } from '../../core/services/api/media.service';
import { StreamingApiService, ContinueWatchingItem, RecommendationItem, FeaturedItem, featuredSupported } from '../../core/services/api/streaming-api.service';
import { ServerVersionService } from '../../core/services/server-version.service';
import { OfflinePlaybackSyncService } from '../../core/services/offline-playback-sync.service';
import { OfflineViewService } from '../../core/services/offline-view.service';
import { DeviceLibraryComponent } from '../../shared/components/device-library/device-library';
import { LibrariesApiService, LibrarySummary } from '../../core/services/api/libraries-api.service';
import { PlaylistsApiService, Playlist, PlaylistItem } from '../../core/services/api/playlists-api.service';
import { LikesApiService, LikedItem, LikeTarget } from '../../core/services/api/likes-api.service';
import { RequestsService, FliksRequestRow } from '../../core/services/api/requests.service';
import { PartyApiService, type PartySummaryDto } from '../../core/services/api/party-api.service';
import { TvRowDirective } from '../../shared/directives/tv-row.directive';
import { PartyService } from '../../core/services/party/party.service';
import { partyWhen } from '../party/party-time';
import { coverPosters } from '../party/party-thumb';
import { pickFanart } from '../../shared/utils/media-artwork.util';
import { translatePlural } from '../../core/pipes/translate-plural.pipe';
import { SseService, requestActivity } from '../../core/services/sse.service';
import {
  DownloadProgressService,
  MediaDownloadProgress,
} from '../../core/services/download-progress.service';
import { DownloadDetailModalComponent } from '../../shared/components/download-detail-modal/download-detail-modal';
import { ProfilesService } from '../../core/services/api/profiles.service';
import { ConfirmationService } from '../../core/services/confirmation.service';
import { playlistEpisodeLabel } from '../../shared/utils/media-play.util';
import { WatchQueueService } from '../../core/services/watch-queue.service';
import { MediaStartService } from '../../core/services/media-start.service';
import { ScrollMemoryService } from '../../core/services/scroll-memory.service';
import { DefaultFocusDirective } from '../../shared/directives/default-focus.directive';
import { HeroPage, NavbarService } from '../../core/services/navbar.service';
import { DisplaySettingsService } from '../../core/services/display-settings.service';
import { HomeSettingsService, HomeSectionKey, HomeSectionType, ResolvedHomeSection } from '../../core/services/home-settings.service';
import { LibraryPrefsService } from '../../core/services/library-prefs.service';
import { CardAction } from '../../core/services/card-actions.service';
import { HeroCarouselComponent } from '../../shared/components/hero-carousel/hero-carousel';
import { NotifyBannerComponent } from '../../shared/components/notify-banner/notify-banner';
import { MediaCardComponent } from '../../shared/components/media-card/media-card';
import { MosaicCardComponent } from '../../shared/components/mosaic-card/mosaic-card';
import { HorizontalScrollerComponent } from '../../shared/components/horizontal-scroller';
import { LucideIconComponent } from '../../shared/components/lucide-icon';
import { SetupChecklistComponent } from '../../shared/components/setup-checklist/setup-checklist';
import { FollowRequestsCardComponent } from '../../shared/components/follow-requests-card/follow-requests-card';
import { ReceivedRecommendationsCardComponent } from '../../shared/components/received-recommendations-card/received-recommendations-card';
import { TvSectionDirective } from '../../shared/directives/tv-section.directive';
import { TvService } from '../../core/services/tv.service';
import { ServerConfigService } from '../../core/services/server-config.service';
import { EmptyStateComponent } from '../../shared/components/empty-state/empty-state';
import { AuthService } from '../../core/services/auth.service';
import { RequestCardComponent } from '../requests/request-card/request-card';
import { RequestDeclineModalComponent } from '../requests/request-decline-modal/request-decline-modal.component';
import { RequestDeclineFlow } from '../requests/request-flows';
import { libraryColorVar } from '../../core/constants/library-appearance';
import { StorageScopeService } from '../../core/services/storage-scope.service';
import { itemArtwork } from '../../shared/utils/media-artwork.util';
import { armPageSlide } from '../../shared/utils/page-slide';
import { CacheRead } from '../../core/interceptors/cache.interceptor';
import { MediaLinkPipe } from '../../core/pipes/media-link.pipe';
import { CardAcquisitionPipe } from '../../core/pipes/card-acquisition.pipe';
import { canMarkWatched, mediaDetailLink, kindOf } from '../../core/media-kinds';
import type { MediaType } from '../../core/enums/media-type.enum';

/** Home page: horizontal sections for libraries, continue watching, coming soon, recently added and recommendations. */
@Component({
  selector: 'app-home',
  imports: [CardAcquisitionPipe, 
    RecentlyPlayedRowComponent,
    HomeEditorComponent,
    NgTemplateOutlet,
    CdkDropList,
    CdkDrag,
    CdkDragHandle,
    DropListSettleDirective,
    KeyboardReorderDirective,
    LucideDynamicIcon,
    MediaLinkPipe,
    HeroCarouselComponent,
    RouterLink, TranslatePipe, DefaultFocusDirective,
    LocaleDatePipe,
    MediaCardComponent,
    MosaicCardComponent,
    HorizontalScrollerComponent,
    LucideIconComponent,
    SetupChecklistComponent,
    EmptyStateComponent,
    FollowRequestsCardComponent,
    NotifyBannerComponent,
    ReceivedRecommendationsCardComponent,
    TvSectionDirective,
    TvRowDirective,
    RequestCardComponent,
    RequestDeclineModalComponent,
    DownloadDetailModalComponent,
    DeviceLibraryComponent,
  ],
  templateUrl: './home.html',
})
export class HomeComponent implements OnInit, OnDestroy, HeroPage {
  /** Holds the page's hero picture, which keeps the phone bar clear while it is under it. */
  private readonly heroHost: HTMLElement = inject(ElementRef).nativeElement;
  private readonly mediaService = inject(MediaService);
  private readonly streamingApi = inject(StreamingApiService);
  private readonly serverVersion = inject(ServerVersionService);
  private readonly offlineSync = inject(OfflinePlaybackSyncService);
  protected readonly deviceOnly = inject(OfflineViewService).pageView(
    () => this.continueWatching().length > 0 || this.libraries().length > 0,
  );
  private readonly confirmation = inject(ConfirmationService);
  private readonly router = inject(Router);
  private readonly mediaStart = inject(MediaStartService);
  protected readonly watchQueue = inject(WatchQueueService);
  private readonly librariesApi = inject(LibrariesApiService);
  private readonly storageScope = inject(StorageScopeService);
  private readonly musicApi = inject(MusicApiService);
  private readonly playlistsApi = inject(PlaylistsApiService);
  private readonly likesApi = inject(LikesApiService);
  private readonly requestsService = inject(RequestsService);
  private readonly sse = inject(SseService);
  protected readonly partyApi = inject(PartyApiService);
  private readonly party = inject(PartyService);
  private readonly downloadProgress = inject(DownloadProgressService);
  private readonly profilesApi = inject(ProfilesService);
  private readonly scrollMemory = inject(ScrollMemoryService);
  private readonly navbar = inject(NavbarService);
  private readonly translate = inject(TranslateService);
  private readonly displaySettings = inject(DisplaySettingsService);
  private readonly home = inject(HomeSettingsService);
  private readonly libraryPrefs = inject(LibraryPrefsService);
  readonly auth = inject(AuthService);
  private readonly injector = inject(Injector);
  private readonly route = inject(ActivatedRoute);
  protected readonly itemArtwork = itemArtwork;

  private static readonly SCROLL_KEY = 'home';
  /** Cached route: the stale signals stay on screen while a cache-first pass
   *  repaints and a forced pass brings in what changed elsewhere. */
  private readonly routeFresh = keepRouteFresh({
    refresh: () => {
      const freshSince = Date.now();
      this.home.refresh();
      void this.loadAllSections({ known: true });
      queueMicrotask(() => void this.loadAllSections({ force: true, freshSince }));
    },
    // On resume the sections are already rendered, so a cache-first pass would
    // repaint nothing.
    refreshOnResume: () => {
      this.home.refresh();
      void this.loadAllSections({ force: true });
    },
    scrollKey: HomeComponent.SCROLL_KEY,
  });
  private readonly declineModal = viewChild(RequestDeclineModalComponent);
  readonly decline = new RequestDeclineFlow(() => this.declineModal());
  private readonly detailModal = viewChild(DownloadDetailModalComponent);

  /** Media whose download-detail modal is open; its live progress is fed in. */
  readonly detailMediaId = signal<number | null>(null);
  readonly detailProgress = computed<MediaDownloadProgress | null>(() => {
    const id = this.detailMediaId();
    return id != null ? (this.downloadProgress.progress().get(id) ?? null) : null;
  });

  readonly libraries = signal<LibrarySummary[]>([]);
  private readonly librariesLoaded = signal(false);
  protected readonly noLibraries = computed(() => this.librariesLoaded() && this.libraries().length === 0);
  protected readonly isAdminUser = computed(() => this.auth.canAccessSettings());
  protected readonly isTv = inject(TvService).isTv;
  protected readonly serverAddress = inject(ServerConfigService).serverUrl() || location.origin;
  private readonly continueWatchingRaw = signal<ContinueWatchingItem[]>([]);
  /** Server list with any position queued while offline layered on top — the
   *  API keeps returning the pre-offline progress until the queue flushes. */
  readonly continueWatching = computed(() =>
    this.offlineSync.overlayProgress(this.continueWatchingRaw()),
  );
  readonly recentMedia = signal<Media[]>([]);
  readonly comingSoon = signal<CalendarEntry[]>([]);
  readonly leavingSoon = signal<Media[]>([]);
  /** The call to action of a rail with nothing in it: below every zone, so its arrival moves none of them. */
  protected readonly showPartyEmpty = computed(
    () => this.partiesLoaded() && !this.parties().length && this.partyApi.canCreate() && this.visibleSections().some((s) => s.type === 'watch-parties'),
  );
  /** Live and scheduled watch parties of the viewer, live first (server order). */
  readonly parties = signal<PartySummaryDto[]>([]);
  protected readonly partiesLoaded = signal(false);
  protected partySubtitle(p: PartySummaryDto): string {
    const when =
      p.status === 'live'
        ? translatePlural(this.translate, 'party.card_live', p.memberCount, { host: p.host.username })
        : this.translate.instant('party.card_scheduled', {
            when: p.scheduledAt ? partyWhen(p.scheduledAt, this.translate) : '',
            host: p.host.username,
          });
    return p.playlist ? `${when} · ${this.translate.instant('party.playlist_label', { name: p.playlist.name })}` : when;
  }
  protected readonly leavingLabel = (m: Media) => leavingLabel(this.translate, m.deleteAt!);
  private readonly recommendationsRaw = signal<RecommendationItem[]>([]);
  /** The carousel's picks; its own ids leave the recommendations row so the two never repeat. */
  protected readonly featured = signal<FeaturedItem[]>([]);
  private readonly featuredLoaded = signal(false);
  readonly recommendations = computed(() => {
    const shown = new Set(this.heroVisible() ? this.featured().map((f) => f.media.id) : []);
    return this.recommendationsRaw().filter((r) => !shown.has(r.media.id));
  });
  /** Accessible playlists ordered by last modification, for the "playlists" zone. */
  readonly playlists = signal<Playlist[]>([]);
  /** The viewer's liked content, for the "likes" zone. */
  readonly likes = signal<LikedItem[]>([]);
  /** Albums the viewer played last, for the "recently played" zone. */
  protected readonly albums = signal<AlbumRow[]>([]);
  /** Recently-added items per library, keyed by library id (opt-in zones). */
  readonly libraryRecent = signal<Map<number, Media[]>>(new Map());
  /** Latest requests (scoped to rights by the backend) for the optional
   *  "Demandes récentes" zone. */
  readonly recentRequests = signal<FliksRequestRow[]>([]);
  readonly requestActionBusyId = signal<number | null>(null);
  private qualityProfileNames = signal<Map<number, string>>(new Map());
  private languageProfileNames = signal<Map<number, string>>(new Map());

  /** Whether the user may have requests at all (own via create, or all via
   *  manage) — gates the "Demandes récentes" zone in home + settings. */
  get requestsAllowed(): boolean {
    return (
      this.auth.hasPermission('requests.create') ||
      this.auth.hasPermission('requests.manage')
    );
  }
  /** Managers can approve/decline and see the requester. */
  get canManageRequests(): boolean {
    return this.auth.hasPermission('requests.manage');
  }

  /** Accessible libraries in the user's chosen order, with hidden ones
   *  removed — the set surfaced on the home page (cards + per-library zones). */
  readonly displayLibraries = computed(() =>
    this.libraryPrefs.present(this.libraries()),
  );

  /** The user's resolved home layout (order + visibility), reconciled with
   *  the libraries they can currently access. Drives template rendering. */
  readonly sections = computed(() =>
    this.home.resolve(
      this.displayLibraries().map((l) => ({ id: l.id, name: l.name })),
      { requests: this.requestsAllowed },
    ),
  );
  /** Cold-start affordance only: coming back to Home serves cached data, so a
   *  placeholder would flash for nothing. */
  private static skeletonShown = false;
  /** Gates the skeleton and fade-in; cleared after the cold-start reveal since `reuse: true` re-attaches this instance and would replay animations. */
  readonly coldStart = signal(!HomeComponent.skeletonShown);
  /** True until every section resolves once; the skeleton stands in for the page during that pass. */
  readonly loadingFirstPass = signal(this.coldStart());

  /** Shape of one skeleton row: how the zone's cards are laid out. */
  private static readonly SHAPES: Partial<Record<HomeSectionType, 'tile' | 'landscape' | 'portrait'>> = {
    'watch-parties': 'landscape',
    libraries: 'tile',
    'continue-watching': 'landscape',
    queue: 'landscape',
    likes: 'landscape',
    'hero-carousel': 'landscape',
  };
  private static readonly LAYOUT_KEY = 'fliks.home.layout';
  /** Last rendered layout, replayed as the next cold-start skeleton so placeholders match the real zones. */
  readonly skeletonLayout = signal<{ shape: string; cards: number[] }[]>([]);
  /** Stays up past the swap so it fades out over the zones staggering in beneath it. */
  private readonly skeletonFadingOut = signal(false);
  readonly showSkeleton = computed(() => this.loadingFirstPass() || this.skeletonFadingOut());

  /** Form-factor exclusions belong to `HomeSettingsService.resolve`, which is
   *  what produced `sections()`: a zone hidden on TV is not in it at all. */
  readonly visibleSections = computed(() =>
    this.sections().filter((s) => s.visible),
  );

  private readonly heroVisible = computed(
    () => featuredSupported(this.serverVersion) && this.visibleSections().some((s) => s.type === 'hero-carousel'),
  );

  /** The carousel holds its place until its picks answer; an empty answer gives the place back. */
  protected readonly showHero = computed(() => !this.deviceOnly() && this.heroVisible() && (!this.featuredLoaded() || this.featured().length > 0));
  /** Wherever the top bar shows, the carousel picture runs under it, so home is a hero page from its first frame. */
  readonly heroChrome = computed(() =>
    this.showHero() && this.navbar.mobileNavbarVisible() ? { host: this.heroHost, brand: true } : null,
  );

  /** The carousel's first button, else resuming, else the page's first focusable. */
  protected readonly defaultFocus = computed(() =>
    this.showHero()
      ? "[data-home-focus='hero']"
      : this.visibleSections().some((s) => s.type === 'continue-watching') && this.continueWatching().length > 0
        ? "[data-home-focus^='cw:']"
        : '',
  );

  qualityProfileDisplay(id: number | null): string {
    if (id == null) return '-';
    return this.qualityProfileNames().get(id) ?? `#${id}`;
  }
  languageProfileDisplay(id: number | null): string {
    if (id == null) return '-';
    return this.languageProfileNames().get(id) ?? `#${id}`;
  }

  protected partyImage(p: PartySummaryDto): string | null {
    if (p.cover?.kind === 'upload') return p.cover.url;
    const item = p.cover?.kind === 'item' ? p.cover.item : p.item;
    return item ? (pickFanart({ ...item, id: item.mediaId }) ?? item.posterUrl) : null;
  }
  protected readonly coverPosters = coverPosters;

  private loadParties(): void {
    void this.partyApi.list().then(
      (l) => {
        this.parties.set(l);
        this.partiesLoaded.set(true);
      },
      () => undefined,
    );
  }

  protected newParty(): void {
    this.party.createRequest.set({ title: '' });
  }

  private readonly partyCreated = this.party.created.pipe(takeUntilDestroyed()).subscribe(() => this.loadParties());

  private readonly partyEvents = this.sse.partyEvents.pipe(takeUntilDestroyed()).subscribe((e) => {
    if (this.routeFresh()) return;
    if (e.type === 'party.updated' || e.type === 'party.invited' || e.type === 'party.starting') this.loadParties();
  });

  /** A stopped playback (here or on a driven device) leaves the row stale; the server announces every stop to all connections. */
  private readonly playbackStopped = this.sse.stopped.subscribe(() => {
    // A parked page refetches everything when it comes back.
    if (this.routeFresh() || !this.visibleSections().some((s) => s.type === 'continue-watching')) return;
    this.streamingApi
      .getContinueWatching(undefined, { force: true })
      .then((list) => this.continueWatchingRaw.set(list))
      .catch(() => {
        // The row keeps its previous contents rather than emptying on a blip.
      });
  });

  /** A request changed status: refresh the recent-requests row so its badge follows without a manual reload. */
  private readonly requestChanged = requestActivity(this.sse)
    .pipe(debounceTime(300), takeUntilDestroyed())
    .subscribe(() => this.loadRecentRequests({ force: true }));
  /** Re-filters on the "only my requests" toggle; skips the first run since ngOnInit already loads. */
  private firstOnlyMyRequestsRun = true;
  private readonly onlyMyRequestsEffect = effect(() => {
    void this.displaySettings.settings().onlyMyRequests;
    if (this.firstOnlyMyRequestsRun) {
      this.firstOnlyMyRequestsRun = false;
      return;
    }
    void this.loadFilteredSections();
  });
  /** Re-fetches recently-added on ranking-mode or zone changes; skips the first run since ngOnInit already loads. */
  private firstHomeSettingsRun = true;
  /** What the rows load depends on: a zone that only moves refetches nothing. */
  private readonly loadedZones = computed(() =>
    [this.home.settings().recentlyAddedMode, ...this.visibleSections().map((s) => s.key).sort()].join(),
  );
  private readonly homeSettingsEffect = effect(() => {
    void this.loadedZones();
    if (this.firstHomeSettingsRun) {
      this.firstHomeSettingsRun = false;
      return;
    }
    this.loadRecentlyPlayed();
    this.loadRecentRequests();
    void this.loadFilteredSections();
  });

  /** Library cards stack their page, the rail switches root; both read a tap, not a system-owned gesture (no pointerup). */
  protected readonly armSlide = armPageSlide;

  isMixedLibrary(id: number): boolean {
    return (this.libraries().find((l) => l.id === id)?.mediaTypes.length ?? 0) > 1;
  }

  libraryUrl(lib: LibrarySummary): string {
    return `/libraries/${encodeURIComponent(lib.name)}`;
  }

  libraryColor(lib: LibrarySummary): string {
    return libraryColorVar(lib.color);
  }

  openPlaylist(id: number): void {
    void this.router.navigate(['/playlists', id]);
  }

  isLiked(mediaId: number, episodeId?: number | null, seasonId?: number | null): boolean {
    return this.likes().some(
      (l) => l.mediaId === mediaId && l.episodeId === (episodeId ?? null) && l.seasonId === (seasonId ?? null),
    );
  }

  /** Flips the row first from what the card shows; a failed request restores it. */
  async toggleLike(item: LikedItem, liked: boolean) {
    const prev = this.likes();
    const others = prev.filter(
      (l) => !(l.mediaId === item.mediaId && l.seasonId === item.seasonId && l.episodeId === item.episodeId),
    );
    this.likes.set(liked ? [item, ...others] : others);
    const target: LikeTarget = {
      mediaId: item.mediaId,
      seasonId: item.seasonId ?? undefined,
      episodeId: item.episodeId ?? undefined,
    };
    try {
      await (liked ? this.likesApi.like(target) : this.likesApi.unlike(target));
    } catch {
      this.likes.set(prev);
    }
  }

  protected mediaLike(m: { id: number; type: MediaType; title: string; posterUrl: string | null; fanartUrl: string | null; available?: boolean; files?: unknown[] }): LikedItem {
    return {
      mediaId: m.id,
      mediaType: m.type,
      title: m.title,
      posterUrl: m.posterUrl,
      fanartUrl: m.fanartUrl,
      seasonId: null,
      episodeId: null,
      label: null,
      stillUrl: null,
      available: m.available ?? !!m.files?.length,
    };
  }

  protected continueWatchingLike(item: ContinueWatchingItem): LikedItem {
    const { mediaId: id, mediaType: type, mediaTitle: title, posterUrl, fanartUrl } = item;
    return {
      ...this.mediaLike({ id, type, title, posterUrl, fanartUrl, available: true }),
      episodeId: item.episodeId,
      label: item.episodeLabel,
      stillUrl: item.stillUrl,
    };
  }

  protected calendarLike(entry: CalendarEntry): LikedItem {
    return this.mediaLike({ ...entry, id: entry.mediaId, available: entry.hasFile });
  }

  /** Cards actually rendered by each zone, for the layout snapshot. */
  protected sectionCount(s: ResolvedHomeSection): number {
    switch (s.type) {
      case 'watch-parties': return this.parties().length;
      case 'libraries': return this.displayLibraries().length;
      case 'continue-watching': return this.continueWatching().length;
      case 'queue': return this.watchQueue.rows().length;
      case 'recently-played': return this.albums().length;
      case 'received-recommendations': return this.received()?.items().length ?? 0;
      case 'recommendations': return this.recommendations().length;
      case 'likes': return this.likes().length;
      case 'recently-added': return this.recentMedia().length;
      case 'playlists': return this.playlists().length;
      case 'coming-soon': return this.comingSoon().length;
      case 'requests-recent': return this.recentRequests().length;
      case 'library-recent': return this.libraryRecent().get(s.libraryId ?? -1)?.length ?? 0;
      default: return 0; // received-recommendations is a card, not a rail
    }
  }

  /** Entrance delay of each zone: the empty ones take no turn. */
  protected readonly stagger = computed(() => {
    let turn = 0;
    return new Map(this.visibleSections().map((s) => [s.key, `${Math.min(this.sectionCount(s) ? turn++ : turn, 7) * 80}ms`]));
  });

  /** Whether the zones are being arranged, in place. */
  protected readonly editing = signal(false);
  protected readonly editor = viewChild(HomeEditorComponent);
  private readonly received = viewChild(ReceivedRecommendationsCardComponent);
  protected readonly zoneLabels = ZONE_LABELS;
  protected readonly icons = icons;

  /** From the row of `zone`, or from under the last one. */
  protected edit(zone?: HomeSectionKey): void {
    this.switchEditing(true, zone, '[cdkDragHandle]');
  }

  protected closeEditor(zone?: HomeSectionKey): void {
    this.switchEditing(false, zone, `.zone-body :is(${FOCUSABLE_SELECTOR}), [data-home-focus='hero'] :is(${FOCUSABLE_SELECTOR})`);
  }

  /** Zones with nothing to show come and go around `zone`, or the first one on screen: it keeps its place.
   *  When it goes too, the next zone takes its place, else the one before. */
  private switchEditing(on: boolean, zone: HomeSectionKey | undefined, target: string): void {
    const zones = [...this.heroHost.querySelectorAll<HTMLElement>('[data-home-zone]:not(.hidden)')];
    const tops = zones.map((z) => z.getBoundingClientRect().top);
    const from = Math.max(0, zones.findIndex((z) => (zone ? z.dataset['homeZone'] === zone : z.getBoundingClientRect().bottom > 0)));
    const near = [...zones.slice(from), ...zones.slice(0, from).reverse()];
    this.editing.set(on);
    afterNextRender(
      () => {
        const at = near.find((z) => z.offsetParent);
        if (at) window.scrollBy({ top: at.getBoundingClientRect().top - tops[from], behavior: 'instant' });
        if (!wantsFocusRestore()) return;
        const el = zone ? at?.querySelector<HTMLElement>(target) : null;
        if (el) el.focus({ preventScroll: true });
        else this.heroHost.querySelector<HTMLElement>('app-home-editor button, [data-home-focus="customize"]')?.focus();
      },
      { injector: this.injector },
    );
  }

  private captureLayout(): void {
    const rows = this.visibleSections()
      .map((s) => ({
        shape: HomeComponent.SHAPES[s.type] ?? 'portrait',
        cards: Math.min(this.sectionCount(s), 8),
      }))
      .filter((r) => r.cards > 0);
    if (!rows.length) return;
    try {
      localStorage.setItem(
        `${HomeComponent.LAYOUT_KEY}::${this.storageScope.suffix()}`,
        JSON.stringify(rows),
      );
    } catch { /* quota or private mode — the generic skeleton still works */ }
  }

  private readLayout(): { shape: string; cards: number[] }[] {
    let rows: { shape: string; cards: number }[] = [];
    try {
      rows = JSON.parse(
        localStorage.getItem(`${HomeComponent.LAYOUT_KEY}::${this.storageScope.suffix()}`) ?? '[]',
      );
    } catch { /* corrupt — fall through to the default below */ }
    if (!Array.isArray(rows) || !rows.length) {
      rows = [{ shape: 'portrait', cards: 7 }, { shape: 'portrait', cards: 7 }, { shape: 'portrait', cards: 7 }];
    }
    return rows.map((r) => ({
      shape: r.shape ?? 'portrait',
      cards: Array.from({ length: Math.max(1, Math.min(r.cards ?? 7, 8)) }, (_, i) => i),
    }));
  }

  constructor() {
    onParked(() => this.editing.set(false));
  }

  async ngOnInit() {
    this.scrollMemory.activate(HomeComponent.SCROLL_KEY);
    // Each section guards itself with `@if (().length)` so sections paint
    // independently as their data arrives. No global loading gate.
    const cold = this.coldStart();
    HomeComponent.skeletonShown = true;
    if (cold) this.skeletonLayout.set(this.readLayout());
    const freshSince = Date.now();
    await this.loadAllSections({ known: true });
    // Profile names only label the request cards (`#id` until then): not worth delaying the first rows for.
    if (this.requestsAllowed) {
      afterNextRender(() => void this.loadRequestProfiles(), { injector: this.injector });
    }
    if (cold) {
      this.skeletonFadingOut.set(true);
      this.loadingFirstPass.set(false);
      // Long enough for the last zone's staggered fade and its cards' entrance to have finished.
      setTimeout(() => {
        this.skeletonFadingOut.set(false);
        this.coldStart.set(false);
      }, 1500);
    }
    this.captureLayout();
    // App-open SWR: pass 1 rendered from cache; force a network refresh that overwrites signals in place.
    queueMicrotask(() => void this.loadAllSections({ force: true, freshSince }));
    this.scrollMemory.restore(HomeComponent.SCROLL_KEY, this.injector);
  }

  ngOnDestroy() {
    this.scrollMemory.deactivateIf(HomeComponent.SCROLL_KEY);
    this.playbackStopped.unsubscribe();
  }

  /** Fetches every section in parallel, keeping existing values visible until each response lands.
   * `known` paints whatever is cached; `force` refreshes from the network what the `known` pass did not fetch. */
  private async loadAllSections(opts: CacheRead = {}): Promise<void> {
    let globalRows: Promise<void> | undefined;
    try {
      // Uncached rows paint on arrival: awaiting them holds the skeleton over
      // cached rows for as long as a dead link takes to fail.
      void this.playlistsApi.list(opts).then(
        (pls) =>
          this.playlists.set(
            pls.filter((p) => !p.queue).sort((a, b) => b.updatedAt.localeCompare(a.updatedAt)).slice(0, 20),
          ),
        () => undefined,
      );
      void this.likesApi.mine(undefined, opts).then((likes) => this.likes.set(likes), () => undefined);
      this.loadRecentlyPlayed(opts);
      this.loadRecentRequests(opts);
      this.loadParties();
      globalRows = this.loadGlobalRows(opts);
      const [libs, cw, recs, featured] = await Promise.all([
        this.librariesApi.listMine(opts).catch(() => null),
        this.streamingApi.getContinueWatching(undefined, opts).catch(() => null),
        // The server default is 15: ask for the carousel's 4 on top so the row keeps its length.
        this.streamingApi.getRecommendations({ ...opts, limit: 19 }).catch(() => null),
        this.streamingApi.getFeatured(opts).catch(() => null),
      ]);
      if (libs) {
        this.libraries.set(libs);
        this.librariesLoaded.set(true);
      }
      if (cw) this.continueWatchingRaw.set(cw);
      if (recs) this.recommendationsRaw.set(recs);
      if (featured) {
        this.featured.set(featured);
        this.featuredLoaded.set(true);
      }
    } catch { /* ignore */ }
    // The per-library rows read which libraries are visible, so they wait for the list.
    await Promise.all([globalRows, this.loadLibraryRows(opts)]);
  }

  private loadRecentlyPlayed(opts: CacheRead = {}): void {
    if (!this.visibleSections().some((s) => s.type === 'recently-played')) return;
    void this.musicApi.recentlyPlayed(opts).then((a) => this.albums.set(a as AlbumRow[]), () => undefined);
  }

  /** Uncached: sent before any await, so a refresh's two passes overlap and share one request. */
  private loadRecentRequests(opts: CacheRead = {}) {
    if (!this.visibleSections().some((s) => s.type === 'requests-recent')) return;
    void this.requestsService
      .list({ limit: 12 }, opts)
      .then((r) => this.recentRequests.set(r.data), () => undefined);
  }

  private async loadFilteredSections(opts: CacheRead = {}): Promise<void> {
    await Promise.all([this.loadGlobalRows(opts), this.loadLibraryRows(opts)]);
  }

  private async loadGlobalRows(opts: CacheRead): Promise<void> {
    const mine = this.displaySettings.settings().onlyMyRequests;
    const today = new Date();
    const threeDaysAgo = new Date(today);
    threeDaysAgo.setDate(threeDaysAgo.getDate() - 3);
    const in30d = new Date(today);
    in30d.setDate(in30d.getDate() + 30);
    const startStr = threeDaysAgo.toISOString().slice(0, 10);
    const in30dStr = in30d.toISOString().slice(0, 10);

    void this.mediaService.getLeavingSoon(opts).then((l) => this.leavingSoon.set(l.slice(0, 20)), () => undefined);
    try {
      const [recent, calendar] = await Promise.all([
        this.mediaService.getRecentlyAdded(
          {
            mode: this.home.settings().recentlyAddedMode,
            limit: 20,
            excludeWatched: true,
            requestedByMe: mine || undefined,
          },
          opts,
        ),
        this.mediaService.getCalendar(startStr, in30dStr, true, mine, opts).catch(() => []),
      ]);
      this.recentMedia.set(recent);
      const upcoming = calendar
        .filter((e) => !e.hasFile && (e.event === 'digital' || e.event === 'airing' || e.event === 'release'))
        .sort((a, b) => a.date.localeCompare(b.date));
      const seen = new Set<number>();
      this.comingSoon.set(
        upcoming.filter((e) => {
          if (seen.has(e.mediaId)) return false;
          seen.add(e.mediaId);
          return true;
        }).slice(0, 20),
      );
    } catch { /* ignore */ }
  }

  /** Only the per-library rows the user has enabled (opt-in). */
  private async loadLibraryRows(opts: CacheRead): Promise<void> {
    const mine = this.displaySettings.settings().onlyMyRequests;
    const mode = this.home.settings().recentlyAddedMode;
    const libSections = this.visibleSections().filter(
      (s) => s.type === 'library-recent' && s.libraryId != null,
    );
    const libEntries = await Promise.all(
      libSections.map((s) =>
        this.mediaService
          .getRecentlyAdded(
            {
              libraryId: s.libraryId,
              mode,
              limit: 20,
              excludeWatched: true,
              requestedByMe: mine || undefined,
            },
            opts,
          )
          .then((items) => [s.libraryId as number, items] as const)
          .catch(() => [s.libraryId as number, [] as Media[]] as const),
      ),
    );
    this.libraryRecent.set(new Map(libEntries));
  }

  private async loadRequestProfiles() {
    try {
      const [qp, lp] = await Promise.all([
        this.profilesApi.getQualityProfiles(),
        this.profilesApi.getLanguageProfiles(),
      ]);
      this.qualityProfileNames.set(new Map(qp.map((p) => [p.id, p.name])));
      this.languageProfileNames.set(new Map(lp.map((p) => [p.id, p.name])));
    } catch {
      /* profiles optional — cards fall back to "#id" */
    }
  }

  async approveRequest(id: number, wholeAlbum = false) {
    this.requestActionBusyId.set(id);
    try {
      this.patchRequest(await this.requestsService.approve(id, wholeAlbum ? { wholeAlbum } : {}));
    } catch {
      /* global error toast */
    } finally {
      this.requestActionBusyId.set(null);
    }
  }

  /** Open the download-detail modal for a request card's media (badge click). */
  onBadgeClick(row: FliksRequestRow): void {
    const id = row.media?.id;
    if (id == null) return;
    this.detailMediaId.set(id);
    this.detailModal()?.open();
  }

  async submitDecline() {
    const id = this.decline.forId();
    if (id == null) return;
    this.requestActionBusyId.set(id);
    try {
      this.patchRequest(
        await this.requestsService.decline(id, this.decline.reasonText()),
      );
      this.decline.close();
    } catch {
      /* global error toast */
    } finally {
      this.requestActionBusyId.set(null);
    }
  }

  private patchRequest(updated: FliksRequestRow) {
    this.recentRequests.update((list) =>
      list.map((r) => (r.id === updated.id ? updated : r)),
    );
  }

  /** Removes the card optimistically; a failed request restores the list via a fresh fetch. */
  async dismissRecommendation(rec: RecommendationItem) {
    const id = rec.media.id;
    this.recommendationsRaw.update((list) => list.filter((r) => r.media.id !== id));
    try {
      await this.streamingApi.dismissRecommendation(id);
    } catch {
      // Restore the row by refetching — the global error toast already fired.
      this.streamingApi
        .getRecommendations()
        .then((list) => this.recommendationsRaw.set(list))
        .catch(() => {});
    }
  }

  /** Plays the first playable file (full media fetched on demand, the lean DTO has no file ids); falls back to detail. */
  async playRecommendation(rec: RecommendationItem) {
    try {
      await this.mediaStart.start(rec.media);
    } catch {
      /* error handled by global interceptor */
    }
  }

  /** One list per recommendation: a new one on each pass would re-render its card. */
  private readonly recActions = new WeakMap<RecommendationItem, CardAction[]>();
  /** Only "mark watched": recommendations are pre-filtered to unwatched, so no inline indicator. */
  recommendationActions(rec: RecommendationItem): CardAction[] {
    let actions = this.recActions.get(rec);
    if (!actions) {
      actions = [{ labelKey: 'media_card.mark_watched', icon: 'eye', run: () => void this.markRecommendationWatched(rec) }];
      this.recActions.set(rec, actions);
    }
    return actions;
  }

  /** Series marks in bulk, movies via their first file (fetched on demand); drops the title from the list. */
  private async markRecommendationWatched(rec: RecommendationItem) {
    const id = rec.media.id;
    try {
      if (kindOf(rec.media.type).hasSeasons) {
        await this.streamingApi.toggleSeriesWatched(id, true);
      } else {
        const media = await this.mediaService.getOne(id);
        const fileId = media.files?.[0]?.id;
        if (!fileId) return;
        await this.streamingApi.toggleWatched(id, fileId);
      }
      this.recommendationsRaw.update((list) => list.filter((r) => r.media.id !== id));
    } catch {
      /* global error toast */
    }
  }

  protected readonly episodeLine = playlistEpisodeLabel;

  playLiked(item: LikedItem): void {
    void this.mediaStart.start({ id: item.mediaId, type: 'movie' });
  }

  protected readonly queueKey = (row: PlaylistItem) => row.itemId;

  playQueueRow(row: PlaylistItem): void {
    void this.mediaStart.playRow(row);
  }

  async playContinueWatching(item: ContinueWatchingItem) {
    await this.mediaStart.resume(item);
  }

  /** Needs a movie with a file or a series (bulk endpoint); lean rows without a file keep it hidden. */
  canMarkMediaWatched(m: Media): boolean {
    return canMarkWatched(m);
  }

  async toggleContinueWatchingWatched(item: ContinueWatchingItem, watched: boolean) {
    try {
      await this.streamingApi.toggleWatched(item.mediaId, item.mediaFileId, item.episodeId ?? undefined, item.itemId);
      // Marking may surface the next episode (backend auto-advances), so refetch the row rather than filter locally.
      if (watched) {
        const list = await this.streamingApi.getContinueWatching(undefined, { force: true }).catch(() => null);
        if (list) this.continueWatchingRaw.set(list);
      }
    } catch { /* global error toast */ }
  }

  async toggleRecentMediaWatched(m: Media, watched: boolean) {
    try {
      if (kindOf(m.type).hasSeasons) {
        await this.streamingApi.toggleSeriesWatched(m.id, watched);
      } else {
        const fileId = m.files?.[0]?.id;
        if (!fileId) return;
        await this.streamingApi.toggleWatched(m.id, fileId);
      }
      if (watched) {
        // Recently-added is loaded with excludeWatched=true, so drop the watched row now.
        this.recentMedia.update(list => list.filter(x => x.id !== m.id));
      }
    } catch { /* global error toast */ }
  }

  /** Same as {@link toggleRecentMediaWatched} for a per-library recently-added
   *  row — drops the watched item from that library's bucket. */
  async toggleLibraryRecentWatched(libraryId: number, m: Media, watched: boolean) {
    try {
      if (kindOf(m.type).hasSeasons) {
        await this.streamingApi.toggleSeriesWatched(m.id, watched);
      } else {
        const fileId = m.files?.[0]?.id;
        if (!fileId) return;
        await this.streamingApi.toggleWatched(m.id, fileId);
      }
      if (watched) {
        this.libraryRecent.update((map) => {
          const items = map.get(libraryId);
          if (!items) return map;
          const next = new Map(map);
          next.set(libraryId, items.filter((x) => x.id !== m.id));
          return next;
        });
      }
    } catch { /* global error toast */ }
  }

  async removeContinueWatching(item: ContinueWatchingItem) {
    const confirmed = await this.confirmation.confirm({
      title: this.translate.instant('home.cw_remove_title'),
      message: this.translate.instant('home.cw_remove_message', { title: item.mediaTitle }),
    });
    if (!confirmed) return;
    try {
      await this.streamingApi.hideFromContinueWatching(item.mediaId);
      this.continueWatchingRaw.update(list => list.filter(i => i.mediaId !== item.mediaId));
    } catch { /* ignore */ }
  }
}
