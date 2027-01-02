import {
  AfterViewInit,
  Component,
  DestroyRef,
  ElementRef,
  Injector,
  OnDestroy,
  ViewEncapsulation,
  afterNextRender,
  computed,
  effect,
  inject,
  signal,
  untracked,
  viewChild,
} from '@angular/core';
import { homeOf } from '../../core/utils/app-urls';
import { ActivatedRoute, Router, type Params } from '@angular/router';
import { Title } from '@angular/platform-browser';
import { BrandingService } from '../../core/services/branding.service';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { ToastService } from '../../core/services/toast.service';
import { StreamingApiService, PlaybackInfoResponse } from '../../core/services/api/streaming-api.service';
import { BrowserDeviceProfileService, DeviceProfile } from '../../core/services/browser-device-profile.service';
import type { PreRollItem } from '@fliks/plugin-ui';
import { SseService } from '../../core/services/sse.service';
import { RemoteService } from '../../core/services/remote.service';
import { SessionSyncService } from '../../core/services/session-sync.service';
import { backTarget } from './back-target';
import { OffPagePlayer } from '../../core/services/playback/off-page-player';
import { PlaybackSession, type PlayItem } from '../../core/services/playback/playback-session';
import { LocalPlaybackOutput } from './local-playback-output';
import { PlayerLoader, isLoadSuperseded, type LoadOp, type LoadOutcome, type ReloadRequest } from './player-loader';
import type { CastStart, PlaybackOutput, PlaybackSnapshot, VideoHandoff } from '../../core/services/playback/playback-output';
import { PickerRow } from '../../shared/remote-picker/remote-picker-list';
import { AuthService } from '../../core/services/auth.service';
import { PlaybackAccess, type PlaybackMedia } from '../../core/services/playback/playback-access';
import { CastService } from '../../core/services/cast.service';
import { DownloadManagerService } from '../../core/services/download-manager.service';
import { OfflinePlaybackSyncService } from '../../core/services/offline-playback-sync.service';
import { NetworkService } from '../../core/services/network.service';
import { DownloadCacheService, type DownloadTask, type OfflineSubtitle } from '../../core/services/download-cache.service';
import {
  CastPlayerService,
  CastAudioOption,
  buildCastAudioOptions,
} from '../../core/services/cast-player.service';
import { ServerConfigService } from '../../core/services/server-config.service';
import { NavigationHistoryService } from '../../core/services/navigation-history.service';
import { NavbarService } from '../../core/services/navbar.service';
import { PlaybackQueueService } from '../../core/services/playback-queue.service';
import { AudioPlayerService } from '../../core/services/audio-player/audio-player.service';
import { downloadResume } from './download-resume';
import { buildPlayerStats, formatAudioLabel, formatAudioParts, playbackModeOf, downloadFor, resumeAt, snapToKeyframe, videoFinished, SpriteMetadata, type CropRect, type PlaybackMode } from '../../core/utils/player.utils';
import { LoadTimeoutError, formatErrorDiagnostics, isNetworkOrAbort, type PlaybackError } from '../../core/services/playback-engine/playback-error';
import { environment } from '../../../environments/environment';
import { normalizeLangCode } from '../../core/utils/language.utils';
import {
  PlayerSettingsService,
  SUBTITLE_SIZE_MAP, SUBTITLE_COLOR_MAP, SUBTITLE_SHADOW_MAP, SUBTITLE_BG_MAP,
  type AudioStreamChoice,
} from '../../core/services/player-settings.service';
import { Capacitor, registerPlugin, type PluginListenerHandle } from '@capacitor/core';
import { App as CapApp } from '@capacitor/app';

import type { AudioTrack, PlaybackEngine, VariantTrack } from '../../core/services/playback-engine/playback-engine';
import { QoeReporter } from '../../core/services/qoe-reporter.service';
import { PlayerQoe, PlayheadWatch, frozenAfterMs, redactSecrets, type ReloadWhy } from './player-qoe';
import {
  createEngineSurface,
  preloadShakaEngine,
  releaseEngineSurface,
  showEngineSurface,
  type EngineSurfaceKind,
} from '../../core/services/playback-engine/engine-surface';
import { NativeEngine } from '../../core/services/playback-engine/native-engine';
import { DesktopEngine } from '../../core/services/playback-engine/desktop-engine';
import { directPlayMime } from '../../core/services/device-capabilities/direct-play-mime';
import { isTizenAvplayAvailable } from '../../core/services/playback-engine/tizen-avplay';
import type { NativeSidecarSubtitle } from '../../core/plugins/native-player.plugin';
import { PlayerScreen } from './player-screen';
import { ImageSize, ImageUrls } from '../../core/pipes/resolve-url.pipe';
import { PlayerStateService } from '../../core/services/player-state.service';
import { dropClearsPick, subtitleManifestRank } from '../../core/utils/subtitle-tracks';
import { isImageBasedSubtitleCodec } from '../../core/utils/subtitle-codecs';
import { TrackManagerService, SubtitleOption, type LaunchTracks, launchPickFor, streamIndexForTrack, trackForStreamIndex } from '../../core/services/track-manager.service';
import { BEST_QUALITY_ID, QualityManagerService } from '../../core/services/quality-manager.service';
import { SpeedTestService } from '../../core/services/speed-test.service';
import { DeviceService, viewTransitionsEnabled } from '../../core/services/device.service';

/** An audio entry of the menu: an engine track (or a streamInfo fallback) labelled from streamInfo. */
interface AudioOption {
  id: string;
  label: string;
  language: string;
  menuHead?: string;
  menuSub?: string;
  /** False when the device cannot decode the track: listed, but never picked. */
  supported?: boolean;
}

const RELOAD_NEGOTIATE_TIMEOUT_MS = 15_000;
/** A cold launch may wait on a transcode or a scan; a reload keeps the shorter bound. */
const LAUNCH_NEGOTIATE_TIMEOUT_MS = 30_000;
/** A seek the engine never reports landed frees the bar after this long. */
const SEEK_LOCK_CAP_MS = 30_000;
/** Nothing loads and the receiver shows no video for this long: it let go. */
const RECEIVER_GONE_MS = 3_000;

/** How a switch opens its item; without `at` the server's resume point applies, unless `noResumeLookup`. */
interface SwitchOptions {
  at?: number;
  paused?: boolean;
  tracks?: LaunchTracks;
  noResumeLookup?: boolean;
}

interface PipPlugin {
  isAvailable(): Promise<{ available: boolean }>;
  enter(): Promise<void>;
  setAutoEnter(options: { enabled: boolean }): Promise<void>;
  updatePlaybackState(options: { playing: boolean }): Promise<void>;
}
const Pip = registerPlugin<PipPlugin>('Pip');

import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../shared/icons';
import { AirPlayService } from '../../core/services/airplay.service';
import { PlayerControlsComponent } from './controls/player-controls';
import { PlayerErrorOverlayComponent } from './overlay/player-error-overlay';
import { ReportProblemService } from '../../core/services/report-problem.service';
import { problemsSupported } from '../../core/services/api/problems.service';
import { ServerVersionService } from '../../core/services/server-version.service';
import { ControlsVisibilityService } from './controls/controls-visibility';
import { type ControlsModel, outputModel } from './controls/controls-model';
import { NO_NOW_PLAYING, NowPlayingMetadataService, describeNowPlaying, mediaSessionText, type NowPlayingMetadata } from '../../core/services/playback/now-playing-metadata.service';
import { CopyFallbackController } from './copy-fallback-controller';
import { RecoveryController } from './recovery-controller';
import type { LocalCopy } from '../../core/services/download-transport/download-transport';
import { localSource, type LocalSource, type PlaybackSource, copyCovers, copyRanOut, copyReach, COPY_END_MARGIN_S } from './playback-source';
import { PlaybackHeartbeat, type HeartbeatSource } from '../../core/services/playback/playback-heartbeat';
import { WebVideoCropController } from './web-video-crop-controller';
import { EdlController } from './edl-controller';
import { KeyframeGrid } from './keyframe-grid';
import { CueController } from './cue-controller';
import { QueueController } from './queue-controller';
import { RemoteController } from './remote-controller';
import { PartySync } from '../../core/services/party/party-sync';
import { KeyboardOverlayService } from '../../core/services/keyboard-overlay.service';
import { PostureService } from '../../core/services/posture.service';
import { PartyService } from '../../core/services/party/party.service';
import { PartyApiService } from '../../core/services/api/party-api.service';
import { PartyInviteComponent } from '../party/party-invite';
import { itemIn, programmeOf } from '../../core/services/party/party-item';
import { ReactionsService } from '../../core/services/party/reactions.service';
import { PartyPanelComponent } from './party/party-panel';
import { PartyFloatersComponent } from './party/party-floaters';
import { PartyReactionDockComponent } from './party/party-reaction-dock';
import { PartyReactionSettingsComponent } from './party/party-reaction-settings';
import { PartySettingsComponent } from './party/party-settings';
import { KeyboardController } from './keyboard-controller';
import { SubtitleController } from './subtitle-controller';
import { isMutedAt, muteRangesOf } from '../../core/utils/edl-policy';
import { PlayerStatsOverlayComponent, PlayerStats } from './overlay/player-stats-overlay';
import { SubtitleSyncPanelComponent } from './overlay/subtitle-sync-panel/subtitle-sync-panel';
import { DefaultFocusDirective } from '../../shared/directives/default-focus.directive';
import { kindOf } from '../../core/media-kinds';

@Component({
  imports: [TranslatePipe, PlayerControlsComponent, PlayerStatsOverlayComponent, SubtitleSyncPanelComponent, PlayerErrorOverlayComponent, DefaultFocusDirective, PartyPanelComponent, PartyFloatersComponent, PartyReactionDockComponent, PartyReactionSettingsComponent, PartySettingsComponent, PartyInviteComponent, LucideDynamicIcon],
  templateUrl: './player.html',
  host: { '(document:fullscreenchange)': 'onFullscreenChange()' },
  providers: [ControlsVisibilityService, CopyFallbackController, WebVideoCropController, QueueController, RemoteController, SubtitleController],
  encapsulation: ViewEncapsulation.None,
  styles: [`
    .player-container {
      position: fixed;
      /* 100dvh caps the container to the visible viewport above iOS Safari's bottom URL bar; 100vh is the
         fallback for browsers without dvh (Tizen Chrome 85). */
      inset: 0;
      height: 100vh;
      height: 100dvh;
      background-color: #000;
      z-index: 100;
      overflow: hidden;
      -webkit-user-select: none;
      user-select: none;
      /* iOS WKWebView rotation fix: force GPU compositing so WebKit
         recalculates the fixed position after orientation change. */
      -webkit-transform: translateZ(0);
      animation: player-open 260ms cubic-bezier(0.2, 0, 0, 1);
    }
    /* translateZ(0) is repeated in the keyframes so the iOS compositing hint
       above survives the animation, which would otherwise replace transform. */
    @keyframes player-open {
      from {
        opacity: 0;
        transform: translateZ(0) scale(0.8);
      }
      to {
        opacity: 1;
        transform: translateZ(0) scale(1);
      }
    }
    /* Closing where view transitions are unavailable (native, TV): the player
       shrinks over the shell, since the destination page is not painted yet. */
    /* Inset by the cutout; the shadow keeps the notch area black. The --safe-* vars are zeroed: the container already clears them. */
    .player-container.avoid-notch {
      inset: env(safe-area-inset-top, 0px) env(safe-area-inset-right, 0px) env(safe-area-inset-bottom, 0px) env(safe-area-inset-left, 0px);
      height: auto;
      box-shadow: 0 0 0 100vmax #000;
      --inset-top: env(safe-area-inset-top, 0px);
      --safe-top: 0px;
      --safe-right: 0px;
      --safe-bottom: 0px;
      --safe-left: 0px;
    }
    .player-container.closing {
      animation: player-close 200ms cubic-bezier(0.4, 0, 1, 1) both;
    }
    @keyframes player-close {
      to {
        opacity: 0;
        transform: translateZ(0) scale(0.8);
      }
    }
    @media (prefers-reduced-motion: reduce) {
      .player-container {
        animation-name: player-open-fade;
      }
      @keyframes player-open-fade {
        from {
          opacity: 0;
        }
      }
      .player-container.closing {
        animation-name: player-close-fade;
      }
      @keyframes player-close-fade {
        to {
          opacity: 0;
        }
      }
    }
    .party-shell {
      position: fixed;
      inset: 0;
      z-index: 100;
      -webkit-transform: translateZ(0);
    }
    @media (prefers-reduced-motion: no-preference) {
      .party-shell.in-party > .player-container {
        transition:
          right 250ms cubic-bezier(0.2, 0, 0, 1),
          height 250ms cubic-bezier(0.2, 0, 0, 1);
      }
    }
    .party-shell[data-party-dock='right'] > .player-container {
      right: 360px;
    }
    /* Beside the side panel there is room above the keyboard: the player fits there while typing. */
    .party-shell.keyboard-open[data-party-dock='right'] > .player-container {
      height: calc(100vh - var(--keyboard-h));
      height: calc(100dvh - var(--keyboard-h));
      --safe-bottom: 0px;
    }
    .party-shell[data-party-dock='drawer'] > .player-container {
      right: 40%;
    }
    .party-shell[data-party-dock='tv'] > .player-container {
      right: 30%;
    }
    .party-shell[data-party-dock='bottom'] > .player-container {
      bottom: auto;
      height: 56.25vw;
    }
    /* Tabletop: the picture above the hinge, the controls below it. --hinge-* are viewport offsets. */
    .player-container.tabletop .player-stage {
      bottom: auto;
      height: calc(var(--hinge-top) - var(--inset-top, 0px));
    }
    /* The host spans the container so its tap zone covers the picture; the rows stack below the crease. */
    .player-container.tabletop > app-player-controls {
      position: absolute;
      inset: 0;
      display: flex;
      flex-direction: column;
      justify-content: space-between;
      padding-top: calc(var(--hinge-bottom) - var(--inset-top, 0px) + 0.5rem);
      --safe-top: 0px;
    }
    .player-container.native-player > .player-video {
      display: none !important;
    }
    .player-video {
      position: absolute;
      inset: 0;
      width: 100%;
      height: 100%;
      object-fit: contain;
      /* Override Tailwind preflight's max-width/height:auto, which leaves black bars on all four sides instead
         of letterboxing the short axis. */
      max-width: none !important;
      max-height: none !important;
    }
    /* Lift native subtitles by --cue-bottom-margin, more when controls show; toggled on the <video> itself
       because an ancestor toggle may not restyle the UA-shadow pseudo in Chromium. */
    .player-video::-webkit-media-text-track-display {
      transition: transform 200ms ease;
      transform: translateY(calc(-1 * var(--cue-bottom-margin, 0vh)));
    }
    .player-video.controls-visible::-webkit-media-text-track-display {
      transform: translateY(calc(-1 * var(--cue-bottom-margin, 0vh) - 20vh));
    }
  `],
})
export class PlayerComponent implements AfterViewInit, OnDestroy {
  protected readonly icons = icons;

  private readonly route = inject(ActivatedRoute);
  private readonly router = inject(Router);
  protected readonly sessionSync = inject(SessionSyncService);
  private readonly streamingApi = inject(StreamingApiService);
  private readonly heartbeat = inject(PlaybackHeartbeat);
  private readonly qoe = new PlayerQoe(inject(QoeReporter));
  private readonly downloadManager = inject(DownloadManagerService);
  private readonly offlineSync = inject(OfflinePlaybackSyncService);
  private readonly network = inject(NetworkService);
  private readonly dlCache = inject(DownloadCacheService);
  private readonly playbackAccess = inject(PlaybackAccess);
  /** Taken once: a player ends its session as whoever opened it, whatever the app switched to since. */
  private readonly access = this.playbackAccess.current();
  private readonly deviceProfileService = inject(BrowserDeviceProfileService);
  private readonly sseService = inject(SseService);
  readonly remoteService = inject(RemoteService);
  private readonly authService = inject(AuthService);
  readonly castService = inject(CastService);
  readonly airPlay = inject(AirPlayService);
  private detachAirPlay: () => void = () => {};
  private readonly castPlayerService = inject(CastPlayerService);
  protected readonly session = inject(PlaybackSession);
  private readonly offPage = inject(OffPagePlayer);
  private readonly pipWired = signal(false);
  /** Leaving the app auto-enters PiP only while the picture is local: a cast has nothing to shrink. */
  private readonly pipAutoEffect = effect(() => {
    if (this.pipWired()) Pip.setAutoEnter({ enabled: this.session.isLocal() && !this.offPage.active() }).catch(() => {});
  });
  private readonly serverConfig = inject(ServerConfigService);
  private readonly images = inject(ImageUrls);
  private readonly playerSettings = inject(PlayerSettingsService);
  private readonly navHistory = inject(NavigationHistoryService);
  private readonly navbar = inject(NavbarService);
  private readonly queue = inject(PlaybackQueueService);
  private readonly audioPlayer = inject(AudioPlayerService);
  private readonly translate = inject(TranslateService);
  private readonly toast = inject(ToastService);
  private readonly title = inject(Title);
  private readonly brand = inject(BrandingService);

  /** The OS media session (browser, MPRIS, SMTC, Now Playing) follows the item this route plays. */
  private readonly mediaSessionEffect = effect(() => {
    const meta = this.nowPlaying();
    if (!meta.title) return;
    untracked(() => {
      const { title, artist } = mediaSessionText(meta);
      const artwork: MediaImage[] = [];
      const art = (url: string) => this.images.resolve(url, 'medium');
      if (meta.posterUrl) artwork.push({ src: art(meta.posterUrl), sizes: '300x450', type: 'image/jpeg' });
      if (meta.fanartUrl) artwork.push({ src: art(meta.fanartUrl), sizes: '1280x720', type: 'image/jpeg' });
      if ('mediaSession' in navigator) navigator.mediaSession.metadata = new MediaMetadata({ title, artist, artwork });
      void window.fliksDesktop?.setMediaSession({ title, artist, artworkUrl: artwork[0]?.src });
    });
  });

  /** Set the tab title from the loaded media (the player route is outside the layout's title effect); keeps the
   *  previous title until the name resolves so the tab doesn't flicker. */
  private readonly tabTitleEffect = effect(() => {
    if (this.offPage.active()) return;
    const media = this.mediaTitle();
    const episode = this.episodeTitle();
    const main = episode ? (media ? `${media} - ${episode}` : episode) : media;
    if (!main) return;
    this.title.setTitle(`${main} · ${this.brand.name() ?? this.translate.instant('app.name')}`);
  });

  // New extracted services
  private readonly state = inject(PlayerStateService);
  private readonly trackManager = inject(TrackManagerService);
  private readonly qualityManager = inject(QualityManagerService);
  private readonly speedTest = inject(SpeedTestService);
  readonly device = inject(DeviceService);

  /** Reset the singleton state at field-init: effects below run before ngAfterViewInit's reset. */
  private readonly _stateReset = (this.state.reset(), null);

  /** Probes read at event time; a per-load `reset()` must not clear them. */
  private readonly _probes = (
    this.state.setEarlyEndProbe(() => this.atCopyEnd()),
    this.state.setDolbyVisionProbe(() => this.isDolbyVisionPassthrough()),
    null
  );

  private readonly videoEl = viewChild<ElementRef<HTMLVideoElement>>('videoElement');
  private readonly containerEl = viewChild<ElementRef<HTMLDivElement>>('playerContainer');
  /** Where the picture goes: the whole container, or the half above the hinge in the tabletop posture. */
  private readonly stageEl = viewChild<ElementRef<HTMLDivElement>>('stage');
  private readonly controls = viewChild(PlayerControlsComponent);
  private readonly shellEl = viewChild<ElementRef<HTMLDivElement>>('partyShell');

  /** Active engine (Shaka on web, Native on Android/iOS); Cast is driven by castPlayerService + castService. */
  private engine: PlaybackEngine | null = null;
  readonly isNativeEngine = signal(false);
  get avoidNotch(): boolean {
    return !this.device.isTv() && this.playerSettings.settings().avoidNotch;
  }
  /** AVPlay (Samsung TV HW decoder) is driving playback: same UX as a Capacitor native engine. */
  readonly isTizenEngine = signal(false);
  /** Tizen WebApp with AVPlay available; distinct from `isNative` (Capacitor) and `device.isTv()` (any TV form
   *  factor, including the browser preview). */
  readonly isTizen = isTizenAvplayAvailable();
  /** LG webOS uses a regular `<video>`, so it groups with the Shaka UX, not the transparent-plane native one. */
  readonly isWebOs = this.device.tvPlatform() === 'webos';
  /** Electron shell with embedded mpv: same transparent-overlay UX as the Capacitor native engine. */
  readonly isDesktopNative = this.device.desktopPlatform() === 'electron';
  /** The page or, on desktop, the native compositor window is fullscreen. */
  readonly fullscreen = signal(false);

  /** Template binding — true when using native (ExoPlayer/AVPlayer) engine. */
  get nativeEngine(): boolean {
    return this.isNativeEngine();
  }

  private appPauseListener: PluginListenerHandle | null = null;
  /** {@link completePostLoadSetup} runs once per mount, from the first load or its copy fallback. */
  private firstLoadSetupDone = false;
  /** True while the user is actively dragging / scrubbing the seekbar. */
  private readonly seekDragging = signal(false);
  private statsInterval: ReturnType<typeof setInterval> | null = null;
  private playheadInterval: ReturnType<typeof setInterval> | null = null;
  private subtitleStyleEl: HTMLStyleElement | null = null;
  /** Buffering right after a seek is not a stall. */
  private lastSeekAt = 0;
  /** When the last reload (quality, audio, burn-in) settled: its first segment may still be on the way. */
  private lastReloadAt = 0;
  /** Buffering right after a reload or track switch finishes is that switch settling, not a stall. */
  private qoeGraceUntil = 0;
  // Desktop mpv far-seek thresholds: forward slack above its cache end, and the back-cache window still served;
  // seeks outside the band reload at the offset.
  private readonly desktopSeekCacheSlackS = 1;
  private readonly desktopSeekBackWindowS = 15;
  // ── Template-facing signal aliases (delegate to services) ──
  readonly loading = this.state.loading;
  readonly videoStarted = this.state.videoStarted;
  readonly error = this.state.error;
  readonly paused = this.state.paused;
  readonly uiPaused = this.state.uiPaused;
  readonly autoplayBlocked = this.state.autoplayBlocked;
  readonly currentTime = this.state.currentTime;
  readonly duration = this.state.duration;
  readonly volume = this.state.volume;
  readonly muted = this.state.muted;
  readonly buffering = this.state.buffering;
  readonly bufferedEnd = this.state.bufferedEnd;
  /** A network failure can be retried once the link is back, even mid-playback. */
  protected readonly canRetry = computed(() => {
    const e = this.error();
    // A retry would play into the same broken copy.
    if (e && this.copyIsDead()) return false;
    return !this.videoStarted() || (!!e && isNetworkOrAbort(e));
  });
  /** Spinner stands in for the video until first paint, except on a refused autoplay (ready, paused: show
   *  play). */
  readonly spinnerVisible = computed(
    () =>
      !this.autoplayBlocked() &&
      !this.error() &&
      (this.loading() ||
        this.buffering() ||
        this.state.holding() ||
        // Shaka can hold a starved playhead without ever reporting `buffering`.
        this.frozenSince() > 0 ||
        !this.videoStarted()),
  );
  protected readonly waitingForNetwork = computed(() => this.state.recovering() && this.network.away());
  /** The playhead the seekbar and time label read: the output's while another device plays, else the engine's. */
  protected readonly playhead = computed(() => {
    const o = this.session.isLocal() ? null : this.session.output();
    return o ? o.position() : this.currentTime();
  });
  /** Everything the controls read of the playing output: the cast or remote output, else the engine's own signals. */
  protected readonly view = computed<ControlsModel>(() => {
    const o = this.session.isLocal() ? null : this.session.output();
    if (o) return outputModel(o, this.session.nowPlaying());
    return {
      paused: this.uiPaused(),
      spinner: this.spinnerVisible(),
      videoStarted: this.videoStarted(),
      duration: this.duration(),
      volume: this.volume(),
      muted: this.muted(),
      canSetVolume: true,
      mediaTitle: this.mediaTitle(),
      episodeTitle: this.displayEpisodeTitle(),
      logoUrl: this.nowPlaying().logoUrl,
      hasNext: this.localOutput.canPlayNext(),
      subtitles: this.subs.availableSubtitles(),
      audioTracks: this.availableAudioTracks(),
      qualities: this.availableQualities(),
      activeSubtitleId: this.subs.activeSubtitleId(),
      activeAudioTrackId: this.activeAudioTrackId(),
      activeQualityId: this.activeQualityId(),
      activeQualityLabel: this.activeQualityLabel(),
      spriteUrl: this.spriteUrl(),
      spriteMetadata: this.spriteMetadata(),
      skipCueLabelKey: this.localOutput.skipCue()?.labelKey ?? null,
      timeline: this.localOutput.timeline(),
      keyframes: this.keyframeGrid.keyframes(),
      nextCue: false,
    };
  });
  readonly playbackMode = this.state.playbackMode;
  readonly hwAccel = this.state.hwAccel;
  readonly activeQualityId = this.qualityManager.activeQualityId;
  readonly availableQualities = this.qualityManager.availableQualities;
  readonly activeResolution = this.qualityManager.activeResolution;
  /** Label of the picked quality, matching the dropdown's `q.label` (never ids like `1080p-hdr`); id until
   *  loaded. */
  readonly activeQualityLabel = computed(() => {
    const id = this.activeQualityId();
    if (id === 'auto') {
      const res = this.activeResolution();
      return res
        ? this.translate.instant('player.auto_resolution', { res })
        : this.translate.instant('player.auto');
    }
    return this.availableQualities().find((q) => q.id === id)?.label ?? id;
  });

