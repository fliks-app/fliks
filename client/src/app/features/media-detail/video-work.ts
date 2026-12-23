import { Directive, computed, effect, inject, input, signal, untracked, viewChild } from '@angular/core';
import { TranslateService } from '@ngx-translate/core';
import { MediaService, type Media, type MediaCastEntry, type MediaCollection, type MediaCrewEntry, type Season } from '../../core/services/api/media.service';
import type { CacheRead } from '../../core/interceptors/cache.interceptor';
import { StreamingApiService, type MediaResumeInfo, type NextUp } from '../../core/services/api/streaming-api.service';
import { AuthService } from '../../core/services/auth.service';
import { MetadataEditorService } from '../../core/services/metadata-editor.service';
import { SpoilerService } from '../../core/services/spoiler.service';
import { TvService } from '../../core/services/tv.service';
import { ToastService } from '../../core/services/toast.service';
import { ConfirmationService } from '../../core/services/confirmation.service';
import { TrackingModalService } from '../../core/services/tracking-modal.service';
import { DownloadAssetsService } from '../../core/services/download-assets.service';
import { DownloadManagerService, episodeLabel, type DownloadTarget } from '../../core/services/download-manager.service';
import { videoProfiled, type AcquisitionFacts } from '../../core/acquisition/acquisition-view';
import { isActive, nothingStartedKey } from '../../core/services/download-status';
import type { MediaActionHandlers } from '../../core/plugin-ui/media-action-registry';
import { hasProviderId } from '../../core/utils/media-identity';
import { KIND_REGISTRY, kindOf } from '../../core/media-kinds';
import { heroAcquisitionChip } from './acquisition-hero';
import type { AcquisitionActionId } from '../../shared/utils/acquisition-status';
import { heroDesktopLayout } from '../../shared/components/hero-base/hero-base';
import { leavingLabel, scopedLeavingLabels } from '../../shared/utils/cleanup.util';
import { DetailHeroComponent } from '../../shared/components/detail-hero/detail-hero';
import { DownloadQualityModalComponent } from '../../shared/components/download-quality-modal/download-quality-modal';
import { SubtitlesModalComponent } from '../../shared/components/subtitles-modal/subtitles-modal';
import { SubtitleList } from '../../shared/components/subtitles-modal/subtitle-list';
import { lazyModal } from '../../shared/utils/lazy-modal';
import { afterViewTransition, viewTransitionEnded } from '../../shared/utils/view-transition';
import { NavbarService } from '../../core/services/navbar.service';
import type { TrackingScope } from '../../shared/components/tracking-status-modal/tracking-status-modal';
import { libraryCast } from './components/media-cast/media-cast.component';
import { WatchedController } from './watched-controller';
import { MEDIA_DETAIL_HOST } from './media-detail-host';
import { pendingRequest } from '../../core/services/api/requests.service';

type PendingDownload = DownloadTarget & { watched: boolean };

/** What the uncacheable /api/playback routes say of a title; a kind with episodes adds their state. */
export interface TitlePlaybackState {
  resume: MediaResumeInfo | null;
  watchedIds?: number[];
  progress?: Record<number, number>;
  nextUp?: NextUp | null;
}

/** What the movie and series pages share: the title's files and playback state, cast, downloads, subtitles and the hero's menu.
 *  A page template must carry the hero, the subtitles modal and the download modal (`#downloadModal`). */
@Directive()
export abstract class VideoWorkBase {
  readonly media = input.required<Media>();
  protected readonly desktop = heroDesktopLayout();

  protected readonly host = inject(MEDIA_DETAIL_HOST);
  protected readonly mediaService = inject(MediaService);
  protected readonly auth = inject(AuthService);
  protected readonly editor = inject(MetadataEditorService);
  protected readonly spoilers = inject(SpoilerService);
  protected readonly translate = inject(TranslateService);
  protected readonly streamingApi = inject(StreamingApiService);
  protected readonly tv = inject(TvService);
  protected readonly toast = inject(ToastService);
  protected readonly confirmation = inject(ConfirmationService);
  protected readonly downloadManager = inject(DownloadManagerService);
  private readonly downloadAssets = inject(DownloadAssetsService);
  private readonly trackingModals = inject(TrackingModalService);

