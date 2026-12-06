import { Component, ElementRef, afterRenderEffect, computed, effect, inject, input, linkedSignal, signal, untracked, viewChild } from '@angular/core';
import { TvRowDirective } from '../../../shared/directives/tv-row.directive';
import { NgTemplateOutlet } from '@angular/common';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { ActivatedRoute, RouterLink } from '@angular/router';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../../shared/icons';
import { translatePlural, TranslatePluralPipe } from '../../../core/pipes/translate-plural.pipe';
import { AddToPlaylistService } from '../../../core/services/add-to-playlist.service';
import { AudioPlayerService } from '../../../core/services/audio-player/audio-player.service';
import type { KaraokeJobChanged } from '../../../core/services/api/karaoke.models';
import { SseService } from '../../../core/services/sse.service';
import { MusicDownloadsService } from '../../../core/services/music-downloads.service';
import { LikesApiService } from '../../../core/services/api/likes-api.service';
import { MediaService, type Media } from '../../../core/services/api/media.service';
import { RequestsService, pendingRequest, titleRef, type TitleRequestState } from '../../../core/services/api/requests.service';
import { MusicApiService } from '../../../core/services/api/music-api.service';
import type { AlbumCandidate, Track } from '../../../core/services/api/music.models';
import { PartyService } from '../../../core/services/party/party.service';
import { IdentifyModalService } from '../../../core/services/identify-modal.service';
import { MetadataEditorService } from '../../../core/services/metadata-editor.service';
import { AuthService } from '../../../core/services/auth.service';
import { CardActionsService, type CardAction } from '../../../core/services/card-actions.service';
import { MediaActionsController } from '../../../shared/utils/media-actions-controller';
import { toCardAction } from '../../../shared/utils/media-menu';
import { AddDialogComponent } from '../../../shared/components/add-dialog/add-dialog';
import type { AddResult } from '../../../shared/components/add-dialog/add-plan';
import { MediaWantsComponent } from '../../../shared/components/media-wants/media-wants';
import type { MediaActionHandlers } from '../../../core/plugin-ui/media-action-registry';
import { DetailHeroComponent } from '../../../shared/components/detail-hero/detail-hero';
import { heroDesktopLayout } from '../../../shared/components/hero-base/hero-base';
import { DetailSectionComponent } from '../../../shared/components/detail-section/detail-section';
import { HorizontalScrollerComponent } from '../../../shared/components/horizontal-scroller';
import { FactsGridComponent, type Fact } from '../../../shared/components/facts-grid/facts-grid';
import { LikeController } from '../../../shared/utils/like-controller';
import {
  artistLine, flashTrack, formatDuration, groupByWork, groupDiscs, splitOrphans, toTrackRequest, trackRowStates, versionChip,
  type AlbumFacts, type Disc, type WorkSection,
} from '../../music/music-utils';
import { MusicDownloadButtonComponent } from '../../../shared/components/music-download-button/music-download-button';
import { ModalHeaderComponent } from '../../../shared/components/modal-header';
import { MediaCardComponent } from '../../../shared/components/media-card/media-card';
import { TrackDownloadGlyphComponent } from '../../../shared/components/track-download-glyph/track-download-glyph';
import { mediaDetailLink } from '../../../core/media-kinds';
import { asAlbumMedia, versionMeta } from './album-media';
import { mediaTitleKey } from '../request-flow-controller';
import { AcquisitionStatusComponent } from '../../../shared/components/acquisition-status/acquisition-status';
import { AcquisitionLineComponent } from '../../../shared/components/acquisition-line/acquisition-line';
import { AcquisitionViewService, acquisitionIcon, renderAcquisitionText, type AcquisitionFacts } from '../../../core/acquisition/acquisition-view';
import { TONE_TEXT, acquisitionGlyph, type AcquisitionActionId } from '../../../shared/utils/acquisition-status';
import { heroAcquisitionChip } from '../acquisition-hero';
import { MEDIA_DETAIL_HOST } from '../media-detail-host';
import { ModalComponent } from '../../../shared/components/modal';

interface DiscView {
  disc: Disc;
  sections: WorkSection[];
}

