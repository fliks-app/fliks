import { CORE_NAV_CONTRIBUTIONS } from '../../core/plugin-ui/core-contributions';
import { Component, provideZonelessChangeDetection, signal, NO_ERRORS_SCHEMA } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { Title } from '@angular/platform-browser';
import { RouterLink, RouterLinkActive, RouterOutlet, Router, provideRouter } from '@angular/router';
import { TranslateLoader, TranslatePipe, provideTranslateService } from '@ngx-translate/core';
import { Subject, filter, of } from 'rxjs';
import { vi } from 'vitest';
import { LucideDynamicIcon } from '@lucide/angular';
import { LayoutComponent } from './layout';
import { NavIconComponent } from './nav-icon';
import { LucideIconComponent } from '../components/lucide-icon';
import { TvRowDirective } from '../directives/tv-row.directive';
import { ResolveUrlPipe } from '../../core/pipes/resolve-url.pipe';
import { AuthService } from '../../core/services/auth.service';
import { ToastService } from '../../core/services/toast.service';
import { LibraryPrefsService } from '../../core/services/library-prefs.service';
import { LibrariesApiService, type LibrarySummary } from '../../core/services/api/libraries-api.service';
import { CountsApiService } from '../../core/services/api/counts-api.service';
import { ServerConfigService } from '../../core/services/server-config.service';
import { PushService } from '../../core/services/push.service';
import { SseService, type SseEvent } from '../../core/services/sse.service';
import { CastService } from '../../core/services/cast.service';
import { RemoteService } from '../../core/services/remote.service';
import { TvRemoteService } from '../../core/services/tv-remote.service';
import { PlaybackSurface } from '../../core/services/playback/playback-surface';
import { PlaybackDevice } from '../../core/services/playback-device.service';
import { PlaybackSession } from '../../core/services/playback/playback-session';
import { NavbarService } from '../../core/services/navbar.service';
import { TvService } from '../../core/services/tv.service';
import { LiveTvAvailabilityService } from '../../core/services/live-tv-availability.service';
import { DeviceService } from '../../core/services/device.service';
import { CastPlayerService } from '../../core/services/cast-player.service';
import { DownloadManagerService } from '../../core/services/download-manager.service';
import { NavigationHistoryService } from '../../core/services/navigation-history.service';
import { NetworkService, type Reach } from '../../core/services/network.service';
import { AddToPlaylistService } from '../../core/services/add-to-playlist.service';
import { RecommendService } from '../../core/services/recommend.service';
import { PartyService } from '../../core/services/party/party.service';
import { TrackingModalService } from '../../core/services/tracking-modal.service';
import { IdentifyModalService } from '../../core/services/identify-modal.service';
import { OptimizeModalService } from '../../core/services/optimize-modal.service';
import { AppUpdateService } from '../../core/services/app-update.service';
import { BackgroundService } from '../../core/services/background.service';
import { SearchStateService } from '../../core/services/search-state.service';
import { PluginUiRegistryService } from '../../core/plugin-ui/plugin-ui-registry.service';
import type { SlotId, UiContribution } from '@fliks/plugin-ui';

// LayoutComponent reads `Capacitor.isNativePlatform()` at construction time to
// decide sidebar vs. phone-dock rendering — mocked so fixtures can force either.
const nativeState = vi.hoisted(() => ({ value: false }));
vi.mock('@capacitor/core', () => ({
  Capacitor: { isNativePlatform: () => nativeState.value, getPlatform: () => (nativeState.value ? 'android' : 'web') },
  registerPlugin: () => ({ setLightStatusBar: () => Promise.resolve() }),
}));
vi.mock('@capacitor/app', () => ({ App: { addListener: () => {} } }));
vi.mock('@capacitor/keyboard', () => ({
  Keyboard: { addListener: () => {}, removeAllListeners: () => {} },
}));