  // Component-owned signals (not delegated)
  readonly playbackRate = signal(1);
  readonly chrome = inject(ControlsVisibilityService);
  private readonly destroyRef = inject(DestroyRef);
  /** Native and passive: a template `(mousemove)` would mark the player for a check on every move. */
  private readonly _pointerMove = afterNextRender(() => {
    const el = this.containerEl()?.nativeElement;
    if (!el) return;
    const onMove = () => this.chrome.onPointerMove();
    el.addEventListener('mousemove', onMove, { passive: true });
    this.destroyRef.onDestroy(() => el.removeEventListener('mousemove', onMove));
  });
  /** A seek still in flight pins the bar too: one slower than the hide delay
   *  would otherwise retract it before the playhead landed. */
  private readonly _chromePins = (this.chrome.configure({
    pinned: computed(
      () => this.uiPaused() || this.buffering() || this.seekDragging() || this.state.seekLocked() || !this.session.isLocal(),
    ),
  }), null);
  private readonly copyFallback = inject(CopyFallbackController);
  private readonly _copyFallbackAttach = (this.copyFallback.attach(this), null);
  protected readonly recovery = new RecoveryController({
    playhead: () => this.engine,
    isDestroyed: () => this.destroyed,
    isCasting: () => !this.session.isLocal(),
    isOnline: () => this.network.isOnline() || this.copyHasMore(),
    isNetworkAway: () => this.network.away(),
    hasMedia: () => !!this.mediaFileId,
    isPaused: () => this.paused(),
    isLoading: () => this.state.loading(),
    reloadInFlight: () => this.loader.busy(),
    resumePosition: () => this.resumePosition(),
    setRecovering: (on) => this.state.setRecovering(on),
    isAdvancing: () => this.state.advancing() && this.frozenSince() === 0,
    hasError: () => !!this.state.error(),
    isDeadEnd: () => this.copyIsDead(),
    showFailure: (f) => {
      this.pendingStartTime = this.resumePosition() || this.pendingStartTime;
      if (this.copyIsDead()) this.state.setError(this.translate.instant('player.offline_not_found'), { source: 'session' });
      else if ('engine' in f) this.state.failWithEngineError(f.engine);
      else this.state.failWith(f.thrown, { dolbyVision: this.isDolbyVisionPassthrough(), source: f.source, code: f.code });
    },
    tryFallback: (e) =>
      this.copyFallback.maybeFallback(
        { source: e.source, code: e.code, message: e.message, audioCodec: e.audioCodec },
        this.engine?.currentTime || this.state.currentTime() || 0,
      ),
    abandonReload: () => this.loader.supersede(),
    reloadSession: (pos) => this.recoverStream(pos),
    warmSession: async () => {
      await this.access.ensureStreamToken(this.mediaFileId);
      await this.prewarmCurrentStream();
    },
    beat: () => this.savePosition(),
    isHidden: () => typeof document !== 'undefined' && document.hidden,
    dropStall: () => this.qoe.dropStall(),
    closeStall: () => this.qoe.closeStall(this.activeSessionId()),
    reportRecovery: (pos, wait, error) => this.qoe.onRecovery(this.activeSessionId(), pos, wait, error),
    graceAfterReload: () => {
      this.qoeGraceUntil = Date.now() + 3_000;
    },
  });

  protected readonly queueCtl = inject(QueueController);
  private readonly _queueAttach = (this.queueCtl.attach({
    media: () => this.media,
    mediaId: () => this.mediaId,
    mediaFileId: () => this.mediaFileId,
    episodeId: () => this.episodeId,
    preRollActive: () => this.preRollActive(),
    hasEngine: () => !!this.engine,
    engineDuration: () => this.engine?.duration,
    duration: () => this.duration(),
    served: () => this.source.served,
    setBackdropUrl: (url) => this.showBackdrop(url),
    reloadForEpisode: (fileId, mediaId, episodeId) => this.reloadForEpisode(fileId, mediaId, episodeId),
    // Nothing takes the app out of Android PiP: closing would leave the origin page in the PiP window.
    close: () => { if (!this.inPipMode()) this.closePlayer(); },
  }), null);
  readonly webCrop = inject(WebVideoCropController);

  /** Not casting, and not on a pre-roll item: only then is the local playhead the one being watched. */
  private edlActive(): boolean {
    if (!this.session.isLocal()) return false;
    return !this.preRollActive() || this.mediaFileId === this.preRollMainFileId;
  }

  private readonly keyframeGrid = new KeyframeGrid((id) => this.streamingApi.getKeyframes(id));
  private readonly edl = new EdlController({
    engine: () => this.engine,
    active: () => this.edlActive(),
    duration: () => this.duration(),
    seek: (to) => this.seekInternal(to),
    end: () => {
      void this.pausePlayback();
      this.state.ended.set(true);
      if (!this.queue.autoplayNext() || !this.queueCtl.upNext()) this.queueCtl.markCurrentComplete();
    },
  });
  readonly edlRanges = this.edl.ranges;
  readonly edlNotice = this.edl.notice;
  private readonly edlAutoSkipEffect = effect(() => {
    const on = this.authService.user()?.edlAutoSkipCommercials !== false;
    untracked(() => this.edl.setAutoSkipCommercials(on));
  });
  /** Display only: the engines do the muting. */
  readonly edlMuted = computed(() => isMutedAt(this.edl.muteRanges(), this.currentTime()));
  private readonly _webCropAttach = (this.webCrop.attach(this), null);
  readonly inPipMode = signal(false);
  private readonly posture = inject(PostureService);
  /** Half-folded like a laptop: the picture above the hinge, the controls below it, shown on the fold.
   *  The party panel docked below the player already takes that lower half. */
  protected readonly tabletop = computed(() =>
    this.inPipMode() || (this.partyPanelShown() && this.party.dock() === 'bottom') ? null : this.posture.hinge(),
  );
  private readonly folded = computed(() => !!this.tabletop());
  private readonly tabletopEffect = effect(() => {
    if (this.folded()) untracked(() => this.chrome.show());
  });
  /** The party dialog to show; mounting it opens it, so its code loads only when asked for. */
  protected readonly partyDialog = signal<'party' | 'reactions' | null>(null);
  protected readonly partyPanelShown = computed(() => this.partyCtl.active() && this.party.panelOpen() && !this.inPipMode());
  readonly pipAvailable = signal(true);
  protected readonly screen = new PlayerScreen({
    native: this.serverConfig.isNative,
    landscapeOnOpen: !this.device.isTv() && this.playerSettings.get().landscapeOnOpen,
    immersiveInPortrait: () => !this.paused() && !this.chrome.visible(),
    suspended: () => this.inPipMode() || this.offPage.active(),
    casting: () => !this.session.isLocal(),
    onRotate: () => {
      if (this.isNativeEngine() && this.engine) this.applyNativeSubtitleStyle();
    },
  });
  readonly statsVisible = signal(false);
  readonly fillScreen = signal(false);
  /** Whether {@link applyVideoCrop} last handed mpv a crop; the overlay reads
   *  this instead of re-guessing from `pi`. */
  private readonly desktopCropApplied = signal(false);
  private readonly nativeCropApplied = signal(false);
  private readonly statsRefreshTick = signal(0);
  // ── Skip-intro state ──
  /** Episode-level intro marker received in playback-info (null for movies / no marker). */
  readonly introMarker = signal<{ startSeconds: number; endSeconds: number } | null>(null);
  /** Outro / end-credits marker — drives the "Épisode suivant" floating button. */
  readonly outroMarker = signal<{ startSeconds: number; endSeconds: number } | null>(null);
  /** In the credits, or the last 30 s without a marker. */
  private readonly nearEnd = computed(() => {
    const d = this.duration();
    return d > 0 && this.currentTime() >= (this.outroMarker()?.startSeconds ?? d - 30);
  });
  private readonly warmNextEffect = effect(() => this.warmNext());
  /** Warms the next item's media read (cached, in-flight shared) so the next start joins it; no session is opened. */
  warmNext(): void {
    const next = this.queueCtl.upNext();
    if (!next || !this.nearEnd() || !this.source.served) return;
    untracked(() => void this.access.media(next.mediaId, { silent: true }).catch(() => {}));
  }
  /** Embedded chapters from playback-info (MKV/MP4). */
  readonly chapters = signal<{ startSeconds: number; endSeconds: number; title?: string }[]>([]);
  /** Set after a manual seek to suppress auto-skip for a short window. */
  private autoSkipSuppressedUntil = 0;
  /** Last processed play/pause toggle; coalesces rapid taps so play()/pause() can't interleave with an MSE
   *  append. */
  private lastTogglePlayAt = 0;
  /** Coalesce window for play/pause toggles. Sized to bridge an MSE append,
   *  not human double-tap cadence. */
  private readonly togglePlayCoalesceMs = 250;
  /** Tracks last episodeId we auto-skipped for to ensure we only auto-skip once per session. */
  private autoSkipFiredForEpisode: number | null = null;

  // ── Pre-roll state ──
  /** Item on screen; the single source of truth for every pre-roll gate. */
  private readonly preRollCurrent = signal<PreRollItem | null>(null);
  readonly preRollActive = computed(() => this.preRollCurrent() !== null);
  /** Skippable unless the plugin explicitly opts out. */
  readonly preRollSkippable = computed(() => {
    const item = this.preRollCurrent();
    return !!item && item.skippable !== false;
  });
  /** Title shown by the controls while a pre-roll item plays. */
  readonly displayEpisodeTitle = computed(() => {
    const key = this.preRollCurrent()?.labelKey;
    return key ? this.translate.instant(key) : this.episodeTitle();
  });
  /** Remaining items, consumed FIFO by {@link advancePreRoll}. */
  private preRollRest: PreRollItem[] = [];
  /** File to land on once the list is exhausted. */
  private preRollMainFileId = 0;
  /** Re-entry guard: the 'ended' latch and an error can both fire in the same tick. */
  private preRollAdvancing = false;

  readonly spriteUrl = signal<string | null>(null);
  readonly spriteMetadata = signal<SpriteMetadata | null>(null);
  readonly activeAudioTrackId = signal<string | null>(null);
  readonly availableAudioTracks = signal<AudioOption[]>([]);

  /** Audio tracks from streamInfo for the Cast remote */
  readonly castAudioOptions = computed<CastAudioOption[]>(() => {
    return buildCastAudioOptions(this.currentFile()?.streamInfo?.audio, this.translate);
  });

  /** True on every standalone bundle (Capacitor + Smart TV): hides fullscreen/PiP toggles. From
   *  ServerConfigService. */
  readonly isNative = this.serverConfig.isNative;
  /** Player-close animation duration; must match the `player-close` keyframes. */
  private static readonly closeAnimationMs = 200;
  /** Set while the closing animation runs, on the platforms that play it here. */
  readonly closing = signal(false);

  private readonly keyboard = new KeyboardController({
    chrome: this.chrome,
    playhead: () => (this.elsewhere() ? this.outputPlayhead() : this.engine),
    canHideControls: () => !this.elsewhere(),
    controls: () => this.controls(),
    isTv: () => this.device.isTv(),
    canControlPlayback: () => this.party.canControl(),
    playbackRate: () => this.playbackRate(),
    onTogglePlay: () => this.onTogglePlay(),
    onSeek: (t) => this.onSeek(t),
    onToggleFullscreen: () => this.onToggleFullscreen(),
    onToggleMute: () => this.onToggleMute(),
    onTogglePip: () => this.onTogglePip(),
    toggleStats: () => this.statsVisible.set(!this.statsVisible()),
    onBack: () => this.onBack(),
    onSpeedChange: (r) => this.onSpeedChange(r),
    stepFrame: (d) => this.stepFrame(d),
    reactionsAvailable: () => this.reactionDock(),
    openReactions: () => this.openReactions(),
  });
  protected readonly subs = inject(SubtitleController);
  private readonly _subsAttach = (this.subs.attach({
    engine: () => this.engine,
    served: () => this.source.served,
    mediaId: () => this.mediaId,
    mediaFileId: () => this.mediaFileId,
    playbackMode: () => this.playbackMode(),
    readsSubtitlesAtLoad: () => this.isNative && !this.isDesktopNative,
    reloadStream: (at, why) => this.reloadStream(at, why),
  }), null);
  protected readonly remote = inject(RemoteController);
  private readonly _remoteAttach = (this.remote.attach({
    mediaFileId: () => this.mediaFileId,
    activeSessionId: () => this.activeSessionId(),
    duration: () => this.duration(),
    onTogglePlay: () => this.onTogglePlay(),
    onSeek: (t) => this.onSeek(t),
    savePosition: (force) => this.savePosition(force),
    reloadStream: () => {
      if (!this.elsewhere()) void this.reloadStream();
    },
    reopenLostSession: () => void this.recovery.recoverFromLostSession('session_lost'),
  }), null);
  protected readonly party = inject(PartyService);
  protected readonly reactions = inject(ReactionsService);
  /** The party reaction row exists: a party with reactions on, and the viewer kept the dock. */
  protected readonly reactionDock = computed(
    () => this.partyCtl.active() && this.party.reactionsEnabled() && this.reactions.enabled() && this.reactions.dock(),
  );
  protected readonly keyboardOverlay = inject(KeyboardOverlayService);
  protected readonly partyCtl = inject(PartySync);
  private readonly partyApi = inject(PartyApiService);
  protected readonly invite = viewChild(PartyInviteComponent);

  /** A solo, local, real item (no pre-roll, no download) the host may turn into a party. */
  protected canStartParty(): boolean {
    return !this.partyCtl.active() && this.partyApi.canCreate() && this.session.isLocal() && !this.preRollActive() && this.source.served && !!this.mediaFileId && !!this.mediaId;
  }

  protected async startParty(): Promise<void> {
    const current = { mediaId: this.mediaId, mediaFileId: this.mediaFileId, ...(this.episodeId != null && { episodeId: this.episodeId }) };
    const dto = await this.party.startHere(this.mediaTitle(), programmeOf(this.queue.items(), current), itemIn(current), this.currentTime());
    // The dialog mounts with the party: open it once rendered.
    if (dto) afterNextRender(() => this.invite()?.open(), { injector: this.injector });
  }

  private readonly detachParty = this.partyCtl.attach({
    engine: () => this.engine,
    urlPartyId: () => +this.route.snapshot.queryParams['party'] || 0,
    openItem: (item) => this.queueCtl.openPartyItem(item),
    showControls: () => this.chrome.show(),
    releasePlayback: () => {
      if (!this.loadedPaused) return;
      this.loadedPaused = false;
      // Before the post-load step it plays by itself; after it, nothing else will.
      if (this.postLoadDone) void this.engine?.play().catch(() => this.autoplayBlocked.set(true));
    },
    onBack: () => this.closePlayer(),
  });

  // Sync play/pause state to PiP action button
  private readonly pipPlaybackEffect = effect(() => {
    if (!this.isNative) return;
    Pip.updatePlaybackState({ playing: !this.uiPaused() }).catch(() => {});
  });

  /** Re-apply native subtitle style on controls show/hide so the bottom-margin
      bump kicks in. Browser playback uses CSS instead — see styles below. */
  private readonly subtitleControlsMarginEffect = effect(() => {
    this.nativeSubtitleBottomBump();
    // webOS drives the DOM subtitle overlay but reports isNativeEngine=false, so it needs an explicit branch or
    // the margin never settles on controls hide.
    if ((this.isNativeEngine() || this.isWebOs) && this.engine) {
      this.applyNativeSubtitleStyle();
    }
  });

  /** Mirror fill-screen onto engines painting outside the <video> (ExoPlayer/AVPlayer); duck-typed like the
   *  subtitle style. */
  private readonly fillScreenEffect = effect(() => {
    const fill = this.fillScreen();
    const engine = this.engine as NativeEngine | null;
    if (engine && typeof engine.setFillScreen === 'function') {
      engine.setFillScreen(fill);
    }
    // contain ↔ cover changes the crop's fit math too.
    this.applyVideoCrop();
  });

  /** Push subtitle appearance to the active renderer on settings change. Untracked: the chrome.visible margin
   *  bump is owned by the effect above. */
  private readonly subtitleAppearanceEffect = effect(() => {
    this.playerSettings.settings();
    untracked(() => {
      this.applySubtitleStyle();
      if ((this.isNativeEngine() || this.isWebOs) && this.engine) {
        this.applyNativeSubtitleStyle();
      }
    });
  });

  // Media info
  /** The item this route plays, set in one place: what reads its ids or record re-runs when it changes. */
  private readonly current = signal<{ fileId: number; mediaId: number; episodeId: number | undefined; media: PlaybackMedia | null }>({
    fileId: 0,
    mediaId: 0,
    episodeId: undefined,
    media: null,
  });
  private get mediaFileId(): number {
    return this.current().fileId;
  }
  private get mediaId(): number {
    return this.current().mediaId;
  }
  private get episodeId(): number | undefined {
    return this.current().episodeId;
  }
  private get media(): PlaybackMedia | null {
    return this.current().media;
  }
  private setItem(patch: Partial<ReturnType<typeof this.current>>): void {
    this.current.update((c) => ({ ...c, ...patch }));
  }
  private readonly reports = inject(ReportProblemService);

  private readonly serverVersion = inject(ServerVersionService);

  protected get reportable(): boolean {
    return this.access.allows().library && this.source.served && this.mediaId > 0 && problemsSupported(this.serverVersion);
  }

  /** From the error panel the kind is locked to `playback`; from the menu the user picks it. */
  protected onReport(kind?: 'playback'): void {
    this.reports.open({
      mediaId: this.mediaId,
      title: this.media?.title ?? '',
      ...(kind ? { kind, locked: true } : {}),
      ...(this.episodeId != null ? { itemId: this.episodeId } : {}),
      ...(this.episodeTitle() ? { scopeLabel: this.episodeTitle() } : {}),
      mediaFileId: this.mediaFileId,
    });
  }
  /** The server's side of {@link source}. */
  private readonly stream: PlaybackSource = {
    served: true,
    info: () => this.loader.info(),
    audioStreams: () => this.currentFile()?.streamInfo?.audio ?? [],
    subtitles: () => this.itemSubtitles(),
    sidecars: () => this.directPlaySidecars(),
    previews: async () => ({
      sheet: this.streamingApi.getThumbnailSpriteUrl(this.mediaFileId),
      metadata: this.streamingApi.getThumbnailMetadataUrl(this.mediaFileId),
    }),
  };
  private source: PlaybackSource = this.stream;

  /** The title's original language (TMDB, ISO 639-1) — drives the `original`
   *  audio-selection mode. */
  private get originalLanguage(): string | null {
    return this.media?.metadata?.originalLanguage ?? null;
  }

  /** The playing file's record from `media.files`, looked up by `mediaFileId`. */
  private currentFile() {
    return this.media?.files?.find((f) => f.id === this.mediaFileId);
  }

  /** The audio the viewer should hear (index into `streamInfo.audio`): every load path configures from it, and
   *  the engine's track is reconciled to it, never the reverse. */
  private activeAudioStreamIndex: number | undefined;
  /** The picks made before pressing play; held until the file they were made on has opened. */
  private launchTracks: LaunchTracks | null = null;
  /** Track id of a switch asked of the engine and not yet seen in its reports. */
  private audioSwitchPending: string | null = null;
  /** Bumped by every audio switch: an older one that settles late must not touch the UI. */
  private audioRequest = 0;
  private audioTracksTimer: ReturnType<typeof setTimeout> | null = null;
  /** The playing file's subtitle list, fetched once: the native engine needs the
   *  sidecars before load(), the picker after it. */
  private subtitleFetch: { fileId: number; list: Promise<SubtitleOption[]> } | null = null;

  /** Files an AirPlay receiver refused in HDR: renegotiated SDR from then on. */
  private readonly sdrFallbackFileIds = new Set<number>();

  /** `deviceProfileService.getProfile()` without DirectPlay, with `rejectCopy` forced or failed audio codecs dropped
   *  when {@link CopyFallbackController} flagged the file, and HDR off once an AirPlay receiver refused it. */
  private deviceProfileFor(mediaFileId: number, passthrough = true): DeviceProfile {
    let profile = this.deviceProfileService.getProfile({ passthrough });
    if (this.copyFallback.shouldForceRemux(mediaFileId)) {
      profile = { ...profile, supportsDirectPlay: false };
    }
    if (this.copyFallback.shouldForceRejectCopy(mediaFileId)) {
      profile = { ...profile, rejectCopy: true };
    }
    const badAudio = this.copyFallback.rejectedAudioCodecs(mediaFileId);
    if (badAudio.size) {
      profile = {
        ...profile,
        directPlayProfiles: profile.directPlayProfiles.map((p) => ({
          ...p,
          audioCodecs: p.audioCodecs.filter((c) => !badAudio.has(c.toLowerCase())),
        })),
      };
    }
    if (this.sdrFallbackFileIds.has(mediaFileId)) {
      profile = { ...profile, supportsHdr: false, supportsDolbyVision: false, dolbyVisionProfiles: undefined };
    }
    return profile;
  }

  // ── CopyFallbackHost (see copy-fallback-controller.ts) ──
  isDestroyed(): boolean {
    return this.destroyed;
  }
  currentSid(): string | undefined {
    return this.loader.sessionId();
  }
  currentMediaFileId(): number {
    return this.mediaFileId;
  }
  hasServerFeature(feature: string): boolean {
    return this.access.hasFeature(feature);
  }
  fail(e: unknown): void {
    this.recovery.fail({ thrown: e });
  }

  private readonly nowPlayingMeta = inject(NowPlayingMetadataService);
  /** Display metadata of the item this route plays: the one place the header, logo and backdrop read. */
  protected readonly nowPlaying = signal<NowPlayingMetadata>(NO_NOW_PLAYING);
  readonly mediaTitle = computed(() => this.nowPlaying().title);
  readonly episodeTitle = computed(() => this.nowPlaying().episodeLabel);
  readonly fanartUrl = computed(() => this.backdrop(this.nowPlaying().backdropUrl, 'full'));
  /** The route's own backdrop, else the one of what another output plays. */
  protected readonly backdropUrl = computed(() => {
    const url = this.session.nowPlaying()?.backdropUrl;
    return this.fanartUrl() ?? this.backdrop(url, 'full');
  });

