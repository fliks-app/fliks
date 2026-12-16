import { Component, ElementRef, Injector, OnInit, afterRenderEffect, computed, inject, input, signal, viewChild } from '@angular/core';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../../../shared/icons';
import { translatePlural } from '../../../../core/pipes/translate-plural.pipe';
import { SERVER_SINCE, ServerVersionService } from '../../../../core/services/server-version.service';
import { AudioPlayerService } from '../../../../core/services/audio-player/audio-player.service';
import { MediaService, type Media } from '../../../../core/services/api/media.service';
import { MusicDownloadsService } from '../../../../core/services/music-downloads.service';
import { asAlbumMedia } from '../../../media-detail/album/album-media';
import { HitStateComponent } from '../../../search/hit-state/hit-state';
import type { RowState } from '../../../search/music-rows';
import { MusicApiService } from '../../../../core/services/api/music-api.service';
import type { AlbumPreview, AlbumPreviewTrack } from '../../../../core/services/api/music.models';
import { LibrariesApiService, type LibrarySummary } from '../../../../core/services/api/libraries-api.service';
import { RequestsService, type TitleKey, type TitleRequestState } from '../../../../core/services/api/requests.service';
import { AuthService } from '../../../../core/services/auth.service';
import { RequestDeclineModalComponent } from '../../../requests/request-decline-modal/request-decline-modal.component';
import { RequestEditModalComponent } from '../../../requests/request-edit-modal/request-edit-modal.component';
import { PendingRequestsFlow } from '../../../requests/request-flows';
import { RequestPendingPanelComponent } from '../../../requests/request-pending-panel/request-pending-panel';
import { RequestWantsComponent } from '../../../requests/request-wants/request-wants';
import { RequestWatchComponent } from '../../../requests/request-watch/request-watch.component';
import { mediaDetailLink } from '../../../../core/media-kinds';
import { AddDialogComponent } from '../../../../shared/components/add-dialog/add-dialog';
import type { AddResult } from '../../../../shared/components/add-dialog/add-plan';
import { HeroBaseComponent, type HeroChip } from '../../../../shared/components/hero-base/hero-base';
import { previewPosterName } from '../../../../shared/utils/view-transition';
import { TrackLineComponent } from '../../../music/track-line.component';
import { flashTrack, formatDuration } from '../../../music/music-utils';
import { PREVIEW_HOST, type PreviewSeed } from '../../preview-host';

/** The add page of an album: the hit's title and cover at once, then its artists and tracklist, and Add, or Request for a user who cannot add. */
@Component({
  selector: 'app-album-preview',
  imports: [RouterLink, TranslatePipe, HitStateComponent, AddDialogComponent, HeroBaseComponent, TrackLineComponent, LucideDynamicIcon, RequestDeclineModalComponent, RequestEditModalComponent, RequestPendingPanelComponent, RequestWantsComponent, RequestWatchComponent],
  templateUrl: './album-preview.component.html',
})
export class AlbumPreviewComponent implements OnInit {
  protected readonly icons = icons;

  private readonly router = inject(Router);
  private readonly requests = inject(RequestsService);
  private readonly host = inject(PREVIEW_HOST);
  private readonly music = inject(MusicApiService);
  private readonly serverVersion = inject(ServerVersionService);
  private readonly translate = inject(TranslateService);
  private readonly auth = inject(AuthService);
  private readonly librariesApi = inject(LibrariesApiService);
  private readonly mediaApi = inject(MediaService);
  private readonly injector = inject(Injector);
  private readonly addDialog = viewChild(AddDialogComponent);
  private readonly declineModal = viewChild(RequestDeclineModalComponent);
  private readonly editModal = viewChild(RequestEditModalComponent);
  protected readonly libraries = signal<LibrarySummary[]>([]);
  protected readonly pending = new PendingRequestsFlow(() => 'album', () => this.declineModal(), () => this.editModal(), () => this.libraries(), () => void this.loadRequests());
  private readonly focusTrack = inject(ActivatedRoute).snapshot.queryParamMap.get('track');
  private readonly el = inject<ElementRef<HTMLElement>>(ElementRef);

  constructor() {
    let focused = !this.focusTrack;
    afterRenderEffect(() => {
      if (!focused && this.album()) focused = flashTrack(this.el.nativeElement, this.focusTrack!);
    });
  }

  readonly provider = input.required<string>();
  readonly externalId = input.required<string>();
  readonly seed = input<PreviewSeed | null>(null);