interface Fixture {
  reach?: Reach;
  userId: number;
  isAdmin: boolean;
  /** What `NavbarService.railMode` reports; defaults to the phone dock or the drawer. */
  railMode?: 'none' | 'drawer' | 'collapsed' | 'expanded';
  device: { isDesktop?: boolean; isTablet?: boolean; isPhone?: boolean; isTv?: boolean; isTouch?: boolean };
  isTv: boolean;
  isNative: boolean;
  libraries: LibrarySummary[];
  pendingRequests: number;
  registry?: Partial<Record<SlotId, UiContribution[]>>;
  /** The SSE frames the component listens to, for a test to push into mid-run. */
  sseEvents?: Subject<SseEvent>;
  notifications?: Subject<{ cat: string }>;
  pairingEvents?: Subject<SseEvent>;
  /** Marks the active page as a hero (fanart) page. */
  isHeroPage?: boolean;
  heroBrand?: boolean;
  away?: boolean;
  /** An audio item is loaded in the root audio player. */
  audio?: boolean;
  /** A parked music session fills the audio mini-player slot. */
  parked?: boolean;
  /** The selected output holds no session. */
  idleOutput?: boolean;
  /** Overrides `CountsApiService.get` — a spy, so tests can assert call counts. */
  /** Overrides the SSE `connectionId` signal, to drive connects and reconnects. */
  connectionId?: ReturnType<typeof signal<string | null>>;
  downloads?: { status: string }[];
  countsGet?: () => Promise<{ mediaByLibrary: Record<number, number>; badgeCounts: Record<string, number>; pendingRequests: number }>;
  /** Defaults to granting only `livetv.read`, so a fixture that denies it still
   *  exercises the real gate instead of a mock that grants everything. */
  hasPermission?: (perm: string) => boolean;
}

const lib = (id: number, name: string, opts: Partial<LibrarySummary> = {}): LibrarySummary => ({
  id,
  name,
  icon: null,
  color: null,
  mediaTypes: ['movie'],
  defaultQualityProfileId: null,
  defaultLanguageProfileId: null,
  folders: [],
  ...opts,
});

const openUpdateModal = vi.fn();
@Component({ template: '' })
class TitledPageStub {}

@Component({ selector: 'app-update-modal', template: '' })
class UpdateModalStub {
  open = openUpdateModal;
}

