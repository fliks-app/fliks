import { homeOf, isPlayerUrl } from './core/utils/app-urls';
import { Component, ViewContainerRef, computed, effect, inject, untracked, viewChild, OnInit, OnDestroy } from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { Router, RouterOutlet } from '@angular/router';
import { Capacitor } from '@capacitor/core';
import { App as CapApp } from '@capacitor/app';
import { hasPending } from './core/services/oidc';
import { AuthService } from './core/services/auth.service';
import { PartySync } from './core/services/party/party-sync';
import { CastPartyRelayService } from './core/services/party/cast-party-relay.service';
import { CastLyricsRelayService } from './core/services/cast-lyrics-relay.service';
import { SseService } from './core/services/sse.service';
import { OffPagePlayer } from './core/services/playback/off-page-player';
import { PlaybackSurface } from './core/services/playback/playback-surface';
import { PluginUiRegistryService } from './core/plugin-ui/plugin-ui-registry.service';
import { RemoteNotificationService } from './core/services/remote-notification.service';
import { DownloadManagerService } from './core/services/download-manager.service';
import { DesktopDownloadsService } from './core/services/desktop-downloads.service';
import { AutoDownloadService } from './core/services/auto-download.service';
import { BrowserDeviceProfileService } from './core/services/browser-device-profile.service';
import { SearchShortcutService } from './core/services/search-shortcut.service';
import { TvService } from './core/services/tv.service';
import { TvSpatialNavService } from './core/services/tv-spatial-nav.service';
import { ToastContainerComponent } from './shared/components/toast-container';
import { PageScrollbarComponent } from './shared/components/page-scrollbar/page-scrollbar';
import { BackgroundComponent } from './shared/components/background/background';
import { ConfirmationModalComponent } from './shared/components/confirmation-modal';
import { ConfirmationService } from './core/services/confirmation.service';
import { FolderPickerModalComponent } from './shared/components/folder-picker-modal/folder-picker-modal';
import { SelectPickerComponent } from './shared/components/select-picker';
import { DismissableStackService } from './core/services/dismissable-stack.service';
import { NavbarService } from './core/services/navbar.service';
import { BackGestureService } from './core/services/back-gesture.service';
import { PwaAutoUpdateService } from './core/services/pwa-auto-update.service';
import { AppResumeService } from './core/services/app-resume.service';
import { OfflinePlaybackSyncService } from './core/services/offline-playback-sync.service';
import { RemoteService } from './core/services/remote.service';
import { TIZEN_MEDIA_KEYS, isBackKey } from './features/player/player-keymap';
import { TvKeyboardDeferralService } from './core/services/tv-keyboard-deferral.service';
import { installTapOutsideBlur } from './core/utils/tap-outside-blur';
import { isRootEntryRoute } from './shared/utils/view-transition';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { BlockingOverlayAction, BlockingOverlayComponent } from './shared/components/blocking-overlay/blocking-overlay';
import { ServerBootService } from './core/services/server-boot.service';
import { NetworkService } from './core/services/network.service';
import { IS_STANDALONE_BUNDLE } from './core/utils/standalone-bundle';
import { vegaShell } from './core/utils/vega-shell';
import { detectDevice } from './core/services/device.service';
import { ReportProblemDialogComponent } from './shared/components/report-problem-dialog/report-problem-dialog';
import { HomeOptionsComponent } from './features/home/home-options/home-options';
import { HomeSettingsService } from './core/services/home-settings.service';
import { ShareModalComponent } from './shared/components/share-modal/share-modal.component';
import { ShareService } from './core/services/share.service';
import { ReportProblemService } from './core/services/report-problem.service';
import { FolderPickerService } from './core/services/folder-picker.service';