  protected readonly album = signal<AlbumPreview | null>(null);
  protected readonly failed = signal(false);
  /** The library's copy of the album, which says which tracks it holds. */
  private readonly library = signal<Media | null>(null);
  private readonly libraryFailed = signal(false);
  private readonly asked = signal<ReadonlySet<string>>(new Set());
  private readonly askedAll = signal(false);
  private pendingRecording: string | null = null;
  private readonly held = computed(() => new Map((asAlbumMedia(this.library())?.album.tracks ?? []).filter((t) => t.recordingId).map((t) => [t.recordingId!, t])));
  /** The library album is on its way: no add yet, or it would flash before the counts. */
  protected readonly awaitingLibrary = computed(() => !!this.album()?.existingMediaId && !this.library() && !this.libraryFailed());
  protected readonly ownedCount = computed(() => (this.album()?.tracks ?? []).filter((t) => this.trackState(t) === 'owned').length);
  protected readonly partial = computed(() => this.ownedCount() > 0 && this.ownedCount() < (this.album()?.trackCount || this.album()?.tracks.length || 0));
  /** Every track is held or already wanted. */
  protected readonly nothingToAdd = computed(() => !!this.album()?.tracks.length && this.album()!.tracks.every((t) => this.trackState(t) !== 'add'));
  /** The tracks a held album still lacks: asking them is no whole-album add. */
  private readonly missing = computed(() =>
    this.album()?.existingMediaId == null ? [] : (this.album()?.tracks ?? []).filter((t) => t.recordingId && this.trackState(t) === 'add').map((t) => t.recordingId!),
  );
  protected readonly fullyOwned = computed(() => !!this.album()?.tracks.length && this.ownedCount() === this.album()!.tracks.length);
  /** The active request on this album, any user; null until fetched or when the caller cannot request. */
  protected readonly titleState = signal<TitleRequestState | null>(null);
  /** An add approves the title's pending rows, so only an approved or processing one leaves nothing to add. */
  protected readonly showAdd = computed(() => {
    if (!this.auto()) return false;
    if (this.requests.addsByImport()) return this.pending.rows().length === 0;
    const s = this.titleState();
    return !s?.requested || (s.pendingRequestIds?.length ?? 0) > 0;
  });
  protected readonly canManageRequests = computed(() => this.auth.hasPermission('requests.manage'));
  protected readonly placeholders = [0, 1, 2, 3, 4, 5, 6, 7];
  protected readonly canRequest = this.requests.canAdd;
  protected readonly auto = computed(() => this.requests.autoKinds().has('album'));
  protected readonly chips: HeroChip[] = [{ label: 'kinds.album', cls: 'badge badge-outline badge-sm md:badge-md' }];
  protected readonly posterTransitionName = computed(() => previewPosterName('album', this.provider(), this.externalId()));
  protected readonly hero = computed(() => {
    const a = this.album();
    const s = this.seed();
    const posterUrl = s?.posterUrl ?? a?.posterUrl ?? null;
    return a ? { title: a.title, posterUrl } : s ? { title: s.title, posterUrl } : null;
  });
  /** The credited artists: the card's names until the page's own, which link, arrive. */
  protected readonly seedArtists = computed(() => (this.album() ? [] : (this.seed()?.artists ?? [])));
  protected readonly metaParts = computed(() => {
    const a = this.album();
    if (!a) return this.seed()?.year ? [String(this.seed()!.year)] : [];
    const count = a.trackCount ? translatePlural(this.translate, 'music.track_count', a.trackCount) : '';
    return [a.year ? String(a.year) : '', count, formatDuration(a.durationMs / 1000)].filter(Boolean);
  });
  protected readonly discs = computed(() => {
    const out: { discNumber: number; tracks: AlbumPreviewTrack[] }[] = [];
    for (const t of this.album()?.tracks ?? []) {
      let d = out.find((x) => x.discNumber === t.discNumber);
      if (!d) out.push((d = { discNumber: t.discNumber, tracks: [] }));
      d.tracks.push(t);
    }
    return out;
  });
  protected readonly inLibraryLink = computed(() => {
    const id = this.album()?.existingMediaId;
    return id ? mediaDetailLink('album', id) : null;
  });

  /** The row's own state: held with a file, wanted (monitored or requested), or still to add. */
  protected trackState(t: AlbumPreviewTrack): RowState {
    const h = t.recordingId ? this.held().get(t.recordingId) : undefined;
    if (h?.hasFile) return 'owned';
    const s = this.titleState();
    const asked = t.recordingId && (this.asked().has(t.recordingId) || s?.requestedRecordings?.includes(t.recordingId));
    return h?.monitored || asked || this.askedAll() || s?.wholeAlbumRequested ? 'pending' : 'add';
  }

  /** The album's one status line, in the search's words. */
  protected statusLine(): string {
    const total = this.album()?.trackCount || this.album()?.tracks.length || 0;
    if (this.partial()) return translatePlural(this.translate, 'search.state_partial', this.ownedCount(), { owned: this.ownedCount(), total });
    if (this.fullyOwned()) return this.translate.instant('search.state_owned');
    const rows = this.album()?.tracks ?? [];
    return this.translate.instant(rows.length && rows.every((t) => this.trackState(t) === 'pending') ? 'search.state_pending' : 'search.state_catalog');
  }