async function createFixture(f: Fixture): Promise<ComponentFixture<LayoutComponent>> {
  nativeState.value = f.isNative;

  TestBed.configureTestingModule({
    schemas: [NO_ERRORS_SCHEMA],
    providers: [
      provideZonelessChangeDetection(),
      provideRouter([]),
      provideTranslateService({
        lang: 'en',
        loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } },
      }),
      { provide: Title, useValue: { setTitle: () => {} } },
      {
        provide: AuthService,
        useValue: {
          user: () => ({ id: f.userId, isAdmin: f.isAdmin }),
          hasPermission: f.hasPermission ?? ((p: string) => p === 'livetv.read' || p === 'requests.create'),
        },
      },
      { provide: LibraryPrefsService, useValue: { present: (libs: LibrarySummary[]) => libs } },
      { provide: LibrariesApiService, useValue: { listMine: () => Promise.resolve(f.libraries) } },
      {
        provide: CountsApiService,
        useValue: {
          get:
            f.countsGet ??
            (() =>
              Promise.resolve({
                mediaByLibrary: {},
                badgeCounts: {},
                pendingRequests: f.pendingRequests,
              })),
        },
      },
      { provide: ServerConfigService, useValue: { serverUrl: () => '' } },
      { provide: PushService, useValue: { setBadge: () => {} } },
      {
        provide: SseService,
        useValue: {
          on: (...types: string[]) => (f.sseEvents ?? new Subject<SseEvent>()).pipe(filter((e) => types.includes(e.type))),
          notifications: f.notifications ?? new Subject<never>(),
          pairingEvents: f.pairingEvents ?? new Subject<SseEvent>(),
          connectionId: f.connectionId ?? (() => null),
          connect: () => {},
          connected: () => true,
        },
      },
      { provide: DownloadManagerService, useValue: { tasks: () => f.downloads ?? [] } },
      { provide: NavigationHistoryService, useValue: { resetNavHistory: () => {} } },
      { provide: AddToPlaylistService, useValue: { request: () => null, clear: () => {} } },
      { provide: RecommendService, useValue: { request: () => null, clear: () => {} } },
      { provide: PartyService, useValue: { createRequest: () => null, reconnecting: () => false } },
      { provide: TrackingModalService, useValue: { request: () => null } },
      { provide: IdentifyModalService, useValue: { request: () => null } },
      { provide: OptimizeModalService, useValue: { request: () => null } },
      { provide: NetworkService, useValue: { reach: () => f.reach ?? 'online', server: () => 'idle', offlineMode: () => false } },
      {
        provide: CastService,
        useValue: { isAvailable: () => false, connecting: () => false, isConnected: () => false, disconnect: () => {}, requestSession: () => {} },
      },
      {
        provide: RemoteService,
        useValue: { selectedTarget: () => null, targets: () => [] },
      },
      { provide: TvRemoteService, useValue: { tv: () => null, sheet: () => null } },
      {
        provide: NavbarService,
        useValue: {
          canGoBack: () => false,
          showPage: () => {},
          navbarTransparent: () => false,
          heroLogoUrl: () => null,
          heroMenu: () => null,
          dockedBars: () => [],
          heroTitle: () => '',
          isHeroPage: () => !!f.isHeroPage,
          heroBrand: () => !!f.heroBrand,
          pageTitle: () => '',
          pageIcon: () => null,
          showBackButton: () => false,
          mobileNavTitle: () => '',
          mobileNavbarVisible: () => !f.railMode || f.railMode === 'drawer' || f.railMode === 'none',
          railMode: () => f.railMode ?? (f.isNative && f.device.isPhone ? 'none' : 'drawer'),
          railDocked: () => f.railMode === 'collapsed' || f.railMode === 'expanded',
          railWidth: () => (f.railMode === 'collapsed' ? 'var(--rail-w)' : '16rem'),
          phoneDock: () => f.isNative && !!f.device.isPhone,
          setPageTitle: () => {},
          resetNavHistory: () => {},
          goBack: () => {},
        },
      },
      { provide: BackgroundService, useValue: { url: () => null } },
      { provide: SearchStateService, useValue: { requestFocus: () => {} } },
      {
        provide: TvService,
        useValue: { isTv: () => f.isTv, isTizen: () => false, isAndroidTv: () => false, isWebOs: () => false },
      },
      { provide: LiveTvAvailabilityService, useValue: { available: () => true } },
      {
        provide: DeviceService,
        useValue: {
          isDesktop: () => !!f.device.isDesktop,
          isTablet: () => !!f.device.isTablet,
          isPhone: () => !!f.device.isPhone,
          isTv: () => !!f.device.isTv,
          reducedEffects: () => !!f.device.isTv,
          isTouch: () => !!f.device.isTouch,
          isDesktopNative: () => false,
          formFactor: () =>
            f.device.isTv ? 'tv'
              : f.device.isDesktop ? 'desktop'
              : f.device.isTablet ? 'tablet'
              : f.device.isPhone ? 'phone'
              : 'desktop',
        },
      },
      {
        provide: CastPlayerService,
        useValue: { hasMedia: () => false, mediaTitle: () => '' },
      },
      { provide: PlaybackSession, useValue: { isLocal: () => !f.away, output: () => (f.idleOutput ? { isIdle: () => true } : null), openPlayer: () => {}, playing: () => null, playingAway: () => false, kind: () => 'local' } },
      { provide: PlaybackDevice, useValue: { canPick: () => false, name: () => null, airPlayActive: () => false, connected: () => false } },
      { provide: PlaybackSurface, useValue: { bar: () => null, outputBar: () => !!f.away && !f.idleOutput, aboveAudio: () => !!f.audio || !!f.parked } },
      { provide: AppUpdateService, useValue: { available: () => false } },
      {
        provide: PluginUiRegistryService,
        useValue: { contributionsFor: (slot: SlotId) => f.registry?.[slot] ?? [] },
      },
    ],
  });

  // Replace the component's `imports` to drop child components unrelated to
  // nav (cast, modals, user menu, background) so their own DI graphs never
  // need stubbing — their now-unmatched tags fall through to NO_ERRORS_SCHEMA.
  TestBed.overrideComponent(LayoutComponent, {
    set: {
      schemas: [NO_ERRORS_SCHEMA],
      imports: [
        RouterOutlet, RouterLink, RouterLinkActive, TranslatePipe,
        LucideDynamicIcon,
        LucideIconComponent,
        NavIconComponent,
        UpdateModalStub,
        TvRowDirective,
        ResolveUrlPipe,
      ],
    },
  });

  await TestBed.compileComponents();
  const fixture = TestBed.createComponent(LayoutComponent);
  fixture.detectChanges();
  // ngOnInit's own refreshCounts() is fire-and-forget (a plain Promise, not
  // tracked by zoneless `whenStable()`) — await it directly for determinism.
  await fixture.componentInstance.refreshCounts();
  fixture.detectChanges();
  return fixture;
}