/** The page of an album, rendered by the media detail page for the `album` kind. */
@Component({
  selector: 'app-album-page',
  imports: [
    ModalComponent,
    AcquisitionStatusComponent, AcquisitionLineComponent, NgTemplateOutlet, RouterLink, TranslatePipe, TranslatePluralPipe, DetailHeroComponent, TrackDownloadGlyphComponent, MediaCardComponent, DetailSectionComponent, HorizontalScrollerComponent, FactsGridComponent,
    ModalHeaderComponent, MediaWantsComponent, MusicDownloadButtonComponent, AddDialogComponent, TvRowDirective, LucideDynamicIcon],
  templateUrl: './album-page.component.html',
  host: { class: 'block' },
})
export class AlbumPageComponent {
  protected readonly icons = icons;

  /** The card handoff (list shape) until the full album lands. */
  readonly media = input.required<Media>();

  private readonly detailHost = inject(MEDIA_DETAIL_HOST);
  private readonly music = inject(MusicApiService);
  private readonly likes = inject(LikesApiService);
  protected readonly player = inject(AudioPlayerService);
  private readonly playlists = inject(AddToPlaylistService);
  private readonly identifyModal = inject(IdentifyModalService);
  private readonly editor = inject(MetadataEditorService);
  private readonly auth = inject(AuthService);
  private readonly requestsApi = inject(RequestsService);
  private readonly mediaApi = inject(MediaService);
  protected readonly party = inject(PartyService);
  protected readonly downloads = inject(MusicDownloadsService);
  private readonly views = inject(AcquisitionViewService);
  protected readonly like = new LikeController(
    { media: () => this.media(), episodeMode: () => false, focusedEpisode: () => null },
    this.likes,
  );

  protected readonly album = computed(() => asAlbumMedia(this.media())?.album ?? null);
  protected readonly release = computed(() => this.album()?.release ?? null);
  /** The caller's heart as just set, over the loaded tracks. */
  private readonly overrides = linkedSignal<Media, Map<number, Partial<Track>>>({ source: this.media, computation: () => new Map() });
  protected readonly tracks = computed(() =>
    (this.album()?.tracks ?? [])
      .map((t) => ({ ...t, ...this.overrides().get(t.itemId) })),
  );
  private readonly cardActions = inject(CardActionsService);
  private readonly translate = inject(TranslateService);
  private readonly activeTrack = signal<Track | null>(null);
  private readonly trackActions = new MediaActionsController({
    base: () => ({ mediaId: this.media().id, kind: 'album', level: 'item', itemId: this.activeTrack()?.itemId }),
    facts: () => ({ isAdmin: this.auth.hasPermission('settings.access'), hasFiles: !!this.activeTrack()?.hasFile, identified: true }),
  });
  protected readonly discs = computed<DiscView[]>(() =>
    groupDiscs(this.split().listed).map((disc) => ({ disc, sections: groupByWork(disc.tracks) })),
  );
  private readonly split = computed(() => splitOrphans(this.tracks()));
  /** Files the ingest could not pair with a track of the release. */
  protected readonly orphanFiles = computed(() => this.split().orphans);
  protected readonly playable = computed(() => this.tracks().filter((t) => t.hasFile));
  protected readonly orphaned = computed(() => !!this.album()?.orphaned);
  protected readonly desktop = heroDesktopLayout();
  /** Identify lists the releases the files may be, instead of the title search of the other kinds. */
  protected readonly actions = computed<MediaActionHandlers>(() => ({
    'media.identify': () => void this.review(),
    'media.details': () => this.detailsDialog()?.nativeElement.showModal(),
    ...(this.canMonitor() && {
      'media.monitor-album-all': () => void this.setMonitored(null, true),
      'media.monitor-album-none': () => void this.setMonitored(null, false),
    }),
    ...(this.auth.hasPermission('media.edit') && { 'media.edit-profiles': () => this.openWants() }),
    ...(this.editor.canEdit() && { 'media.edit': () => this.editor.open({ kind: 'media', media: this.media() }) }),
  }));
  /** Monitoring is an admin act, as on every other kind. */
  protected readonly canMonitor = computed(() => this.auth.hasPermission('settings.access'));
  protected readonly monitorBusy = signal(false);
  /** The album's flag and `all|partial|none`, as the last toggle answered. */
  protected readonly monitorState = linkedSignal<Media, Pick<Media, 'monitored' | 'monitoring'>>({
    source: this.media,
    computation: (m) => ({ monitored: m.monitored, monitoring: m.monitoring }),
  });
  /** A missing track, or every one, is asked for by an album request. */
  private readonly titleKey = computed(() => mediaTitleKey(this.media()));
  protected readonly canRequest = computed(() => this.requestsApi.canAdd() && this.titleKey() != null && this.album() != null);
  /** The add control of a row and of the hero: whoever can monitor monitors, the others request. */
  protected readonly canAddAll = computed(() => this.canMonitor() || this.canRequest());
  protected readonly addAllLabel = computed(() => (this.canMonitor() ? 'acquisition.action.monitor' : this.auto() ? 'music.add_all' : 'music.request_album'));
  protected readonly auto = computed(() => this.requestsApi.autoKinds().has('album'));
  private readonly requestState = signal<TitleRequestState | null>(null);
  private readonly asked = signal<ReadonlySet<string>>(new Set());
  private pendingRecording: string | null = null;
  private readonly addDialog = viewChild(AddDialogComponent);