  protected async play(t: AlbumPreviewTrack): Promise<void> {
    const id = this.album()?.existingMediaId;
    const h = t.recordingId ? this.held().get(t.recordingId) : undefined;
    if (id == null || !h) return;
    try {
      const queue = await this.injector.get(MusicDownloadsService).albumTracks(id);
      const at = queue.findIndex((q) => q.itemId === h.itemId);
      if (at >= 0) await this.injector.get(AudioPlayerService).playTracks(queue, at);
    } catch {
      // the global error toast says why
    }
  }

  /** An album the library holds is completed by monitoring its tracks, as its own page does; a request would be a 409. */
  private get monitors(): boolean {
    return this.album()?.existingMediaId != null && this.auth.hasPermission('media.edit');
  }

  private async monitor(itemIds: number[] | null, recordingId?: string): Promise<void> {
    try {
      await this.mediaApi.updateItemsMonitored(this.album()!.existingMediaId!, itemIds, true);
      if (recordingId) this.asked.update((s) => new Set([...s, recordingId]));
      else this.askedAll.set(true);
      await this.loadLibrary(this.album()!.existingMediaId!);
    } catch {
      // the global error toast says why
    }
  }

  protected addTrack(t: AlbumPreviewTrack): void {
    const h = t.recordingId ? this.held().get(t.recordingId) : undefined;
    if (h && this.monitors) return void this.monitor([h.itemId], t.recordingId!);
    if (!t.recordingId || this.addDialog()?.idle === false) return;
    this.pendingRecording = t.recordingId;
    void this.addDialog()?.add({ kind: 'album', provider: this.provider(), externalId: this.externalId(), title: this.hero()?.title ?? '', recording: { externalId: t.recordingId, albumExternalId: this.externalId() } });
  }

  private titleKey(): TitleKey {
    return { provider: this.provider(), externalId: this.externalId() };
  }

  protected async loadRequests(): Promise<void> {
    const key = this.titleKey();
    const state = this.canRequest()
      ? this.requests.getTitleState(key, 'album').then((s) => this.titleState.set(s))
      : null;
    const pending = this.canManageRequests() ? this.pending.load(key) : null;
    // A failed lookup leaves the page as it was: the Add button stays.
    await Promise.allSettled([state, pending]);
  }

  ngOnInit(): void {
    if (this.canManageRequests()) void this.librariesApi.listMine().then((l) => this.libraries.set(l));
    void this.loadRequests();
    const s = this.seed();
    if (s) this.host.setTitle(s.title);
    this.host.setBackground(s?.posterUrl ?? null, { blur: true });
    void this.load();
  }

  protected async load(): Promise<void> {
    this.failed.set(false);
    try {
      const a = await this.music.albumPreview(this.provider(), this.externalId());
      this.album.set(a);
      if (a.existingMediaId != null) void this.loadLibrary(a.existingMediaId);
      this.host.setTitle(a.title);
      if (!this.seed()?.posterUrl) this.host.setBackground(a.posterUrl, { blur: true });
    } catch {
      this.failed.set(true);
    }
  }

  private async loadLibrary(id: number): Promise<void> {
    try {
      this.library.set(await this.mediaApi.getOne(id, { silent: true, force: true }));
    } catch {
      this.libraryFailed.set(true);
    }
  }

  protected async openArtist(externalId: string): Promise<void> {
    if (this.serverVersion.supports(SERVER_SINCE.catalogPages)) {
      await this.router.navigate(['/discover/artist', 'musicbrainz', externalId]);
      return;
    }
    const { id } = await this.music.resolveArtist({ provider: 'musicbrainz', externalId });
    await this.router.navigate(['/artists', id]);
  }

  protected open(): void {
    if (this.monitors) return void this.monitor(null);
    this.pendingRecording = null;
    void this.addDialog()?.add({
      kind: 'album',
      provider: this.provider(),
      externalId: this.externalId(),
      title: this.hero()?.title ?? '',
      ...(this.missing().length ? { recordings: this.missing() } : {}),
      ...(this.auto() ? { pending: this.pending.rows() } : {}),
    });
  }

  protected onAdded(r: AddResult): void {
    const track = this.pendingRecording;
    this.pendingRecording = null;
    const ids = r.recordings ?? (track ? [track] : []);
    if (!ids.length && r.status !== 'pending' && r.mediaId != null && this.album()?.existingMediaId == null) {
      void this.router.navigate(mediaDetailLink('album', r.mediaId));
      return;
    }
    this.asked.update((s) => new Set([...s, ...ids]));
    if (!ids.length) this.askedAll.set(true);
    void this.loadRequests();
    if (r.status !== 'pending') void this.load();
  }
}