interface CapturedItem {
  label: string;
  icon: string | null;
  badge: string | null;
  href: string | null;
}

function readItem(anchor: Element | null): CapturedItem | null {
  if (!anchor) return null;
  const badgeEl = anchor.querySelector('.badge');
  const badge = badgeEl ? (badgeEl.textContent ?? '').trim() : null;
  const svg = anchor.querySelector('svg');
  const icon = svg
    ? (Array.from(svg.classList).find((c) => c.startsWith('lucide-')) ?? null)
    : null;
  const labelHost = anchor.querySelector(':scope > span:not(.badge)') ?? anchor;
  const label = (labelHost.textContent ?? '').trim();
  return { label, icon, badge, href: anchor.getAttribute('href') };
}

function dockItems(root: HTMLElement): CapturedItem[] {
  const dock = root.querySelector('.dock');
  if (!dock) return [];
  return Array.from(dock.children)
    .filter((c) => c.tagName === 'A' || c.tagName === 'BUTTON')
    .map((c) => readItem(c))
    .filter((x): x is CapturedItem => x !== null);
}

function sheetItems(root: HTMLElement): CapturedItem[] {
  const sheetMenu = root.querySelector('.popover-pop-in ul.menu');
  if (!sheetMenu) return [];
  return Array.from(sheetMenu.querySelectorAll('li'))
    .map((li) => readItem(li.querySelector('a')))
    .filter((x): x is CapturedItem => x !== null);
}

function searchFab(root: HTMLElement): CapturedItem | null {
  return readItem(root.querySelector('a[href="/search"]'));
}

const ADMIN_WITH_LIBRARIES: Fixture = {
  userId: 1,
  isAdmin: true,
  device: { isDesktop: true },
  isTv: false,
  isNative: false,
  libraries: [
    lib(1, 'Movies'),
    lib(2, 'Series'),
    lib(3, 'Anime', { icon: 'swords' }),
  ],
  pendingRequests: 2,
};

const NON_ADMIN_NO_LIBRARIES: Fixture = {
  userId: 2,
  isAdmin: false,
  device: { isTablet: true },
  isTv: false,
  isNative: false,
  libraries: [],
  pendingRequests: 0,
};

const TV_FORM_FACTOR: Fixture = {
  userId: 3,
  isAdmin: false,
  device: { isTv: true },
  isTv: true,
  isNative: false,
  libraries: [lib(1, 'Movies')],
  pendingRequests: 0,
};

const NATIVE_PHONE: Fixture = {
  userId: 4,
  isAdmin: false,
  device: { isPhone: true, isTouch: true },
  isTv: false,
  isNative: true,
  libraries: [
    lib(1, 'Movies'),
    lib(2, 'Series'),
    lib(3, 'Anime', { icon: 'swords' }),
  ],
  pendingRequests: 1,
};

