import { ModalComponent } from '../modal';
import { HttpErrorResponse } from '@angular/common/http';
import { Router } from '@angular/router';
import { Component, ElementRef, computed, inject, output, signal, viewChild } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { TranslatePluralPipe, translatePlural } from '../../../core/pipes/translate-plural.pipe';
import type { MediaType } from '../../../core/enums/media-type.enum';
import { kindOf } from '../../../core/media-kinds';
import { allowanceLine } from '../../../core/utils/request-allowance';
import { BooksApiService } from '../../../core/services/api/books-api.service';
import { LibrariesApiService, type LibrarySummary } from '../../../core/services/api/libraries-api.service';
import type { BookSeriesOf, SeriesListing } from '../../../core/services/api/books.models';
import { MetadataService } from '../../../core/services/api/metadata.service';
import { formatDuration } from '../../../features/music/music-utils';
import { MusicApiService } from '../../../core/services/api/music-api.service';
import { PodcastApiService } from '../../../core/services/api/podcast-api.service';
import { ProfilesService } from '../../../core/services/api/profiles.service';
import { extractMessage } from '../../../core/interceptors/error.interceptor';
import { RequestsService, type CreateRequestBody, type CreateSeriesRequestBody, type FliksRequestStatus, type RequestAllowance } from '../../../core/services/api/requests.service';
import { PushService } from '../../../core/services/push.service';
import type { WantSpec } from '../../../core/services/api/wants-api.service';
import { AuthService } from '../../../core/services/auth.service';
import { ToastService } from '../../../core/services/toast.service';
import { TvSelectDirective } from '../../directives/tv-select.directive';
import { LibraryFolderSelectComponent } from '../library-folder-select/library-folder-select';
import { defaultFolderId } from '../library-folder-select/default-folder';
import { ModalFooterComponent } from '../modal-footer';
import { ModalHeaderComponent } from '../modal-header';
import { SeasonPickerComponent, type SeasonPickerRow } from '../season-picker/season-picker.component';
import { WantsEditorComponent } from '../wants-editor/wants-editor';
import { RequestWantsComponent } from '../../../features/requests/request-wants/request-wants';
import { RequestRequestersComponent } from '../../../features/requests/request-requesters/request-requesters.component';
import {
  type AddRequest,
  type AddResult,
  type Choices,
  type Profile,
  askNothing,
  compatible,
  preselect,
  profileDefaults,
  rememberLibrary,
} from './add-plan';

/** The one way to add or request a provider hit, both a request create: straight away when one library takes
 *  it, else this dialog (library, folder, profiles; seasons for a series; editions for a book). */