  private readonly askedAll = signal(false);
  private readonly karaokeLive = linkedSignal<Media, Map<number, Track['karaoke']>>({ source: this.media, computation: () => new Map() });
  private isRequested(t: Track): boolean {
    const s = this.requestState();
    return !!(this.askedAll() || s?.wholeAlbumRequested || (t.recordingId && (this.asked().has(t.recordingId) || s?.requestedRecordings?.includes(t.recordingId))));
  }

  /** The one state per track the row draws: owned, wanted or unwanted. */
  protected readonly rowState = computed(() =>
    trackRowStates(this.tracks(), {
      requested: (t) => this.isRequested(t),
      karaoke: (t) => (this.karaokeLive().has(t.itemId) ? this.karaokeLive().get(t.itemId) : t.karaoke),
    }),
  );
  protected readonly unwantedCount = computed(() => [...this.rowState().values()].filter((s) => s.kind === 'unwanted').length);
  /** From the loaded album, not the live tracks: the controls stay once the last track is wanted. */
  protected readonly hasUnwanted = computed(() => (this.album()?.tracks ?? []).some((t) => !t.hasFile && !t.monitored && !t.orphaned));
  /** Percent of the album's transfer in flight; null while none is known, undefined when nothing is in flight. */
  protected readonly albumProgress = computed(() => {
    const v = this.views.describe(this.titleFacts());
    return v.chip ? v.percent : undefined;
  });

  /** `null` item ids are every track; one call whatever the scope. */
  protected async setMonitored(itemIds: number[] | null, monitored: boolean): Promise<void> {
    this.monitorBusy.set(true);
    try {
      this.monitorState.set(await this.mediaApi.updateItemsMonitored(this.media().id, itemIds, monitored));
      for (const t of this.tracks()) if (!itemIds || itemIds.includes(t.itemId)) this.patch(t.itemId, { monitored });
    } catch {
      // The global interceptor toasts the failure.
    } finally {
      this.monitorBusy.set(false);
    }
  }

  protected addOrRequestAll(): void {
    if (this.canMonitor()) void this.setMonitored(null, true);
    else this.requestAlbum();
  }

  protected addTrack(t: Track): void {
    const key = this.titleKey();
    if (!key || !t.recordingId || this.addDialog()?.idle === false) return;
    const [provider, externalId] = titleRef(key);
    this.pendingRecording = t.recordingId;
    void this.addDialog()?.add({ kind: 'album', provider, externalId, title: this.media().title, recording: { externalId: t.recordingId, albumExternalId: externalId } });
  }

  protected onRequested(r: AddResult): void {
    const ids = r.recordings ?? (this.pendingRecording ? [this.pendingRecording] : []);
    this.asked.update((s) => new Set([...s, ...ids]));
    if (!ids.length) this.askedAll.set(true);
    this.pendingRecording = null;
    this.loadRequestState();
  }

  protected requestAlbum(): void {
    const key = this.titleKey();
    if (!key) return;
    // An import of an album already held is a 409 on an older server: monitor its tracks instead.
    if (this.requestsApi.addsByImport()) return void this.wantAll();
    const [provider, externalId] = titleRef(key);
    this.pendingRecording = null;
    void this.addDialog()?.add({ kind: 'album', provider, externalId, title: this.media().title });
  }

  /** Monitors every track of the release in one call. */
  private async wantAll(): Promise<void> {
    try {
      await this.mediaApi.update(this.media().id, { monitored: true });
      for (const t of this.tracks()) this.patch(t.itemId, { monitored: true });
      this.monitorState.set({ monitored: true, monitoring: 'all' });
      this.askedAll.set(true);
    } catch {
      // The global interceptor toasts the failure.
    }
  }