describe('LayoutComponent nav — characterisation (data, not pixels)', () => {
  afterEach(() => {
    nativeState.value = false;
  });


  it('docks the rail and drops the mobile navbar where the rail is a column', async () => {
    const fixture = await createFixture({ ...ADMIN_WITH_LIBRARIES, railMode: 'collapsed' });
    const root: HTMLElement = fixture.nativeElement;
    expect(root.querySelector('app-nav-rail')).not.toBeNull();
    expect(root.querySelector('nav.navbar')).toBeNull();
    expect(root.querySelector('.chrome-bar')).not.toBeNull();
    expect(root.querySelector('.drawer')?.classList.contains('drawer-open')).toBe(true);
    expect(dockItems(root)).toEqual([]);
  });

  it('shows the Fliks logo in the navbar when the hero claim asks for the brand (home)', async () => {
    const fixture = await createFixture({ ...ADMIN_WITH_LIBRARIES, isHeroPage: true, heroBrand: true });
    expect(fixture.nativeElement.querySelector('nav.navbar img[src="fliks-logo-ondark.svg"]')).not.toBeNull();
  });

  it('names a hero page after its route title, the hero chrome being set before NavigationEnd', async () => {
    const fixture = await createFixture({ ...ADMIN_WITH_LIBRARIES, isHeroPage: true });
    const setPageTitle = vi.spyOn(TestBed.inject(NavbarService), 'setPageTitle');
    const router = TestBed.inject(Router);
    router.resetConfig([{ path: 'p', component: TitledPageStub, data: { titleKey: 'nav.home' } }]);
    await router.navigateByUrl('/p');
    fixture.detectChanges();
    expect(setPageTitle).toHaveBeenCalledWith('nav.home');
  });

  it('keeps the navbar and its hamburger, and the rail inside the drawer, below md', async () => {
    const fixture = await createFixture(ADMIN_WITH_LIBRARIES);
    const root: HTMLElement = fixture.nativeElement;
    expect(root.querySelector('nav.navbar')).not.toBeNull();
    expect(root.querySelector('.chrome-bar')).toBeNull();
    expect(root.querySelector('.drawer')?.classList.contains('drawer-open')).toBe(false);
    expect(root.querySelector('.drawer-side app-nav-rail')).not.toBeNull();
  });

  it('native phone: dock primary row is Home, Library, Requests + the search FAB', async () => {
    const fixture = await createFixture(NATIVE_PHONE);
    expect(dockItems(fixture.nativeElement)).toEqual([
      { label: 'nav.home', icon: 'lucide-house', badge: null, href: '/' },
      // Three libraries: the cell opens the library sheet instead of linking.
      { label: 'nav.section_library', icon: 'lucide-library', badge: null, href: null },
      { label: 'nav.requests', icon: 'lucide-clipboard-list', badge: null, href: '/requests' },
      { label: 'nav.more', icon: 'lucide-ellipsis-vertical', badge: null, href: null },
    ]);
    expect(searchFab(fixture.nativeElement)).toEqual({
      label: '',
      icon: 'lucide-search',
      badge: null,
      href: '/search',
    });
  });

  it('native phone without the server: the fourth cell is Downloads, and neither search nor more is left', async () => {
    const fixture = await createFixture({ ...NATIVE_PHONE, reach: 'server_down' });
    expect(dockItems(fixture.nativeElement).map((i) => [i.label, i.href])).toEqual([
      ['nav.home', '/'],
      ['nav.section_library', null],
      ['downloads.title', '/downloads'],
    ]);
    expect(fixture.nativeElement.querySelector('[data-chrome-fab]')).toBeNull();
  });

  it('native phone: the more-sheet holds everything not pinned to the dock', async () => {
    const fixture = await createFixture(NATIVE_PHONE);
    fixture.componentInstance.bottomMenuOpen.set(true);
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    // Libraries have their own dock cell: main items first, then acquisition
    // items, each group ordered by weight.
    expect(sheetItems(fixture.nativeElement)).toEqual([
      { label: 'liveTv.title', icon: 'lucide-tv', badge: null, href: '/live-tv' },
      { label: 'nav.playlists', icon: 'lucide-list-video', badge: null, href: '/playlists' },
      { label: 'downloads.title', icon: 'lucide-download', badge: null, href: '/downloads' },
      { label: 'nav.history', icon: 'lucide-rotate-ccw-clock', badge: null, href: '/history' },
      { label: 'nav.calendar', icon: 'lucide-calendar', badge: null, href: '/calendar' },
    ]);
  });

  it('hides Live TV from the dock and the sheet when the user lacks livetv.read', async () => {
    const fixture = await createFixture({ ...NATIVE_PHONE, hasPermission: () => false });
    fixture.componentInstance.bottomMenuOpen.set(true);
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    expect(dockItems(fixture.nativeElement).some((i) => i.label === 'liveTv.title')).toBe(false);
    expect(sheetItems(fixture.nativeElement).some((i) => i.label === 'liveTv.title')).toBe(false);
  });

  it('a plugin contribution with an unknown icon renders a generic glyph, never a blank space', async () => {
    const fixture = await createFixture({
      ...NATIVE_PHONE,
      registry: {
        'nav.acquisition': [
          {
            id: 'fliks.acme.weird-icon',
            slot: 'nav.acquisition',
            weight: 150,
            labelKey: 'x.weird',
            icon: 'not-a-real-lucide-name',
            action: { kind: 'route', path: '/plugins/acme/weird' },
          },
        ],
      },
    });
    fixture.componentInstance.bottomMenuOpen.set(true);
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    const inSheet = sheetItems(fixture.nativeElement).find((i) => i.label === 'x.weird');
    expect(inSheet?.icon).toBe('lucide-circle');
  });

  it('a `when`-hidden plugin contribution is absent from the dock and the sheet alike', async () => {
    const fixture = await createFixture({
      ...NATIVE_PHONE,
      registry: {
        'nav.main': [
          {
            id: 'fliks.acme.admin-only',
            slot: 'nav.main',
            weight: 150,
            labelKey: 'x.admin_only',
            when: ['isAdmin'],
            action: { kind: 'route', path: '/plugins/acme/admin' },
          },
        ],
      },
    });
    fixture.componentInstance.bottomMenuOpen.set(true);
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    // NATIVE_PHONE is a non-admin fixture, so the gated item must show up nowhere.
    expect(dockItems(fixture.nativeElement).some((i) => i.label === 'x.admin_only')).toBe(false);
    expect(sheetItems(fixture.nativeElement).some((i) => i.label === 'x.admin_only')).toBe(false);
  });

  it('names the downloads entry the same on every surface', async () => {
    // `/downloads` is the on-device offline page, unrelated to the acquisition plugin — its
    // per-surface labels predate this work and must survive it.
    const downloads = CORE_NAV_CONTRIBUTIONS.find((c) => c.id === 'core.downloads');

    expect(downloads?.labelKey).toBe('downloads.title');
    expect(downloads?.shortLabelKey).toBeUndefined();
  });
});