@Component({
  selector: 'app-add-dialog',
  imports: [FormsModule, TranslatePipe, TranslatePluralPipe, TvSelectDirective, ModalHeaderComponent, ModalFooterComponent, ModalComponent, SeasonPickerComponent, LibraryFolderSelectComponent, WantsEditorComponent, RequestWantsComponent, RequestRequestersComponent],
  templateUrl: './add-dialog.html',
})
export class AddDialogComponent {
  private readonly auth = inject(AuthService);
  private readonly librariesApi = inject(LibrariesApiService);
  private readonly profilesApi = inject(ProfilesService);
  private readonly metadata = inject(MetadataService);
  private readonly books = inject(BooksApiService);
  private readonly music = inject(MusicApiService);
  private readonly podcasts = inject(PodcastApiService);
  private readonly requestsApi = inject(RequestsService);
  private readonly push = inject(PushService);
  private readonly router = inject(Router);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);
  private readonly dialogEl = viewChild<string, ElementRef<HTMLDialogElement>>('dialog', { read: ElementRef });

  readonly done = output<AddResult>();
  /** The add ended without being made: the dialog was dismissed or the request failed. */
  readonly cancelled = output<void>();
  private settled = false;

  protected readonly req = signal<AddRequest | null>(null);
  protected readonly loading = signal(false);
  protected readonly loadFailed = signal(false);
  protected readonly busy = signal(false);
  protected readonly choices = signal<Choices>({ libraries: [], quality: [], language: [], wantQuality: [] });
  protected readonly libraryId = signal<number | null>(null);
  protected readonly folderId = signal<number | null>(null);
  protected readonly qualityId = signal<number | null>(null);
  protected readonly languageId = signal<number | null>(null);
  protected readonly wants = signal<WantSpec[]>([{ family: 'text', language: null }]);
  protected readonly audioQualityId = signal<number | null>(null);
  /** The series of the book being added: its volumes fill the season picker, keyed by their listing index. */
  protected readonly series = signal<BookSeriesOf['series']>(null);
  private readonly listing = signal<SeriesListing | null>(null);
  protected readonly seriesMode = computed(() => this.series() !== null);
  protected readonly seasons = signal<SeasonPickerRow[]>([]);
  /** Recording ids of the track picker rows, keyed by the row's `seasonNumber` minus one. */
  private readonly albumRecordings = signal<string[]>([]);
  protected readonly selectedSeasons = signal<Set<number>>(new Set());
  protected readonly seasonsLoading = signal(false);
  protected readonly seasonsFailed = signal(false);
  private readonly followOverride = signal<boolean | null>(null);
  /** Preset: no season picked, or the picked ones include the latest known season; the user's tick wins. */
  protected readonly followNewSeasons = computed(() => {
    const picked = this.selectedSeasons();
    const latest = Math.max(...this.seasons().map((s) => s.seasonNumber), 0);
    return this.followOverride() ?? (picked.size === 0 || picked.has(latest));
  });
  private readonly allowances = signal<RequestAllowance | null>(null);
  protected readonly kind = computed<MediaType>(() => this.req()?.kind ?? 'movie');
  /** The create is certain to be approved: the dialog says "Add". */
  protected readonly auto = computed(
    () => this.requestsApi.autoKinds().has(this.kind()) && (!this.seriesMode() || this.auth.hasPermission('media.create')),
  );
  protected readonly canManage = computed(() => this.auth.hasPermission('requests.manage'));
  protected readonly hasSeasons = computed(() => kindOf(this.kind()).hasSeasons);
  protected readonly isVideo = computed(() => this.kind() === 'movie' || this.kind() === 'series');
  protected readonly libraries = computed(() => compatible(this.choices().libraries, this.kind()));
  protected readonly folders = computed(() => this.libraries().find((l) => l.id === this.libraryId())?.folders ?? []);
  /** An approved season add absorbs pending seasons and skips held ones, so nothing is locked for it; a request also locks what others requested. */
  protected readonly alreadyRequested = computed(() =>
    this.seriesMode() ? this.lockedVolumes() : new Set(this.auto() ? [] : (this.req()?.alreadyRequestedSeasons ?? [])),
  );
  /** Volumes the library already holds or someone requested, for an adder too: the server leaves them out. Listed, shown ticked and not pickable. */
  private readonly lockedVolumes = computed(
    () =>
      new Set(
        (this.listing()?.volumes ?? []).flatMap((v, i) => (v.existingMediaId != null || v.requested ? [i + 1] : [])),
      ),
  );
  /** A whole album picks its tracks; one track is the request itself. */
  protected readonly albumMode = computed(() => this.kind() === 'album' && !this.req()?.recording && !this.req()?.recordings);
  /** Seasons of a series, volumes of a book series, or tracks of an album whose tracklist is known. */
  protected readonly picker = computed(() => this.hasSeasons() || this.seriesMode() || (this.albumMode() && (this.seasonsLoading() || this.seasons().length > 0)));
  protected readonly showFollow = computed(
    () =>
      this.seriesMode() ||
      (this.hasSeasons() && !this.req()?.followsNewSeasons && (this.requestsApi.addsByImport() || this.requestsApi.requestsFollowNewSeasons())),
  );
  protected readonly locked = computed(() => !!this.req()?.profilesLocked);
  protected readonly qualityLocked = computed(() => this.locked() && this.req()?.lockedQualityProfileId != null);
  /** Folder and profile pickers are for who adds or manages; a member's request takes the library defaults. */
  protected readonly canChoose = computed(() => this.canManage() || this.auth.hasPermission('media.create'));
  protected readonly noLibrary = computed(() => !this.loading() && this.libraries().length === 0);
  protected readonly nothingPicked = computed(() => this.picker() && (this.seriesMode() || !this.seasonsFailed()) && this.selectedSeasons().size === 0);
  protected readonly wantsReady = computed(() => this.wants().every((w) => w.qualityProfileId != null));
  /** The member's remaining requests of this kind; none without a limit. */
  protected readonly allowance = computed(() => {
    const a = this.allowances()?.[this.kind()];
    return a ? allowanceLine(this.translate, a) : null;
  });
  protected readonly canSubmit = computed(() => {
    if (this.allowance()?.blocked) return false;
    if (this.busy() || this.loading() || this.noLibrary() || this.seasonsLoading() || this.nothingPicked()) return false;
    if (this.kind() === 'podcast') return true;
    if (this.isVideo()) return !this.canChoose() || this.qualityId() != null;
    if (this.kind() === 'book') return this.wantsReady();
    return this.audioQualityId() != null;
  });
  protected readonly titleKey = computed(() => {
    const r = this.req();
    if (!r) return 'discover.add_title';
    if (r.kind === 'podcast') return 'podcast.add_title';
    if (this.kind() === 'album') {
      const track = !!r.recording || !!r.recordings;
      return this.auto() ? (track ? 'discover.add_track' : 'discover.add_music') : track ? 'discover.request_track' : 'discover.request_music';
    }
    return this.auto() ? 'discover.add_title' : 'discover.request_title';
  });
  protected readonly confirmKey = computed(() => {
    if (this.kind() === 'podcast') return 'podcast.add';
    if (this.seriesMode()) return this.auto() ? 'add_dialog.add_volumes' : 'add_dialog.request_volumes';
    if (this.auto()) return 'discover.add_to_library';
    if (this.hasSeasons()) return 'discover.select_seasons';
    return this.kind() === 'album' && !this.req()?.recording && !this.req()?.recordings ? 'discover.request_album' : 'discover.request';
  });

  /** False while an add loads or submits: a second `add()` would replace its request. */
  get idle(): boolean {
    return !this.loading() && !this.busy();
  }

  /** Adds the hit without a question when one library takes it, else opens the dialog. */
  async add(req: AddRequest): Promise<void> {
    if (!this.idle) return;
    this.begin(req);
    if (!(await this.load(req))) {
      this.show();
      return;
    }
    if (!this.seriesMode() && askNothing(req, this.choices())) {
      await this.submit();
      if (!this.settled) this.cancelled.emit();
      return;
    }
    this.show();
  }

  private begin(req: AddRequest) {
    this.settled = false;
    this.req.set(req);
    this.busy.set(false);
    this.loadFailed.set(false);
    this.libraryId.set(null);
    this.folderId.set(null);
    this.qualityId.set(null);
    this.languageId.set(null);
    this.audioQualityId.set(null);
    this.seasons.set([]);
    this.albumRecordings.set([]);
    this.volumesToken++;
    this.series.set(null);
    this.listing.set(null);
    this.selectedSeasons.set(new Set());
    this.seasonsFailed.set(false);
    this.followOverride.set(req.pending?.[0]?.monitorNewSeasons ?? null);
    this.wants.set([{ family: 'text', language: null }]);
    this.allowances.set(null);
  }

  private show() {
    const r = this.req()!;
    this.dialogEl()?.nativeElement.showModal();
    if (this.hasSeasons()) this.loadSeasons(r);
    else if (this.seriesMode()) void this.loadVolumes();
    else if (this.albumMode()) void this.loadAlbumTracks();
  }

  /** The release's tracks for the chosen library, all ticked; a failed fetch leaves the album to add whole. */
  private async loadAlbumTracks(): Promise<void> {
    const r = this.req();
    const libraryId = this.libraryId();
    const token = ++this.volumesToken;
    this.seasons.set([]);
    this.albumRecordings.set([]);
    this.selectedSeasons.set(new Set());
    if (!r || libraryId == null) return;
    this.seasonsLoading.set(true);
    try {
      const all = (await this.music.albumTracks(r.provider, r.externalId, libraryId)).filter((t) => t.recordingId);
      if (token !== this.volumesToken) return;
      const discs = new Set(all.map((t) => t.discNumber)).size > 1;
      this.albumRecordings.set(all.map((t) => t.recordingId!));
      this.seasons.set(
        all.map((t, i) => ({
          seasonNumber: i + 1,
          episodeCount: 0,
          label: `${discs ? `${t.discNumber}.` : ''}${t.number ?? t.position}. ${t.title}`,
          detail: formatDuration(t.durationMs == null ? null : t.durationMs / 1000),
        })),
      );
      this.selectedSeasons.set(new Set(this.seasons().map((s) => s.seasonNumber)));
    } catch {
      // No picker: the album is added whole.
    } finally {
      if (token === this.volumesToken) this.seasonsLoading.set(false);
    }
  }

  private volumesToken = 0;

  /** The series' volumes for the chosen library (the latest choice wins); every one not held is ticked, as the TV add ticks every regular season. */
  private async loadVolumes(): Promise<void> {
    const s = this.series();
    if (!s) return;
    const token = ++this.volumesToken;
    this.seasonsLoading.set(true);
    this.seasonsFailed.set(false);
    try {
      const listing = await this.books.seriesListing(s.namespace, s.id, this.libraryId());
      if (token !== this.volumesToken) return;
      if (listing.volumes.length === 0) {
        this.series.set(null);
        return;
      }
      this.listing.set(listing);
      this.seasons.set(
        listing.volumes.map((v, i) => ({
          seasonNumber: i + 1,
          episodeCount: 0,
          label: v.title
            ? (v.position ? `#${v.position} ` : '') + v.title
            : this.translate.instant('add_dialog.volume_n', { n: v.position ?? i + 1 }),
          detail: v.releaseDate?.slice(0, 4) ?? '',
        })),
      );
      this.selectedSeasons.set(new Set(this.seasons().map((s) => s.seasonNumber).filter((n) => !this.lockedVolumes().has(n))));
    } catch {
      if (token !== this.volumesToken) return;
      this.listing.set(null);
      this.seasons.set([]);
      this.selectedSeasons.set(new Set());
      this.seasonsFailed.set(true);
    } finally {
      if (token === this.volumesToken) this.seasonsLoading.set(false);
    }
  }

  /** Ticks the volumes from the `n`th on, leaving the held ones. */
  protected tickFrom(n: number) {
    const held = this.lockedVolumes();
    this.selectedSeasons.set(new Set(this.seasons().map((s) => s.seasonNumber).filter((i) => i >= n && !held.has(i))));
  }

  /** Libraries and the profiles the kind needs; false when they did not load. */
  private async load(r: AddRequest): Promise<boolean> {
    this.loading.set(true);
    try {
      const video = r.kind === 'movie' || r.kind === 'series';
      const family = r.kind === 'book' ? 'text' : 'audio';
      const [libraries, quality, language, wantQuality, allowances, series] = await Promise.all([
        this.librariesApi.listMine(),
        video ? this.profilesApi.getQualityProfiles() : Promise.resolve([]),
        video ? this.profilesApi.getLanguageProfiles() : Promise.resolve([]),
        video ? Promise.resolve([]) : this.profilesApi.getQualityProfiles(family),
        this.requestsApi.allowance(),
        this.seriesOf(r),
      ]);
      this.allowances.set(allowances);
      this.series.set(series);
      const pairs = (l: Profile[]) => l.map((p) => ({ id: p.id, name: p.name }));
      this.choices.set({ libraries, quality: pairs(quality), language: pairs(language), wantQuality: pairs(wantQuality) });
      if (r.kind === 'book') this.wants.set([{ family: 'text', language: null, qualityProfileId: wantQuality[0]?.id ?? null }]);
      const first = r.pending?.[0];
      this.pick(libraries.find((l) => l.id === first?.libraryId) ?? preselect(libraries, r.kind));
      if (first?.qualityProfileId != null && !this.qualityLocked()) this.qualityId.set(first.qualityProfileId);
      if (first?.languageProfileId != null && !this.locked()) this.languageId.set(first.languageProfileId);
      return true;
    } catch {
      this.loadFailed.set(true);
      return false;
    } finally {
      this.loading.set(false);
    }
  }

  /** The series an opted-in book belongs to; a book of no known series, or an answer that fails, is a single add. */
  private async seriesOf(r: AddRequest): Promise<BookSeriesOf['series']> {
    if (r.kind !== 'book' || !r.series || !this.requestsApi.seriesRequests()) return null;
    try {
      return (await this.books.seriesOf(r.provider, r.externalId)).series;
    } catch {
      return null;
    }
  }

  /** A library: its folder and the profiles it defaults to, a profile the viewer already moved is left. */
  private pick(lib: LibrarySummary | null) {
    const r = this.req();
    const before = profileDefaults(this.libraries().find((l) => l.id === this.libraryId()) ?? null, this.choices());
    const d = profileDefaults(lib, this.choices());
    this.libraryId.set(lib?.id ?? null);
    this.folderId.set(defaultFolderId(lib?.folders));
    const locked = this.locked();
    if (!(locked && this.qualityLocked()) && (this.qualityId() == null || this.qualityId() === before.quality)) this.qualityId.set(d.quality);
    if (!locked && (this.languageId() == null || this.languageId() === before.language)) this.languageId.set(d.language);
    if (r && locked && this.qualityLocked()) this.qualityId.set(r.lockedQualityProfileId ?? null);
    if (r && locked) this.languageId.set(r.lockedLanguageProfileId ?? null);
    if (this.audioQualityId() == null) this.audioQualityId.set(d.want);
  }

  protected selectLibrary(id: number | null) {
    this.pick(this.libraries().find((l) => l.id === id) ?? null);
    if (this.seriesMode()) void this.loadVolumes();
    else if (this.albumMode()) void this.loadAlbumTracks();
  }

  /** An add ticks the pending rows' seasons, else every regular one; a request ticks only what the caller said. */
  private loadSeasons(r: AddRequest) {
    this.seasonsLoading.set(true);
    const pending = r.pending ?? [];
    const wholePending = pending.some((p) => !p.seasons?.length);
    const pre = new Set(pending.length ? pending.flatMap((p) => p.seasons ?? []) : (r.preselectedSeasons ?? []));
    this.metadata
      .getSeasonStubs(r.provider, r.externalId)
      .then((stubs) => {
        this.seasons.set(stubs);
        const taken = this.alreadyRequested();
        const all = stubs.map((s) => s.seasonNumber);
        const ticked =
          this.auto() && (!pending.length || wholePending)
            ? all.filter((n) => n > 0)
            : all.filter((n) => pre.has(n) && !taken.has(n));
        this.selectedSeasons.set(new Set(ticked));
      })
      .catch(() => this.seasonsFailed.set(true))
      .finally(() => this.seasonsLoading.set(false));
  }

  protected toggleFollowNewSeasons() {
    this.followOverride.set(!this.followNewSeasons());
  }

  protected toggleSeason(n: number) {
    this.selectedSeasons.update((set) => {
      const next = new Set(set);
      if (!next.delete(n)) next.add(n);
      return next;
    });
  }

  protected toggleAllSeasons() {
    const taken = this.alreadyRequested();
    const all = this.seasons().map((s) => s.seasonNumber).filter((n) => !taken.has(n));
    this.selectedSeasons.set(this.selectedSeasons().size === all.length ? new Set() : new Set(all));
  }

  protected dismissed() {
    if (!this.settled) this.cancelled.emit();
  }

  protected close() {
    this.dialogEl()?.nativeElement.close();
  }

  protected async submit(): Promise<void> {
    const r = this.req();
    if (!r || !this.canSubmit()) return;
    this.busy.set(true);
    const byImport = this.requestsApi.addsByImport() || r.kind === 'podcast';
    try {
      let row: { status: FliksRequestStatus; mediaId: number | null };
      let collectionId: number | null = null;
      let skipped = 0;
      if (byImport) row = { status: 'approved', mediaId: await this.importIt(r) };
      else if (this.seriesMode()) {
        const created = await this.requestsApi.createSeries(this.seriesBody(r), true);
        collectionId = created.collectionId ?? null;
        skipped = created.skipped?.length ?? 0;
        row = created;
      } else row = await this.requestsApi.create(this.body(r), true);
      const recordings = this.recordings(r);
      this.settled = true;
      rememberLibrary(r.kind, this.libraryId());
      if (byImport) {
        this.toast.success(this.translate.instant('discover.import_success'));
      } else if (row.status !== 'pending') {
        this.toast.success(this.translate.instant('discover.request_approved'));
      } else if (this.auto()) {
        this.toast.info(this.translate.instant('discover.request_sent_for_approval'));
        void this.requestsApi.reloadAutoKinds();
      } else {
        this.toast.success(this.translate.instant('discover.request_success'));
      }
      if (skipped) this.toast.info(translatePlural(this.translate, 'add_dialog.volumes_skipped', skipped));
      this.close();
      if (collectionId != null) void this.router.navigate(['/collections', collectionId]);
      this.done.emit({ status: row.status, mediaId: row.mediaId ?? null, ...(recordings ? { recordings } : {}) });
      if (row.status === 'pending') void this.push.askInContext('request');
    } catch (e) {
      // The import routes keep the global error toast.
      if (e instanceof HttpErrorResponse && !byImport) this.toast.error(extractMessage(e, this.translate));
    } finally {
      this.busy.set(false);
    }
  }

  private place() {
    const folderId = this.folderId();
    return {
      ...(this.libraryId() != null ? { libraryId: this.libraryId()! } : {}),
      ...(this.folders().length > 1 && folderId != null ? { folderId } : {}),
    };
  }

  private async importIt(r: AddRequest): Promise<number | null> {
    const place = this.place();
    switch (r.kind) {
      case 'book': {
        const saved = await this.books.import({ type: 'book', provider: r.provider, externalId: r.externalId, wants: this.readyWants(), ...place });
        return saved.id;
      }
      case 'album': {
        if (r.recording) {
          const w = await this.music.wantRecording({ provider: r.provider, externalId: r.recording.externalId, albumExternalId: r.externalId, wants: this.audioWants(), ...place });
          return w.mediaId;
        }
        const monitoredRecordings = this.recordings(r);
        return (await this.music.importAlbum({ provider: r.provider, externalId: r.externalId, wants: this.audioWants(), ...place, ...(monitoredRecordings ? { monitoredRecordings } : {}) })).id;
      }
      case 'podcast':
        return (await this.podcasts.add(r.provider, r.externalId, this.libraryId() ?? undefined)).id;
      default: {
        const saved = await this.metadata.importMedia({
          type: r.kind,
          provider: r.provider,
          externalId: r.externalId,
          qualityProfileId: this.qualityId()!,
          languageProfileId: this.languageId() ?? undefined,
          ...place,
          ...(this.hasSeasons() && !this.seasonsFailed() ? { monitoredSeasons: [...this.selectedSeasons()].sort((a, b) => a - b) } : {}),
          ...(kindOf(r.kind).hasSeasons ? { monitorNewSeasons: this.followNewSeasons() } : {}),
        });
        return saved.id;
      }
    }
  }

  /** The tracks the add names: the one asked for, or the picked ones; none for the whole album, tracks without a recording included. */
  private recordings(r: AddRequest): string[] | undefined {
    if (r.kind !== 'album') return undefined;
    if (r.recording) return [r.recording.externalId];
    if (r.recordings) return r.recordings;
    const ids = this.albumRecordings();
    const picked = this.selectedSeasons();
    return picked.size === ids.length ? undefined : [...picked].sort((a, b) => a - b).map((n) => ids[n - 1]!);
  }

  private audioWants(): WantSpec[] | undefined {
    const q = this.audioQualityId();
    return q == null ? undefined : [{ family: 'audio', language: null, qualityProfileId: q }];
  }

  private readyWants(): (WantSpec & { qualityProfileId: number })[] {
    const d = this.choices().wantQuality[0]?.id ?? null;
    return this.wants().flatMap((w) => {
      const q = w.qualityProfileId ?? d;
      return q == null ? [] : [{ ...w, qualityProfileId: q }];
    });
  }

  private body(r: AddRequest): CreateRequestBody {
    const place = this.place();
    if (r.kind === 'book') {
      return { mediaType: 'book', ...(r.provider !== 'openlibrary' ? { provider: r.provider } : {}), externalId: r.externalId, title: r.title, wants: this.readyWants(), ...place };
    }
    if (r.kind === 'album') {
      const recordings = this.recordings(r);
      return { mediaType: 'album', externalId: r.externalId, title: r.title, wants: this.audioWants() ?? [], ...(recordings ? { recordings } : {}), ...place };
    }
    return {
      mediaType: r.kind as 'movie' | 'series',
      ...(r.titleKey ?? (r.provider === 'tmdb' ? { tmdbId: Number(r.externalId) } : { provider: r.provider, externalId: r.externalId })),
      title: r.title,
      ...(this.canChoose() ? { qualityProfileId: this.qualityId() ?? undefined, languageProfileId: this.languageId() ?? undefined } : {}),
      ...place,
      ...this.seasonScope(),
      ...(this.showFollow() ? { monitorNewSeasons: this.followNewSeasons() } : {}),
    };
  }

  private seriesBody(r: AddRequest): CreateSeriesRequestBody {
    const s = this.series()!;
    const picked = this.selectedSeasons();
    const volumes = this.listing()!.volumes.filter((_, i) => picked.has(i + 1)).map((v) => v.externalId);
    return { mediaType: 'book', provider: s.namespace, externalId: s.id, title: s.name, volumes, wants: this.readyWants(), monitorNewSeasons: this.followNewSeasons(), ...this.place() };
  }

  /** Every regular season and no special is the whole series: no `seasons`. */
  private seasonScope(): { seasons?: number[] } {
    const picked = this.selectedSeasons();
    if (!this.hasSeasons() || this.seasonsFailed() || picked.size === 0) return {};
    const regular = this.seasons().map((s) => s.seasonNumber).filter((n) => n > 0);
    const whole = regular.length > 0 && regular.every((n) => picked.has(n)) && [...picked].every((n) => n > 0);
    return whole ? {} : { seasons: [...picked].sort((a, b) => a - b) };
  }
}