  protected readonly wantsOpen = signal(false);
  private readonly wantsDialog = viewChild<string, ElementRef<HTMLDialogElement>>('wantsDialog', { read: ElementRef });

  private readonly focusTrack = inject(ActivatedRoute).snapshot.queryParamMap.get('track');
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);

  constructor() {
    let focused = !this.focusTrack;
    afterRenderEffect(() => {
      if (!focused && this.tracks().length) focused = flashTrack(this.host.nativeElement, this.focusTrack!);
    });
    inject(SseService).karaokeEvents.pipe(takeUntilDestroyed()).subscribe((e) => {
      if (e.type !== 'karaoke.job_changed') return;
      const j = e as unknown as KaraokeJobChanged;
      const kept = j.state === 'queued' || j.state === 'running' || j.state === 'ready';
      this.karaokeLive.update((m) => new Map(m).set(j.itemId, kept ? { state: j.state as 'queued' | 'running' | 'ready', stage: j.stage, progress: j.progress ?? null } : null));
    });
    effect(() => {
      if (this.canRequest() || this.detailHost.requestFlow.canManage()) untracked(() => this.loadRequestState());
    });
  }

  private loadRequestState(): void {
    const key = this.titleKey();
    if (key) void this.requestsApi.getTitleState(key, 'album').then((s) => this.requestState.set(s), () => undefined);
  }

  /** What the title's acquisition status reads. */
  protected readonly titleFacts = computed<AcquisitionFacts>(() => {
    const m = this.media();
    return {
      scope: 'title',
      mediaId: m.id,
      mediaType: 'album',
      hasFile: this.tracks().some((t) => t.hasFile),
      monitored: m.monitored,
      unit: m.acquisition,
      request: pendingRequest(this.requestState()),
      canRequest: this.canRequest(),
      canApprove: this.detailHost.requestFlow.canManage() && !!pendingRequest(this.requestState()),
      watching: this.requestState()?.watching ?? false,
    };
  });
  private readonly chip = heroAcquisitionChip(() => this.titleFacts());
  protected readonly headerBadge = this.chip.badge;
  protected readonly openDownloadDetail = this.chip.open;

  /** Where each track without a file stands. */
  protected readonly trackFacts = computed(() => {
    const m = this.media();
    return new Map(
      this.tracks().map((t): [number, AcquisitionFacts] => [
        t.itemId,
        {
          scope: 'item',
          mediaId: m.id,
          mediaType: 'album',
          itemId: t.itemId,
          hasFile: t.hasFile,
          monitored: t.monitored,
          unit: t.acquisition,
          parent: m.acquisition,
          request: this.isRequested(t) ? pendingRequest(this.requestState()) : null,
        },
      ]),
    );
  });

  /** The compact form of each track's status, labelled with its short text. */
  protected readonly trackGlyph = computed(
    () =>
      new Map(
        [...this.trackFacts()].map(([id, facts]) => {
          const v = this.views.describe(facts);
          const g = acquisitionGlyph(v);
          return [id, g && { ...g, label: v.short ? renderAcquisitionText(this.translate, v.short) : '' }];
        }),
      ),
  );
  protected readonly toneText = TONE_TEXT;
  protected readonly icon = acquisitionIcon;

  protected onAcquisitionAct(id: AcquisitionActionId): void {
    switch (id) {
      case 'monitor':
        void this.setMonitored(null, true);
        break;
      case 'request':
        this.requestAlbum();
        break;
      case 'notify':
        void this.detailHost.requestFlow.notifyMe(this.requestState()?.requestId, () => this.requestAlbum(), () => this.loadRequestState());
        break;
      case 'approve':
        void this.detailHost.requestFlow.approve(this.requestState()?.pendingRequestIds ?? [], () => this.loadRequestState());
        break;
      case 'edit_profile':
        this.openWants();
        break;
    }
  }

  private openWants(): void {
    this.wantsOpen.set(true);
    this.wantsDialog()?.nativeElement.showModal();
  }
  protected readonly artistsText = computed(() => artistLine(this.album()?.artists ?? []));
  protected readonly coverUrl = computed(() => this.release()?.coverUrl ?? this.media().posterUrl);
  protected readonly duration = computed(() => formatDuration(this.tracks().reduce((s, t) => s + (t.durationSeconds ?? 0), 0)));
  protected readonly facts = computed<Fact[]>(() => {
    const e = this.release();
    return [
      { label: 'music.country', value: e?.country },
      { label: 'music.media', value: e?.media },
      { label: 'music.label', value: e?.label },
      { label: 'music.catalog_number', value: e?.catalogNumber },
      { label: 'music.barcode', value: e?.barcode },
      { label: 'music.release_date', value: e?.releaseDate, format: 'date' },
    ];
  });
  protected readonly line = artistLine;
  protected readonly formatTime = formatDuration;

  private tracksText(n: number | null): string {
    return n ? translatePlural(this.translate, 'music.track_count', n) : '';
  }

  /** The release's own label, only when the group has several releases. */
  protected readonly versionLabel = computed(() => versionChip(this.release()?.disambiguation, this.album()?.versions.length ?? 0));

  /** A held version is its album page; a missing one opens its release preview. */
  protected readonly otherVersions = computed(() =>
    (this.album()?.versions ?? [])
      .filter((v) => v.mediaId !== this.media().id)
      .map((v) => ({
        id: v.releaseId,
        title: v.disambiguation ?? this.translate.instant('music.version_standard'),
        subtitle: versionMeta(v, this.tracksText(v.trackCount)),
        link: v.mediaId != null ? mediaDetailLink('album', v.mediaId) : ['/add/album', 'musicbrainz', v.releaseId],
        missing: v.mediaId == null,
      })),
  );

  private request(t: Track) {
    const m = this.media();
    const facts: AlbumFacts = {
      mediaId: m.id,
      title: m.title,
      coverUrl: this.coverUrl(),
      artists: this.artistsText(),
      albumGain: this.release()?.albumGain ?? null,
      albumPeak: this.release()?.albumPeak ?? null,
    };
    return toTrackRequest(t, facts);
  }

  protected play(startItemId?: number): Promise<void> {
    const list = this.playable();
    const start = startItemId == null ? 0 : Math.max(0, list.findIndex((t) => t.itemId === startItemId));
    return this.player.playTracks(list.map((t) => this.request(t)), start);
  }

  protected readonly playingItemId = computed(() => (this.player.musicMode() ? this.player.track()?.itemId : null));
  private readonly albumLoaded = computed(() => this.player.musicMode() && this.player.track()?.mediaId === this.media().id);
  protected readonly albumPlaying = computed(() => this.albumLoaded() && this.player.playing());

  /** Pauses or resumes this album when it is the one loaded, else starts it. */
  protected togglePlay(): void {
    if (this.albumLoaded()) this.player.toggle();
    else void this.play();
  }

  protected readonly playableIds = computed(() => this.playable().map((t) => t.itemId));
  protected readonly albumSource = () => Promise.resolve(this.playable().map((t) => this.request(t)));

  protected toggleDownload(t: Track): void {
    void (this.downloads.itemIds().has(t.itemId) ? this.downloads.remove([t.itemId]) : this.downloads.download([this.request(t)]));
  }

  protected addAlbumToPlaylist(): void {
    this.playlists.open({ mediaId: this.media().id });
  }

  protected addToPlaylist(t: Track): void {
    this.playlists.open({ itemId: t.itemId });
  }

  /** The track's own actions, then the acquisition rows, in the panel the other kinds use. */
  protected openTrackMenu(t: Track, anchor: HTMLElement): void {
    this.activeTrack.set(t);
    const own = (key: string, icon: string, run: () => void, disabled = false): CardAction => ({
      label: this.translate.instant(key), icon, run, disabled, section: 'track',
    });
    const actions: CardAction[] = [
      ...(this.canPlayNext() ? [own('music.play_next', 'list-start', () => this.enqueue(t, 'next'), !t.hasFile)] : []),
      own('music.add_to_queue', 'list-end', () => this.enqueue(t, 'last'), !t.hasFile),
      own('playlists.add_to_playlist_title', 'list-plus', () => this.addToPlaylist(t), !t.hasFile),
      ...(this.downloads.available() && t.hasFile
        ? [own(this.downloads.itemIds().has(t.itemId) ? 'downloads.remove_from_device' : 'downloads.download', 'download', () => this.toggleDownload(t))]
        : []),
      ...(['failed', 'import_failed'].includes(this.views.describe(this.trackFacts().get(t.itemId)!).state) && this.retrySearch()
        ? [own('music.retry_search', 'search', this.retrySearch()!)]
        : []),
      ...(this.desktop() ? [] : [own(t.favourite ? 'music.unfavourite' : 'music.favourite', 'heart', () => void this.toggleFavourite(t))]),
      ...(this.creditGroups(t).length ? [own('music.credits', 'users', () => this.openCredits(t))] : []),
      ...(this.canMonitor() ? [own(t.monitored ? 'media_detail.unmonitor_track' : 'media_detail.monitor_track', t.monitored ? 'eye-off' : 'eye', () => void this.setMonitored([t.itemId], !t.monitored))] : []),
      ...(this.editor.canEdit() ? [own('media_detail.edit_details', 'pencil', () => this.editor.open({ kind: 'track', media: this.media(), track: t }))] : []),
      ...this.trackActions.rows().map((r) => toCardAction(r)),
    ];
    this.cardActions.register({ actions, anchor, placement: 'button', title: t.title, subtitle: this.artistsText(), imageUrl: this.coverUrl(), imageAspect: 'square' });
    this.cardActions.show();
  }

  /** A disc's own menu, when the album has several. */
  protected openDiscMenu(d: DiscView, anchor: HTMLElement): void {
    const ids = d.disc.tracks.map((t) => t.itemId);
    const all = d.disc.tracks.every((t) => t.monitored);
    this.cardActions.register({
      actions: [{
        label: this.translate.instant(all ? 'media_detail.unmonitor_disc' : 'media_detail.monitor_disc'),
        icon: all ? 'eye-off' : 'eye',
        run: () => void this.setMonitored(ids, !all),
        section: 'track',
      }],
      anchor,
      placement: 'button',
      title: this.translate.instant('music.disc', { n: d.disc.discNumber }),
      subtitle: this.artistsText(),
      imageUrl: this.coverUrl(),
      imageAspect: 'square',
    });
    this.cardActions.show();
  }

  /** The track's own "grab best" row, when a provider serves it. */
  private retrySearch(): (() => void) | null {
    const rows = this.trackActions.rows().flatMap((r) => r.children ?? [r]);
    return rows.find((r) => r.actionId === 'item.grab-best')?.run ?? null;
  }

  /** A member of a party that takes turns has no "next": the server places each song by turn. */
  private canPlayNext(): boolean {
    return !(this.party.active() && this.party.party()?.rotation && !this.party.isHost());
  }

  protected enqueue(t: Track, where: 'next' | 'last'): void {
    this.player.enqueueTracks([this.request(t)], where);
  }

  protected readonly creditsOf = signal<Track | null>(null);
  private readonly detailsDialog = viewChild<string, ElementRef<HTMLDialogElement>>('detailsDialog', { read: ElementRef });
  private readonly creditsDialog = viewChild<string, ElementRef<HTMLDialogElement>>('creditsDialog', { read: ElementRef });
  protected readonly candidates = signal<AlbumCandidate[] | null>(null);
  protected readonly reviewing = signal(false);

  /** Lists the releases the files may be; the viewer picks one to identify the album. */
  protected async review(): Promise<void> {
    this.reviewing.set(true);
    try {
      this.candidates.set(await this.music.candidates(this.media().id));
    } catch {
      this.candidates.set(null);
    } finally {
      this.reviewing.set(false);
    }
  }

  protected async pick(c: AlbumCandidate): Promise<void> {
    this.reviewing.set(true);
    try {
      await this.music.identify(this.media().id, c);
      this.candidates.set(null);
      this.identifyModal.markIdentified();
    } catch {
      // The global interceptor toasts the failure.
    } finally {
      this.reviewing.set(false);
    }
  }

  private patch(itemId: number, p: Partial<Track>): void {
    this.overrides.update((m) => new Map(m).set(itemId, { ...m.get(itemId), ...p }));
  }

  protected async toggleFavourite(t: Track): Promise<void> {
    const target = { mediaId: this.media().id, episodeId: t.itemId };
    this.patch(t.itemId, { favourite: !t.favourite });
    try {
      await (t.favourite ? this.likes.unlike(target) : this.likes.like(target));
    } catch {
      this.patch(t.itemId, { favourite: t.favourite });
    }
  }

  protected openCredits(t: Track): void {
    this.creditsOf.set(t);
    this.creditsDialog()?.nativeElement.showModal();
  }

  protected creditGroups(t: Track): { role: string; names: string }[] {
    const by = new Map<string, string[]>();
    for (const c of t.credits) by.set(c.role, [...(by.get(c.role) ?? []), c.instrument ? `${c.name} (${c.instrument})` : c.name]);
    return [...by].map(([role, names]) => ({ role, names: names.join(', ') }));
  }
}