describe('LayoutComponent dock, libraries sheet', () => {
  afterEach(() => {
    nativeState.value = false;
  });

  it('a search tap on the search page only dismisses the open sheet, then focuses the input', async () => {
    const layout = (await createFixture(NATIVE_PHONE)).componentInstance;
    vi.spyOn(TestBed.inject(Router), 'url', 'get').mockReturnValue('/search');
    const focus = vi.spyOn(TestBed.inject(SearchStateService), 'requestFocus');

    layout.toggleLibrarySheet();
    layout.onSearchNavClick();
    expect(layout.librarySheetOpen()).toBe(false);
    expect(focus).not.toHaveBeenCalled();

    layout.onSearchNavClick();
    expect(focus).toHaveBeenCalledOnce();
  });
});

describe('LayoutComponent running downloads badge', () => {
  it('counts the downloads in flight, not the paused, finished or failed ones', async () => {
    const downloads = ['downloading', 'queued', 'waiting_network', 'paused', 'ready', 'failed'].map((status) => ({ status }));
    const fixture = await createFixture({ ...NON_ADMIN_NO_LIBRARIES, downloads });
    expect(fixture.componentInstance.badgeCounts()['activeDownloads']).toBe(3);
  });
});

describe('LayoutComponent sidebar counts — SSE debounce', () => {
  afterEach(() => {
    nativeState.value = false;
  });

  it('refreshes on the requests notification of a server without request.changed', async () => {
    const notifications = new Subject<{ cat: string }>();
    const get = vi.fn(() => Promise.resolve({ mediaByLibrary: {}, badgeCounts: {}, pendingRequests: 0 }));
    await createFixture({ ...NON_ADMIN_NO_LIBRARIES, notifications, countsGet: get });
    get.mockClear();

    vi.useFakeTimers();
    try {
      notifications.next({ cat: 'account' });
      await vi.advanceTimersByTimeAsync(1000);
      expect(get).toHaveBeenCalledTimes(0);

      notifications.next({ cat: 'requests' });
      await vi.advanceTimersByTimeAsync(1000);
      expect(get).toHaveBeenCalledTimes(1);
    } finally {
      vi.useRealTimers();
    }
  });

  it('collapses a burst of count-bearing SSE events into a single trailing refresh', async () => {
    const events = new Subject<SseEvent>();
    const get = vi.fn(() =>
      Promise.resolve({ mediaByLibrary: {}, badgeCounts: {}, pendingRequests: 0 }),
    );
    const fixture = await createFixture({
      ...NON_ADMIN_NO_LIBRARIES,
      sseEvents: events,
      countsGet: get,
    });
    get.mockClear();

    vi.useFakeTimers();
    try {
      events.next({ type: 'queue.updated' });
      await vi.advanceTimersByTimeAsync(100);

      events.next({ type: 'queue.updated' });
      await vi.advanceTimersByTimeAsync(100);

      events.next({ type: 'request.changed' });
      await vi.advanceTimersByTimeAsync(100);

      // Still inside the debounce window re-armed by the last event: no request yet.
      expect(get).toHaveBeenCalledTimes(0);

      await vi.advanceTimersByTimeAsync(400);
      expect(get).toHaveBeenCalledTimes(1);
    } finally {
      vi.useRealTimers();
    }
  });

  it('skips the first SSE connection after the boot fetch and refetches on a reconnect', async () => {
    const connectionId = signal<string | null>(null);
    const get = vi.fn(() =>
      Promise.resolve({ mediaByLibrary: {}, badgeCounts: {}, pendingRequests: 0 }),
    );
    const fixture = await createFixture({ ...NON_ADMIN_NO_LIBRARIES, connectionId, countsGet: get });
    get.mockClear();

    connectionId.set('a');
    fixture.detectChanges();
    expect(get).toHaveBeenCalledTimes(0);

    connectionId.set(null);
    fixture.detectChanges();
    connectionId.set('b');
    fixture.detectChanges();
    expect(get).toHaveBeenCalledTimes(1);
  });
});