  private backdrop(url: string | null | undefined, size: ImageSize): string | null {
    return url ? this.images.resolve(url, size) : null;
  }

  /** Shows `meta`; a backdrop it lacks keeps the one already painted. */
  private showNowPlaying(meta: NowPlayingMetadata): void {
    this.nowPlaying.update((cur) => ({ ...meta, backdropUrl: meta.backdropUrl ?? cur.backdropUrl }));
  }

  private showBackdrop(backdropUrl: string): void {
    this.nowPlaying.update((cur) => ({ ...cur, backdropUrl }));
  }

  /** The metadata of `media`, loaded by this route, for the item it plays. */
  private applyMedia(media: PlaybackMedia): void {
    this.nowPlayingMeta.prime(media);
    this.showNowPlaying(describeNowPlaying(media, this.episodeId));
  }
  /** The backdrop fades in once decoded, not on insertion. */
  protected readonly backdropLoaded = signal<string | null>(null);

  /** Low-quality `fanartUrl` for the backdrop LQIP layer. */
  readonly fanartThumbUrl = computed(() => this.backdrop(this.nowPlaying().backdropUrl, 'thumb'));
  protected readonly loader = new PlayerLoader({
    stopSession: (sid) => void this.streamingApi.stopSession(sid, this.access).catch(() => {}),
    canReplace: () => this.access.hasFeature('sessionReplaces'),
    discardEngine: (engine, releaseSurface) => this.discardEngine(engine, releaseSurface),
    ended: (kind) => {
      if (kind === 'launch') return;
      this.qoeGraceUntil = Date.now() + 3_000;
      if (kind === 'reload') this.lastReloadAt = Date.now();
    },
  });

  private discardEngine(engine: PlaybackEngine, releaseSurface: boolean): void {
    if (releaseSurface) {
      releaseEngineSurface();
      const video = this.videoEl()?.nativeElement;
      if (video) video.style.display = '';
    }
    void engine.destroy().catch(() => {});
  }

  /** Last URL handed to the engine's load(), surfaced (token-redacted) in the
   *  error diagnostics so a failed open shows which endpoint/format was tried. */
  private lastStreamUrl = '';

  /** Live-session id for the next stream request: the one the output in effect holds. */
  private activeSessionId(): string | undefined {
    return this.currentOutput().sessionId();
  }

  /** The output in effect; this device's own while detached, as at teardown. */
  private currentOutput(): PlaybackOutput {
    return this.session.output() ?? this.localOutput;
  }

  readonly playerStats = computed<PlayerStats | null>(() => {
    if (!this.statsVisible()) return null;

    // currentTime() is deliberately not read (~4Hz, unused): the stats panel refreshes off statsRefreshTick
    // (1Hz). Read here so an engine-level track switch (no playback-info refetch) reruns this.
    const quality = this.activeQualityId();
    void this.statsRefreshTick();
    const activeAudioTrackId = this.activeAudioTrackId();
    const availableAudioTracks = this.availableAudioTracks();
    const activeVariantOriginalVideoId = this.getActiveVariant()?.originalVideoId ?? null;

    return buildPlayerStats({
      quality,
      pi: this.loader.info(),
      engineStats: this.engine?.getStats(),
      hwAccel: this.hwAccel(),
      lastStreamUrl: this.source.served ? this.lastStreamUrl : '',
      activeVariantOriginalVideoId,
      availableQualities: this.qualityManager.availableQualities(),
      resolutionLabel: (w, h) => this.qualityManager.resolutionLabel(w, h),
      transcodeTierFromVariantHeight: (h, w) => this.qualityManager.transcodeTierFromVariantHeight(h, w),
      translate: this.translate,
      sourceVideoStream: this.currentFile()?.streamInfo?.video?.[0],
      cropAppliedByPlayer: this.isDesktopNative
        ? this.desktopCropApplied()
        : this.isNativeEngine()
          ? this.nativeCropApplied()
          : this.webCrop.videoCropStyle() != null,
      isDesktopNative: this.isDesktopNative,
      // iOS PiP (AVPictureInPicture) renders the full frame, bypassing the crop;
      // Android PiP keeps the same view hierarchy, so the crop still applies.
      pipOrFullscreenActive:
        this.isPipOrNativeFullscreen() ||
        (this.isNativeEngine() && this.inPipMode() && Capacitor.getPlatform() === 'ios'),
      activeAudioTrackId,
      availableAudioTracks,
      activeAudioStreamIndex: this.activeAudioStreamIndex,
      sourceAudioStreams: this.currentFile()?.streamInfo?.audio,
    });
  });

  /** PiP or iOS native fullscreen paint the decoded frame, bypassing the CSS crop. */
  private isPipOrNativeFullscreen(): boolean {
    const video = this.videoEl()?.nativeElement as
      | (HTMLVideoElement & { webkitDisplayingFullscreen?: boolean })
      | undefined;
    return !!video && (document.pictureInPictureElement === video || !!video.webkitDisplayingFullscreen);
  }

  // ── Lifecycle ──

  /** Offline launch on the engine this shell plays local files with. */
  private async launchOffline(op: LoadOp, localUrl: string, from: () => number | undefined): Promise<void> {
    if (this.isDesktopNative) {
      // Desktop: the original container lives on disk; mpv plays it back
      // offline (file://) with full codec coverage + embedded tracks.
      await this.createDesktopEngine(op);
      this.applyVideoCrop();
      await op.wait(this.prepareLoad());
      await op.load(this.engine!, localUrl, from());
    } else if (this.isNative) {
      // Android: ExoPlayer with CacheDataSource (offline HLS from cache)
      await this.createNativeEngine(op);
      this.applyNativeSubtitleStyle();
      this.applyVideoCrop();

      await op.wait(this.prepareLoad());
      await op.load(this.engine!, localUrl, from(), 'application/x-mpegURL');
    } else {
      // Web: Shaka offline URI ("offline:123") — IndexedDB-backed
      await this.createShakaEngine(op);
      this.applyVideoCrop();
      await op.wait(this.prepareLoad());
      await op.load(this.engine!, localUrl, from());
    }
  }

  /** Tizen (AVPlay) and webOS (LG native <video>) share one shape: HW decoder, DOM subtitle overlay,
   *  streamInfo audio fallback, no Shaka/MSE. Only the engine instance differs. */
  private async launchTv(op: LoadOp, startTime: number | undefined): Promise<void> {
    if (this.isWebOs) {
      await this.createWebOsEngine(op);
    } else {
      await this.createTizenEngine(op);
      this.applyVideoCrop();
    }
    this.applyNativeSubtitleStyle();

    // Fetched in parallel with engine load; AVPlay's `setExternalSubtitlePath` needs READY/PLAYING, so
    // the active subtitle is attached after prepareAsync resolves.
    const tvSubsPromise = this.itemSubtitles();

    // Auth rides in the URL query (?token=); the Bearer header is for
    // AVPlay/ExoPlayer only — the webOS <video> ignores it.
    const token =
      this.access.tokenFor(this.mediaFileId);
    const headers = token ? { Authorization: `Bearer ${token}` } : undefined;

    const { url: tizenUrl, mimeType: tizenMimeType } = this.buildPlayUrl({
      startTime,
    });
    await op.wait(this.prepareLoad());
    await op.load(this.engine!, tizenUrl, startTime, tizenMimeType, headers);

    // Expose to the picker only: auto-pick runs once for all engines in `autoSelectSubtitle` below (it
    // handles visibility and burn-in).
    const subs = await op.wait(tvSubsPromise);
    this.subs.availableSubtitles.set(subs);
  }

  /** Android ExoPlayer / desktop mpv launch. */
  private async launchNative(op: LoadOp, startTime: number | undefined, mode: PlaybackMode): Promise<void> {
    // Subtitles arrive as HLS SUBTITLES renditions, so load() doesn't depend on this fetch; resolved
    // after load() like the Shaka path, as awaiting it first delays the first frame.
    void this.itemSubtitles();

    if (this.isDesktopNative) await this.createDesktopEngine(op);
    else await this.createNativeEngine(op);

    this.applyNativeSubtitleStyle();

    if (this.isDesktopNative) this.applyVideoCrop();

    if (this.engine instanceof NativeEngine) this.applyVideoCrop();

    const token =
      this.access.tokenFor(this.mediaFileId);
    const headers = token ? { Authorization: `Bearer ${token}` } : undefined;

    // Pin the quality constraint before load so ExoPlayer can't pick 4K on a phone (A/V desync): `auto`
    // leaves ABR free, `original` pins source dimensions, a specific rung pins its width/height.
    if (mode !== 'direct' && this.engine instanceof NativeEngine) {
      const savedQualityId = this.activeQualityId();
      if (savedQualityId !== 'auto') {
        let w: number;
        let h: number;
        if (savedQualityId === 'original') {
          w = this.loader.info()?.source?.width ?? 3840;
          h = this.loader.info()?.source?.height ?? 2160;
        } else {
          const rung = this.qualityManager.availableQualities().find(q => q.id === savedQualityId);
          w = rung?.width ?? 1920;
          h = rung?.height ?? 1080;
        }
        this.engine.selectVariantTrack({ width: w, height: h });
      }
    }
    await op.wait(this.prepareLoad());
    const { url: nativeUrl, mimeType: nativeMimeType } = this.buildPlayUrl({
      startTime,
    });
    await op.load(this.engine!, nativeUrl, startTime, nativeMimeType, headers);
  }

  /** Web launch: Shaka with the saved-quality ABR setup and long retry windows for slow segment waits. */
  private async launchShaka(op: LoadOp, startTime: number | undefined, mode: PlaybackMode): Promise<void> {
    await this.createShakaEngine(op);
    this.applyVideoCrop();

    // Start subtitle loading in parallel with engine.load (Shaka doesn't need them upfront)
    void this.itemSubtitles();

    if (mode !== 'direct') {
      const savedQualityId = this.activeQualityId();
      if (savedQualityId === 'auto') {
        this.qualityManager.selectQuality(
          { id: 'auto', label: 'Auto', height: 0 },
          this.engine, mode, true,
        );
      }

      // A saved quality disables ABR; the backend serves a single-variant master, so there's one track
      // anyway.
      this.engine!.configure?.({
        abr: {
          enabled: savedQualityId === 'auto',
          defaultBandwidthEstimate: this.qualityManager.startBandwidthEstimate(),
        },
        streaming: {
          retryParameters: { maxAttempts: 5, baseDelay: 1000 },
          // 0 opts out of Shaka's disableStream: never silently switch
          // language/quality away from what the user picked.
          maxDisabledTime: 0,
        },
        manifest: {
          retryParameters: { maxAttempts: 5, baseDelay: 1000 },
        },
      });
    }

    // `buildPlayUrl` threads `startTime` into HLS URLs (backend pre-spawns FFmpeg at the offset); direct
    // play gets the explicit `video/mp4` mimeType for Shaka.
    const { url: shakaUrl, mimeType: shakaMimeType } = this.buildPlayUrl({
      startTime,
    });
    await op.wait(this.prepareLoad());
    await op.load(this.engine!, shakaUrl, startTime, shakaMimeType);
  }

  async ngAfterViewInit() {
    void this.audioPlayer.close();
    this.session.beginRoute();
    this.state.reset();
    this.qoe.reset();
    this.recovery.clearEpisode();
    this.firstLoadSetupDone = false;

    this.enterScreen();

    this.webCrop.init();
    const video = this.videoEl()?.nativeElement;
    if (video) this.detachAirPlay = this.airPlay.attachVideo(video);

    // Eager backdrop from router state, set before any await so the loading screen renders on the first tick.
    const navState = (this.router.getCurrentNavigation()?.extras?.state ?? history.state) as { backdropUrl?: string | null; tracks?: LaunchTracks | null; paused?: boolean } | null;
    const launchPaused = navState?.paused ?? false;
    this.launchTracks = navState?.tracks ?? null;
    if (navState?.backdropUrl) this.showBackdrop(navState.backdropUrl);

    const qp = this.route.snapshot.queryParams;
    this.setItem({
      fileId: +this.route.snapshot.params['mediaFileId'],
      mediaId: qp['mediaId'] ? +qp['mediaId'] : 0,
      episodeId: qp['episodeId'] ? +qp['episodeId'] : undefined,
    });
    const resumeTime = 't' in qp ? +qp['t'] : undefined;

    const playlistId = qp['playlistId'] ? +qp['playlistId'] : undefined;
    const partyId = qp['party'] ? +qp['party'] : undefined;
    this.queue.open({ mediaId: this.mediaId, episodeId: this.episodeId }, { playlistId, partyId });

    this.registerListeners();
    await this.session.rejoinCast();
    if (this.destroyed) return;
    // A bookmarked or typed /watch/<fileId> names no media.
    if (!this.mediaId) {
      const owner = await this.access.fileOwner(this.mediaFileId).catch(() => null);
      if (this.destroyed || this.loader.aborted()) return;
      if (owner) this.setItem({ mediaId: owner.mediaId, episodeId: owner.episodeId ?? undefined });
    }
    if (this.session.isLocal()) {
      this.attachLocalOutput();
      const completed = await this.openLocal({ position: resumeTime, paused: launchPaused, tracks: this.launchTracks }, 'launch');
      if (!completed || this.destroyed) return;
    } else {
      await this.openOnOutput(resumeTime ?? this.access.startAt(this.mediaId, this.episodeId), launchPaused);
      this.state.loading.set(false);
      if (this.destroyed) return;
      this.loadMediaAside();
      // A pending take-back starts the one local launch from here, at the output's position.
      this.attachLocalOutput();
    }
    this.outputFollowing = true;
  }

  private attachLocalOutput(): void {
    this.detachLocalOutput = this.session.attachLocal(this.localOutput);
  }

  /** Opens the local engine on the route's item, at `resumeTime` when given; false when the launch did not run to its end. */
  private async startLocal(resumeTime: number | undefined, kind: 'launch' | 'resume'): Promise<boolean> {
    // The chunk downloads during the start requests; createShakaEngine awaits the same import.
    if (!this.isTizen && !this.isWebOs && !this.isDesktopNative && !this.isNative) preloadShakaEngine();
    return (await this.loader.run(kind, (op) => this.launch(op, resumeTime))) ?? false;
  }

  /** The launch body: every await is `op.wait`, so a leave or a newer launch stops it where it stands. */
  private async launch(op: LoadOp, resumeTime: number | undefined): Promise<boolean> {
    const qp = this.route.snapshot.queryParams;
    this.setupOwed = null;
    // Hoisted so the catch can anchor a remux fallback at the resume point.
    let startTime: number | undefined = resumeTime ?? undefined;

    try {
      // A finished download plays locally whatever the connectivity; `offline=1` (downloads page) insists on it.
      const forced = qp['offline'] === '1';
      const download = this.deviceDownload(this.mediaFileId, !forced && !this.session.isLocal());
      const copy = download ? await op.wait(this.downloadManager.localSource(download)) : null;
      if (forced && !copy) {
        this.state.setError(this.translate.instant('player.offline_not_found'), {
          source: 'session',
        });
        return false;
      }
      let local = copy ? this.deviceSource(copy, download) : null;
      const resume =
        startTime === undefined && local && this.mediaId
          ? downloadResume(
              this.offlineSync.resumePositionFor(this.mediaId, this.episodeId),
              this.network.isOnline()
                ? this.access.readPosition(this.mediaId, this.episodeId)
                : undefined,
            )
          : undefined;
      // An unfinished copy that stops short of the start leaves it to the stream; offline there is nothing else.
      const startsAt = resume?.at() ?? resumeTime;
      if (local && this.network.isOnline() && !copyCovers(local, startsAt ?? 0)) {
        local = null;
        resumeTime = startTime = startsAt;
      }
      this.source = local ?? this.stream;

      if (startTime === undefined && !local) resumeTime = startTime = this.access.startAt(this.mediaId, this.episodeId);

      // Minted in parallel with the other loads (time-to-first-frame critical path); awaited before headers are
      // built.
      const streamTokenPromise = local ? null : this.requireStreamToken();
      streamTokenPromise?.catch(() => {});
      // None needs the device probe: media, subtitle list and the EDL negotiatePlayback reads run alongside it.
      const mediaPromise = this.mediaId && !local ? this.access.media(this.mediaId, { silent: true }) : null;
      mediaPromise?.catch(() => {});
      if (mediaPromise) void this.itemSubtitles(mediaPromise);
      if (!local) void this.hasMuteRanges(this.mediaFileId);

      // playback-info runs once the media is known: its audio index picks the DEFAULT rendition, and
      // startQuality/startAt let the backend pre-spawn ffmpeg.
      await op.wait(this.deviceProfileService.whenDesktopProbed());
      // The service is app-scoped: without this the request would carry the
      // previous media's rung instead of the user's saved one.
      this.qualityManager.restorePreference();
      let playbackInfoPromise: Promise<PlaybackInfoResponse> | null = null;
      const requestPlaybackInfo = () => {
        if (local || playbackInfoPromise) return;
        // The launch failure path shows the server's reason on its error card.
        playbackInfoPromise = op.negotiate((replaces) =>
          this.negotiatePlayback(resumeTime, {}, {
            skipErrorToast: true,
            preRollFirst: this.preRollMayRun(resumeTime),
            timeoutMs: LAUNCH_NEGOTIATE_TIMEOUT_MS,
            replaces,
          }),
        );
        playbackInfoPromise.catch(() => {});
      };

      // No stopSessions here — getOrCreateSession handles stale sessions naturally
      if (mediaPromise) {
        const media = await op.wait(mediaPromise);
        this.setItem({ media });
        this.resolveAudioTarget();
        await op.wait(this.planSubtitleDelivery());
        requestPlaybackInfo();

        this.applyMedia(media);

        const file = media.files?.find((f: any) => f.id === this.mediaFileId);
        this.queueCtl.itemStarted();

        // Use duration from streamInfo (reliable, from ffprobe)
        const si = file?.streamInfo as any;
        const knownDuration = si?.durationSeconds;
        if (knownDuration && knownDuration > 0) {
          this.state.duration.set(knownDuration);
        }
      }

      const requested = startTime;
      const point = () => (local && resume ? resume.at() : requested);
      startTime = point();
      this.pendingStartTime = startTime ?? 0;

      if (local) {
        this.applyOfflineHeader(local.task);
        this.queueCtl.itemStarted();
        this.loadMediaAside();
        this.adoptLocalSource(local);
        this.resolveAudioTarget();

        const from = () => {
          const end = local!.playableUntilS;
          const asked = point();
          startTime = this.edlStartTime(
            asked === undefined || end === undefined ? asked : Math.max(0, Math.min(asked, end - 2 * COPY_END_MARGIN_S)),
          );
          this.pendingStartTime = startTime ?? 0;
          return startTime;
        };
        await this.launchOffline(op, local.url, from);
        this.copyRun = { from: startTime ?? 0, played: false, back: false };
        if (resume) {
          op.after(async () => {
            const newer = await resume.late();
            if (newer === undefined || op.stale() || this.state.videoStarted()) return;
            const at = this.edlStartTime(newer) ?? 0;
            if (Math.abs(at - (startTime ?? 0)) <= 2) return;
            if (this.sourceChangesAt(at)) this.seekInternal(at);
            else await this.engine?.seek(at);
          });
        }
      } else {
        // Await playback-info (kicked off in parallel with media load above)
        requestPlaybackInfo();
        const answered = await playbackInfoPromise!;
        startTime ??= answered.startAtSeconds || undefined;
        this.pendingStartTime = startTime ?? 0;
        await this.maybeStartPreRoll(op, startTime);
        // No item played (every one failed to negotiate): the film opens now, the way a plugin-free launch does.
        if (answered.deferred && !this.preRollActive()) {
          await op.negotiate((replaces) =>
            this.negotiatePlayback(resumeTime, {}, { skipErrorToast: true, timeoutMs: LAUNCH_NEGOTIATE_TIMEOUT_MS, replaces }),
          );
        }
        const pi = this.loader.info()!;

        // Mode, options + the rung the backend locked in, BEFORE load
        this.adoptPlaybackInfo(pi);
        startTime = this.edlStartTime(startTime);

        const mode = this.playbackMode();

        // Cache the file's stream JWT before building URLs and Bearer headers: ExoPlayer/AVPlay/Shaka bake auth at
        // load() and the 1h access token would expire mid-film. A pre-roll swapped the file since the mint.
        if (streamTokenPromise) {
          await op.wait(streamTokenPromise);
          await op.wait(this.requireStreamToken());
        }

        if (this.abrReadsSeed(mode)) await this.measureSpeed(op);

        // Native (Capacitor) uses the platform player, Samsung Tizen uses AVPlay (Shaka's MSE chokes on Tizen
        // 6.5: EAC3 claims support but `addSourceBuffer` throws); web keeps Shaka.
        if (this.isTizen || this.isWebOs) {
          await this.launchTv(op, startTime);
        } else if (this.isDesktopNative || this.isNative) {
          await this.launchNative(op, startTime, mode);
        } else {
          await this.launchShaka(op, startTime, mode);
        }
      }

      op.check();
      this.qualityManager.applyQualityPreferenceAfterLoad(this.engine, this.playbackMode());
      this.firstLoadSetupDone = true;
      await this.completePostLoadSetup();

    } catch (e: any) {
      if (op.stale()) {
        this.discardUnfinishedEngine();
        return false;
      }
      console.error('[Player] Init error:', e?.code, e?.category, e?.data, e);
      const recovered = () => {
        if (this.firstLoadSetupDone) return;
        this.firstLoadSetupDone = true;
        return this.completePostLoadSetup();
      };
      if (e instanceof LoadTimeoutError) {
        this.retryAfterLoadTimeout(op, () => recovered());
      } else if (!this.fallBackFromRemuxOnLoadError(e, startTime ?? 0, recovered)) {
        this.state.failWith(e, { dolbyVision: this.isDolbyVisionPassthrough() });
        // preRollAdvanceEffect handles a pre-roll failure; this teardown would null the engine it needs.
        if (!this.preRollActive()) {
          // TV/native engines leave their surface parked over the error overlay
          // if they die during load(): tear it down so the card is visible.
          if ((this.isTizenEngine() || this.isDesktopNative || this.isNativeEngine()) && this.engine) {
            releaseEngineSurface();
            const video = this.videoEl()?.nativeElement;
            if (video) video.style.display = '';
            try {
              await this.engine.destroy();
            } catch {
              /* engine state may already be torn down - fine */
            }
            this.engine = null;
            this.isTizenEngine.set(false);
            this.isNativeEngine.set(false);
          }
        }
      }
    } finally {
      if (!op.stale()) this.state.loading.set(false);
    }
    return true;
  }

  /** A launch that ended before its first load settled leaves no engine behind: a take-back reopens through `startLocal`. */
  private discardUnfinishedEngine(): void {
    const engine = this.engine;
    if (!engine || this.postLoadDone) return;
    this.engine = null;
    this.isTizenEngine.set(false);
    this.isNativeEngine.set(false);
    this.discardEngine(engine, !this.loader.busy());
  }

  private registerListeners(): void {
    // Best-effort cleanup on unload; `pagehide` too because iOS Safari/WebView often skips `beforeunload`
    // (bfcache, backgrounding), which would leave the ffmpeg session until its idle GC.
    window.addEventListener('beforeunload', this.onBeforeUnload);
    window.addEventListener('pagehide', this.onBeforeUnload);
    if (this.isTizen || this.isWebOs) document.addEventListener('visibilitychange', this.onTvVisibility);

    // PiP mode change listener (native Android)
    if (this.isNative) {
      Pip.isAvailable().then(({ available }) => this.pipAvailable.set(available)).catch(() => this.pipAvailable.set(false));
      window.addEventListener('pipModeChanged', this.onPipModeChanged as EventListener);
      window.addEventListener('pipAction', this.onPipAction as EventListener);
      this.pipWired.set(true);
      // Leaving the app (Home, PiP, lock) may be followed by a kill: save the position now.
      void CapApp.addListener('pause', () => void this.savePosition(true)).then((h) => {
        if (this.destroyed) void h.remove();
        else this.appPauseListener = h;
      });
    }
    // The desktop shell's OS media controls ask for a seek here, so a transcode seek renegotiates like a scrub.
    this.stopDesktopSeekRequests = window.fliksDesktop?.on((e) => {
      if (e.type === 'seekRequest') this.onSeek(e.payload.position);
    });
  }

