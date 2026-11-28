import {
  Component,
  signal,
  inject,
  computed,
  OnInit,
  OnDestroy,
  viewChild,
} from '@angular/core';
import { TvSelectDirective } from '../../shared/directives/tv-select.directive';
import { FormsModule } from '@angular/forms';
import { ActivatedRoute, ParamMap, Router, RouterLink } from '@angular/router';
import { takeUntilDestroyed, toSignal } from '@angular/core/rxjs-interop';
import { debounceTime, distinctUntilChanged, map, skip } from 'rxjs';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { TranslatePluralPipe, translatePlural } from '../../core/pipes/translate-plural.pipe';
import { AuthService } from '../../core/services/auth.service';
import { ConfirmationService } from '../../core/services/confirmation.service';
import {
  RequestsService,
  RequestAllowance,
  FliksRequestRow,
  FliksRequestStatus,
  REQUEST_STATUSES,
  RequestKind,
  awaitsSearch,
  isTrackRequest,
  requestAddLink,
} from '../../core/services/api/requests.service';
import { PROBLEM_STATUS_FILTERS, ProblemStatusFilter } from '../../core/services/api/problems.service';
import { ServerVersionService } from '../../core/services/server-version.service';
import { problemsSupported } from '../../core/services/api/problems.service';
import { ProfilesService } from '../../core/services/api/profiles.service';
import {
  LibrariesApiService,
  LibrarySummary,
} from '../../core/services/api/libraries-api.service';
import { ToastService } from '../../core/services/toast.service';
import { keepRouteFresh } from '../../core/services/keep-route-fresh';
import { ScrollMemoryService } from '../../core/services/scroll-memory.service';
import { AcquisitionLineComponent } from '../../shared/components/acquisition-line/acquisition-line';
import { requestAcquisitionFacts } from './request-acquisition';
import { RequestPosterComponent } from './request-poster';
import { RequestWantsComponent } from './request-wants/request-wants';
import { RequestDeclineModalComponent } from './request-decline-modal/request-decline-modal.component';
import { RequestViewDeclineModalComponent } from './request-view-decline-modal/request-view-decline-modal.component';
import { RequestEditModalComponent } from './request-edit-modal/request-edit-modal.component';
import { ProblemsListComponent } from './problems-list/problems-list';
import { RequestDeclineFlow, RequestEditFlow } from './request-flows';
import { DropdownMenuComponent } from '../../shared/components/dropdown-menu';
import { SseService, requestActivity } from '../../core/services/sse.service';
import {
  DownloadProgressService,
  MediaDownloadProgress,
} from '../../core/services/download-progress.service';
import { RequestStatusBadgeComponent } from './request-status-badge/request-status-badge.component';
import { DownloadDetailModalComponent } from '../../shared/components/download-detail-modal/download-detail-modal';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../shared/icons';
import { LocaleDatePipe } from '../../core/pipes/locale-date.pipe';
import { KIND_REGISTRY, MEDIA_KINDS, kindOf } from '../../core/media-kinds';
import { allowanceLine } from '../../core/utils/request-allowance';
import { RowSkeletonComponent } from '../../shared/components/row-skeleton/row-skeleton';
import { EmptyStateComponent } from '../../shared/components/empty-state/empty-state';

/** An approve-all fires one frame per request: one refetch for the burst. */
const REQUEST_CHANGED_DEBOUNCE_MS = 300;

@Component({
  selector: 'app-requests',
  imports: [EmptyStateComponent, RowSkeletonComponent, TvSelectDirective,
    FormsModule,
    LocaleDatePipe,
    TranslatePipe,
    TranslatePluralPipe,
    RouterLink,
    AcquisitionLineComponent,
    RequestPosterComponent,
    RequestWantsComponent,
    ProblemsListComponent,
    RequestDeclineModalComponent,
    RequestViewDeclineModalComponent,
    RequestEditModalComponent,
    DropdownMenuComponent,
    RequestStatusBadgeComponent,
    DownloadDetailModalComponent, LucideDynamicIcon],
  templateUrl: './requests.html',
})
export class RequestsComponent implements OnInit, OnDestroy {
  protected readonly icons = icons;