@Component({
  selector: 'app-root',
  imports: [
    BackgroundComponent,
    RouterOutlet, ToastContainerComponent, PageScrollbarComponent, ConfirmationModalComponent, FolderPickerModalComponent, SelectPickerComponent,
    BlockingOverlayComponent, ReportProblemDialogComponent, ShareModalComponent, HomeOptionsComponent, TranslatePipe],
  templateUrl: './app.html',
})
export class App implements OnInit, OnDestroy {
  private readonly auth = inject(AuthService);
  protected readonly reportProblem = inject(ReportProblemService);
  protected readonly shares = inject(ShareService);
  protected readonly homeSettings = inject(HomeSettingsService);
  protected readonly folderPicker = inject(FolderPickerService);
  private readonly tvKeyboard = inject(TvKeyboardDeferralService);
  private readonly sse = inject(SseService);
  private readonly surface = inject(PlaybackSurface);
  private readonly remoteNotification = inject(RemoteNotificationService);
  /** Injected to ensure DownloadManagerService singleton is created (authEffect, nativeEffect). */
  private readonly dlManager = inject(DownloadManagerService);
  private readonly desktopDownloads = inject(DesktopDownloadsService);
  /** Injected so the auto-download reconciler runs on auth-ready (native, non-TV). */
  private readonly autoDownload = inject(AutoDownloadService);
  private readonly deviceProfile = inject(BrowserDeviceProfileService);
  /** Eagerly instantiate TvService so it can detect Android TV and set the body `tv` class. */
  private readonly tv = inject(TvService);
  /** Eagerly instantiate to bind the global D-pad handler on TV. */
  private readonly tvSpatialNav = inject(TvSpatialNavService);
  private readonly router = inject(Router);
  /** Eagerly instantiate to bind the global search shortcuts. */
  private readonly searchShortcut = inject(SearchShortcutService);
  private readonly dismissStack = inject(DismissableStackService);
  private readonly navbar = inject(NavbarService);
  private readonly backGesture = inject(BackGestureService);
  protected readonly pwaAutoUpdate = inject(PwaAutoUpdateService);
  private readonly serverBoot = inject(ServerBootService);
  protected readonly restarting = inject(NetworkService).restarting;
  /** Native keeps its downloads reachable while the server is down, as the unreachable chip does; TV has none. */
  protected readonly serverBootActions = computed<BlockingOverlayAction[]>(() =>
    this.restarting() && IS_STANDALONE_BUNDLE && detectDevice().formFactor !== 'tv'
      ? [{ label: this.translate.instant('downloads.title'), run: () => {
          this.serverBoot.dismiss();
          void this.router.navigate(['/downloads'], { state: { rootEntry: true } });
        } }]
      : []);
  private readonly appResume = inject(AppResumeService);
  /** Injected so the offline playback queue is flushed on start, not only when
   *  some page happens to instantiate the service. */
  private readonly offlineSync = inject(OfflinePlaybackSyncService);
  /** Injected so a command aimed at this device is honoured wherever the user
   *  is in the app: including the player route, which sits outside the layout. */
  private readonly remote = inject(RemoteService);
  /** Injected so party reactions reach the Chromecast from any page. */
  private readonly castPartyRelay = inject(CastPartyRelayService);
  private readonly castLyricsRelay = inject(CastLyricsRelayService);
  private readonly partySync = inject(PartySync);
  private readonly confirmation = inject(ConfirmationService);
  private readonly pluginUi = inject(PluginUiRegistryService);
  private readonly translate = inject(TranslateService);
  private readonly offPageSlot = viewChild.required('offPage', { read: ViewContainerRef });
  private readonly offPagePlayer = inject(OffPagePlayer);
  private readonly offPageMount = effect(() => this.offPagePlayer.mount(this.offPageSlot()));
  private backButtonListener?: { remove: () => Promise<void> };
  private visibilityListener?: () => void;

  /** The stream belongs to the app root: `watch/:mediaFileId` is a sibling of the layout route and would have none on a cold deep-link.
   *  An effect, since the service closes the stream on a session change and must reopen it. */
  private readonly sseBootstrap = effect(() => {
    const authenticated = this.auth.isAuthenticated();
    untracked(() => {
      if (authenticated) void this.sse.connect();
      else this.sse.close();
    });
  });
  /** A provider's sources changed: the buttons and the releases modal read them from the registry. */
  private readonly sourcesRefresh = this.sse
    .on('acquisition.sources')
    .pipe(takeUntilDestroyed())
    .subscribe(() => void this.pluginUi.load(true));
  private resumeListener?: { remove: () => Promise<void> };
  private pauseListener?: { remove: () => Promise<void> };
  private tvBackKeyListener?: (e: KeyboardEvent) => void;
  private escapeKeyListener?: (e: KeyboardEvent) => void;