describe('LayoutComponent pairing requests', () => {
  it('prompts for every request, even two in the same tick, and drops a cancelled one', async () => {
    const pairingEvents = new Subject<SseEvent>();
    await createFixture({ ...NON_ADMIN_NO_LIBRARIES, pairingEvents });
    const toast = TestBed.inject(ToastService);
    const info = vi.spyOn(toast, 'info').mockReturnValueOnce(11).mockReturnValueOnce(12);
    const dismiss = vi.spyOn(toast, 'dismiss');
    const mine = NON_ADMIN_NO_LIBRARIES.userId;

    pairingEvents.next({ type: 'pairing.requested', userId: mine, pairingId: 'a', deviceName: 'TV' });
    pairingEvents.next({ type: 'pairing.requested', userId: mine, pairingId: 'b', deviceName: 'Phone' });
    pairingEvents.next({ type: 'pairing.requested', userId: mine + 1, pairingId: 'c', deviceName: 'Other' });
    expect(info).toHaveBeenCalledTimes(2);

    pairingEvents.next({ type: 'pairing.cancelled', userId: mine, pairingId: 'a' });
    expect(dismiss).toHaveBeenCalledExactlyOnceWith(11);
  });
});

describe('LayoutComponent signed-in device', () => {
  it('tells the account an administrator signed a device in to', async () => {
    const sseEvents = new Subject<SseEvent>();
    await createFixture({ ...NON_ADMIN_NO_LIBRARIES, sseEvents });
    const info = vi.spyOn(TestBed.inject(ToastService), 'info').mockReturnValue(1);
    const mine = NON_ADMIN_NO_LIBRARIES.userId;

    sseEvents.next({ type: 'device.signed_in', userId: mine + 1, username: 'a', deviceName: 'TV' });
    sseEvents.next({ type: 'device.signed_in', userId: mine, username: 'a', deviceName: 'TV' });
    expect(info).toHaveBeenCalledOnce();
  });
});