  private stopDesktopSeekRequests: (() => void) | undefined;

  ngOnDestroy() {
    this.destroyed = true;
    this.loader.abort();
    this.unregisterSession();
    this.stopDesktopSeekRequests?.();
    this.leaveScreen();
    this.detachOffPage();
    this.edl.clear();
    this.webCrop.destroy();
    this.detachAirPlay();
    this.remote.dispose();
    this.detachParty();
    this.detachLocalOutput();
    // A remount detours through `/` without changing the location; any other leave is the viewer's.
    if (this.session.isLocal() && !this.offPage.replaced && !this.router.getCurrentNavigation()?.extras.skipLocationChange) this.queue.playerClosed();
    const saved = this.heartbeat.bank();
    this.unregisterHeartbeat();
    this.qoe.setStalled(false, { sessionId: this.activeSessionId(), position: this.engine?.currentTime ?? 0 });
    if (this.session.isLocal()) {
      this.qoe.onTeardown(this.activeSessionId());
      this.qoe.flushKeepalive(this.activeSessionId());
    }
    // Stopping the session kills the server's streams: Shaka must have aborted its requests first, or a failing one
    // reaches the torn-down parser. keepalive fetch (not HttpClient) so the stop survives a page unload.
    const sid = this.session.isLocal() ? this.activeSessionId() : undefined;
    // After the last save, which the server ignores once the session is gone.
    const stopSession = () => void saved.finally(() => this.fireAndForgetStopSessions(sid));
    if (this.engine) {
      if (this.isNativeEngine()) {
        releaseEngineSurface();
      }
      void this.engine.destroy().catch(() => {}).finally(stopSession);
      // Drop the reference so any late async (recovery / cast resume) can't
      // reload a torn-down engine and relaunch playback in the background.
      this.engine = null;
    } else {
      stopSession();
    }
    this.removeSubtitleStyle();
    const video = this.videoEl()?.nativeElement;
    if (video) {
      video.removeEventListener('seeking', this.onSeeking);
      video.removeEventListener('seeked', this.onSeeked);
    }
    this.spriteAbort?.abort();
    this.cues.cancelTimers();
    if (this.statsInterval) clearInterval(this.statsInterval);
    if (this.playheadInterval) clearInterval(this.playheadInterval);
    this.recovery.dispose();
    window.removeEventListener('beforeunload', this.onBeforeUnload);
    window.removeEventListener('pagehide', this.onBeforeUnload);
    document.removeEventListener('visibilitychange', this.onTvVisibility);
    if (this.isNative) {
      Pip.setAutoEnter({ enabled: false }).catch(() => {});
      window.removeEventListener('pipModeChanged', this.onPipModeChanged as EventListener);
      window.removeEventListener('pipAction', this.onPipAction as EventListener);
      void this.appPauseListener?.remove();
    }
    this.session.endView();
  }

  // ── Pre-roll ──

  /** The start position moved past any cut or commercial that covers it. */
  private edlStartTime(startTime: number | undefined): number | undefined {
    const t = startTime ?? 0;
    const resolved = this.edl.resolveStart(t);
    if (resolved === t) return startTime;
    this.pendingStartTime = resolved;
    return resolved;
  }

  /** Whether a pre-roll may take over this launch, so the server can leave the film's session closed. */
  private preRollMayRun(startTime: number | undefined): boolean {
    return !startTime && this.source.served && this.session.isLocal()
      && this.route.snapshot.queryParams['noPreRoll'] !== '1';
  }

  /** Take over the launch with the plugin's pre-roll list when the response
   *  carries one. No-op on resume, offline, Cast, or when nothing negotiates. */
  private async maybeStartPreRoll(
    op: LoadOp,
    startTime: number | undefined,
  ): Promise<void> {
    const items = this.loader.info()?.preRoll ?? [];
    if (!items.length || !this.preRollMayRun(startTime)) return;

    const mainFileId = this.mediaFileId;
    const mainSid = this.loader.sessionId();
    const rest = [...items];
    while (rest.length) {
      const item = rest.shift()!;
      // No `replaces`: the film's session stays open until a candidate answers, so a launch where every one fails
      // is byte-identical to a plugin-free one, on any server.
      const info = await op.negotiate(
        () => this.negotiatePlayback(undefined, { fileId: item.mediaFileId }, { skipErrorToast: true, timeoutMs: LAUNCH_NEGOTIATE_TIMEOUT_MS }),
        { replace: false },
      ).catch((e) => {
        if (isLoadSuperseded(e)) throw e;
        return null;
      });
      if (!info) continue; // this candidate failed to negotiate — try the next
      if (mainSid) await op.wait(this.streamingApi.stopSession(mainSid, this.access).catch(() => {}));
      this.preRollMainFileId = mainFileId;
      this.preRollRest = rest;
      this.preRollCurrent.set(item);
      this.setItem({ fileId: item.mediaFileId });
      this.state.duration.set(info.source?.durationSeconds ?? 0);
      return;
    }
  }

  /** Move past the item on screen: the next pre-roll item, else the main video.
   *  Reuses {@link reloadForEpisode} for every transition, main item included. */
  private async advancePreRoll(): Promise<void> {
    if (!this.preRollActive() || this.preRollAdvancing) return;
    this.preRollAdvancing = true;
    try {
      const next = this.preRollRest.shift();
      if (next) this.preRollCurrent.set(next);
      const fileId = next ? next.mediaFileId : this.preRollMainFileId;
      this.state.ended.set(false);
      this.state.error.set(null);
      await this.reloadForEpisode(fileId, this.mediaId, this.episodeId, { noResumeLookup: true });
      // With no engine to switch on, the item never lands: a fresh mount plays the main film.
      if (!this.destroyed && !this.engine && this.mediaFileId !== fileId && this.session.isLocal()) this.remountWithoutPreRoll();
    } finally {
      // Guards lift only once the main item is the loaded file — a chained
      // failure re-enters this before landing there.
      if (this.mediaFileId === this.preRollMainFileId) this.preRollCurrent.set(null);
      this.preRollAdvancing = false;
    }
  }

  /** Skip-button handler — drops the item on screen; any remaining items still play. */
  skipPreRoll(): void {
    void this.advancePreRoll();
  }

  /** Pre-roll chains unconditionally on end or error — autoplay settings don't
   *  apply, and a failure must never be able to stop the main video. */
  private readonly preRollAdvanceEffect = effect(() => {
    if (!this.preRollActive()) return;
    if (!this.state.ended() && !this.state.error()) return;
    // Without an engine there is nothing to load into, so the run cannot continue in place.
    if (!this.engine) {
      this.remountWithoutPreRoll();
      return;
    }
    void this.advancePreRoll();
  });

  /** Remount on the main item with `noPreRoll=1` so the fresh mount doesn't
   *  retry a pre-roll that died before it could be advanced in place. */
  private remountWithoutPreRoll(): void {
    // The gate stays on until this component dies: teardown sends a last beat, and with it
    // cleared the trailer's playhead would land on the main film's row.
    const qp = { ...this.route.snapshot.queryParams, noPreRoll: '1' };
    void this.router
      .navigateByUrl(homeOf(this.router.url), { skipLocationChange: true })
      .then(() =>
        this.router.navigate([this.access.playerPath, this.preRollMainFileId], {
          queryParams: qp,
          replaceUrl: true,
        }),
      );
  }

  // ── Engine factories ──

  private async createShakaEngine(op: LoadOp): Promise<void> {
    const { engine } = await this.createSurface(op, 'shaka');
    this.engine = engine;
    this.isNativeEngine.set(false);
    this.state.bindEngine(engine);

    // videoStarted flips on the engine 'firstFrame' (frame presented to the compositor); the DOM 'playing'
    // event can precede first paint and would hide the fanart backdrop too early.
    engine.on('firstFrame', () => {
      this.state.videoStarted.set(true);
    });
    this.wireAudioTracks(engine);
    this.wireErrorRecovery(engine);
  }

  private async createWebOsEngine(op: LoadOp): Promise<void> {
    // webOS plays through the same visible <video> as Shaka, with no transparent hardware plane, so the Shaka
    // UX (isNativeEngine=false) fits.
    const { engine } = await this.createSurface(op, 'webos');
    this.engine = engine;
    this.isNativeEngine.set(false);
    this.state.bindEngine(engine);

    engine.on('firstFrame', () => {
      this.state.videoStarted.set(true);
    });
    this.wireAudioTracks(engine);
    this.wireErrorRecovery(engine);
  }

  private async createTizenEngine(op: LoadOp): Promise<void> {
    const { engine } = await this.createSurface(op, 'tizen');
    this.engine = engine;
    this.isTizenEngine.set(true);
    // Group with the native-engine UX; code gated on `!isNativeEngine()` would otherwise treat AVPlay as a
    // Shaka session and attach <video> listeners we no longer own.
    this.isNativeEngine.set(true);
    this.state.bindEngine(engine);

    engine.on('firstFrame', () => {
      this.state.videoStarted.set(true);
    });
    this.wireAudioTracks(engine);
    this.wireErrorRecovery(engine);
  }

  private async createNativeEngine(op: LoadOp): Promise<void> {
    const { engine } = await this.createSurface(op, 'native');
    if (engine instanceof NativeEngine) {
      engine.cropSupported = this.deviceProfileService.nativeCropsBlackBars();
      engine.backgroundAudio = this.playerSettings.get().backgroundAudio;
      engine.mediaInfo = () => {
        const art = this.media?.fanartUrl || this.media?.posterUrl;
        return {
          ...mediaSessionText(this.nowPlaying()),
          artworkUrl: art ? this.images.resolve(art, 'medium') : undefined,
        };
      };
      engine.onNext = () => void this.queueCtl.advance();
      engine.onPrevious = () =>
        void this.queueCtl.playPrevious();
      engine.onStop = () => this.closePlayer();
      engine.onToggleLike = () => void this.queueCtl.notificationLike.toggle();
    }
    this.wireNativePlayerEngine(engine);
  }

  private async createDesktopEngine(op: LoadOp): Promise<void> {
    const { engine } = await this.createSurface(op, 'desktop');
    if (engine instanceof DesktopEngine) this.fullscreen.set(engine.fullscreen);
    engine.on('fullscreenChanged', (e) => this.fullscreen.set(e.fullscreen));
    // The page stays `visible` in a hidden window (background throttling is off), so the shell says so.
    engine.on('windowHidden', () => this.bankAndPause());
    this.wireNativePlayerEngine(engine);
  }

  /** Swapped by specs, since a relative `vi.mock` is refused. */
  private readonly surfaceFactory = createEngineSurface;

  /** Engine plus the surface contract that goes with it; the wiring below is
   *  this player's own. */
  private async createSurface(op: LoadOp, kind: EngineSurfaceKind) {
    const surface = await op.engine(this.surfaceFactory({
      kind,
      video: this.videoEl()!.nativeElement,
      container: this.stageEl()?.nativeElement,
    }));
    this.edl.attach(surface.engine);
    this.keyframeGrid.attach(surface.engine);
    return surface;
  }

  /** What the engine's next load() opened paused, so the post-load `play()` is skipped. */
  private loadedPaused = false;
  /** The first load's post-load step ran (it issues the solo autoplay). */
  private postLoadDone = false;
  /** The engine itself was opened paused: a native engine then needs an explicit `play()` once released. */
  private openedPaused = false;

  /** Playback came back from another output that was paused: the next load opens paused. */
  private resumePaused = false;

  /** Engines that can open paused do so for a party that is not playing; the others autoplay and the party pauses them. */
  private armStartPaused(engine: PlaybackEngine): void {
    if (engine.startPaused === undefined) {
      // A hand-back from a paused output skips the post-load play instead.
      this.loadedPaused = this.resumePaused;
      return;
    }
    engine.startPaused = this.loadedPaused = this.openedPaused = this.partyCtl.startsPaused() || this.resumePaused;
  }

  /** Shared wiring for the transparent-overlay native engines (ExoPlayer/AVPlayer, Electron mpv): bind state,
   *  surface the first frame, arm session-expired recovery. */
  private wireNativePlayerEngine(engine: PlaybackEngine): void {
    this.wireAudioTracks(engine);
    this.engine = engine;
    this.isNativeEngine.set(true);
    this.state.bindEngine(engine);

    // videoStarted flips on 'firstFrame' so spinner+fanart stay until the surface paints; a 'playing'
    // stateChanged hook would be too early.
    engine.on('firstFrame', () => {
      this.state.videoStarted.set(true);
    });
    this.wireErrorRecovery(engine);
    if (engine instanceof NativeEngine) engine.on('timeUpdate', this.heartbeatOnNativeTick);
  }

  /** The playing file's audio stream info, in engine track order. */
  private audioStreamInfo(): AudioStreamChoice[] {
    return this.source.audioStreams();
  }

  /** Feeds every report of the engine's audio tracks into {@link adoptAudioTracks}. */
  private wireAudioTracks(engine: PlaybackEngine): void {
    engine.on('audioTracksChanged', (e) => this.adoptAudioTracks(e.tracks));
  }

  /** The launch pick, for the file it was made on only: not an episode switch, nor a pre-roll item. */
  private launchPick(): LaunchTracks | null {
    return launchPickFor(this.launchTracks, this.mediaFileId);
  }

  /** The audio the item opens on, known before any engine reports a track: the
   *  remembered pick, else the mode's language, else the file's default. */
  private resolveAudioTarget(): void {
    this.activeAudioStreamIndex = this.playerSettings.resolveAudioStreamIndex(
      this.mediaFileId, this.audioStreamInfo(), this.mediaId, this.originalLanguage,
      this.launchPick()?.audioStreamIndex, this.deviceProfileService.playableAudioCodecs(),
      this.deviceProfileService.maxAudioChannels(),
    );
  }

  /** Engine tracks labelled from streamInfo (engines list them in its order), so
   *  the menu reads like the media-detail header. */
  /** In file order: webOS lists the DEFAULT rendition first, so its own order flips with every audio reload. */
  private describeAudioTracks(raw: AudioTrack[]): (AudioOption & { selected: boolean })[] {
    const streams = this.audioStreamInfo();
    const indexed = raw.map((t, i) => ({ t, i, si: streamIndexForTrack(t.id, raw, streams, this.activeAudioStreamIndex) ?? i }));
    return indexed.sort((a, b) => a.si - b.si).map(({ t, i, si }) => {
      const parts = streams[si] ? formatAudioParts(streams[si], this.translate, si + 1) : null;
      const fallback = t.label || this.translate.instant('player.audio_track_n', { index: i + 1 });
      return {
        id: t.id,
        label: streams[si] ? formatAudioLabel(streams[si], this.translate, si + 1) : fallback,
        menuHead: parts?.head ?? fallback,
        menuSub: parts?.sub ?? '',
        language: normalizeLangCode(t.language),
        selected: !!t.selected,
        supported: t.supported,
      };
    });
  }

  private switchesAudioInPlace(): boolean {
    return this.deviceProfileService.engineTraits().switchesAudioInPlace !== false;
  }

  private isAudioPlayable(trackId: string): boolean {
    return this.availableAudioTracks().find((t) => t.id === trackId)?.supported !== false;
  }

  /** Takes the audio tracks the engine (or streamInfo fallback) offers: refreshes the menu, never shrinking it
   *  on a partial report, then reconciles the engine's active track with the target. */
  private adoptAudioTracks(raw: AudioTrack[]): void {
    const tracks = this.describeAudioTracks(raw);
    if (!tracks.length) return;
    const existing = this.availableAudioTracks();
    const sameList = tracks.length === existing.length && tracks.every((t, i) => t.id === existing[i].id && t.language === existing[i].language && t.supported === existing[i].supported);
    if (tracks.length >= existing.length && !sameList) this.availableAudioTracks.set(tracks);
    const list = this.availableAudioTracks();
    const active = tracks.find((t) => t.selected)?.id ?? null;
    this.reconcileAudio(list, list.some((t) => t.id === active) ? active : null);
  }

  /** Makes the engine play the target audio and the menu show it; `engineActive` is null if the engine is
   *  silent. A requested switch counts as done until reported, so a stale report neither repeats nor loops. */
  private reconcileAudio(tracks: AudioOption[], engineActive: string | null): void {
    const idx = this.activeAudioStreamIndex;
    const target = idx == null ? undefined : trackForStreamIndex(idx, this.audioStreamInfo(), tracks);
    if (!target || target.supported === false) {
      this.reconcileActiveAudioTrack(tracks, engineActive);
      return;
    }
    this.activeAudioTrackId.set(target.id);
    if (engineActive === target.id) this.audioSwitchPending = null;
    else if (engineActive && this.audioSwitchPending !== target.id && this.switchesAudioInPlace()) {
      this.applyAudioTrack(target.id).catch((e) => console.warn('[player] audio reconcile failed', e));
    }
  }

  /** Extra bottom margin (vh) keeping native-renderer cues clear of the bar —
   *  halved for the seek OSD, which is a fraction of the full bar's height. */
  private nativeSubtitleBottomBump(): number {
    if (!this.chrome.visible() || this.tabletop()) return 0;
    return this.chrome.seekOsd() ? 5 : 10;
  }

  /** Clears the top bar, which the seek OSD hides. */
  private nativeSubtitleTopBump(): number {
    return this.chrome.visible() && !this.chrome.seekOsd() && !this.tabletop() ? 10 : 0;
  }

  // ── Player actions ──

  /** The sync tool pauses and plays locally; closing it rejoins the group. */
  onCloseSubtitleSync() {
    this.subs.onCloseSubtitleSync();
    if (this.partyCtl.active()) this.partyCtl.resync();
  }

  private outputPlayhead(): { paused: boolean; currentTime: number } | null {
    const o = this.elsewhere();
    return o && { paused: o.paused(), currentTime: o.position() };
  }

  /** The cast receiver or remote target while playback is there, else null. */
  protected elsewhere(): PlaybackOutput | null {
    return this.session.isLocal() ? null : this.session.output();
  }

  protected onNext(auto = false): void {
    if (!this.session.command({ type: 'next' })) void this.queueCtl.advance(auto);
  }

  onTogglePlay() {
    if (this.elsewhere()) {
      this.session.command({ type: 'toggle' });
      return;
    }
    if (!this.engine) return;
    if (!this.subs.subtitleSyncOpen() && this.session.command({ type: 'toggle' })) return;
    this.togglePlayHere();
  }

  private togglePlayHere(): void {
    if (!this.engine) return;
    // Coalesce rapid taps: a second toggle inside this window is dropped so play()/pause() can't interleave
    // with an in-flight MSE append and desync A/V.
    const now = Date.now();
    if (now - this.lastTogglePlayAt < this.togglePlayCoalesceMs) return;
    this.lastTogglePlayAt = now;
    // Play after an end replays from the start: only a `<video>` does it by itself.
    if (this.state.ended()) {
      const t = this.edl.resolveSeek(0);
      if (t !== null) this.seekInternal(t);
    }
    // Decide off what the control shows, so a tap during launch pauses.
    if (this.uiPaused()) {
      this.playPlayback();
      this.chrome.resetHideTimer();
    } else {
      void this.pausePlayback();
    }
  }

  /** Every intentional play goes through here. The control shows it at once: desktop mpv's stateChanged can
   *  lag ~1s and a reload swallows it; the engine event reasserts, a rejected command reverts. */
  private playPlayback(): void {
    this.state.paused.set(false);
    this.engine?.play().catch(() => {
      const paused = this.engine?.paused ?? true;
      this.state.paused.set(paused);
      if (paused) this.state.buffering.set(false);
    });
  }

  /** Every intentional pause goes through here so the launch stops counting as
   *  in flight. */
  private pausePlayback(): Promise<void> {
    this.state.startingPlayback.set(false);
    this.state.paused.set(true);
    return (this.engine?.pause() ?? Promise.resolve()).catch(() =>
      this.state.paused.set(this.engine?.paused ?? true),
    );
  }

  onSeekDragChange(dragging: boolean) {
    this.seekDragging.set(dragging);
    if (dragging) {
      // Freeze the engine→state mirror while dragging so `timeUpdate` doesn't push the bar back under the
      // user's finger. Local only: another output takes the seek, and nothing here would release the lock.
      if (this.session.isLocal()) this.state.seekLocked.set(true);
    } else {
      this.chrome.resetHideTimer();
      // Keep the lock: `onSeek` fires next with the commit value and schedules its own release.
    }
  }

  onSeek(time: number) {
    if (this.session.command({ type: 'seek', at: time })) return;
    const dur = this.duration();
    if (!dur) {
      // Clamping to Math.min(time, 0) would jump to the start and report
      // position 0 back as truth instead of dropping a too-early seek.
      console.warn('[player] onSeek: rejecting seek before duration is known', time);
      return;
    }
    const requested = Math.max(0, Math.min(time, dur));
    let t = this.edl.resolveSeek(snapToKeyframe(requested, this.currentTime(), this.keyframeGrid.keyframes()));
    if (t === null) return;
    // Offline, seeking stops at the downloaded part.
    const end = this.reach();
    if (end && !this.network.isOnline()) t = Math.max(0, Math.min(t, end - 2 * COPY_END_MARGIN_S));
    this.seekInternal(t);
    // Suppress auto-skip for 2s after a manual seek so the user can step back
    // into the intro on purpose without being kicked forward again.
    this.autoSkipSuppressedUntil = Date.now() + 2000;
    this.chrome.resetHideTimer();
  }

  private readonly injector = inject(Injector);

  /** See {@link copyReach}: the one reading of the download behind this file. */
  private readonly reach = computed(() =>
    copyReach(downloadFor(this.downloadManager.tasks(), this.current().fileId, false)),
  );

  /** An unfinished copy running out reads as a stall there: the recovery picks what plays next. */
  private readonly copyEndEffect = effect(() => {
    if (this.state.buffering()) untracked(() => this.onStall());
  });

  private onStall(): void {
    if (this.atCopyEnd()) void this.recovery.recoverFromLostSession('other');
  }

  private atCopyEnd(): boolean {
    return copyRanOut(this.source, this.enginePosition());
  }

  private enginePosition(): number {
    return this.engine?.currentTime || this.state.currentTime();
  }

  /** The copy playing has since grown past where it stopped: loading it again needs no network. */
  private copyHasMore(): boolean {
    if (this.source.served) return false;
    const now = this.reach();
    const loaded = this.source.loadedUntilS ?? Infinity;
    return now !== undefined && now > loaded && copyCovers({ playableUntilS: now }, this.enginePosition());
  }

  /** The reaction row alone, open, on the emoji last focused there (else the first): the controls stay down. */
  private openReactions(): void {
    this.chrome.showReactions();
    afterNextRender(
      () => {
        const last = this.reactions.lastFocused;
        const row = document.querySelector('app-party-reaction-dock');
        const emoji = (last && row?.querySelector<HTMLElement>(`[data-emoji="${CSS.escape(last)}"]`)) || row?.querySelector<HTMLElement>('.emoji');
        emoji?.focus({ preventScroll: true });
      },
      { injector: this.injector },
    );
  }