  ngOnInit() {
    this.tvKeyboard.init();
    this.auth.hydrateFromServer();
    // Pre-warm device profile cache (codec probing) so it's instant when the player needs it
    this.deviceProfile.getProfile();
    // Watch for a fresher PWA build emitted by the Angular service worker
    // — when one lands, full-reload the tab so the new asset map is live.
    this.pwaAutoUpdate.init();
    this.remoteNotification.init();

    this.initInputModalityTracking();
    installTapOutsideBlur();

    // Native shells reconnect from the Capacitor resume hook below: a second reconnect would detach this device again.
    if (!Capacitor.isNativePlatform()) {
      this.visibilityListener = () => {
        if (document.visibilityState === 'visible') {
          this.sse.resume();
          void this.surface.resync();
        }
      };
      document.addEventListener('visibilitychange', this.visibilityListener);
    }

    if (Capacitor.isNativePlatform()) {
      // On <html> too: overlays are reparented under <html>, out of reach of body-scoped selectors.
      document.documentElement.classList.add('native');
      document.body.classList.add('native');

      void import('./core/plugins/web-auth.plugin').then((m) =>
        m.listenOidcCallbacks((route) => void this.router.navigateByUrl(route), hasPending, () => !!this.auth.user()),
      );

      CapApp.addListener('backButton', () => {
        this.handleBackButton();
      }).then((handle) => {
        this.backButtonListener = handle;
      });

      // iOS has no hardware back and a Capacitor app gets no interactive pop,
      // so the left-edge swipe is recognized natively and lands here.
      this.backGesture.init(() => this.handleBackButton());

      // Stamp the background-entry time so the resume handler can tell a real
      // away-spell from a momentary interruption (see AppResumeService).
      CapApp.addListener('pause', () => {
        this.appResume.markBackgrounded();
        this.surface.backgrounded();
      }).then((handle) => {
        this.pauseListener = handle;
      });

      // On return from background: reconnect SSE, and let data pages refresh
      // themselves if we were away long enough for the backend to have moved on.
      CapApp.addListener('resume', () => {
        this.sse.resume();
        void this.surface.resync();
        this.appResume.markResumed();
      }).then((handle) => {
        this.resumeListener = handle;
      });
    }

    // Escape mirrors hardware back (topmost dismissable layer, else route back), except on form controls
    // (INPUT / TEXTAREA / contentEditable / SELECT) whose native Escape is preferable.
    this.escapeKeyListener = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return;
      // Defer to the native Escape on form controls; `closest()` covers Chrome dispatching on the open <option>, `activeElement` covers <document>.
      const target = e.target as HTMLElement | null;
      const active = document.activeElement as HTMLElement | null;
      const isFormControl = (el: HTMLElement | null) =>
        !!el && (el.isContentEditable || !!el.closest('select, input, textarea'));
      if (isFormControl(target) || isFormControl(active)) return;
      e.preventDefault();
      e.stopPropagation();
      this.handleBackButton();
    };
    window.addEventListener('keydown', this.escapeKeyListener, true);

