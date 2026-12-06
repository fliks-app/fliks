import { Component, ElementRef, OnDestroy, OnInit, afterRenderEffect, computed, inject, input, signal, viewChild } from '@angular/core';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../../../shared/icons';
import { translatePlural } from '../../../../core/pipes/translate-plural.pipe';
import { MusicApiService } from '../../../../core/services/api/music-api.service';
import type { AlbumPreview, AlbumPreviewTrack } from '../../../../core/services/api/music.models';
import { LibrariesApiService, type LibrarySummary } from '../../../../core/services/api/libraries-api.service';
import { FliksRequestRow, RequestsService, type TitleKey, type TitleRequestState } from '../../../../core/services/api/requests.service';
import { AuthService } from '../../../../core/services/auth.service';
import { NavbarService } from '../../../../core/services/navbar.service';
import { ToastService } from '../../../../core/services/toast.service';
import { RequestDeclineModalComponent } from '../../../requests/request-decline-modal/request-decline-modal.component';
import { RequestEditModalComponent } from '../../../requests/request-edit-modal/request-edit-modal.component';
import { RequestDeclineFlow, RequestEditFlow } from '../../../requests/request-flows';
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
  imports: [RouterLink, TranslatePipe, AddDialogComponent, HeroBaseComponent, TrackLineComponent, LucideDynamicIcon, RequestDeclineModalComponent, RequestEditModalComponent, RequestPendingPanelComponent, RequestWantsComponent, RequestWatchComponent],
  templateUrl: './album-preview.component.html',
})
export class AlbumPreviewComponent implements OnInit, OnDestroy {
  protected readonly icons = icons;

  private readonly router = inject(Router);
  private readonly requests = inject(RequestsService);
  private readonly host = inject(PREVIEW_HOST);
  private readonly music = inject(MusicApiService);
  private readonly translate = inject(TranslateService);
  private readonly auth = inject(AuthService);
  private readonly navbar = inject(NavbarService);
  private readonly toast = inject(ToastService);
  private readonly librariesApi = inject(LibrariesApiService);
  private readonly addDialog = viewChild(AddDialogComponent);
  private readonly declineModal = viewChild(RequestDeclineModalComponent);
  private readonly editModal = viewChild(RequestEditModalComponent);
  protected readonly libraries = signal<LibrarySummary[]>([]);
  protected readonly decline = new RequestDeclineFlow(() => this.declineModal());
  protected readonly edit = new RequestEditFlow(() => this.editModal(), () => this.libraries());
  protected readonly actionBusyId = signal<number | null>(null);
  private destroyed = false;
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
  /** The active request on this album, any user; null until fetched or when the caller cannot request. */
  protected readonly titleState = signal<TitleRequestState | null>(null);
  protected readonly pendingRequests = signal<FliksRequestRow[]>([]);
  /** An add approves the title's pending rows, so only an approved or processing one leaves nothing to add. */
  protected readonly showAdd = computed(() => {
    if (!this.auto()) return false;
    if (this.requests.addsByImport()) return this.pendingRequests().length === 0;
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
  protected readonly metaParts = computed(() => {
    const a = this.album();
    if (!a) return [];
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

  ngOnDestroy(): void {
    this.destroyed = true;
  }

  private titleKey(): TitleKey {
    return { provider: this.provider(), externalId: this.externalId() };
  }

  protected async loadRequests(): Promise<void> {
    const key = this.titleKey();
    const state = this.canRequest()
      ? this.requests.getTitleState(key, 'album').then((s) => this.titleState.set(s))
      : null;
    const pending = this.canManageRequests()
      ? this.requests.list({ ...key, mediaType: 'album', status: 'pending', kind: 'add', limit: 50 }, { force: true }).then((p) => this.pendingRequests.set(p.data))
      : null;
    // A failed lookup leaves the page as it was: the Add button stays.
    await Promise.allSettled([state, pending]);
  }

  protected async approveRequest(id: number): Promise<void> {
    this.actionBusyId.set(id);
    try {
      const approved = await this.requests.approve(id);
      if (this.destroyed) return;
      const mediaId = approved.media?.id;
      if (mediaId == null) return void (await this.loadRequests());
      this.navbar.markAsBackNavigation();
      void this.router.navigate(mediaDetailLink('album', mediaId), { replaceUrl: true });
    } catch {
      /* the global error toast says why */
    } finally {
      this.actionBusyId.set(null);
    }
  }

  protected async submitDecline(): Promise<void> {
    const id = this.decline.forId();
    if (id == null) return;
    this.actionBusyId.set(id);
    try {
      await this.requests.decline(id, this.decline.reasonText());
      if (this.destroyed) return;
      this.decline.close();
      await this.loadRequests();
    } finally {
      this.actionBusyId.set(null);
    }
  }

  protected async saveEdit(): Promise<void> {
    const row = this.edit.row();
    if (!row) return;
    this.edit.saving.set(true);
    try {
      await this.requests.update(row.id, this.edit.changes(row));
      if (this.destroyed) return;
      this.toast.success(this.translate.instant('requests.edit_success'));
      this.edit.close();
      await this.loadRequests();
    } finally {
      this.edit.saving.set(false);
    }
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
      this.host.setTitle(a.title);
      if (!this.seed()?.posterUrl) this.host.setBackground(a.posterUrl, { blur: true });
    } catch {
      this.failed.set(true);
    }
  }

  protected async openArtist(externalId: string): Promise<void> {
    try {
      const { id } = await this.music.resolveArtist({ provider: 'musicbrainz', externalId });
      await this.router.navigate(['/artists', id]);
    } catch {
      /* the global error toast says why */
    }
  }

  protected open(): void {
    void this.addDialog()?.add({
      kind: 'album',
      provider: this.provider(),
      externalId: this.externalId(),
      title: this.hero()?.title ?? '',
      ...(this.auto() ? { pending: this.pendingRequests() } : {}),
    });
  }

  protected onAdded(r: AddResult): void {
    if (r.status === 'pending') void this.loadRequests();
    else if (r.mediaId != null) void this.router.navigate(mediaDetailLink('album', r.mediaId));
  }
}