  protected readonly kinds = KIND_REGISTRY;
  protected readonly isTrackRequest = isTrackRequest;
  protected readonly awaitsSearch = awaitsSearch;
  protected readonly acquisitionFacts = requestAcquisitionFacts;
  private readonly route = inject(ActivatedRoute);
  private readonly router = inject(Router);
  private readonly requestsService = inject(RequestsService);
  private readonly profilesApi = inject(ProfilesService);
  private readonly librariesApi = inject(LibrariesApiService);
  private readonly translate = inject(TranslateService);
  private readonly confirmation = inject(ConfirmationService);
  private readonly toast = inject(ToastService);
  private readonly scrollMemory = inject(ScrollMemoryService);
  private readonly sse = inject(SseService);
  private readonly downloadProgress = inject(DownloadProgressService);
  private readonly serverVersion = inject(ServerVersionService);
  readonly auth = inject(AuthService);
  private static readonly SCROLL_KEY = 'requests';
  private static statusOf(q: ParamMap): FliksRequestStatus | null {
    const status = q.get('status') as FliksRequestStatus | null;
    return status && REQUEST_STATUSES.includes(status) ? status : null;
  }
  private static problemStatusOf(q: ParamMap): ProblemStatusFilter | '' {
    const status = q.get('status') as ProblemStatusFilter | null;
    return status && PROBLEM_STATUS_FILTERS.includes(status) ? status : '';
  }
  /** Cached route: a return keeps the list and its scroll, then refetches the loaded rows. */
  private readonly routeFresh = keepRouteFresh({
    refresh: () => void this.refreshStatuses(),
    scrollKey: RequestsComponent.SCROLL_KEY,
  });

  /** A request changed status (approved, declined, available): refetch so the row and its progress badge follow. */
  private readonly requestChanged = requestActivity(this.sse)
    .pipe(debounceTime(REQUEST_CHANGED_DEBOUNCE_MS), takeUntilDestroyed())
    .subscribe(() => void this.refreshStatuses());

  /** The URL is the filter: a push to `/requests?status=…` lands on a cached or visible page, where `ngOnInit` does not run again. */
  readonly statusFilter = toSignal(
    this.route.queryParamMap.pipe(map((q) => RequestsComponent.statusOf(q) ?? '')),
    { initialValue: RequestsComponent.statusOf(this.route.snapshot.queryParamMap) ?? '' },
  );
  protected readonly problemsSupported = () => problemsSupported(this.serverVersion);
  /** `?view=problems`: the list source is the problem reports, and `status` is theirs (`active`, `resolved`, `closed`). */
  readonly problemsView = toSignal(
    this.route.queryParamMap.pipe(map((q) => this.problemsSupported() && q.get('view') === 'problems')),
    { initialValue: this.problemsSupported() && this.route.snapshot.queryParamMap.get('view') === 'problems' },
  );
  readonly problemStatus = toSignal(
    this.route.queryParamMap.pipe(map((q) => RequestsComponent.problemStatusOf(q))),
    { initialValue: RequestsComponent.problemStatusOf(this.route.snapshot.queryParamMap) },
  );
  private readonly statusParam = this.route.queryParamMap
    .pipe(map(RequestsComponent.statusOf), distinctUntilChanged(), skip(1), takeUntilDestroyed())
    .subscribe(() => this.reload());

  private readonly declineModal = viewChild(RequestDeclineModalComponent);
  private readonly viewDeclineModal = viewChild(RequestViewDeclineModalComponent);
  private readonly editModal = viewChild(RequestEditModalComponent);
  private readonly detailModal = viewChild(DownloadDetailModalComponent);

  /** Media whose download-detail modal is open; its live progress is fed in. */
  readonly detailMediaId = signal<number | null>(null);
  readonly detailProgress = computed<MediaDownloadProgress | null>(() => {
    const id = this.detailMediaId();
    return id != null ? (this.downloadProgress.progress().get(id) ?? null) : null;
  });