describe('LayoutComponent update dialog', () => {
  it('opens on every request, not only the first', async () => {
    const fixture = await createFixture(NON_ADMIN_NO_LIBRARIES);
    openUpdateModal.mockClear();
    for (const calls of [1, 2]) {
      fixture.componentInstance.openUpdateModal();
      fixture.detectChanges();
      await fixture.whenStable();
      fixture.detectChanges();
      expect(openUpdateModal).toHaveBeenCalledTimes(calls);
    }
  });
});

describe('LayoutComponent — chrome clearance', () => {
  afterEach(() => {
    nativeState.value = false;
  });

  it('reserves the same space on a hero page as anywhere else', async () => {
    const plain = (await createFixture(NATIVE_PHONE)).componentInstance.chromeTop();
    TestBed.resetTestingModule();
    const hero = (await createFixture({ ...NATIVE_PHONE, isHeroPage: true })).componentInstance.chromeTop();

    // A hero page takes the bar's height back in CSS (`body.hero-page`), which
    // NavbarService toggles synchronously. Folding it into this value instead
    // lands it a change detection late — after WebKit has laid out the cached
    // page the router just reattached, which iOS 18.7 never redoes.
    expect(hero).toBe(plain);
  });

  it('clears the bottom system bar where no dock does it', async () => {
    const phone = (await createFixture(NATIVE_PHONE)).componentInstance;
    expect(phone.chromeBottom()).toBe('calc(calc(4rem + env(safe-area-inset-bottom, 0px)) + 1rem)');
    TestBed.resetTestingModule();
    const tablet = (await createFixture({ ...NATIVE_PHONE, device: { isPhone: false, isTouch: true } })).componentInstance;
    expect(tablet.chromeBottom()).toBe('calc(env(safe-area-inset-bottom, 0px) + 1rem)');
  });

  it('adds the cast mini-bar to the bottom clearance only while playback is away', async () => {
    const here = (await createFixture(NATIVE_PHONE)).componentInstance;
    expect(here.chromeBottomTotal()).toBe(here.chromeBottom());
    TestBed.resetTestingModule();
    const away = (await createFixture({ ...NATIVE_PHONE, away: true })).componentInstance;
    expect(away.chromeBottomTotal()).toBe(`calc(${away.chromeBottom()} + 4.25rem)`);
  });

  it('counts no bar the rail docks', async () => {
    const docked = (await createFixture({ ...ADMIN_WITH_LIBRARIES, railMode: 'collapsed', away: true, audio: true })).componentInstance;
    expect(docked.chromeBottomTotal()).toBe(docked.chromeBottom());
  });

  it('adds the audio mini-bar to the bottom clearance while an item is loaded, on top of the cast one', async () => {
    const audio = (await createFixture({ ...NATIVE_PHONE, audio: true })).componentInstance;
    expect(audio.chromeBottomTotal()).toBe(`calc(${audio.chromeBottom()} + 4.25rem)`);
    TestBed.resetTestingModule();
    const both = (await createFixture({ ...NATIVE_PHONE, audio: true, away: true })).componentInstance;
    expect(both.chromeBottomTotal()).toBe(`calc(${both.chromeBottom()} + 8.5rem)`);
  });

  it('takes the audio slot from PlaybackSurface.aboveAudio, which counts a parked music session', async () => {
    const parked = (await createFixture({ ...NATIVE_PHONE, parked: true })).componentInstance;
    expect(parked.chromeBottomTotal()).toBe(`calc(${parked.chromeBottom()} + 4.25rem)`);
  });

  it('adds nothing for an idle output of another device', async () => {
    const idle = (await createFixture({ ...NATIVE_PHONE, away: true, idleOutput: true })).componentInstance;
    expect(idle.chromeBottomTotal()).toBe(idle.chromeBottom());
  });
});

describe('LayoutComponent: connection signal', () => {
  it('has the strip on TV, and leaves the chip to the rail', async () => {
    const root: HTMLElement = (await createFixture(TV_FORM_FACTOR)).nativeElement;
    expect(root.querySelector('app-connection-signal')).not.toBeNull();
    expect(root.querySelector('app-connection-chip')).toBeNull();
  });
});