  /** Seek with the lock and the desktop far-seek reload; not a user seek for the intro auto-skip. */
  private seekInternal(t: number) {
    if (this.engine) {
      this.heartbeat.releaseWatched();
      // A party idles at its estimate of the end: seeking there is no way back into the item.
      if (t < this.duration() - 1) this.state.ended.set(false);
      // Lock before seeking so `timeUpdate` events still reporting the OLD position can't bounce the bar back;
      // `state.currentTime.set(t)` pins it at the target until `awaitSeekUnlock` releases.
      this.state.seekLocked.set(true);
      this.state.currentTime.set(t);
      this.lastSeekAt = Date.now();
      if (this.loader.seek(t)) {
        // A load in flight starts there: the lock lifts once it has landed (see `landAimedSeek`).
        this.pendingStartTime = t;
      } else {
        // A seek to 0 is the user's, not an unsettled load.
        this.pendingStartTime = 0;
        if (this.copyStopped()) void this.replayCopy(t);
        else if (this.sourceChangesAt(t) || this.desktopFarSeekNeedsReload(t)) void this.seekByReload(t);
        else void this.awaitSeekUnlock(t);
      }
    }
    // Every engine funnels through here, unlike the DOM `seeked` event (<video> only), so desktop/native seeks
    // reach a controller before the next heartbeat.
    void this.savePosition(true);
  }

  /** Step one frame, pausing first. Falls back to 24 fps when the source rate
   *  is unknown — a slightly wrong step beats a dead key. */
  private stepFrame(direction: -1 | 1) {
    if (!this.engine) return;
    const fps = Number(this.loader.info()?.source?.frameRate) || 24;
    if (!this.engine.paused) this.onTogglePlay();
    this.onSeek(this.engine.currentTime + direction / fps);
  }

  /** Generation counter bumped by every `onSeek`, so a newer seek invalidates an older `awaitSeekUnlock`
   *  mid-flight (e.g. a held arrow key). */
  private seekGeneration = 0;

  /** Hold the seekbar until the engine says the seek landed; the cap frees it from one that never says. */
  private async awaitSeekUnlock(target: number): Promise<void> {
    const gen = ++this.seekGeneration;
    let cap: ReturnType<typeof setTimeout> | undefined;
    try {
      await Promise.race([this.engine?.seek(target), new Promise((r) => (cap = setTimeout(r, SEEK_LOCK_CAP_MS)))]);
    } catch {
      // The rejection (Tizen's 35 s timeout) emits no error, so lifting the lock here is what frees the bar.
      if (gen === this.seekGeneration) this.state.seekLocked.set(false);
      return;
    } finally {
      clearTimeout(cap);
    }
    // AVPlay has no getSpeed(), so a rate it drops on its own is invisible:
    // re-assert the user's pick after every seek rather than trust it held.
    this.restorePlaybackRate();
    if (gen === this.seekGeneration) this.state.seekLocked.set(false);
  }

  /** Desktop mpv multi-audio HLS only: true when `target` falls outside mpv's
   *  demuxer cache, forcing a reload (see {@link seekByReload}) instead of an in-place seek. */
  private desktopFarSeekNeedsReload(target: number): boolean {
    if (
      !this.isDesktopNative ||
      !(this.engine instanceof DesktopEngine) ||
      this.playbackMode() === 'direct' ||
      this.availableAudioTracks().length <= 1
    ) {
      return false;
    }
    const pos = this.engine.currentTime;
    const bufferedEnd = this.engine.buffered;
    return (
      target > bufferedEnd + this.desktopSeekCacheSlackS ||
      target < pos - this.desktopSeekBackWindowS
    );
  }

  /** Far-seek path: reload the stream anchored at `target` instead of seeking in place, then release the
   *  seekbar lock: a load that resolved has landed. */
  private async seekByReload(target: number): Promise<void> {
    const gen = ++this.seekGeneration;
    this.state.loading.set(true);
    let reloaded = false;
    const outcome = await this.loader.reload({ at: target }, async (op) => {
      this.engine?.resetRecoveryGuard();
      try {
        reloaded = await this.loadSourceAt(op, target, { preservePause: true, unmute: false });
        this.recovery.clearEpisode();
      } catch (e) {
        if (!isLoadSuperseded(e)) this.recoverOnceEnded(op);
        throw e;
      }
    });
    this.state.loading.set(false);
    // The fallback reload anchors at `target` itself, and a failed one is the recovery's.
    if (outcome !== 'done' || !reloaded) {
      this.state.seekLocked.set(false);
      return;
    }
    this.recovery.resetStallWatchdog();
    if (gen === this.seekGeneration) this.state.seekLocked.set(false);
  }

  /** The seek a viewer made while a load ran lands once it has: the engine seeks if the load started far from it. */
  private landAimedSeek(op: LoadOp, startedAt: number): void {
    const target = op.aimed();
    if (target === undefined) return;
    if (Math.abs(target - startedAt) > 2) void this.awaitSeekUnlock(target);
    else {
      this.seekGeneration++;
      this.state.seekLocked.set(false);
    }
  }

  /** A load that failed on its own: the recovery takes over once the op has ended and no longer counts as busy. */
  private recoverOnceEnded(op: LoadOp): void {
    op.after(() => this.recovery.recoverFromLostSession('other'));
  }

  /** The post-load setup of a load that timed out, owed to the next load that lands. */
  private setupOwed: (() => Promise<void> | void) | null = null;

  private retryAfterLoadTimeout(op: LoadOp, setup: () => Promise<void> | void): void {
    this.setupOwed = setup;
    this.recoverOnceEnded(op);
  }

  // ── Skip-intro UX ──

  protected readonly cues = new CueController({
    edl: this.edl,
    chrome: this.chrome,
    preRollActive: () => this.preRollActive(),
    videoStarted: () => this.videoStarted(),
    introMarker: () => this.introMarker(),
    outroMarker: () => this.outroMarker(),
    currentTime: () => this.currentTime(),
    upNext: () => this.queueCtl.upNext(),
    // A party's next item is the host's call, never a countdown on every member.
    autoplay: () => this.queue.autoplayNext() && !this.partyCtl.active(),
    playNext: (auto) => this.onNext(auto),
    engaged: () => this.chrome.visible() || (this.controls()?.cueFocused() ?? false),
    hasEngine: () => !!this.engine,
    seek: (t) => this.seekInternal(t),
  });
  private readonly localOutput = new LocalPlaybackOutput(
    {
      engine: () => this.engine,
      sessionId: () => this.loader.sessionId(),
      audioStreamIndex: () => this.activeAudioIndex(),
      mediaId: () => this.mediaId,
      episodeId: () => this.episodeId,
      seekTo: (t) => this.seekInternal(t),
      pausePlayback: () => this.pausePlayback(),
      playLocal: () => this.playPlayback(),
      togglePlay: () => this.togglePlayHere(),
      position: () => (this.state.seekLocked() ? this.state.currentTime() : (this.engine?.currentTime ?? 0)),
      spriteUrl: this.spriteUrl,
      spriteMetadata: this.spriteMetadata,
      subtitles: this.subs.availableSubtitles,
      audioTracks: this.availableAudioTracks,
      qualities: this.qualityManager.availableQualities,
      activeSubtitleId: this.subs.activeSubtitleId,
      activeAudioTrackId: this.activeAudioTrackId,
      activeQualityId: this.activeQualityId,
      skipCue: computed(() => {
        if (this.cues.commercialCueVisible()) return { labelKey: 'player.edl.skip_commercial' };
        return this.cues.inIntroRange() ? { labelKey: 'player.skip_intro' } : null;
      }),
      timeline: computed(() => ({
        downloadedEnd: Number.isFinite(this.reach()) ? this.reach() : 0,
        intro: this.introMarker(),
        outro: this.outroMarker(),
        chapters: this.chapters(),
        edl: this.edl.ranges(),
      })),
      canPlayNext: computed(() => this.queueCtl.upNext() !== null),
      skip: () => this.cues.onSkipCue(),
      playNext: () => void this.queueCtl.advance(),
      selectSubtitle: (id) => this.subs.selectById(id),
      selectAudio: (id) => this.onSelectAudioTrack(id),
      selectQuality: (id) => this.onSelectQualityById(id),
      onBack: () => this.closePlayer(),
      release: () => this.releaseForHandoff(),
      stepAside: () => this.stepAside(),
      snapshot: () => this.snapshot(),
      resume: (snapshot) => this.resumeLocal(snapshot),
      open: (item) => this.openInPlace(item),
    },
    this.state,
  );
  private detachLocalOutput: () => void = () => {};

  private readonly cueTimerPauseEffect = effect(() => this.cues.syncTimers());
  private readonly nextEpisodeCueEffect = effect(() => this.cues.syncNextEpisodeCue());

  /** Auto-skip when the cursor enters the intro window, the setting is on, this episode wasn't already
   *  auto-skipped, and there was no manual seek in the last 2s. */
  private readonly autoSkipEffect = effect(() => {
    if (!this.cues.inIntroRange()) return;
    if (!this.playerSettings.get().autoSkipIntro) return;
    if (Date.now() < this.autoSkipSuppressedUntil) return;
    const epId = this.episodeId ?? -1;
    if (this.autoSkipFiredForEpisode === epId) return;
    this.autoSkipFiredForEpisode = epId;
    this.cues.skipIntro();
  });

  /** Playback going on in an item marked watched gives it its real position back. */
  private readonly releaseWatchedEffect = effect(() => {
    if (!this.state.paused()) untracked(() => this.heartbeat.releaseWatched());
  });
  private readonly notificationLikeEffect = effect(() => this.queueCtl.trackNotificationLike());
  private readonly notificationNavEffect = effect(() => this.queueCtl.syncNotificationNav());
  private readonly autoAdvanceEffect = effect(() => this.queueCtl.autoAdvance());

  /** The download of a file on this device, for a viewer who may have one. */
  private deviceDownload(fileId: number, finishedOnly: boolean): DownloadTask | undefined {
    return this.access.allows().downloads ? downloadFor(this.dlCache.load(), fileId, finishedOnly) : undefined;
  }

  private deviceSource(copy: LocalCopy, task: DownloadTask | undefined): LocalSource {
    return localSource(
      copy,
      task,
      () => this.offlineSubtitleOptions(task),
      (key) => this.downloadManager.pageFileUrl(key),
      () => this.reach(),
    );
  }

  /** What a copy on the device stands in for: playback-info's markers, chapters and EDL, on a direct play. */
  private adoptLocalSource(local: LocalSource): void {
    this.source = local;
    const info = local.info();
    this.applyMarkers(info?.markers);
    this.chapters.set(info?.chapters ?? []);
    this.edl.load(this.mediaFileId, this.authService.user()?.edlEnabled === false ? undefined : info?.edl);
    this.state.playbackMode.set('direct');
    this.state.setMinDuration(local.durationS ?? 0);
    this.qualityManager.availableQualities.set([]);
    this.lastStreamUrl = local.url;
    void this.loadSpriteMetadata();
  }

  /** Whether a seek to `t` leaves what plays: past an unfinished copy, or from the stream back into one. */
  private sourceChangesAt(t: number): boolean {
    if (!this.source.served) return !copyCovers(this.source, t);
    // A download that finished while its title streams is left alone.
    const end = this.reach();
    return Number.isFinite(end) && this.session.isLocal() && copyCovers({ playableUntilS: end }, t);
  }

  /** The copy on the device if it takes over at `at`: an unfinished one from the stream, or one that reaches further
   *  than what plays. */
  private async copyTakingOver(at: number): Promise<LocalSource | null> {
    if (!this.session.isLocal()) return null;
    const task = this.deviceDownload(this.mediaFileId, false);
    const copy = task && (await this.downloadManager.localSource(task));
    if (!copy) return null;
    const next = this.deviceSource(copy, task);
    if (!copyCovers(next, at)) return null;
    // From the stream only an unfinished copy; from a copy only one that has grown since it was taken.
    const takes = this.source.served
      ? next.loadedUntilS !== undefined
      : (next.loadedUntilS ?? Infinity) > (this.source.loadedUntilS ?? Infinity);
    return takes ? next : null;
  }

  /** The copy on the device where it takes over, else the stream. False as {@link refreshSidAndReload}. */
  private async loadSourceAt(
    op: LoadOp,
    at: number,
    opts: { preservePause: boolean; unmute: boolean; follow?: boolean },
  ): Promise<boolean> {
    if (!this.engine) return true;
    const local = await op.wait(this.copyTakingOver(at));
    if (!local) return this.refreshSidAndReload(op, at, opts);
    await this.loadLocalCopy(op, local, at, opts);
    return true;
  }

  private async loadLocalCopy(
    op: LoadOp,
    local: LocalSource,
    at: number,
    opts: { preservePause: boolean; back?: boolean },
  ): Promise<void> {
    const paused = opts.preservePause && this.pauseIntent();
    const endReload = this.state.beginReload();
    try {
      this.loader.release();
      this.adoptLocalSource(local);
      this.subs.replaceAvailable(await op.wait(local.subtitles()));
      this.subs.activeBurnInId = null;
      this.applyVideoCrop();
      await op.wait(this.prepareLoad());
      const mime = this.isNative && !this.isDesktopNative ? 'application/x-mpegURL' : undefined;
      const from = op.start(at);
      await op.load(this.engine!, local.url, from, mime);
      this.copyRun = { from: from ?? 0, played: false, back: !!opts.back };
      this.restorePlayState(paused);
      op.after(() => this.subs.restoreSubtitle(at));
    } finally {
      endReload();
    }
  }

  /** The copy's last load: where it started, whether it has played since, and whether it was a step back. */
  private copyRun = { from: 0, played: false, back: false };

  /** Offline, nothing of the copy plays: it never did from the start, or not even after stepping back. */
  private copyIsDead(): boolean {
    const { from, played, back } = this.copyRun;
    return !this.source.served && !this.network.isOnline() && !played && (back || from <= COPY_END_MARGIN_S);
  }

  /** Offline, a copy stopped at a hole or at the end of its part: there is nothing to retry there. */
  protected copyStopped(): boolean {
    return this.state.recovering() && !this.source.served && !this.network.isOnline();
  }

  protected backToDownloaded(): void {
    this.onSeek(this.currentTime() - 30);
  }

  /** The engine stopped on the copy: a seek loads it again there, and the wait ends. */
  private async replayCopy(at: number): Promise<void> {
    const stopped = this.source;
    if (stopped.served) return;
    this.recovery.clearEpisode();
    await this.loader.run('resume', async (op) => {
      const local = (await op.wait(this.copyTakingOver(at))) ?? stopped;
      await this.loadLocalCopy(op, local, at, { preservePause: false, back: true });
    });
    this.state.seekLocked.set(false);
  }

  /** The header from the download, so it shows offline; online, the media fetch fills in what the download lacks. */
  private applyOfflineHeader(task: DownloadTask | undefined): void {
    if (!task) return;
    this.showNowPlaying(this.nowPlayingMeta.describeDownload(task));
  }

  /** Fetch the media record off the launch path, for a local copy or an item another output plays: the header,
   *  next episode and series queue need it; the stream, tracks and subtitles do not. */
  private loadMediaAside(): void {
    if (!this.mediaId || !this.network.isOnline()) return;
    const fileId = this.mediaFileId;
    void this.access.media(this.mediaId, { silent: true }).then(
      (media) => {
        if (fileId !== this.mediaFileId) return;
        this.setItem({ media });
        this.applyMedia(media);
        this.queueCtl.itemStarted();
      },
      () => {},
    );
  }

  /** Switch to another file of the open series without tearing the player down: swap the source like a reload and
   *  refresh episode-scoped state. Outdates any load in flight; false when it did not run to its end. */
  private async reloadForEpisode(
    mediaFileId: number,
    mediaId: number,
    episodeId: number | undefined,
    opts: SwitchOptions = {},
  ): Promise<boolean> {
    if (!this.engine || mediaFileId === this.mediaFileId) return false;
    // The outgoing item's last beat is up to 10 s old and a switch closes the saves: bank it first.
    void this.heartbeat.bank();
    const switched = await this.loader.run('switch', (op) => this.switchItem(op, mediaFileId, mediaId, episodeId, opts), true);
    return switched !== undefined;
  }

  private async switchItem(
    op: LoadOp,
    mediaFileId: number,
    mediaId: number,
    episodeId: number | undefined,
    opts: SwitchOptions,
  ): Promise<boolean> {
    const engine = this.engine!;
    engine.resetRecoveryGuard();
    const previousSessionId = this.loader.sessionId();
    this.qoe.setStalled(false, { sessionId: previousSessionId, position: engine.currentTime });
    this.qoe.onTeardown(previousSessionId);
    this.qoe.flushKeepalive(previousSessionId);
    let startTime = opts.at;
    // A handoff before the new item is named still carries the old one, whose clock goes with its stream.
    this.pendingStartTime = engine.currentTime;
    this.resumePaused = opts.paused === true;
    if (opts.tracks) this.launchTracks = opts.tracks;
    try {
      // Surface the loading backdrop (set to the new episode's still below)
      // over the outgoing frame and rewind the playhead UI to the start.
      this.state.reset();
      this.qoe.reset();
      this.recovery.clearEpisode();
      // The outgoing session is carried, not stopped: the next negotiation replaces it, so other devices on the
      // file stay alive and the account's session moves to the new item.
      this.loader.forget();
      this.resetTrackState();

      // A fresh load needs the outgoing stream stopped: native surfaces freeze otherwise, AVPlay and mpv play on.
      if (this.isNativeEngine()) await op.wait(engine.unload().catch(() => {}));

      this.setItem({ fileId: mediaFileId, episodeId });
      this.pendingStartTime = opts.at ?? 0;
      // Same series → media is unchanged; reload it only if the id differs
      // (a queue can cross media). Refresh the title/logo when it does.
      if (mediaId && mediaId !== this.mediaId) {
        this.setItem({ mediaId });
        this.setItem({ media: await op.wait(this.access.media(mediaId, { silent: true })) });
      }
      if (this.media) this.applyMedia(this.media);
      this.queueCtl.itemStarted();

      const file = this.currentFile();
      const knownDuration = (file?.streamInfo as any)?.durationSeconds;
      if (knownDuration && knownDuration > 0) this.state.duration.set(knownDuration);

      // The new file opens on its own audio pick; the backend marks it DEFAULT.
      this.resolveAudioTarget();
      await op.wait(this.planSubtitleDelivery());

      // The new file's token goes into its own playback-info call.
      await op.wait(this.requireStreamToken());
      const at = opts.at ?? (opts.noResumeLookup ? undefined : this.access.startAt(this.mediaId, this.episodeId));
      await this.negotiateAndLoad(op, {
        negotiateAt: at,
        start: (pi) => {
          // Skipped for a pre-roll transition: the ids stay on the main film, so it would seek a trailer.
          startTime = at ?? (opts.noResumeLookup ? undefined : pi.startAtSeconds || undefined);
          this.pendingStartTime = startTime ?? 0;
          startTime = op.start(this.edlStartTime(startTime));
          this.pendingStartTime = startTime ?? 0;
          return { url: startTime, load: startTime };
        },
        onLoaded: () => this.edl.settle(),
      });
      op.after(() => this.completeEpisodeSwitchSetup());
    } catch (e: any) {
      if (isLoadSuperseded(e)) throw e;
      if (e instanceof LoadTimeoutError) {
        this.retryAfterLoadTimeout(op, () => this.completeEpisodeSwitchSetup());
      } else if (!this.fallBackFromRemuxOnLoadError(e, startTime ?? 0, () => this.completeEpisodeSwitchSetup())) {
        this.recovery.fail({ thrown: e });
      }
    } finally {
      if (!op.stale()) {
        this.resumePaused = false;
        this.state.loading.set(false);
      }
    }
    return true;
  }

  /** An item sent to this device replaces the one playing; false when only a new mount can open it: no settled engine,
   *  a pre-roll, or a copy on the device on either side. */
  private openInPlace(item: PlayItem): boolean {
    if (!this.engine || !this.postLoadDone || !item.mediaId || this.preRollActive() || !this.source.served) return false;
    if (this.deviceDownload(item.fileId, false)) return false;
    const sameFile = item.fileId === this.mediaFileId;
    if (sameFile && (this.state.error() || item.episodeId !== this.episodeId)) return false;
    this.state.ended.set(false);
    // The item comes with no queue of its own; a series one is rebuilt with its media.
    this.queue.open(item);
    if (sameFile) {
      this.queueCtl.itemStarted();
      void this.resumeLocal({
        item,
        position: item.positionSeconds ?? this.engine.currentTime,
        paused: item.paused === true,
        tracks: item.tracks ?? { fileId: item.fileId },
      });
      return true;
    }
    this.followItemInUrl(item, {});
    void this.reloadForEpisode(item.fileId, item.mediaId, item.episodeId, {
      at: item.positionSeconds,
      paused: item.paused,
      tracks: item.tracks,
    });
    return true;
  }

  onVolumeChange(vol: number) {
    const other = this.elsewhere();
    if (other) return other.setVolume(vol);
    if (!this.engine) return;
    // Dragging sets the level and lifts a mute; state signals follow the engine's `volumechange` event.
    this.engine.volume = vol;
    if (vol > 0 && this.engine.muted) this.engine.muted = false;
  }

  onToggleMute() {
    const other = this.elsewhere();
    if (other) return other.toggleMute();
    if (!this.engine) return;
    // Toggle audible/silent, not the raw mute flag: when silent (muted or level 0) a click restores sound,
    // bumping level 0 to full so the button never looks stuck.
    const silent = this.engine.muted || this.engine.volume === 0;
    if (silent) {
      this.engine.muted = false;
      if (this.engine.volume === 0) this.engine.volume = 1;
    } else {
      this.engine.muted = true;
    }
  }

  /** Once playback starts, clear the autoplay-blocked flag and report it to remote controllers. */
  private readonly autoplayClearEffect = effect(() => {
    if (!this.state.videoStarted()) return;
    untracked(() => {
      if (!this.autoplayBlocked()) return;
      this.autoplayBlocked.set(false);
      void this.savePosition(true);
    });
  });

  /** A local pause reaches a remote controller only on the next heartbeat (up to 10s); one effect on the engine
   *  state covers every transport source. */
  private lastReportedPaused: { fileId: number; paused: boolean } | null = null;
  private readonly transportReportEffect = effect(() => {
    const paused = this.uiPaused();
    untracked(() => this.reportTransportChange(paused));
  });

  /** Flush only on a real transition, and not before the first frame: the load
   *  path moves this flag around while there is nothing worth reporting. */
  private reportTransportChange(paused: boolean): void {
    if (!this.state.videoStarted()) return;
    // Keyed by file: an episode switch dips through paused while `videoStarted` is false, so a memory carried
    // over from the previous episode must not suppress the resume report.
    const last = this.lastReportedPaused;
    if (last && last.fileId === this.mediaFileId && last.paused === paused) return;
    this.lastReportedPaused = { fileId: this.mediaFileId, paused };
    void this.savePosition(true);
  }

  /** Which track is on is decided by the auto-selection during load as much as
   *  by a click, so report the value rather than the gesture. */
  private lastReportedTracks = '';
  private readonly trackReportEffect = effect(() => {
    const out = this.currentOutput();
    const audioId = out.activeAudioTrackId();
    const subtitleId = out.activeSubtitleId();
    const key = `${this.mediaFileId}|${audioId}|${subtitleId}`;
    untracked(() => {
      if (!this.state.videoStarted()) return;
      if (this.lastReportedTracks === key) return;
      this.lastReportedTracks = key;
      void this.savePosition(true);
    });
  });

  /** The first frame is when the resume position and the duration are finally
   *  true; the load-time heartbeat ran before any of it was known. */
  private readonly firstFrameReportEffect = effect(() => {
    if (!this.state.videoStarted()) return;
    untracked(() => {
      if (this.engine && this.session.isLocal()) {
        this.qoe.onFirstFrame(this.activeSessionId());
        void this.qoe.refresh(this.engine, this.activeSessionId());
      }
      void this.savePosition(true);
    });
  });

  /** A refused autoplay waits on the viewer, not on the stream. */
  private readonly qoeAutoplayHoldEffect = effect(() => {
    const held = this.autoplayBlocked();
    untracked(() => this.qoe.holdStartup(held));
  });

  /** Buffering after the first frame that no seek, load or quality switch explains. */
  private readonly qoeStallEffect = effect(() => this.syncStall());