  private readonly allowances = signal<RequestAllowance | null>(null);
  /** One line per kind the member has a limit on. */
  protected readonly allowanceLines = computed(() => {
    const all = this.allowances();
    return MEDIA_KINDS.flatMap((k) => {
      const a = all?.[k];
      return a ? [{ kind: k, ...allowanceLine(this.translate, a) }] : [];
    });
  });

  readonly rows = signal<FliksRequestRow[]>([]);
  readonly total = signal(0);
  readonly loading = signal(false);
  readonly kindFilter = signal<RequestKind | ''>('');
  /** Only the caller's own rows; offered to who sees others' rows. */
  readonly mineFilter = signal(false);
  /** Only a manager's list holds other users' rows (rule 9). */
  protected readonly canFilterMine = () => this.auth.hasPermission('requests.manage');
  /** Read-only modal: motif affiché après un refus. */
  readonly viewDeclineReasonModal = signal<{
    mediaTitle: string;
    reason: string;
  } | null>(null);
  readonly actionBusyId = signal<number | null>(null);

  // Edit modal
  readonly qualityProfiles = signal<{ id: number; name: string }[]>([]);
  readonly languageProfiles = signal<{ id: number; name: string }[]>([]);
  /** Libraries the caller can target — used by the edit modal's picker. */
  readonly libraries = signal<LibrarySummary[]>([]);

  readonly decline = new RequestDeclineFlow(() => this.declineModal());
  readonly edit = new RequestEditFlow(() => this.editModal(), () => this.libraries());

  private page = 1;

  /** Pending rows on screen, what "Approve all" acts on; shown on the Pending filter for managers only. */
  readonly approvableRows = computed(() =>
    this.statusFilter() === 'pending' && this.auth.hasPermission('requests.manage')
      ? this.rows().filter((r) => r.status === 'pending')
      : [],
  );
  /** `[done, total]` while "Approve all" runs. */
  readonly approveAllProgress = signal<[number, number] | null>(null);

  readonly canLoadMore = computed(
    () => this.total() > this.rows().length,
  );

  async ngOnInit() {
    this.scrollMemory.activate(RequestsComponent.SCROLL_KEY);
    this.reload();
    try {
      const [qp, lp, libs] = await Promise.all([
        this.profilesApi.getQualityProfiles(),
        this.profilesApi.getLanguageProfiles(),
        this.librariesApi.listMine(),
      ]);
      this.qualityProfiles.set(qp.map((p) => ({ id: p.id, name: p.name })));
      this.languageProfiles.set(lp.map((p) => ({ id: p.id, name: p.name })));
      this.libraries.set(libs);
    } catch { /* profiles optional */ }
  }

  ngOnDestroy() {
    this.scrollMemory.deactivateIf(RequestsComponent.SCROLL_KEY);
  }

  onStatusChange(value: string) {
    void this.router.navigate([], { queryParams: { status: value || null }, queryParamsHandling: 'merge', replaceUrl: true });
  }

  async onKindChange(value: string) {
    const problems = value === 'problems';
    if (problems || this.problemsView()) {
      await this.router.navigate([], {
        queryParams: { view: problems ? 'problems' : null, status: problems ? 'active' : null },
        queryParamsHandling: 'merge',
        replaceUrl: true,
      });
      if (problems) return;
    }
    this.kindFilter.set(value as RequestKind | '');
    this.reload();
  }

  onMineChange(mine: boolean) {
    this.mineFilter.set(mine);
    this.reload();
  }

  private listFilters() {
    const status = this.statusFilter();
    const kind = this.kindFilter();
    const userId = this.mineFilter() ? this.auth.user()?.id : undefined;
    return {
      ...(status ? { status } : {}),
      ...(kind ? { kind } : {}),
      ...(userId != null ? { userId } : {}),
    };
  }

  loadMore() {
    this.page++;
    this.fetch(true);
  }