  protected readonly kinds = KIND_REGISTRY;
  readonly watched = new WatchedController({ media: () => this.media() }, this.streamingApi);

  protected readonly canManageSubtitles = computed(() => this.auth.hasPermission('subtitles.manage'));
  protected readonly canEditProfiles = computed(() => this.auth.hasPermission('media.edit'));
  protected readonly canDelete = computed(() => this.auth.hasPermission('media.delete'));
  protected readonly isAdmin = computed(() => this.auth.hasPermission('settings.access'));

  /** No metadata-provider id: title, artwork and provider-derived sections all come from the file. */
  protected readonly unidentified = computed(() => !hasProviderId(this.media()));

  protected readonly cast = signal<MediaCastEntry[]>([]);
  protected readonly castMembers = computed(() => libraryCast(this.cast()));
  protected readonly crew = signal<MediaCrewEntry[]>([]);
  protected readonly collection = signal<MediaCollection | null>(null);
  protected readonly directors = computed(() =>
    this.crew()
      .filter((c) => c.job?.toLowerCase() === 'director')
      .map((c) => c.person.name),
  );
  protected readonly resumeInfo = signal<MediaResumeInfo | null>(null);

  // ── Files ──
  protected readonly mediaFiles = computed(() => {
    const m = this.media();
    // Series files belong to episodes; hide orphans at the root.
    return kindOf(m.type).hasSeasons ? [] : (m.files ?? []);
  });
  protected readonly headerFiles = computed(() => {
    const m = this.media();
    return kindOf(m.type).hasSeasons ? (m.files ?? []) : this.mediaFiles();
  });
  /** Falls back to the file's own duration when the provider never gave a runtime. */
  protected readonly displayRuntime = computed(() => {
    const m = this.media();
    if (m.runtime) return m.runtime;
    const seconds = this.mediaFiles()[0]?.streamInfo?.durationSeconds;
    return seconds ? Math.round(seconds / 60) : (m.runtime ?? null);
  });
  readonly selectedFileId = signal<number | null>(null);
  protected readonly activeFileId = computed(() => this.selectedFileId() ?? this.mediaFiles()[0]?.id ?? null);
  protected readonly activeFile = computed(() => {
    const id = this.activeFileId();
    return this.mediaFiles().find((f) => f.id === id) ?? null;
  });

  /** Keep the selection pointing at a file that still exists, validated against
   *  every file (a series' selection is an episode file, absent from `mediaFiles`). */
  private readonly autoSelectFileEffect = effect(() => {
    const all = this.media().files ?? [];
    const current = this.selectedFileId();
    if (current != null && all.some((f) => f.id === current)) return;
    this.selectedFileId.set(this.mediaFiles()[0]?.id ?? null);
  });

  // ── Loading ──
  private readonly mediaId = computed(() => this.media().id);
  private readonly identified = computed(() => hasProviderId(this.media()));

  /** Nothing here survives a switch to another title. */
  private readonly resetEffect = effect(() => {
    this.mediaId();
    untracked(() => {
      this.resumeInfo.set(null);
      this.watched.reset();
      this.selectedFileId.set(null);
      this.collection.set(null);
      this.onTitleChange();
    });
  });

  private readonly loadEffect = effect(() => {
    this.mediaId();
    if (!this.host.fullLoaded()) return;
    untracked(() => {
      void this.loadPlaybackState();
      void this.downloadAssets.refreshArtwork(this.media());
    });
  });

  /** Needs the id alone, so it runs beside the media request rather than after it. */
  private readonly idEffect = effect(() => {
    const id = this.mediaId();
    untracked(() => {
      this.requestCastAndCrew();
      void this.playbackFor(id);
    });
  });

  /** Tracks the media object, not its id: a reload after a collection edit replaces it. */
  private readonly collectionEffect = effect(() => {
    const id = this.media().id;
    untracked(() =>
      this.paintThenRefresh((opts) =>
        this.mediaService.getCollection(id, opts).then(afterViewTransition).then((c) => this.mediaId() === id && this.collection.set(c)),
      ),
    );
  });

