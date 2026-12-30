import { computed, signal } from '@angular/core';
import type { TranslateService } from '@ngx-translate/core';
import type { Media, Season } from '../../core/services/api/media.service';
import { titleRef } from '../../core/services/api/requests.service';
import type { RequestsService, TitleKey, TitleRequestState } from '../../core/services/api/requests.service';
import type { AuthService } from '../../core/services/auth.service';
import type { ConfirmationService } from '../../core/services/confirmation.service';
import type { ToastService } from '../../core/services/toast.service';
import type { RequestApproveDialogComponent } from '../requests/request-approve-dialog/request-approve-dialog.component';
import type { AddDialogComponent } from '../../shared/components/add-dialog/add-dialog';

export interface RequestFlowHost {
  media(): Media | null;
  addDialog(): AddDialogComponent | undefined;
  approveDialog(): RequestApproveDialogComponent | undefined;
  reload(): Promise<void>;
}

export interface RequestFlowDeps {
  auth: AuthService;
  requests: RequestsService;
  confirmation: ConfirmationService;
  toast: ToastService;
  translate: TranslateService;
}

/** The key a library title is requested by: its TMDB id, else a plugin id, else its TVDB id.
 *  Comics and podcasts can't be requested, so they have none. */
export function mediaTitleKey(m: Media | null): TitleKey | null {
  if (!m || m.type === 'comic' || m.type === 'podcast') return null;
  if (m.tmdbId != null) return { tmdbId: m.tmdbId };
  const pin = m.externalIds?.find((e) => e.provider === m.preferredProvider) ?? m.externalIds?.[0];
  if (pin) return { provider: pin.provider, externalId: pin.value };
  return m.tvdbId != null ? { provider: 'tvdb', externalId: String(m.tvdbId) } : null;
}

/** Requesting and deleting through requests: who may, what is already pending, the dialogs. */
export class RequestFlowController {
  /** A requester without the monitoring toggle (`media.create`) and a key to request against;
   *  an unidentified title has none, so the Demander actions stay hidden. */
  readonly canRequest = computed(
    () =>
      !this.deps.auth.hasPermission('media.create') &&
      this.deps.auth.hasPermission('requests.create') &&
      mediaTitleKey(this.host.media()) != null,
  );

  /** Manager view of an active request: approve and see who asked. */
  readonly canManage = computed(() => this.deps.auth.hasPermission('requests.manage'));

  /** A manager and the title has a pending request to approve. */
  readonly canApprove = computed(() => this.canManage() && (this.titleState()?.pendingRequestIds?.length ?? 0) > 0);

  /** Requester (no `media.delete`) can ask an admin to delete this library
   *  title. Admins with `media.delete` delete directly and never see it. */
  readonly canRequestDeletion = computed(
    () =>
      this.deps.auth.hasPermission('requests.create') &&
      !this.deps.auth.hasPermission('media.delete') &&
      mediaTitleKey(this.host.media()) != null,
  );

  /** A deletion request is already pending (this session or found on load); hides the deletion entry. */
  readonly deleteRequestPending = signal(false);

  /** Surfaces the "request deletion" entry: the viewer may request it and no
   *  deletion request is already pending. */
  readonly showRequestDeletion = computed(
    () => this.canRequestDeletion() && !this.deleteRequestPending(),
  );

  /** Global active-request state for the current title (any user). Drives
   *  the Demander gates and the series profile lock. Null until fetched. */
  readonly titleState = signal<TitleRequestState | null>(null);

  /** An active whole-title request exists (any user): movie or whole-series; blocks the header Demander entry. */
  readonly hasBlockingRequest = computed(() => this.titleState()?.requested ?? false);

  /** Season numbers already covered by an active per-season request (any
   *  user). Gates the season-level Demander entry and pre-fed to the modal. */
  readonly requestedSeasons = computed<number[]>(() => this.titleState()?.requestedSeasons ?? []);

  /** What to re-read when a request approved here changes: its import may end after the answer. */
  private readonly approved = new Map<number, () => void>();

  constructor(
    private readonly host: RequestFlowHost,
    private readonly deps: RequestFlowDeps,
  ) {}

  /** Fetch what the viewer's gates depend on; admins skip the round-trips. */
  load(m: Media): void {
    const key = mediaTitleKey(m);
    if (this.canRequest() || this.canManage()) void this.loadTitleState(key, m.type);
    if (this.canRequestDeletion()) void this.loadDeleteRequestState(key, m.type);
  }