  reload() {
    if (this.problemsView()) return;
    this.page = 1;
    this.rows.set([]);
    this.fetch(false);
    void this.requestsService.allowance().then((a) => this.allowances.set(a));
  }

  private async fetch(append: boolean, force = false) {
    this.loading.set(true);
    try {
      const res = await this.requestsService.list(
        { page: this.page, limit: 25, ...this.listFilters() },
        { force },
      );
      this.rows.update((prev) =>
        append ? [...prev, ...res.data] : res.data,
      );
      this.total.set(res.total);
    } finally {
      this.loading.set(false);
    }
  }

  /** Force-refetches the loaded rows so backend status transitions surface, preserving the loaded page depth. */
  private async refreshStatuses(): Promise<void> {
    if (this.problemsView()) return;
    const limit = Math.max(25, this.rows().length);
    try {
      const res = await this.requestsService.list(
        { page: 1, limit, ...this.listFilters() },
        { force: true },
      );
      this.rows.set(res.data);
      this.total.set(res.total);
      this.page = Math.max(1, Math.ceil(res.data.length / 25));
    } catch {
      /* ignore — next reload/resume refreshes */
    }
  }

  canCancel(row: FliksRequestRow): boolean {
    if (row.status !== 'pending') return false;
    const u = this.auth.user();
    if (!u) return false;
    // `row.user.id` is always populated by the join; the `@RelationId` `row.userId` can be missing depending on serialization.
    const ownerId = row.user?.id ?? row.userId;
    return ownerId === u.id;
  }

  /** Manager or owner of the pending request (same as `canCancel`); deletion requests carry no profiles, so nothing to edit. */
  canEdit(row: FliksRequestRow): boolean {
    if (row.kind === 'delete') return false;
    if (this.auth.hasPermission('requests.manage')) return true;
    return this.canCancel(row);
  }

  /** Colonne d’actions : supprimer seul (hors pending / refus avec motif gérés ailleurs). */
  showOrphanDeleteColumn(row: FliksRequestRow): boolean {
    if (!this.auth.hasPermission('requests.manage')) return false;
    if (row.status === 'pending') return false;
    if (row.status === 'declined' && row.declinedReason?.trim()) return false;
    return true;
  }

  /** Admin (or pending owner) can hard-delete the request. Distinct from
   *  `canCancel`, which is the owner-on-a-pending wording used in the UI. */
  canDeleteRequest(row: FliksRequestRow): boolean {
    return this.auth.hasPermission('requests.manage');
  }

  /** Whether the mobile kebab dropdown should render at all — hide it
   *  entirely on rows where no actionable item would appear. */
  mobileActionsAvailable(row: FliksRequestRow): boolean {
    return (
      this.canEdit(row) ||
      this.canDeleteRequest(row) ||
      this.canCancel(row)
    );
  }

  openViewDeclineReason(row: FliksRequestRow) {
    const reason = row.declinedReason?.trim();
    if (row.status !== 'declined' || !reason) return;
    this.viewDeclineReasonModal.set({ mediaTitle: row.title, reason });
    this.viewDeclineModal()?.showModal();
  }

  closeViewDeclineReason() {
    this.viewDeclineModal()?.close();
    this.viewDeclineReasonModal.set(null);
  }

  async submitDecline() {
    const id = this.decline.forId();
    if (id == null) return;
    this.actionBusyId.set(id);
    try {
      const updated = await this.requestsService.decline(id, this.decline.reasonText());
      this.patchRow(updated);
      this.decline.close();
    } finally {
      this.actionBusyId.set(null);
    }
  }

  /** A video's approval sets its library and profiles first; the other kinds have nothing to set. */
  approveClicked(row: FliksRequestRow) {
    if (kindOf(row.mediaType).families.includes('video')) this.edit.open(row, 'approve');
    else void this.approve(row.id);
  }