  private requestCastAndCrew(): void {
    const id = this.mediaId();
    this.cast.set([]);
    this.crew.set([]);
    // Provider-derived sections have nothing to fetch for an unidentified title; a handover stub can't tell yet.
    if (this.host.fullLoaded() && !this.identified()) return;
    this.paintThenRefresh((opts) =>
      Promise.all([
        this.mediaService.getCast(id, opts).then(afterViewTransition).then((c) => this.mediaId() === id && this.cast.set(c)),
        this.mediaService.getCrew(id, opts).then(afterViewTransition).then((c) => this.mediaId() === id && this.crew.set(c)),
      ]),
    );
    this.loadRelated(id);
  }

  /** Paints what the cache holds, then refreshes from the network what that pass did not just fetch. */
  protected paintThenRefresh(read: (opts: CacheRead) => Promise<unknown>): void {
    const freshSince = Date.now();
    void read({ known: true })
      .catch(() => undefined)
      .then(() => read({ force: true, freshSince }))
      .catch(() => undefined);
  }

  /** Rails a kind adds below the cast. */
  protected loadRelated(_id: number): void {}

  /** What a kind clears when another title replaces this one. */
  protected onTitleChange(): void {}

  /** Cached page back on screen: the playback state is the only thing that moved. */
  private lastReturn = this.host.returns();
  private readonly returnEffect = effect(() => {
    const n = this.host.returns();
    if (n === this.lastReturn) return;
    this.lastReturn = n;
    untracked(() => {
      void this.loadPlaybackState(true);
      this.hero()?.reloadPlaybackState();
    });
  });

  /** The `?action=` deep links this page answers: the episode's own tracking and refresh, and subtitles. */
  private readonly pageActions = this.host.registerPageActions({
    subtitles: () => this.openSubtitles(),
    tracking: () => this.openTracking(this.trackingScope()),
    refresh: () => void this.refreshMetadata(),
  });

  /** The playback state read with the route id; applied, then dropped, once the full media is in. */
  private playback: { id: number; state: Promise<TitlePlaybackState>; landed: TitlePlaybackState | null } | null = null;

  private playbackFor(id: number): Promise<TitlePlaybackState> {
    if (this.playback?.id !== id) {
      const landed = this.landedPlaybackState(id);
      this.playback = { id, state: landed ? Promise.resolve(landed) : this.fetchPlaybackState(id), landed };
    }
    return this.playback.state;
  }

  /** What a card's touch already read, so the first render carries it instead of a later pass mid-transition. */
  protected landedPlaybackState(id: number): TitlePlaybackState | null {
    return this.streamingApi.landedPlaybackState(id, false);
  }

  /** Kept off the render path; `fresh` reads it again when the page returns on screen. */
  private async loadPlaybackState(fresh = false): Promise<void> {
    const id = this.mediaId();
    if (fresh) this.playback = null;
    const pending = this.playbackFor(id);
    const state = this.playback?.landed ?? (await pending);
    if (this.playback?.state === pending) this.playback = null;
    if (this.mediaId() === id) this.applyPlaybackState(this.media(), state);
  }

  protected async fetchPlaybackState(id: number): Promise<TitlePlaybackState> {
    return { resume: await this.streamingApi.getMediaResumeInfo(id).catch(() => null) };
  }

  protected applyPlaybackState(m: Media, state: TitlePlaybackState): void {
    this.applyResume(m, state.resume);
  }

  /** Pre-select the last-played file if available. */
  protected applyResume(m: Media, resumeInfo: MediaResumeInfo | null): void {
    this.resumeInfo.set(resumeInfo);
    if (resumeInfo?.mediaFileId && (m.files ?? []).some((f) => f.id === resumeInfo.mediaFileId)) {
      this.selectedFileId.set(resumeInfo.mediaFileId);
    }
  }

  // ── Hero, subtitles, tracking ──
  protected readonly hero = viewChild(DetailHeroComponent);
  protected readonly subtitleSection = viewChild(SubtitlesModalComponent);
  protected readonly subtitlesOpener = lazyModal(() => this.subtitleSection());
  protected readonly subtitleList = new SubtitleList({
    mediaId: () => this.mediaId(),
    fileId: () => this.subtitleFile()?.id ?? null,
    streams: () => this.subtitleFile()?.streamInfo?.subtitles,
    audio: () => this.subtitleFile()?.streamInfo?.audio,
    parked: () => this.host.parked(),
  });
  /** The file whose subtitles the hero and the modal show. */
  protected subtitleFile() {
    return this.activeFile();
  }
  /** The file details sit below the fold: built once the opening transition ends, at once on a return that restores into them. */
  protected readonly fileInfoReady = viewTransitionEnded(inject(NavbarService).navigatedBack());