  private syncStall(): void {
    let frozenSince = this.frozenSince();
    const buffering = this.state.buffering();
    const started = this.state.videoStarted();
    untracked(() => {
      const pos = this.engine?.currentTime ?? 0;
      if (!this.wasBuffering && buffering) {
        this.bufferStartAt = Date.now();
        this.bufferStartPos = pos;
      } else if (this.wasBuffering && !buffering) {
        // Still frozen once the engine calls it over: keep one episode open until the playhead moves.
        if (started && !this.paused()) {
          const carried = this.playheadWatch.carryOver(
            Date.now(),
            this.bufferStartAt,
            this.bufferStartPos,
            pos,
            this.engine?.positionUpdateMs,
          );
          frozenSince = carried ? this.bufferStartAt : this.playheadWatch.frozenSince;
          this.frozenSince.set(frozenSince);
        }
      }
      this.wasBuffering = buffering;
      const stalled = (buffering && started) || frozenSince > 0;
      this.trackStall(stalled, frozenSince || undefined);
    });
  }

  /** Playhead frozen while it should advance, even when the engine never said `buffering`. */
  private readonly frozenSince = signal(0);
  private readonly playheadWatch = new PlayheadWatch(0);
  private wasBuffering = false;
  private bufferStartAt = 0;
  private bufferStartPos = 0;
  private watchPlayhead(): void {
    const now = Date.now();
    const engine = this.engine;
    // Decided before touching the position: on Tizen it is a synchronous AVPlay call.
    const watching =
      !!engine &&
      !this.paused() &&
      !this.uiPaused() &&
      this.state.videoStarted() &&
      !this.state.loading() &&
      !this.state.seekLocked() &&
      !this.state.ended() &&
      !this.state.error() &&
      this.session.isLocal() &&
      !(typeof document !== 'undefined' && document.hidden);
    const pos = watching ? engine.currentTime : -1;
    const dur = watching ? engine.duration : 0;
    if (pos > this.copyRun.from + 1) this.copyRun.played = true;
    this.playheadWatch.tick(pos, watching && !(dur && pos >= dur - 0.5), now, frozenAfterMs(engine?.positionUpdateMs));
    this.frozenSince.set(this.playheadWatch.frozenSince);
  }

  private trackStall(stalled: boolean, since?: number): void {
    const at = since ?? Date.now();
    const ignored =
      this.state.seekLocked() ||
      this.loader.busy() ||
      this.recovery.active ||
      at < this.qoeGraceUntil ||
      at - Math.max(this.lastSeekAt, this.lastReloadAt) < 2_000;
    const position = this.engine?.currentTime ?? 0;
    const end = this.state.bufferedEnd();
    this.qoe.setStalled(stalled && !this.state.error(), {
      bufferAheadS: end > 0 && this.engine?.measuresBuffer !== false ? Math.max(0, end - position) : null,
      sessionId: this.activeSessionId(),
      position,
      ignored,
      since,
    });
  }

  private readonly qoeErrorEffect = effect(() => {
    const err = this.state.error();
    if (!err) return;
    untracked(() =>
      this.qoe.onError(this.activeSessionId(), this.engine?.currentTime ?? 0, {
        code: err.code,
        message: err.message,
        category: err.source,
      }),
    );
  });

  protected onFullscreenChange(): void {
    this.fullscreen.set(!!document.fullscreenElement);
  }

  onToggleFullscreen() {
    // Desktop compositor: the visible surface is the native (SDL) window owned
    // by the addon, not this offscreen WebView, so toggle fullscreen there.
    if (this.isDesktopNative && this.engine instanceof DesktopEngine) {
      this.engine.setFullscreen(!this.engine.fullscreen);
      return;
    }
    // iOS Safari rejects the Fullscreen API on arbitrary elements; only the <video> tag's
    // `webkitEnterFullscreen` works. Detect by capability, not UA, so iPadOS desktop mode still works.
    if (!document.fullscreenEnabled) {
      const video = this.videoEl()?.nativeElement as (HTMLVideoElement & {
        webkitEnterFullscreen?: () => void;
        webkitExitFullscreen?: () => void;
        webkitDisplayingFullscreen?: boolean;
      }) | undefined;
      if (video?.webkitEnterFullscreen) {
        if (video.webkitDisplayingFullscreen) {
          video.webkitExitFullscreen?.();
        } else {
          video.webkitEnterFullscreen();
        }
        return;
      }
    }
    if (document.fullscreenElement) {
      document.exitFullscreen();
    } else {
      const el = this.shellEl()?.nativeElement ?? this.containerEl()?.nativeElement ?? document.documentElement;
      el.requestFullscreen();
    }
  }

  onTogglePip() {
    if (!this.session.isLocal()) return;
    if (this.isNative) {
      Pip.enter().catch(() => {});
      return;
    }
    const video = this.videoEl()?.nativeElement;
    if (!video) return;
    if (document.pictureInPictureElement) {
      document.exitPictureInPicture();
    } else {
      video.requestPictureInPicture();
    }
  }

  /** A destination picked from the player's own list takes over the running playback at its current position. */
  async onPickDevice(row: PickerRow): Promise<void> {
    // AirPlay reroutes this very playback: nothing to hand off. Synchronous,
    // Safari only opens its picker inside the click.
    if (row.kind === 'airplay') {
      this.airPlay.showPicker();
      return;
    }
    if (row.kind === 'local') await this.session.moveTo('local');
    else await this.session.moveTo(row.kind === 'remote' ? 'remote' : 'cast', row.kind === 'cast-web' ? undefined : row.id);
  }

  private trackSetup: Promise<void> = Promise.resolve();

  /** Moving off this device: the load in flight ends, the engine falls silent and unloads, and what the target needs is handed over. */
  private async releaseForHandoff(): Promise<VideoHandoff | null> {
    const resolveSubtitle = !this.firstLoadSetupDone;
    // No engine and no launch on its way: nothing plays here.
    if (!this.mediaId || (!this.engine && !this.loader.busy())) return null;
    // The cast must start on the main item, never on a trailer.
    if (this.preRollActive()) {
      this.preRollRest = [];
      if (this.engine) await this.advancePreRoll();
      else this.preRollCurrent.set(null);
      this.setItem({ fileId: this.preRollMainFileId });
    }
    const localSessionId = this.loader.handOff();
    await this.trackSetup.catch(() => {});
    const engine = this.engine;
    const snapshot = this.snapshot() ?? this.targetSnapshot();
    // The picture leaves: the phone turns freely.
    this.screen.releaseForCast();
    if (engine) {
      await this.pausePlayback();
      engine.muted = true;
      await engine.unload();
    }
    return {
      kind: 'video',
      snapshot,
      cast: this.castStart(),
      resolveSubtitle,
      audioLanguage: this.targetAudioLanguage(),
      localSessionId,
    };
  }

  /** The item and position a launch still in flight is headed to, for a handoff that came before the engine did. */
  private targetSnapshot(): PlaybackSnapshot {
    return {
      item: { fileId: this.mediaFileId, mediaId: this.mediaId, episodeId: this.episodeId },
      position: this.pendingStartTime,
      paused: false,
      tracks: { fileId: this.mediaFileId, audioStreamIndex: this.activeAudioStreamIndex, subtitleId: this.subs.activeSubtitleId() },
    };
  }

  /** What a handoff carries: the engine's position, the viewer's pause intent and the picks on screen. */
  private snapshot(): PlaybackSnapshot | null {
    if (!this.engine || !this.mediaId) return null;
    return {
      item: { fileId: this.mediaFileId, mediaId: this.mediaId, episodeId: this.episodeId },
      position: this.loader.switching() ? this.pendingStartTime : this.engine.currentTime,
      paused: this.pauseIntent(),
      tracks: { fileId: this.mediaFileId, audioStreamIndex: this.activeAudioStreamIndex, subtitleId: this.subs.activeSubtitleId() },
    };
  }

  /** Another output already plays: this engine pauses and mutes, whichever kind it is. */
  private stepAside(): void {
    this.loader.supersede();
    this.screen.releaseForCast();
    void this.pausePlayback();
    if (this.engine) this.engine.muted = true;
  }

  /** What a receiver needs to describe the running media: the local picks are what it starts on. */
  private castStart(): CastStart {
    return {
      mediaFileId: this.mediaFileId,
      mediaId: this.mediaId,
      episodeId: this.episodeId,
      playbackMode: this.playbackMode(),
      subtitles: this.subs.availableSubtitles(),
      qualities: [],
      audioTracks: this.castAudioOptions(),
      activeQualityId: this.activeQualityId(),
      activeSubtitleId: this.subs.activeSubtitleId(),
      activeAudioStreamIndex: this.activeAudioStreamIndex,
      playbackId: this.qoe.playbackId,
    };
  }

  /** Resolve the `startQuality` wire value: the explicit rung id, or in 'auto' the top rung when the engine has
   *  no client-side ABR (desktop mpv). Single source for every playback-info/stream-url call. */
  private resolveStartQuality(): string | undefined {
    const active = this.activeQualityId();
    // `best` is client-only: the first negotiation goes out like auto, then adoptNegotiatedQuality names the rung.
    if (active === BEST_QUALITY_ID) return undefined;
    if (active !== 'auto') return active;
    // Still 'auto': DirectStream's playUrl carries remux=1 alone, and a
    // pinned rung here would collapse the master onto a transcoded rung.
    if (this.loader.info()?.playMethod === 'DirectStream') return undefined;
    const supportsAbr = this.deviceProfileService.getProfile().supportsAbr ?? true;
    return supportsAbr ? undefined : this.qualityManager.topRungId();
  }

  /** The playback-info call for the current track state (burn-in pick, audio index, rung); every request goes
   *  through here. `over` swaps a field: another file (no picks sent) or the profile/rung. */
  private async negotiatePlayback(
    startAt?: number,
    over: Partial<{ fileId: number; profile: DeviceProfile; quality: string }> = {},
    opts?: { skipErrorToast?: boolean; replaces?: string; preRollFirst?: boolean; timeoutMs?: number },
  ): Promise<PlaybackInfoResponse> {
    const fileId = over.fileId ?? this.mediaFileId;
    const onScreen = fileId === this.mediaFileId;
    const own = this.deviceProfileFor(fileId, !(await this.hasMuteRanges(fileId)));
    const request = {
      profile: onScreen && this.subs.needsHlsSubtitles ? { ...own, needsHlsSubtitles: true } : own,
      burnInId: onScreen ? this.subs.activeBurnInId : null,
      audioStreamIndex: onScreen ? this.activeAudioStreamIndex : undefined,
      quality: this.resolveStartQuality(),
      ...over,
    };
    const info = await this.streamingApi.getPlaybackInfo(
      fileId,
      request.profile,
      request.burnInId ?? undefined,
      request.audioStreamIndex,
      request.quality,
      startAt,
      undefined,
      opts,
    );
    // The server opened the session without a burn-in it could not apply: the fresh list decides the pick.
    if (onScreen && info.burnInDropped != null && info.burnInDropped === request.burnInId) {
      await this.settleDroppedBurnIn(info.burnInDropped);
    }
    return info;
  }

  /** A forced re-read of the item's list; null when it fails, so the list the player has stays. */
  private async readFreshSubtitles(): Promise<SubtitleOption[] | null> {
    const fileId = this.mediaFileId;
    try {
      const list = await this.trackManager.loadSubtitles(
        this.mediaId, fileId, this.streamingApi, this.media, { force: true },
      );
      if (fileId !== this.mediaFileId) return null;
      this.subtitleFetch = { fileId, list: Promise.resolve(list) };
      return list;
    } catch {
      return null;
    }
  }

  /** The server dropped a burn-in: the fresh list decides. A track it no longer burns in stays picked as text;
   *  one it still claims, or that is gone, is cleared. */
  private async settleDroppedBurnIn(subtitleDbId: number): Promise<void> {
    const fileId = this.mediaFileId;
    this.subs.activeBurnInId = null;
    const fresh = await this.readFreshSubtitles();
    if (fileId !== this.mediaFileId) return;
    const row = fresh?.find((s) => s.subtitleDbId === subtitleDbId);
    if (fresh && this.subs.availableSubtitles().length) this.subs.replaceAvailable(fresh);
    if (dropClearsPick(row)) {
      this.subs.activeSubtitleId.set(null);
      this.subs.activeBurnInId = null;
      this.toast.info(this.translate.instant('player.subtitle_not_shown'));
    }
  }

  private readonly muteRangesByFile = new Map<number, Promise<boolean>>();

  /** Whether the file's `.edl` mutes anything; a bitstream sink ignores volume, so the muted part must be decoded.
   *  Only asked where passthrough is on offer; an unreadable EDL counts as muted. */
  private hasMuteRanges(fileId: number): Promise<boolean> {
    if (!this.deviceProfileService.offersPassthrough()) return Promise.resolve(false);
    let known = this.muteRangesByFile.get(fileId);
    if (!known) {
      known = this.access.edl(fileId).then((r) => muteRangesOf(r).length > 0, () => true);
      this.muteRangesByFile.set(fileId, known);
    }
    return known;
  }

  /** What an engine must be told before every load(): its configuration is read
   *  anew on each one, so nothing carries over from the previous load. */
  private async prepareLoad(): Promise<void> {
    this.audioSwitchPending = null;
    this.configureAudioLanguage();
    if (this.engine) this.armStartPaused(this.engine);
    if (this.engine instanceof NativeEngine) {
      this.engine.setOffline(!this.source.served);
      this.engine.setPreloadedSubtitles(await this.source.sidecars());
    }
  }

  /** The subtitle list of the file on screen, fetched on first use. */
  private itemSubtitles(media: PlaybackMedia | null | Promise<PlaybackMedia> = this.media): Promise<SubtitleOption[]> {
    if (this.subtitleFetch?.fileId !== this.mediaFileId) {
      this.subtitleFetch = {
        fileId: this.mediaFileId,
        list: this.trackManager.loadSubtitles(this.mediaId, this.mediaFileId, this.streamingApi, media),
      };
    }
    return this.subtitleFetch.list;
  }

  /** The server replaces subtitle files (upgrade, OCR, sync) and a sidecar URL carries its token: a reload re-reads
   *  the list, so no load ships a file that is gone. */
  private async refreshItemSubtitles(): Promise<void> {
    if (!this.source.served || !this.subs.availableSubtitles().length) return;
    const fresh = await this.readFreshSubtitles();
    if (fresh) this.subs.replaceAvailable(fresh);
  }

  /** What a local copy never asked for, once a stream replaces it; the viewer's picks move over. */
  private async adoptServerTracks(): Promise<void> {
    this.loadMediaAside();
    const fresh = await this.readFreshSubtitles();
    if (!fresh) return;
    this.subs.replaceAvailable(fresh);
    // This stream was negotiated without the pick: a burned-in one renegotiates on restore.
    this.subs.activeBurnInId = null;
  }

  /** The subtitle the item opens on, once its list and audio are known. This is the one use
   *  of the launch pick, so the item's later reloads and episode switches never see it. */
  private async autoSelectSubtitle(): Promise<void> {
    const picked = this.launchPick()?.subtitleId;
    if (this.launchPick()) this.launchTracks = null;
    const planned = this.subs.activeBurnInId;
    const plannedSub = planned == null ? undefined : this.subs.availableSubtitles().find((s) => s.subtitleDbId === planned);
    // The plan already decided a burn-in: the stream carries it, so the pick is that one.
    if (plannedSub) {
      await this.subs.applySubtitle(plannedSub);
      return;
    }
    await this.trackManager.autoSelectSubtitle(
      this.subs.availableSubtitles(),
      this.availableAudioTracks(),
      this.activeAudioTrackId(),
      this.mediaFileId,
      (sub) => this.subs.applySubtitle(sub),
      this.mediaId,
      this.targetAudioLanguage(),
      picked,
    );
  }

  /** Settles before the negotiation what the automatic selection will pick: a text subtitle this engine
   *  can't sideload makes the first load HLS, a burned-in one is negotiated with it, so no reload follows. */
  private async planSubtitleDelivery(): Promise<void> {
    this.subs.needsHlsSubtitles = false;
    this.subs.activeBurnInId = null;
    const auto: { sub: SubtitleOption | null } = { sub: null };
    await this.trackManager.autoSelectSubtitle(
      await this.itemSubtitles(), [], null, this.mediaFileId,
      async (sub) => { auto.sub = sub; },
      this.mediaId, this.targetAudioLanguage(), this.launchPick()?.subtitleId,
    );
    const picked = auto.sub;
    // The mode is unknown before the negotiation: plan as DirectPlay, so only mode-independent burn-ins are carried.
    const burned = !!picked && this.subs.burnsIn(picked, 'direct');
    this.subs.activeBurnInId = burned ? (picked.subtitleDbId ?? null) : null;
    this.subs.needsHlsSubtitles = !!picked && !picked.isImage && !burned && this.subs.textNeedsHls();
  }

  /** A stream's sidecars for the native MediaItem: external files in direct play only (HLS ships them as
   *  renditions, so a list there would double them), in {@link subtitleOrdinal} order. */
  private async directPlaySidecars(): Promise<NativeSidecarSubtitle[]> {
    if (this.playbackMode() !== 'direct') return [];
    return (await this.itemSubtitles())
      .filter((s) => !s.isImage && !!s.url && s.id.startsWith('ext-'))
      .sort((a, b) => this.subs.manifestRank(a) - this.subs.manifestRank(b))
      .map((s) => ({ url: s.url, language: s.language, label: s.label, forced: !!s.forced }));
  }

  /** Drops what the outgoing item chose so the next starts clean. The engine forgets its subtitle too: engines
   *  keep their selection across load() and auto-selection never asks for Off. */
  private resetTrackState(): void {
    try { this.engine?.setTextVisibility(false); } catch {}
    if (this.audioTracksTimer) clearTimeout(this.audioTracksTimer);
    this.audioTracksTimer = null;
    this.availableAudioTracks.set([]);
    this.activeAudioTrackId.set(null);
    this.activeAudioStreamIndex = undefined;
    this.audioSwitchPending = null;
    this.subs.availableSubtitles.set([]);
    this.subs.activeSubtitleId.set(null);
    this.subs.activeBurnInId = null;
    this.subs.needsHlsSubtitles = false;
    this.subs.subtitleRequest++;
  }

  /** The target's language for engines that pre-select by it (Shaka, mpv `alang`), unless a
   *  server master marks it DEFAULT: Shaka would skip that for a 2-channel track of the language. */
  private configureAudioLanguage(): void {
    const serverMaster = this.playbackMode() !== 'direct';
    const language = serverMaster ? undefined : this.targetAudioLanguage();
    this.engine?.configure?.({
      preferredAudioLanguage: language ? normalizeLangCode(language) : '',
    });
  }

  /** Language of the audio that will play, known from streamInfo before any
   *  engine lists a track. */
  private targetAudioLanguage(): string | undefined {
    const idx = this.activeAudioStreamIndex;
    return idx == null ? undefined : this.audioStreamInfo()[idx]?.language;
  }

  /** engine.currentTime can read 0 right after an error (e.g. Tizen AVPlay): use the mirrored position. */
  private resumePosition(): number {
    const pos = this.engine?.currentTime ?? 0;
    return pos > 1 ? pos : this.state.currentTime();
  }

  /** `startAt` for a reload: the live position, including 0; never omitted,
   *  since an omitted value falls back to the stale saved DB position. */
  private reloadStartAt(pos: number | undefined): number | undefined {
    // The clock reads 0 until the load's seek lands: carry the resume point it is headed to.
    const at = !pos && this.pendingStartTime > 0 ? this.pendingStartTime : pos;
    return at != null ? Math.floor(at) : undefined;
  }

  /** `{url, mimeType}` for the engine's `load()`, from the negotiated `pi`.
   *  `startTime` is HLS-only: the encoder starts there, and every load at a known position passes it. */
  private buildPlayUrl(opts: {
    sid?: string | null;
    startTime?: number;
  } = {}): { url: string; mimeType?: string } {
    const pi = this.loader.info()!;
    const sid = opts.sid ?? pi.sessionId;
    const built: { url: string; mimeType?: string } = {
      url: this.streamingApi.buildPlayUrl(pi, {
        sid: sid ?? undefined,
        startAt: opts.startTime,
        startQuality: this.resolveStartQuality(),
      }),
      mimeType: pi.playMethod === 'DirectPlay' ? directPlayMime(pi.source?.container) : undefined,
    };
    this.lastStreamUrl = built.url;
    return built;
  }

  /** Apply a freshly negotiated `pi`: playback mode, hw-accel, quality
   *  ladder/pin, crop, and markers/chapters. Shared so every reload path stays in sync. */
  private adoptPlaybackInfo(pi: PlaybackInfoResponse): void {
    const leftCopy = !this.source.served;
    this.source = this.stream;
    this.state.setMinDuration(0);
    if (leftCopy) void this.loadSpriteMetadata();
    this.state.playbackMode.set(playbackModeOf(pi));
    this.state.hwAccel.set(pi.hwAccel);
    this.qualityManager.buildQualityOptions(pi);
    this.qualityManager.adoptNegotiatedQuality(pi.quality);
    this.applyVideoCrop();
    this.applyMarkers(pi.markers);
    this.chapters.set(pi.chapters ?? []);
    this.edl.load(this.mediaFileId, pi.edl);
    this.keyframeGrid.use(this.state.playbackMode() === 'direct' ? this.mediaFileId : null);
  }

  private applyMarkers(markers: PlaybackInfoResponse['markers']): void {
    this.introMarker.set(markers?.intro ?? null);
    this.outroMarker.set(markers?.outro ?? null);
  }

  /** Mint a fresh LiveSession via `playback-info` and reload the engine at
   *  `pos` with the new sid. False when the remux fallback took the reload over. */
  private async refreshSidAndReload(
    op: LoadOp,
    pos: number,
    opts: { preservePause: boolean; unmute: boolean; paused?: boolean; restart?: boolean; follow?: boolean },
  ): Promise<boolean> {
    if (!this.engine || !this.mediaFileId) return true;
    try {
      await this.reloadAt(op, pos, { ...opts, restart: opts.restart ?? false });
      return true;
    } catch (e) {
      if (isLoadSuperseded(e) || !this.fallBackFromRemuxOnLoadError(e, pos)) throw e;
      return false;
    }
  }

  /** The viewer's pause intent. Before the first frame `paused` still holds its initial `true`: a launch not
   *  yet started (native autoplays without `play()`), never a pause to preserve. */
  private pauseIntent(): boolean {
    return this.state.videoStarted() && this.paused();
  }

  /** Native engines autoplay on load(), so a paused user must be actively re-paused after a reload. */
  private restorePlayState(wasPaused: boolean): void {
    if (!this.engine || !this.session.isLocal()) return;
    if (wasPaused) void this.pausePlayback();
    else this.playPlayback();
  }

  /** Set in ngOnDestroy: blocks late async reloads (sessionLost, sessionExpired, Cast resume) that would
   *  relaunch a native player in the background. */
  private destroyed = false;