  async approve(id: number, wholeAlbum = false) {
    this.actionBusyId.set(id);
    try {
      const updated = await this.requestsService.approve(id, wholeAlbum ? { wholeAlbum } : {});
      this.patchRow(updated);
    } finally {
      this.actionBusyId.set(null);
    }
  }

  async submitApprove() {
    const row = this.edit.row();
    if (!row) return;
    this.edit.saving.set(true);
    try {
      this.patchRow(await this.requestsService.approve(row.id, this.edit.approveBody(row)));
      this.edit.close();
    } catch {
      // error toast handled by interceptor
    } finally {
      this.edit.saving.set(false);
    }
  }

  /** Sequential client loop over the approve route, so each request is searched right away. */
  async approveAll() {
    const ids = this.approvableRows().map((r) => r.id);
    if (!ids.length || this.approveAllProgress()) return;
    const ok = await this.confirmation.confirm({
      title: translatePlural(this.translate, 'requests.approve_all_title', ids.length),
      message: this.translate.instant('requests.approve_all_message'),
      confirmLabel: translatePlural(this.translate, 'requests.approve_all_confirm', ids.length),
      variant: 'info',
    });
    if (!ok) return;
    let done = 0;
    let failed = 0;
    this.approveAllProgress.set([0, ids.length]);
    for (const id of ids) {
      try {
        await this.requestsService.approve(id, {}, true);
        done++;
      } catch {
        failed++;
      }
      this.approveAllProgress.set([done + failed, ids.length]);
    }
    this.approveAllProgress.set(null);
    this.reload();
    if (failed) {
      this.toast.error(this.translate.instant('requests.approve_all_partial', { done, failed }));
    } else {
      this.toast.success(translatePlural(this.translate, 'requests.approve_all_done', done));
    }
  }

  async removeRequest(row: FliksRequestRow) {
    const manage = this.auth.hasPermission('requests.manage');
    const message = manage
      ? this.translate.instant('requests.confirm_delete')
      : this.translate.instant('requests.confirm_cancel');
    if (
      !(await this.confirmation.confirm({
        title: this.translate.instant('common.confirm'),
        message,
        variant: 'danger',
      }))
    ) {
      return;
    }
    const id = row.id;
    this.actionBusyId.set(id);
    try {
      await this.requestsService.remove(id);
      this.rows.update((list) => list.filter((r) => r.id !== id));
      this.total.update((t) => Math.max(0, t - 1));
      this.toast.success(this.translate.instant('requests.delete_success'));
    } finally {
      this.actionBusyId.set(null);
    }
  }

  async saveEdit() {
    const row = this.edit.row();
    if (!row) return;
    this.edit.saving.set(true);
    try {
      const updated = await this.requestsService.update(row.id, this.edit.changes(row));
      this.patchRow(updated);
      this.toast.success(this.translate.instant('requests.edit_success'));
      this.edit.close();
    } catch {
      // error toast handled by interceptor
    } finally {
      this.edit.saving.set(false);
    }
  }

  private patchRow(updated: FliksRequestRow) {
    this.rows.update((list) =>
      list.map((r) => (r.id === updated.id ? updated : r)),
    );
  }

  mediaLink(row: FliksRequestRow): (string | number)[] {
    // `row.media` is resolved by (tmdbId, type), so it exists even when the request's `mediaId` FK is still null.
    const libraryId = row.media?.id;
    if (libraryId) {
      return ['/' + kindOf(row.mediaType).segment, libraryId];
    }
    return requestAddLink(row);
  }

  qualityProfileDisplay(id: number | null): string {
    if (id == null) return '-';
    return this.qualityProfiles().find((p) => p.id === id)?.name ?? `#${id}`;
  }

  languageProfileDisplay(id: number | null): string {
    if (id == null) return '-';
    return this.languageProfiles().find((p) => p.id === id)?.name ?? `#${id}`;
  }

  /** Open the download-detail modal for a request's media (badge click). */
  onBadgeClick(row: FliksRequestRow): void {
    const id = row.media?.id;
    if (id == null) return;
    this.detailMediaId.set(id);
    this.detailModal()?.open();
  }
}