  protected openSubtitles(): void {
    this.subtitlesOpener.open((m) => m.show());
  }

  protected reloadSubtitles(): void {
    void this.subtitleList.load();
  }

  protected trackingScope(): TrackingScope {
    return { kind: this.media().type };
  }

  protected openTracking(scope: TrackingScope): void {
    this.trackingModals.open(this.mediaId(), scope);
  }

  async deleteFile(fileId: number, deleteOnDisk: boolean): Promise<void> {
    try {
      await this.mediaService.deleteFile(this.mediaId(), fileId, deleteOnDisk);
      // Not a local splice: the server also flips the episode's `hasFile`, which the season tree renders from.
      await this.host.reload();
    } catch {
      // ignore
    }
  }

  protected scopedLeaving(seasons: Season[]): string[] {
    return scopedLeavingLabels(this.translate, seasons);
  }

  protected leavingLabel(deleteAt: string): string {
    return leavingLabel(this.translate, deleteAt);
  }

  // ── The hero's menu ──

  /** The entries the hero cannot handle alone; a kind page narrows or adds to them. */
  protected readonly actions = computed<MediaActionHandlers>(() => ({
    ...this.commonActions(),
    ...this.titleActions(),
  }));

  protected commonActions(): MediaActionHandlers {
    return {
      'media.identify': () => this.host.openIdentify(),
      'media.refresh-metadata': () => void this.refreshMetadata(),
      'media.analyze': () => this.host.openAnalyze(),
      'media.edit-subtitles': () => this.openSubtitles(),
      'media.request': () => this.host.requestFlow.openForMedia(),
      'media.toggle-monitored': () => void this.toggleMonitored(),
    };
  }

  /** The entries that act on the whole title. */
  protected titleActions(): MediaActionHandlers {
    return {
      'media.monitor-series-all': () => void this.host.setMonitored(true),
      'media.monitor-series-future': () => void this.host.setMonitored(false, true),
      'media.monitor-series-none': () => void this.host.setMonitored(false),
      ...(this.editor.canEdit() && { 'media.edit': () => this.editor.open({ kind: 'media', media: this.media() }) }),
      'media.edit-profiles': () => this.host.openProfiles(),
      'media.edit-library': () => this.host.openLibrary(),
      'media.delete': () => void this.host.deleteMedia(),
      'media.request-deletion': () => this.host.requestFlow.requestDeletion(),
    };
  }

  protected refreshMetadata(): Promise<void> {
    return this.host.refreshMetadata();
  }

  protected toggleMonitored(): Promise<void> {
    return this.host.toggleMonitored();
  }

  // ── Downloads ──

  /** What the title's acquisition status reads; every video kind shares it. */
  protected readonly titleFacts = computed<AcquisitionFacts>(() => {
    const m = this.media();
    const state = this.host.requestFlow.titleState();
    const hasFile = kindOf(m.type).hasSeasons
      ? (m.seasons ?? []).some((s) => s.episodes?.some((e) => e.hasFile))
      : this.mediaFiles().length > 0;
    return {
      scope: 'title',
      mediaId: m.id,
      mediaType: m.type,
      hasFile,
      monitored: m.monitored,
      unit: m.acquisition,
      profiled: videoProfiled(m),
      request: pendingRequest(state),
      canRequest: this.host.requestFlow.canRequest(),
      canApprove: this.host.requestFlow.canApprove(),
      watching: state?.watching ?? false,
    };
  });

  private readonly chip = heroAcquisitionChip(() => this.titleFacts());
  /** Header chip of an upgrade in flight on a title that has its file. */
  protected readonly headerBadge = this.chip.badge;

  protected openDownloadDetailModal(): void {
    this.chip.open();
  }

  /** The buttons of `app-acquisition-status` that the page runs itself. */
  protected onAcquisitionAct(id: AcquisitionActionId): void {
    switch (id) {
      case 'monitor':
        void this.toggleMonitored();
        break;
      case 'request':
        this.host.requestFlow.openForMedia();
        break;
      case 'notify':
        void this.host.requestFlow.notifyMe();
        break;
      case 'approve':
        void this.host.requestFlow.approve();
        break;
      case 'edit_profile':
        this.host.openProfiles();
        break;
    }
  }