  /** Fetch the title's active-request state; re-run after submit so gates and profile lock flip without reload. */
  private async loadTitleState(key: TitleKey | null, mediaType: Media['type']) {
    if (!key) return;
    try {
      this.titleState.set(await this.deps.requests.getTitleState(key, mediaType));
    } catch {
      /* swallowed; global interceptor surfaces it */
    }
  }

  /** Seed the pending-deletion gate from the viewer's visible requests so the
   *  entry hides when a deletion request already exists on this title. */
  private async loadDeleteRequestState(key: TitleKey | null, mediaType: Media['type']) {
    if (!key) return;
    const [provider, externalId] = titleRef(key);
    try {
      const res = await this.deps.requests.list({ kind: 'delete', status: 'pending' });
      this.deleteRequestPending.set(
        res.data.some(
          (r) => r.provider === provider && r.externalId === externalId && r.mediaType === mediaType,
        ),
      );
    } catch {
      /* swallowed; the backend still rejects a duplicate on submit */
    }
  }

  /** Ask an admin to delete this library title. Confirms first, then submits a
   *  deletion request scoped to the whole title (movie or series). */
  async requestDeletion() {
    const m = this.host.media();
    const key = mediaTitleKey(m);
    if (!m || !key || m.type === 'book') return;
    if (
      !(await this.deps.confirmation.confirm({
        title: this.deps.translate.instant('media_detail.request_deletion_title'),
        message: this.deps.translate.instant('media_detail.request_deletion_confirm', {
          title: m.title,
        }),
        variant: 'danger',
      }))
    ) {
      return;
    }
    try {
      await this.deps.requests.create({
        kind: 'delete',
        mediaType: m.type,
        ...key,
        title: m.title,
      });
      this.deleteRequestPending.set(true);
      this.deps.toast.success(this.deps.translate.instant('media_detail.request_deletion_success'));
    } catch {
      /* error toast surfaced by the global interceptor */
    }
  }

  /** Open the request modal for the current title — movie or
   *  whole-series scope (no seasons pre-selected). */
  openForMedia() {
    this.openModal({});
  }

  /** Open the request modal with a single season preselected; the user can still toggle seasons. */
  openForSeason(season: Season) {
    this.openModal({ preselectedSeasons: [season.seasonNumber] });
  }

  private openModal(extra: { preselectedSeasons?: number[] }) {
    const m = this.host.media();
    const key = mediaTitleKey(m);
    if (!m || !key) return;
    const state = this.titleState();
    const [provider, externalId] = titleRef(key);
    if (m.type === 'book') {
      void this.host.addDialog()?.add({ kind: 'book', title: m.title, provider, externalId, alwaysAsk: true, requestedWants: state?.requestedWants });
      return;
    }
    void this.host.addDialog()?.add({
      kind: m.type,
      title: m.title,
      provider,
      externalId,
      titleKey: key,
      followsNewSeasons: !!m.monitorNewSeasons,
      alreadyRequestedSeasons: this.requestedSeasons(),
      ...extra,
      profilesLocked: state?.profilesLocked ?? false,
      lockedQualityProfileId: state?.lockedQualityProfileId ?? null,
      lockedLanguageProfileId: state?.lockedLanguageProfileId ?? null,
    });
  }

  /** Follows the pending request `requestId`; without one, asking for the title is how the viewer gets told. */
  async notifyMe(requestId: number | null | undefined = this.titleState()?.requestId, ask: () => void = () => this.openForMedia(), done: () => void = () => this.onSubmitted()) {
    if (requestId == null) return ask();
    try {
      await this.deps.requests.watch(requestId);
      this.deps.toast.success(this.deps.translate.instant('requests.watch_success'));
      done();
    } catch {
      this.deps.toast.error(this.deps.translate.instant('requests.watch_error'));
    }
  }

  /** Approves the title's pending requests through the requests page's dialog, then reloads the page. */
  async approve(ids: number[] = this.titleState()?.pendingRequestIds ?? [], done: () => void = () => this.onSubmitted()) {
    try {
      if (!(await this.host.approveDialog()?.approve(ids))) return;
    } catch {
      return; // the global interceptor toasts
    }
    for (const id of ids) this.approved.set(id, done);
    await this.host.reload();
    done();
  }

  /** `request.changed` of the server: re-reads the page when it was approved here. */
  async changed(requestId: number): Promise<void> {
    const done = this.approved.get(requestId);
    if (!done) return;
    await this.host.reload();
    done();
  }

  /** Re-fetch on submit so the More-menu Demander disappears and the
   *  season list flips its already-requested badges. */
  onSubmitted() {
    const m = this.host.media();
    if (m) void this.loadTitleState(mediaTitleKey(m), m.type);
  }
}