    // Smart TV "Return" key: Capacitor's `backButton` never fires on Tizen, webOS or Vega; see `isBackKey`.
    const platform = this.tv.tvPlatform();
    if (platform === 'tizen' || platform === 'webos' || platform === 'vega') {
      const handler = (e: KeyboardEvent) => {
        if (isBackKey(e)) {
          e.preventDefault();
          this.handleBackButton();
        }
      };
      this.tvBackKeyListener = handler;
      window.addEventListener('keydown', handler);
    }
    if (platform === 'tizen') {
      const input = (window as unknown as { tizen?: { tvinputdevice?: { registerKey: (k: string) => void } } }).tizen
        ?.tvinputdevice;
      for (const key of TIZEN_MEDIA_KEYS) {
        try {
          input?.registerKey(key);
        } catch {
          /* key unsupported on this firmware */
        }
      }
    }
  }

  /** Toggles `html.keyboard-modality` on keyboard / D-pad vs pointer / touch use; CSS gates `:focus-visible` on it
   *  because Safari treats an iOS long-press as focus-visible. `html.tv-host` bypasses the suppression. */
  private initInputModalityTracking(): void {
    const NAV_KEYS = new Set([
      'Tab',
      'ArrowUp',
      'ArrowDown',
      'ArrowLeft',
      'ArrowRight',
      'Enter',
      ' ',
    ]);
    let keyboardActive = false;
    const setKeyboard = (on: boolean) => {
      if (on === keyboardActive) return;
      keyboardActive = on;
      // On <html>, not <body>: overlays are reparented out of the body to
      // escape stacking contexts, so a body-scoped rule can't reach them.
      document.documentElement.classList.toggle('keyboard-modality', on);
    };
    // Capture phase: components owning these keys stopPropagation them, so a bubble listener would miss the press.
    window.addEventListener(
      'keydown',
      (e) => {
        if (NAV_KEYS.has(e.key)) setKeyboard(true);
      },
      { capture: true },
    );
    const clearOnPointer = () => setKeyboard(false);
    window.addEventListener('pointerdown', clearOnPointer, { capture: true });
    window.addEventListener('touchstart', clearOnPointer, {
      capture: true,
      passive: true,
    });
  }

  /** Hardware-back common path shared by Capacitor and Tizen; only the event source differs. */
  private handleBackButton(): void {
    // A focused <select> means its picker is open; blur it to close before route-level back.
    const active = document.activeElement as HTMLElement | null;
    if (active?.tagName === 'SELECT') {
      active.blur();
      return;
    }
    // Close the topmost bottom sheet, dialog or other dismissable layer before navigating.
    if (this.dismissStack.dismissTop()) {
      return;
    }
    // A top-level page opens the rail before exiting; deeper, the open rail hands focus back to the page.
    if (this.tv.isTv() && this.tvSpatialNav.railBack(!this.navbar.canGoBack())) return;
    // On /watch defer to the player's back handler, which replaces the URL with the detail page instead of history.back().
    if (isPlayerUrl(this.router.url)) {
      window.dispatchEvent(new CustomEvent('app:playerBack'));
      return;
    }
    const home = homeOf(this.router.url);
    // A visitor's home is the share itself: what came before it is not the app's.
    const visitorHome = home !== '/' && this.router.url.split('#')[0] === home && !this.auth.isAuthenticated();
    // Capacitor's `canGoBack` never grows for pushState SPAs, and `history.back()` is unreliable on Android's WebView; NavbarService navigates explicitly.
    if (!visitorHome && this.navbar.canGoBack()) {
      this.navbar.goBack();
      return;
    }
    // A top-level page other than home steps back to home before leaving the app; an entry screen leaves at once (home bounces back to it).
    if (this.router.url.split(/[?#]/)[0] !== home && !isRootEntryRoute(this.router.routerState.snapshot.root)) {
      void this.router.navigateByUrl(home, { state: { rootEntry: true } });
      return;
    }
    // Top level without in-app history: leave the app; Return was preventDefault'd, so ask the platform to exit.
    const platform = this.tv.tvPlatform();
    if (platform === 'tizen') {
      // Samsung certification: Return on the top-level page must ask before
      // quitting, and the popup has to be ours — no system dialog exists.
      if (this.confirmation.state()) return;
      void this.confirmation
        .confirm({
          title: this.translate.instant('app.exit_title'),
          message: this.translate.instant('app.exit_message'),
          confirmLabel: this.translate.instant('common.yes'),
          cancelLabel: this.translate.instant('common.no'),
        })
        .then((confirmed) => {
          if (!confirmed) return;
          const tizen = (window as unknown as { tizen?: { application?: { getCurrentApplication: () => { exit: () => void } } } }).tizen;
          try {
            tizen?.application?.getCurrentApplication().exit();
          } catch {
            /* exit() can throw on dev profiles — ignore */
          }
        });
    } else if (platform === 'webos') {
      const sys = (window as unknown as { webOSSystem?: { platformBack?: () => void } }).webOSSystem;
      try {
        sys?.platformBack?.();
      } catch {
        /* platformBack unavailable on some firmware — ignore */
      }
    } else if (platform === 'vega') {
      // Only the native shell can close the app; it listens for this message.
      vegaShell()?.postMessage('exit');
    }
  }

  ngOnDestroy() {
    if (this.visibilityListener) {
      document.removeEventListener('visibilitychange', this.visibilityListener);
    }
    this.backButtonListener?.remove();
    this.backGesture.destroy();
    this.resumeListener?.remove();
    this.pauseListener?.remove();
    if (this.tvBackKeyListener) {
      window.removeEventListener('keydown', this.tvBackKeyListener);
    }
    if (this.escapeKeyListener) {
      window.removeEventListener('keydown', this.escapeKeyListener, true);
    }
  }
}