  protected readonly downloadModal = viewChild<DownloadQualityModalComponent>('downloadModal');
  protected readonly downloadOpener = lazyModal(() => this.downloadModal());

  /** The file the download button acts on. */
  protected downloadFileId(): number | null {
    return this.activeFileId();
  }

  /** The episode the download button acts on, when there is one. */
  protected downloadFocus(): { season: Season; episode: { id: number; episodeNumber: number; title?: string | null } } | null {
    return null;
  }

  /** Download of the file on screen; a failed one reads as none. */
  protected readonly fileDownload = computed(() => {
    const id = this.downloadFileId();
    const task = id ? this.downloadManager.tasks().find((t) => t.mediaFileId === id && t.status !== 'failed') : undefined;
    return task ?? null;
  });

  protected readonly activeDownloadProgress = computed(() => {
    const t = this.fileDownload();
    return t && isActive(t.status) ? t.progress : null;
  });

  /** Targets chosen from a season, the series or an episode row; consumed by the next quality pick. */
  protected pendingDownloads: PendingDownload[] | null = null;

  protected openBatch(targets: PendingDownload[]): void {
    if (!targets.length) return;
    this.pendingDownloads = targets;
    const unwatched = targets.filter((t) => !t.watched).length;
    this.downloadOpener.open((m) => void m.openBatch(targets[0].mediaFileId!, { all: targets.length, unwatched }));
  }

  protected openDownloadModal(): void {
    this.pendingDownloads = null;
    const fileId = this.downloadFileId();
    const task = this.fileDownload();
    if (fileId) this.downloadOpener.open((m) => void m.open(fileId, task?.quality ?? null));
  }

  protected async onRemoveDownload(): Promise<void> {
    const task = this.fileDownload();
    if (!task) return;
    const active = isActive(task.status);
    const confirmed = await this.confirmation.confirm({
      title: this.translate.instant('common.confirm'),
      message: this.translate.instant(active ? 'downloads.confirm_cancel' : 'downloads.confirm_delete'),
      confirmLabel: this.translate.instant(active ? 'downloads.cancel_download' : 'common.delete'),
      variant: 'danger',
    });
    if (confirmed) await this.downloadManager.deleteDownload(task);
  }

  protected async onDownload(ev: { mediaFileId: number; quality: string; unwatchedOnly: boolean }): Promise<void> {
    const pending = this.pendingDownloads;
    this.pendingDownloads = null;
    if (pending) {
      const targets = ev.unwatchedOnly ? pending.filter((t) => !t.watched) : pending;
      // Announced up front: the batch creates its downloads one by one, which takes a while.
      const count = targets.filter((t) => !t.mediaFileId || !this.downloadManager.isOnDevice(t.mediaFileId)).length;
      if (count) {
        this.toast.success(
          this.translate.instant(count === 1 ? 'downloads.episodes_queued_one' : 'downloads.episodes_queued_other', { count }),
        );
      }
      const { started, failed, skipped } = await this.downloadManager.createMany(targets, ev.quality);
      if (failed) this.toast.error(this.translate.instant('downloads.error'));
      else if (!started) this.toast.info(this.translate.instant(nothingStartedKey(skipped, targets.length)));
      return;
    }
    try {
      const m = this.media();
      const focus = this.downloadFocus();
      const episode = focus ? episodeLabel(focus.season.seasonNumber, focus.episode.episodeNumber, focus.episode.title) : undefined;
      const prev = this.downloadManager.tasks().find((t) => t.mediaFileId === ev.mediaFileId && t.status !== 'failed');
      if (prev) await this.downloadManager.deleteDownload(prev);
      await this.downloadManager.createDownload(ev.mediaFileId, ev.quality, m.title, episode, {
        mediaId: m.id,
        posterUrl: m.posterUrl,
        type: m.type,
        episodeId: focus?.episode.id,
        seasonNumber: focus?.season.seasonNumber,
        episodeNumber: focus?.episode.episodeNumber,
      });
      this.toast.success(this.translate.instant('downloads.started'));
    } catch {
      this.toast.error(this.translate.instant('downloads.error'));
    }
  }
}