  /** One-time setup after the first successful load (tracks, Cast/autoplay,
   *  intervals, seeked listener, sprites), whether the load or its copy fallback succeeded. */
  private async completePostLoadSetup(): Promise<void> {
    // A fallback can settle after ngOnDestroy; its intervals would never be cleared.
    if (this.destroyed || !this.engine || !this.session.isLocal()) return;
    this.postLoadDone = true;
    // Tracks and subtitles load beside playback: a slow subtitle list must not delay the first frame.
    const trackSetupPromise = this.trackSetup = (async () => {
      // The stream's fetch started in parallel with engine.load (Shaka + native).
      if (!this.subs.availableSubtitles().length) this.subs.availableSubtitles.set(await this.source.subtitles());
      this.loadAudioTracks();
      await this.autoSelectSubtitle();
    })();
    trackSetupPromise.catch((e) => console.warn('[player] track setup failed', e));

    if ((!this.isNativeEngine() || this.isDesktopNative || this.openedPaused) && !this.loadedPaused) {
      this.engine!.play().catch(() => {
        // No user gesture on a remotely started device: the browser refuses autoplay. Reported so a controller
        // can tell why the device is paused (its own play button is refused too).
        console.warn('[player] autoplay blocked');
        this.autoplayBlocked.set(true);
        void this.savePosition(true);
      });
    } else if (this.loadedPaused) {
      // Opened paused: no pause event ends the launch the transport shows as playing.
      void this.pausePlayback();
    }

    // Hide controls after autoplay starts
    this.chrome.resetHideTimer();

    this.recovery.resetStallWatchdog();
    const video = this.videoEl()?.nativeElement;
    if (video) {
      video.addEventListener('seeking', this.onSeeking);
      video.addEventListener('seeked', this.onSeeked);
    }

    // Apply subtitle appearance + load thumbnail sprite metadata
    this.applySubtitleStyle();
    this.loadSpriteMetadata();

    // Update stats every second
    this.recovery.armClock();
    this.playheadInterval = setInterval(() => this.watchPlayhead(), this.isTizen ? 500 : 250);
    this.statsInterval = setInterval(() => {
      this.recovery.tickClockWatch();
      this.recovery.checkStall();
      const stats = this.engine?.getStats();
      const variant = stats?.activeVariant;
      if (variant?.height) {
        // Extract profile name from active variant URL (e.g. "/720p/" → "720p")
        const active = this.getActiveVariant();
        const urlMatch = active?.originalVideoId?.match(/\/(\d+p)\//);
        const rung = this.qualityManager.availableQualities().find((q) => q.id === urlMatch?.[1])
          ?? this.qualityManager.rungForVariant(variant.width, variant.height);
        const label = rung?.label ?? `${variant.width}x${variant.height}`;
        this.qualityManager.activeResolution.set(label);
      }
      if (this.statsVisible()) {
        this.state.currentTime.set(this.engine?.currentTime ?? 0);
        this.statsRefreshTick.update((n) => n + 1);
      }
    }, 1000);
  }

  /** Post-load steps for an episode switch, run after its own load or its copy fallback. */
  private async completeEpisodeSwitchSetup(): Promise<void> {
    if (!this.session.isLocal()) return;
    if (this.loadedPaused) void this.pausePlayback();
    else if (!this.isNativeEngine()) this.engine?.play().catch(() => this.autoplayBlocked.set(true));
    this.subs.availableSubtitles.set(await this.itemSubtitles());
    this.loadAudioTracks();
    await this.autoSelectSubtitle();

    // Refresh the seek-preview sprites for the new file.
    void this.loadSpriteMetadata();

    // Reveal the controls across the switch so the new title/episode shows;
    // the auto-hide countdown retracts them on the usual delay.
    this.chrome.show();
  }

  /** Segment URLs bake the token at load: a failed mint must fail the load, not fall back to the 1 h access token. */
  private async requireStreamToken(): Promise<void> {
    if (!(await this.access.ensureStreamToken(this.mediaFileId))) throw new Error('stream token unavailable');
  }

  /** Wires the two ways a live session goes bad: `sessionExpired` (a backend 410) and `error`, both handed to the
   *  recovery, which retries or ends on the card. */
  private wireErrorRecovery(engine: PlaybackEngine): void {
    // A frame on screen after a failure (a quality switch, a reload) means playback is back: the error panel goes.
    engine.on('firstFrame', () => this.state.error.set(null));
    engine.on('sessionExpired', () => {
      void this.recovery.recoverFromLostSession('session_expired');
    });
    engine.on('externalPlaybackFailed', ({ reason }) => {
      void this.onExternalPlaybackFailed(reason);
    });
    engine.on('error', (e) => this.recovery.onEngineError(e));
  }

  /** A receiver that can't show HDR refuses an HDR-only master: renegotiate SDR once, then show the card rather
   *  than sit on a spinner. */
  private async onExternalPlaybackFailed(reason: string): Promise<void> {
    if (this.destroyed || !this.session.isLocal()) return;
    const id = this.mediaFileId;
    const pi = this.loader.info();
    const trySdr = !!pi?.source?.hdrFormat && !pi.tonemapping && !this.sdrFallbackFileIds.has(id);
    if (!this.engine || !trySdr) {
      this.state.setError(this.translate.instant('player.error_airplay_unsupported'), {
        message: `AirPlay receiver stopped playback: ${reason}`,
      });
      return;
    }
    this.sdrFallbackFileIds.add(id);
    this.state.setRecovering(true);
    try {
      await this.reloadStream(this.engine.currentTime, { reason: 'sdr_fallback' });
    } catch (e) {
      if (!this.state.error()) this.state.failWith(e);
    } finally {
      this.state.setRecovering(false);
    }
  }

  /** Delegates to {@link CopyFallbackController.fallBackFromLoadError}. */
  private fallBackFromRemuxOnLoadError(
    e: any, position: number, onRecovered?: () => Promise<void> | void,
  ): boolean {
    return this.copyFallback.fallBackFromLoadError(e, position, onRecovered);
  }

  /** Full technical dump for the error card's details block and "copy diagnostics": Shaka
   *  code/category/severity, failing variant, playback context, `data[]`. */
  errorDiagnostics(): string {
    const err = this.state.error();
    if (!err) return '';
    // playbackMode/hwAccel are meaningful only once a negotiation resolved; before that they hold the previous
    // title's values (state.reset() doesn't clear them).
    const dump = formatErrorDiagnostics(err, {
      currentTime: this.state.currentTime(),
      mode: this.loader.info() ? this.state.playbackMode() : undefined,
      hwAccel: this.loader.info() ? this.state.hwAccel() : undefined,
      engine: this.engineLabel(),
      url: this.lastStreamUrl,
      title: this.diagnosticsTitle(),
      device: this.diagnosticsDevice(),
      appVersion: environment.version,
    });
    return redactSecrets(dump);
  }

  /** Concrete playback engine behind the current session — `source: engine`
   *  alone can't tell desktop mpv from mobile native from a TV player. */
  private engineLabel(): string {
    if (this.isDesktopNative) return 'desktop-mpv';
    if (this.isTizenEngine()) return 'tizen-avplay';
    if (this.isWebOs) return 'webos';
    if (this.isNativeEngine()) return 'native';
    return 'shaka';
  }

  /** `Film` or `Series — S1:E2 - Episode` for the diagnostics header. */
  private diagnosticsTitle(): string {
    const title = this.mediaTitle();
    const episode = this.episodeTitle();
    return episode ? `${title} - ${episode}` : title;
  }

  /** Form factor + shell/platform + user agent, so a pasted report says which
   *  build and OS hit the error. */
  private diagnosticsDevice(): string {
    const platform = this.device.desktopPlatform() ?? this.device.tvPlatform();
    const label = platform
      ? `${this.device.formFactor()}/${platform}`
      : this.device.formFactor();
    return `${label} · ${navigator.userAgent}`;
  }

  /** Strip auth secrets before the diagnostics block is shown or copied: the
   *  stream URL carries a `?token=<JWT>` and requests use a Bearer header. */
  /** Whether this start's ABR reads the stored bandwidth: auto quality over HLS, on Shaka or the Android player. */
  private abrReadsSeed(mode: PlaybackMode): boolean {
    if (mode === 'direct' || this.activeQualityId() !== 'auto') return false;
    if (this.isTizen || this.isWebOs || this.isDesktopNative) return false;
    return !this.isNative || this.device.isAndroidNative();
  }

  /** The speed test before a play, cancelled with the op when it goes stale. */
  private async measureSpeed(op: LoadOp): Promise<void> {
    const ctl = new AbortController();
    try {
      await op.wait(this.speedTest.measureIfStale(ctl.signal));
    } catch (e) {
      ctl.abort();
      throw e;
    }
  }

  /** True when the media is Dolby Vision served untouched (DirectPlay/DirectStream), so a decode failure is a
   *  DV-capability failure. Read live at error time via the PlayerStateService probe. */
  private isDolbyVisionPassthrough(): boolean {
    const method = this.loader.info()?.playMethod;
    if (method !== 'DirectPlay' && method !== 'DirectStream') return false;
    const v = this.currentFile()?.streamInfo?.video?.[0];
    return (v?.dvProfile ?? 0) > 0;
  }

  /** GET the HLS manifest on the live sid at the playhead: a keep-alive plus prewarm that revives a GC'd
   *  session and starts ffmpeg at the resume segment (no-op if running). Skipped off HLS and offline. */
  private async prewarmCurrentStream(): Promise<void> {
    const sid = this.loader.sessionId();
    if (!sid || this.playbackMode() === 'direct') {
      return;
    }
    // A hidden tab sees the same gap from timer throttling and nobody awaits a warm encoder; the heartbeat
    // revives it. Only a visible player earns the respawn.
    if (typeof document !== 'undefined' && document.hidden) return;
    const pos = Math.floor(
      this.engine?.currentTime || this.state.currentTime() || 0,
    );
    // Same builder as the load path, so the prewarm URL can never drift from
    // what the engine actually plays.
    const res = await fetch(this.buildPlayUrl({ sid, startTime: pos }).url, { cache: 'no-store' });
    // A bad status (401 token race, 404 GC'd session) resolves silently:
    // log it so it's not invisible when the heartbeat's own recovery masks it.
    if (!res.ok) {
      console.warn(`[player] prewarm fetch failed: ${res.status} ${res.statusText}`);
    }
  }

  /** Back on this device at `position`: reload the engine, or open it for the first time when the route started
   *  on another output. The pre-handoff LiveSession was GC'd, so mint a fresh sid rather than reuse
   *  the loader's held sid, which would race the heartbeat fallback and flash a reload. */
  private async resumeLocal(s: PlaybackSnapshot): Promise<void> {
    if (this.destroyed) return;
    if (this.onScreen) this.screen.applyLandscapeOnOpen();
    const adopted = this.itemAdopted;
    this.itemAdopted = false;
    // A launch that ended before its first load settled left no engine: that one reopens through `startLocal`.
    const reload = !!this.engine && this.postLoadDone;
    try {
      if (!reload) this.state.loading.set(true);
      if (await this.openLocal(s, reload ? 'reload' : 'resume') && reload && adopted) {
        await this.completeEpisodeSwitchSetup();
      }
    } catch (e) {
      // No retry path after a handoff: surface a terminal error instead of a silently dead player.
      if (this.destroyed) return;
      if (e instanceof LoadTimeoutError) void this.recovery.recoverFromLostSession('other');
      else this.recovery.fail({ thrown: e });
    }
  }

  /** The one way this device's engine opens: the first launch and every hand-back apply position, pause and picks here. */
  private async openLocal(
    { position, paused, tracks }: { position: number | undefined; paused: boolean; tracks: LaunchTracks | null },
    how: 'launch' | 'resume' | 'reload',
  ): Promise<boolean> {
    this.resumePaused = paused;
    try {
      if (how !== 'reload') {
        this.launchTracks = tracks;
        return await this.startLocal(position, how);
      }
      await this.adoptTracks(tracks);
      const reloaded = await this.loader.run(
        'resume',
        (op) => this.refreshSidAndReload(op, position ?? 0, { preservePause: false, unmute: true, paused }),
        true,
      );
      return reloaded ?? false;
    } finally {
      this.resumePaused = false;
    }
  }

  /** The route opened while another output plays: no engine. The route's item goes there when it differs. */
  private async openOnOutput(resumeTime: number | undefined, paused: boolean): Promise<void> {
    if (this.session.claimOpened(this.mediaFileId)) return;
    const cur = this.session.output()?.item();
    if (cur && cur.mediaId === this.mediaId && cur.episodeId === this.episodeId) return;
    await this.session.play(
      {
        fileId: this.mediaFileId,
        mediaId: this.mediaId,
        episodeId: this.episodeId,
        positionSeconds: resumeTime,
        paused,
        tracks: this.launchTracks ?? undefined,
      },
      { fromStart: resumeTime === 0 },
    );
  }

  /** Set once the route took over an item the output switched to; the next local load finishes its setup. */
  private itemAdopted = false;
  private outputFollowing = false;

  /** The output moved to another item on its own (next, auto-next, party): the route follows, so saves, "this
   *  device" and the header refer to what plays. */
  private readonly followOutputEffect = effect(() => {
    const item = this.session.playing();
    untracked(() => {
      if (!this.outputFollowing || this.destroyed || !item || item.fileId === this.mediaFileId) return;
      void this.adoptOutputItem(item);
    });
  });

  private async adoptOutputItem(item: { fileId: number; mediaId: number; episodeId?: number }): Promise<void> {
    this.setItem({ fileId: item.fileId, episodeId: item.episodeId });
    this.loader.forget();
    this.itemAdopted = true;
    this.resetTrackState();
    this.followItemInUrl(item);
    if (item.mediaId !== this.mediaId) {
      this.setItem({ mediaId: item.mediaId });
      const media = await this.access.media(item.mediaId, { silent: true }).catch((e) => {
        console.warn('[player] media fetch failed for the adopted item', item.mediaId, e);
        return null;
      });
      if (this.destroyed || this.mediaFileId !== item.fileId) return;
      // The previous title's record never stands in for the new one.
      this.setItem({ media });
    }
    if (this.media) this.applyMedia(this.media);
    this.queueCtl.itemStarted();
    const duration = (this.currentFile()?.streamInfo as any)?.durationSeconds;
    if (duration > 0) this.state.duration.set(duration);
    this.resolveAudioTarget();
    await this.planSubtitleDelivery();
  }

  /** Route reuse keeps the player mounted; replaceUrl keeps the old item out of history. */
  private followItemInUrl(item: { fileId: number; mediaId: number; episodeId?: number }, params: Params = this.route.snapshot.queryParams): void {
    if (this.offPage.active()) return;
    const { episodeId: _prev, ...rest } = params;
    const queryParams = { ...rest, mediaId: item.mediaId, ...(item.episodeId ? { episodeId: item.episodeId } : {}) };
    this.navbar.markAsBackNavigation();
    void this.router.navigate([this.access.playerPath, item.fileId], { queryParams, replaceUrl: true });
  }

  /** A reload negotiates from the player's own picks, so the ones made on the other output are moved over
   *  first, mapped to what this device can do with them. */
  private async adoptTracks(tracks: LaunchTracks | null): Promise<void> {
    const picked = launchPickFor(tracks, this.mediaFileId);
    if (!picked) return;
    if (picked.audioStreamIndex != null) this.activeAudioStreamIndex = picked.audioStreamIndex;
    if (picked.subtitleId === undefined) return;
    const sub = (await this.itemSubtitles()).find((s) => s.id === picked.subtitleId);
    this.subs.activeSubtitleId.set(sub?.id ?? null);
    this.subs.activeBurnInId = sub && this.subs.burnsIn(sub) ? (sub.subtitleDbId ?? null) : null;
  }

  /** A reload resets the pipeline to the default rate: re-apply, then read back so an engine that refuses moves
   *  the control instead of the UI lying. */
  private restorePlaybackRate(): void {
    // 0 is Shaka holding the picture while it buffers, not a speed: it restores its own.
    if (!this.engine || this.engine.playbackRate === 0) return;
    const wanted = this.playbackRate();
    if (wanted !== 1) this.engine.playbackRate = wanted;
    this.playbackRate.set(this.engine.playbackRate);
  }

  onSpeedChange(rate: number) {
    if (!this.engine || this.partyCtl.active()) return;
    this.engine.playbackRate = rate;
    // Read back rather than trust the request: an engine can silently keep the previous rate (e.g. Tizen AVPlay
    // outside READY/PLAYING/PAUSED).
    this.playbackRate.set(this.engine.playbackRate);
    this.edl.rearm();
  }

  /** Whether the episode reached the backend's completion threshold (within 30s of the end, or past 90%); a
   *  finished episode's "back" goes to the next one. */
  private episodeFinished(): boolean {
    // A pre-roll item reading past 90% must not send "back" to the next episode.
    if (this.preRollActive()) return false;
    return videoFinished(this.currentTime(), this.duration());
  }

  /** What the shared heartbeat reports for this page, including its final beat after the output is detached. */
  private readonly heartbeatSource: HeartbeatSource = {
    access: this.access,
    output: () => this.currentOutput(),
    item: () => ({ mediaId: this.mediaId, fileId: this.mediaFileId, episodeId: this.episodeId }),
    reportable: () => {
      if (this.loader.switching() || this.state.error()) return false;
      // mediaFileId is the pre-roll's while mediaId still names the film: an escaped beat would stamp the film's row with the trailer's position.
      if (!this.mediaId || this.preRollActive()) {
        console.warn('[player] heartbeat: no active media or pre-roll in progress, skipping');
        return false;
      }
      return true;
    },
    offline: () => !this.source.served,
    reading: ({ position, duration }) => {
      // The clock reads 0 until the load's seek to the resume point lands, so report where the load is headed; any true reading retires it.
      if (position > 0) this.pendingStartTime = 0;
      else if (this.pendingStartTime > 0) position = this.pendingStartTime;
      return { position, duration: duration || this.engine?.duration || 0 };
    },
    extras: (sessionId) => {
      const extras: ReturnType<HeartbeatSource['extras']> = { castDevice: this.castService.deviceName() ?? undefined };
      if (!sessionId) return extras;
      extras.episodeLabel = this.episodeTitle() || null;
      if (this.engine && !this.state.error()) {
        extras.qoe = this.qoe.current(sessionId) ?? undefined;
        if (this.source.served) this.qualityManager.rememberBandwidth(extras.qoe?.bandwidthBps);
        void this.qoe.refresh(this.engine, sessionId);
      }
      return extras;
    },
    background: (beat) => {
      // The WebView is suspended in PiP and with the screen off: the native side repeats this beat meanwhile.
      const engine = this.engine;
      if (!(engine instanceof NativeEngine) || !this.source.served) return;
      return beat.token().then((token) => {
        if (token) engine.setHeartbeat({ url: beat.url, token, body: beat.body });
      });
    },
    onLostSession: () => this.recovery.recoverFromLostSession('session_lost'),
    onBeatFailed: () => this.recovery.markResumeDue(),
  };

  private readonly unregisterHeartbeat = this.heartbeat.register(this.heartbeatSource, 'page');

  /** Another device took the account session: stay as its view, else close like a back and hand over what it takes to start again. */
  private readonly unregisterSession = this.sessionSync.registerPlayer({
    sessionId: () => this.activeSessionId(),
    // Watching another device's session is not playing: observing it must not stop.
    active: () => !this.session.viewing(),
    report: () => void this.savePosition(),
    yield: async (keepOpen) => {
      const { mediaId, mediaFileId: fileId } = this;
      if (!mediaId || !fileId) return;
      // The view needs the new owner to observe: read the session before the route commits to it.
      if (keepOpen && !this.offPage.active() && this.engine && this.session.isLocal() && !this.loader.busy() && !this.preRollActive() && (await this.sessionSync.refresh(), this.sessionSync.observableOwner())) {
        await this.savePosition();
        if (await this.session.yieldToView()) return;
      }
      this.closePlayer();
    },
  });

  // The view closes like a back once the owner plays no video; another file of it is followed by `followOutputEffect`.
  private readonly viewEndEffect = effect(() => {
    const end = this.session.viewEnd();
    if (!end) return;
    untracked(() => {
      this.onBack();
      this.session.handOverView(end);
    });
  });

  /** iOS drops the receiver's flag for as long as the player holds no item, the audio route still on it. */
  private onReceiver(): boolean {
    return this.airPlay.videoActive() || (this.airPlay.routeActive() && (this.state.reloading() || this.loader.switching()));
  }

  /** Set once playback is over, so that leaving the page closes the player whatever shows its picture. */
  private over = false;

  private readonly detachOffPage = this.offPage.attach({
    // A remount detours through `/`: that one must destroy this player.
    outlivesPage: () =>
      !this.over && !this.destroyed && this.onReceiver() && this.session.isLocal() && !!this.engine && !this.error() && this.access.keepsPlaying()
      && !this.partyCtl.active() && !this.router.getCurrentNavigation()?.extras.skipLocationChange,
    fileId: () => this.mediaFileId,
    left: () => {
      this.leaveScreen();
      releaseEngineSurface();
      this.session.endView();
    },
    shown: () => {
      this.closing.set(false);
      this.enterScreen();
      if (this.isNativeEngine()) showEngineSurface();
      this.session.beginRoute();
      this.chrome.show();
    },
  });

  /** Off its page the player shows no picture here: it comes back on an error, or once the receiver let go. */
  private readonly returnToPageEffect = effect((onCleanup) => {
    if (!this.offPage.active() || !this.session.isLocal()) return;
    if (!this.error() && (this.airPlay.videoActive() || this.loading() || this.state.reloading())) return;
    const timer = setTimeout(() => this.session.openPlayer(), this.error() ? 0 : RECEIVER_GONE_MS);
    onCleanup(() => clearTimeout(timer));
  });

  private onScreen = false;

  /** What the player holds of the screen and the keyboard while its page shows. */
  private enterScreen(): void {
    this.onScreen = true;
    this.screen.open();
    void this.keyboardOverlay.enter();
    document.addEventListener('keydown', this.keyboard.onKeyDown);
    window.addEventListener('app:playerBack', this.onPlayerBackEvent);
  }

  private leaveScreen(): void {
    if (!this.onScreen) return;
    this.onScreen = false;
    this.screen.close();
    this.keyboardOverlay.leave();
    document.removeEventListener('keydown', this.keyboard.onKeyDown);
    window.removeEventListener('app:playerBack', this.onPlayerBackEvent);
  }

  /** Playback is over or stopped: the player goes, whether or not its page shows. */
  private closePlayer(): void {
    this.over = true;
    if (this.offPage.active()) this.offPage.close();
    // A navigation already takes the viewer elsewhere: a back of our own would cancel it.
    else if (!this.router.getCurrentNavigation()) this.onBack();
  }

  /** The viewer leaves the page; a video a receiver shows plays on. */
  onBack() {
    if (!this.offPage.keeps()) {
      this.over = true;
      this.loader.abort();
      this.detachLocalOutput();
    }
    this.savePosition();
    const kind = this.media?.type ?? this.source.mediaType ?? 'movie';
    const next = this.queue.peekNext();
    const landing = this.episodeFinished() && next?.mediaId === this.mediaId ? (next.episodeId ?? this.episodeId) : this.episodeId;
    const target = backTarget({
      origin: this.navHistory.originUrl,
      mediaId: this.mediaId,
      detail: this.access.detailUrl(this.mediaId, kind, landing),
    });
    // Same handoff as a media card: the detail page paints from the record the player holds.
    const handoff = this.media && target.startsWith(`/${kindOf(kind).segment}/${this.mediaId}`) ? { media: this.media } : undefined;
    // Landing on the origin pops /watch (replaceUrl would stack a duplicate); another target replaces it. Either
    // way the NavigationEnd is marked a back-pop so /watch isn't pushed on NavbarService's history.
    this.navbar.markAsBackNavigation();
    const prev = this.navHistory.originUrl;
    void this.animateClose().then(() => {
      // A load that replaced this player during the animation must not be navigated back over.
      if (this.destroyed) return;
      if (prev && prev.split('?')[0] === target.split('?')[0]) {
        history.back();
        return;
      }
      if (target === '/') {
        void this.router.navigate(['/'], { replaceUrl: true });
        return;
      }
      void this.router.navigateByUrl(target, { replaceUrl: true, state: handoff });
    });
  }

  /** Hold the navigation for the closing animation, run on the player over the app background (the destination
   *  isn't mounted yet); with a view transition available it animates over the destination instead. */
  private async animateClose(): Promise<void> {
    // A native surface renders outside the WebView, so the player owns no pixels
    // here to shrink — animating them just fades the page to black.
    if (document.documentElement.classList.contains('native-player-active')) return;
    if (viewTransitionsEnabled()) return;
    this.closing.set(true);
    await new Promise((resolve) =>
      setTimeout(resolve, PlayerComponent.closeAnimationMs),
    );
  }

  /** Retry a cold-open failure (playback never started). */
  onRetry() {
    // ponytail: route bounce instead of extracting initPlayback(); extract it if the flicker shows.
    this.state.error.set(null);
    const target = this.router.url;
    void this.router
      .navigateByUrl(homeOf(this.router.url), { skipLocationChange: true })
      .then(() => this.router.navigateByUrl(target, { replaceUrl: true }));
  }

  onOpenMedia() {
    if (!this.offPage.keeps()) {
      this.over = true;
      this.detachLocalOutput();
    }
    this.savePosition();
    const kind = this.media?.type ?? 'movie';
    void this.router.navigateByUrl(this.access.detailUrl(this.mediaId, kind, this.episodeId), { replaceUrl: true });
  }

  // ── Offline subtitles ──

  /** The downloaded subtitles of the file, in manifest order like the online list. */
  private async offlineSubtitleOptions(task: DownloadTask | undefined): Promise<SubtitleOption[]> {
    const stored: { sub: OfflineSubtitle; url: string }[] = [];
    for (const sub of task?.offlineSubtitles ?? []) {
      // Native: file:// URI (must match preloaded URLs for track matching).
      // Web: blob URL (Shaka handles both).
      const url = await this.downloadManager.playerFileUrl(sub.key);
      if (url) stored.push({ sub, url });
    }
    const rank = ({ sub }: { sub: OfflineSubtitle }) => subtitleManifestRank(sub.trackKey ?? `offline-${sub.key}`);
    return stored.sort((a, b) => rank(a) - rank(b)).map(({ sub, url }, i) => ({
      id: `offline-${sub.key}`,
      trackKey: sub.trackKey,
      // Built at playback so labels follow the current locale and settings; older
      // downloads only kept their one-line label.
      ...(sub.hearingImpaired != null
        ? this.trackManager.describeSubtitle(sub, i + 1)
        : { label: sub.label, menuHead: sub.label, menuSub: '' }),
      url,
      language: sub.language,
      languageTag: sub.languageTag,
      isImage: isImageBasedSubtitleCodec(sub.codec),
      imageFile: isImageBasedSubtitleCodec(sub.codec),
      forced: sub.forced ?? false,
      hearingImpaired: sub.hearingImpaired,
      providerType: sub.providerType,
    }));
  }

  /** Apply the user's subtitle style to a native engine, plus the bar-clearance bump (the WebKit `::cue` shift
   *  used in browser mode doesn't apply on ExoPlayer/AVPlayer). */
  private applyNativeSubtitleStyle() {
    // NativeEngine and TizenEngine both expose `setSubtitleStyle` (Shaka uses applySubtitleStyle()); duck-typed
    // to avoid importing TizenEngine just for the type.
    if (!(this.engine && typeof (this.engine as NativeEngine).setSubtitleStyle === 'function')) {
      return;
    }
    const s = this.playerSettings.get();
    const extraMargin = this.nativeSubtitleBottomBump();
    (this.engine as NativeEngine).setSubtitleStyle({
      size: s.subtitleSize,
      color: s.subtitleColor,
      shadow: s.subtitleShadow,
      background: s.subtitleBackground,
      bottomMargin: s.subtitleBottomMargin + extraMargin,
      topMargin: s.subtitleTopMargin + this.nativeSubtitleTopBump(),
    });
  }

  // ── Subtitles ──

  /** Load audio tracks: the engine's own once it lists them, else the streamInfo
   *  fallback (`si-*`), which a backend reload switches. */
  private loadAudioTracks() {
    if (!this.engine) return;

    // Wait a moment for the engine to parse the manifest/file
    if (this.audioTracksTimer) clearTimeout(this.audioTracksTimer);
    this.audioTracksTimer = setTimeout(() => {
      if (!this.engine) return;

      // Native engines populate audio tracks via audioTracksChanged event.
      // If already populated, don't overwrite.
      if (this.isNativeEngine() && this.availableAudioTracks().length > 1) return;

      const engineTracks = this.engine.getAudioTracks();
      const streams = this.audioStreamInfo();
      // An engine that folds renditions by language enumerates fewer tracks
      // than the source: keep streamInfo so none leaves the menu.
      const foldsTracks =
        !!this.deviceProfileService.getProfile().dedupesAudioByLanguage &&
        engineTracks.length < streams.length;

      if (engineTracks.length <= 1 || foldsTracks) {
        // Offline: don't show si-* fallback tracks — they can't be switched
        // via the engine. Only real engine-detected tracks are switchable.
        if (!this.source.served || streams.length <= 1) return;
        this.adoptAudioTracks(
          streams.map((a, i) => ({ id: `si-${i}`, language: a.language ?? 'und', label: '' })),
        );
        return;
      }
      this.adoptAudioTracks(engineTracks);
    }, 2000);
  }

  /** Keep `activeAudioTrackId` pointing at a track in the list, or the selector shows no language selected;
   *  `preferred` is the engine's own active track, used when the current id is gone. */
  private reconcileActiveAudioTrack(
    tracks: { id: string }[],
    preferred?: string | null,
  ): void {
    if (!tracks.length) return;
    const current = this.activeAudioTrackId();
    if (current && tracks.some((t) => t.id === current)) return;
    this.activeAudioTrackId.set(
      (preferred && tracks.some((t) => t.id === preferred) ? preferred : null) ??
        tracks[0].id,
    );
  }

  /** A viewer's audio pick: remembered for the title, then applied. */
  onPickSubtitle(id: string | null): void {
    const o = this.elsewhere();
    if (o) o.selectSubtitle(o.availableSubtitles().find((x) => x.id === id) ?? null);
    else void this.subs.selectById(id);
  }

  async onSelectAudioTrack(trackId: string) {
    const o = this.elsewhere();
    if (o) {
      o.selectAudio(o.availableAudioTracks().find((x) => x.id === trackId) ?? null);
      return;
    }
    this.chrome.resetHideTimer();
    if (!this.isAudioPlayable(trackId)) return;
    this.trackManager.saveAudioSelection(
      trackId, this.availableAudioTracks(), this.mediaId, this.audioStreamInfo(),
    );
    await this.applyAudioTrack(trackId);
  }

  /** Makes `trackId` the target audio; a later reloadStream() sends its streamInfo index to /playback-info,
   *  otherwise the new master marks the old rendition DEFAULT=YES and the language reverts. */
  private async applyAudioTrack(trackId: string): Promise<void> {
    const request = ++this.audioRequest;
    const tracks = this.availableAudioTracks();
    const fromLabel = tracks.find((t) => t.id === this.activeAudioTrackId())?.label;
    this.activeAudioTrackId.set(trackId);
    const index = streamIndexForTrack(
      trackId, this.availableAudioTracks(), this.audioStreamInfo(), this.activeAudioStreamIndex,
    );
    if (index != null) this.activeAudioStreamIndex = index;
    this.audioSwitchPending = trackId;

    // si-* tracks (the streamInfo fallback) and an engine that can't switch in place only follow a backend
    // reload marking the new audio index DEFAULT. Offline: nothing to reload.
    if (trackId.startsWith('si-') || !this.switchesAudioInPlace()) {
      this.audioSwitchPending = null;
      if (!this.source.served) {
        console.warn('[player] applyAudioTrack: no backend to reload for offline playback', trackId);
        return;
      }
      const toLabel = tracks.find((t) => t.id === trackId)?.label;
      await this.reloadStream(undefined, { reason: 'audio', from: fromLabel, to: toLabel });
      return;
    }

    // Engine-level audio switch. Capture the pause intent first: a native engine reloads the stream to switch
    // track and comes back playing, which must not resume a paused user.
    const wasPaused = this.pauseIntent();
    if (this.isNativeEngine()) this.state.buffering.set(true);
    this.qoeGraceUntil = Number.MAX_SAFE_INTEGER;
    try {
      await this.engine?.selectAudioTrack(trackId);
    } finally {
      this.qoeGraceUntil = Date.now() + 3_000;
      // A newer switch owns the buffering veil and the play state now.
      if (request === this.audioRequest) {
        if (this.isNativeEngine()) this.state.buffering.set(false);
      }
    }
    if (request === this.audioRequest) this.restorePlayState(wasPaused);
  }

  protected get syncMediaId() { return this.mediaId; }
  protected get syncMediaFileId() { return this.mediaFileId; }

  protected onTapOverlay() {
    if (this.elsewhere()) return;
    if (this.subs.syncHidesControls()) this.onTogglePlay();
    else this.chrome.toggle();
  }

  // Bound DOM handlers kept as stable references so ngOnDestroy can remove
  // them — inline closures would pin this route-scoped component per session.
  private onSeeking = () => {
    this.lastSeekAt = Date.now();
  };
  private onSeeked = () => {
    this.lastSeekAt = Date.now();
    this.recovery.resetStallWatchdog();
    // Forced: a jump can't be interpolated by a controller, so waiting for the ten-second cadence left other
    // remotes on a stale position. No loop: a controller only sends on a gesture.
    void this.savePosition(true);
  };
  private spriteAbort?: AbortController;

  // ── Event handlers ──

  private onBeforeUnload = () => {
    this.qoe.setStalled(false, { sessionId: this.activeSessionId(), position: this.engine?.currentTime ?? 0 });
    this.keepalivePositionSave();
    if (this.session.isLocal()) {
      this.qoe.onTeardown(this.activeSessionId());
      this.qoe.flushKeepalive(this.activeSessionId());
      this.fireAndForgetStopSessions(this.activeSessionId());
    }
  };

  /** Home, input switch and standby hide the app without unloading it: bank the position and pause; the engine
   *  releases and reacquires its own decoder. */
  private onTvVisibility = () => {
    if (document.visibilityState === 'hidden') this.bankAndPause();
  };

  private bankAndPause(): void {
    void this.savePosition(true);
    void this.pausePlayback();
  }

  private onPlayerBackEvent = () => {
    // Desktop: Escape leaves the native (SDL) compositor fullscreen first, before closing controls or exiting.
    if (
      this.isDesktopNative &&
      this.engine instanceof DesktopEngine &&
      this.engine.fullscreen
    ) {
      this.engine.setFullscreen(false);
      return;
    }
    // TV remote Return and desktop Escape close a visible controls bar first, then exit on the next press;
    // phones and tablets exit directly (touch users dismiss controls by tapping the video).
    if ((this.device.isTv() || this.device.isDesktop()) && this.chrome.visible() && !this.elsewhere()) {
      this.chrome.hide();
      return;
    }
    this.onBack();
  };

  private onPipModeChanged = (e: Event) => {
    const isInPip = (e as CustomEvent).detail?.isInPipMode ?? false;
    this.inPipMode.set(isInPip);
  };

  private onPipAction = (e: Event) => {
    const action = (e as CustomEvent).detail?.action;
    if (action === 'togglePlayback') {
      this.onTogglePlay();
    }
  };

  onCloseStats() {
    this.statsVisible.set(false);
  }

  /** The rectangle this client should remove: only when this copy is the one
   *  playing (`videoCopyStream`) - a re-encode already cut it server-side. */
  activeCropRect(): CropRect | undefined {
    const info = this.source.info();
    return info?.videoCopyStream ? info.source?.crop : undefined;
  }

  /** Push the black-bar rectangle onto the active engine: mpv crops
   *  decode-side, every other engine gets {@link WebVideoCropController}'s CSS crop. */
  private applyVideoCrop(): void {
    const c = this.activeCropRect();
    if (this.isDesktopNative) {
      this.engine?.configure?.({
        videoCrop: c ? `${c.width}x${c.height}+${c.x}+${c.y}` : null,
      });
      this.desktopCropApplied.set(!!c && !!this.engine);
      return;
    }
    // Duck-typed: the native and AVPlay engines crop on their plane, and naming AVPlay here would bundle it.
    const plane = this.engine as Pick<NativeEngine, 'setCrop'> | null;
    if (typeof plane?.setCrop === 'function') {
      const { width, height } = this.sourceSize();
      this.nativeCropApplied.set(plane.setCrop(c, width, height));
      return;
    }
    this.webCrop.refresh();
  }

  // ── WebVideoCropHost (see web-video-crop-controller.ts) ──
  cropsAtOutput(): boolean {
    return this.isDesktopNative || this.isNativeEngine();
  }
  sourceSize(): { width: number; height: number } {
    const source = this.source.info()?.source;
    return { width: source?.width ?? 0, height: source?.height ?? 0 };
  }
  fit(): 'contain' | 'cover' {
    return this.fillScreen() ? 'cover' : 'contain';
  }
  containerElement(): HTMLElement | undefined {
    return this.containerEl()?.nativeElement;
  }
  videoElement(): HTMLVideoElement | undefined {
    return this.videoEl()?.nativeElement;
  }

  async onSelectQualityById(id: string) {
    const o = this.elsewhere();
    if (o) {
      const pick = o.availableQualities().find((q) => q.id === id);
      if (pick) o.selectQuality(pick);
      return;
    }
    const option = this.availableQualities().find(q => q.id === id);
    if (!option) return;
    // Re-selecting the active rung is a no-op: reloadStream() would still kill + re-mint the session for no
    // change.
    if (id === this.activeQualityId()) {
      this.chrome.resetHideTimer();
      return;
    }
    const mode = this.playbackMode();
    const from = this.availableQualities().find(q => q.id === this.activeQualityId())?.totalBitrateBps;
    this.qoe.onQualitySwitch(this.activeSessionId(), this.engine?.currentTime ?? 0, option.totalBitrateBps, from);
    // A rung below source, or any rung on the HLS ladder, re-negotiates; `original` in direct play doesn't.
    // When reloading pass engine=null so no variant is picked that the reload discards (re-applied after load).
    const willReload = mode !== 'direct' || id !== 'original';
    this.qualityManager.selectQuality(option, willReload ? null : this.engine, mode, false, true);
    if (willReload) {
      await this.reloadStream(undefined, { reason: 'quality' });
    }

    this.chrome.resetHideTimer();
  }

  // ── Private helpers ──

  /** Reload the stream (burn-in toggle, audio switch, quality). User-initiated, so re-arm the native recovery guard;
   *  one asked while a load runs waits in the loader's slot, with `at` overriding the resume anchor. */
  async reloadStream(at?: number, why: ReloadWhy = { reason: 'other' }): Promise<LoadOutcome> {
    if (!this.engine) return 'superseded';
    return this.loader.reload({ at, why }, (op, req) => this.userReload(op, req));
  }

  private async userReload(op: LoadOp, req: ReloadRequest): Promise<void> {
    const engine = this.engine;
    if (!engine) return;
    engine.resetRecoveryGuard();
    // A locked seekbar holds a target the engine hasn't reached: anchor there,
    // or a mid-seek switch restarts where the user just left.
    const anchor = req.at ?? (this.state.seekLocked() ? this.currentTime() : engine.currentTime);
    this.qoe.onReload(this.activeSessionId(), anchor, req.why ?? { reason: 'other' });
    try {
      await this.refreshSidAndReload(op, anchor, { preservePause: true, unmute: false, restart: true });
      this.recovery.clearEpisode();
    } catch (e) {
      if (!isLoadSuperseded(e)) this.recoverOnceEnded(op);
      throw e;
    }
  }

  /** A recovery's reload: yields to the load that already runs, since that one owns the session. */
  private async recoverStream(pos: number): Promise<'done' | 'superseded'> {
    if (!this.engine || !this.mediaFileId) return 'done';
    // A copy only fails while playing: a pause then is the engine's own (mpv at the end of a file).
    const preservePause = this.source.served;
    const out = await this.loader.recover((op) =>
      this.loadSourceAt(op, pos, { preservePause, unmute: false, follow: true }),
    );
    return out === undefined ? 'superseded' : 'done';
  }

  /** Negotiate the stream of the current file, adopt it and load it: the part a reload and an episode switch share.
   *  `start` runs once the info is adopted and gives the position the URL and the engine start from. */
  private async negotiateAndLoad(
    op: LoadOp,
    o: {
      negotiateAt?: number;
      timeoutMs?: number;
      start: (pi: PlaybackInfoResponse) => { url?: number; load?: number };
      onLoaded?: () => void;
    },
  ): Promise<void> {
    const engine = this.engine!;
    const leavesLocalCopy = !this.source.served;
    const pi = await op.negotiate((replaces) =>
      this.negotiatePlayback(o.negotiateAt, {}, { replaces, timeoutMs: o.timeoutMs }),
    );
    this.adoptPlaybackInfo(pi);
    // Refresh a near-expiry stream token first: segment and subtitle URLs bake it in.
    await op.wait(this.requireStreamToken());
    if (leavesLocalCopy) await op.wait(this.adoptServerTracks());
    const start = o.start(pi);
    const { url, mimeType } = this.buildPlayUrl({ startTime: start.url });
    await op.wait(this.prepareLoad());
    await op.load(engine, url, start.load, mimeType);
    op.loaded();
    o.onLoaded?.();
    const owed = this.setupOwed;
    this.setupOwed = null;
    if (owed) op.after(async () => owed());
    this.qualityManager.applyQualityPreferenceAfterLoad(engine, this.playbackMode());
    this.restorePlaybackRate();
    this.landAimedSeek(op, start.load ?? start.url ?? 0);
  }

  /** The reload sequence around {@link negotiateAndLoad}. The URL always carries `startAt`;
   *  `restart` (user switch) also pauses the old stream first, else the session is refreshed behind a live one. */
  private async reloadAt(
    op: LoadOp,
    pos: number,
    opts: { preservePause: boolean; unmute: boolean; restart: boolean; paused?: boolean; follow?: boolean },
  ): Promise<void> {
    const engine = this.engine!;
    const at = this.reloadStartAt(pos) ?? 0;
    const endReload = this.state.beginReload();
    try {
      // Capture the viewer's play/pause intent before the teardown: a switch must not resume a paused player.
      const wasPaused = opts.paused ?? (opts.preservePause ? this.pauseIntent() : false);
      // The new stream restarts at `at`: the old one must not play on through the renegotiation.
      if (opts.restart) await op.wait(engine.pause().catch(() => {}));
      if (opts.unmute) engine.muted = false;
      await op.wait(this.refreshItemSubtitles());
      await this.negotiateAndLoad(op, {
        negotiateAt: at,
        // A request sent on a keep-alive socket a NAT dropped never answers; the abort frees it for the retry.
        timeoutMs: RELOAD_NEGOTIATE_TIMEOUT_MS,
        start: () => {
          engine.keepFrame = opts.restart;
          // A stream that played on through the negotiation resumes where it got to, not where it was asked.
          const reached = opts.follow && this.state.advancing() ? this.reloadStartAt(engine.currentTime) : undefined;
          const from = op.start(reached ?? at) ?? 0;
          return { url: from, load: opts.restart || from > 0 ? from : undefined };
        },
      });
      op.check();
      this.restorePlayState(wasPaused);
      op.after(() => this.subs.restoreSubtitle(at));
    } finally {
      endReload();
    }
  }

  /** The 10 s cadence loses up to 10 s of resume point when the window closes; HttpClient requests die with the page. */
  private keepalivePositionSave(): void {
    const pos = this.state.seekLocked() ? this.state.currentTime() : (this.engine?.currentTime ?? 0);
    if (!this.mediaId || !this.mediaFileId || this.preRollActive() || !this.session.isLocal() || this.loader.switching()) return;
    if (!Number.isFinite(pos) || pos <= 0) return;
    void this.access.writePositionOnExit(this.mediaId, {
      positionSeconds: pos,
      durationSeconds: this.engine?.duration || this.duration() || 0,
      mediaFileId: this.mediaFileId,
      episodeId: this.episodeId,
    });
  }

  private fireAndForgetStopSessions(sid: string | undefined) {
    // Release this device's session on exit, DirectPlay included, so its "now watching" row clears at once
    // instead of lingering until the backend idle reap.
    if (!sid) return;
    const { url, init } = this.streamingApi.stopSessionRequest(sid, this.access);
    fetch(url, init).catch(() => {});
  }

  /** Get the currently active variant track. */
  private getActiveVariant(): VariantTrack | null {
    return this.engine?.getVariantTracks?.().find((t) => t.active) ?? null;
  }

  /** Where the load in flight is seeking to; see {@link heartbeatSource}. */
  private pendingStartTime = 0;

  /** Active audio as a streamInfo index, the one space the backend, detail header and clients agree on (a
   *  shaka-* id is engine-local). */
  private activeAudioIndex(): number | null {
    if (this.activeAudioStreamIndex != null) return this.activeAudioStreamIndex;
    const id = this.activeAudioTrackId();
    const pos = this.availableAudioTracks().findIndex((t) => t.id === id);
    return pos >= 0 ? pos : null;
  }

  private heartbeatOnNativeTick = () => this.heartbeat.beatIfDue();

  private savePosition(force = false): Promise<void> {
    return this.heartbeat.beat(force);
  }

  /** Push subtitle appearance to both renderers: CSS variables on .player-container for UITextDisplayer (DOM),
   *  and a global <style> targeting video::cue for NativeTextDisplayer (fallback / WebKit fullscreen). */
  private applySubtitleStyle() {
    const s = this.playerSettings.get();
    const fontSize = SUBTITLE_SIZE_MAP[s.subtitleSize] ?? SUBTITLE_SIZE_MAP['normal'];
    const color = SUBTITLE_COLOR_MAP[s.subtitleColor] ?? '#ffffff';
    const shadow = SUBTITLE_SHADOW_MAP[s.subtitleShadow] ?? 'none';
    const bg = SUBTITLE_BG_MAP[s.subtitleBackground] ?? 'transparent';

    // CSS variables for the UITextDisplayer path plus the WebKit cue bottom-margin lift, set on the container
    // so the variable reaches both the <video> shadow pseudo and the .shaka-text-container sibling.
    const container = this.containerEl()?.nativeElement;
    if (container) {
      container.style.setProperty('--cue-font-size', fontSize);
      container.style.setProperty('--cue-color', color);
      container.style.setProperty('--cue-bg', bg);
      container.style.setProperty('--cue-shadow', shadow);
      container.style.setProperty('--cue-bottom-margin', `${s.subtitleBottomMargin}vh`);
      container.style.setProperty('--cue-top-margin', `${s.subtitleTopMargin}vh`);
    }
    const video = this.videoEl()?.nativeElement;
    if (video) {
      video.style.setProperty('--cue-bottom-margin', `${s.subtitleBottomMargin}vh`);
    }

    // Native VTTCue path: global <style> fallback for Shaka's NativeTextDisplayer (e.g. WebKit fullscreen) and
    // non-Shaka native engines.
    const css = `video::cue {
  font-size: ${fontSize} !important;
  color: ${color} !important;
  background: ${bg} !important;
  background-color: ${bg} !important;
  text-shadow: ${shadow};
  line-height: 1.2 !important;
}`;
    if (!this.subtitleStyleEl) {
      this.subtitleStyleEl = document.createElement('style');
      document.head.appendChild(this.subtitleStyleEl);
    }
    this.subtitleStyleEl.textContent = css;
  }

  private removeSubtitleStyle() {
    if (this.subtitleStyleEl) {
      this.subtitleStyleEl.remove();
      this.subtitleStyleEl = null;
    }
  }

  private async loadSpriteMetadata(): Promise<void> {
    this.spriteAbort?.abort();
    const { signal } = (this.spriteAbort = new AbortController());
    try {
      // A copy saved without previews borrows the server's.
      const files =
        (await this.source.previews()) ?? (this.network.isOnline() ? await this.stream.previews() : null);
      if (!files || signal.aborted) return;
      const res = await fetch(files.metadata, { signal });
      if (!res.ok) return;
      const meta: SpriteMetadata = await res.json();
      this.spriteMetadata.set(meta);
      this.spriteUrl.set(files.sheet);
      // Decode now, not on the first arrow press: the sheet is one large image, and a lazy fetch leaves the
      // first scrub previewing an empty tooltip.
      new Image().src = files.sheet;
    } catch {
      // Sprite not available or aborted on teardown — tooltip shows time only
    }
  }

}
