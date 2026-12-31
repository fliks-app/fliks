import { DestroyRef, computed, inject, signal } from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { Router } from '@angular/router';
import { TranslateService } from '@ngx-translate/core';
import { RequestsService, type ApproveBody, type FliksRequestRow, type TitleKey } from '../../core/services/api/requests.service';
import { SseService } from '../../core/services/sse.service';
import { NavbarService } from '../../core/services/navbar.service';
import { ToastService } from '../../core/services/toast.service';
import type { MediaType } from '../../core/enums/media-type.enum';
import type { WantSpec } from '../../core/services/api/wants-api.service';
import type { LibrarySummary } from '../../core/services/api/libraries-api.service';
import { kindOf, mediaDetailLink, wantFamiliesOf } from '../../core/media-kinds';
import { defaultFolderId } from '../../shared/components/library-folder-select/default-folder';
import type { RequestDeclineModalComponent } from './request-decline-modal/request-decline-modal.component';
import type { RequestEditModalComponent } from './request-edit-modal/request-edit-modal.component';

/** State and open/close of the decline dialog; the page owns the submit call. */
export class RequestDeclineFlow {
  readonly forId = signal<number | null>(null);
  readonly reasonText = signal('');

  constructor(private readonly modal: () => RequestDeclineModalComponent | undefined) {}

  open(id: number): void {
    this.forId.set(id);
    this.reasonText.set('');
    this.modal()?.showModal();
  }

  close(): void {
    this.modal()?.close();
    this.forId.set(null);
  }
}

/** State and open/close of the edit dialog, also used to approve with edits; the page owns the submit call. */
export class RequestEditFlow {
  readonly row = signal<FliksRequestRow | null>(null);
  readonly mode = signal<'edit' | 'approve'>('edit');
  readonly folderId = signal<number | null>(null);
  /** Null until the request's choice is known; the approval then derives it from the seasons. */
  readonly monitorNewSeasons = signal<boolean | null>(null);
  readonly qualityProfileId = signal<number | null>(null);
  readonly languageProfileId = signal<number | null>(null);
  readonly libraryId = signal<number | null>(null);
  readonly wants = signal<WantSpec[]>([]);
  readonly saving = signal(false);

  /** Libraries the request's media type fits, the set the dialog's picker offers. */
  readonly compatibleLibraries = computed(() => {
    const row = this.row();
    if (!row) return [];
    return this.libraries().filter((l) => l.mediaTypes.includes(row.mediaType));
  });

  constructor(
    private readonly modal: () => RequestEditModalComponent | undefined,
    private readonly libraries: () => LibrarySummary[],
  ) {}

  open(row: FliksRequestRow, mode: 'edit' | 'approve' = 'edit'): void {
    this.mode.set(mode);
    this.row.set(row);
    this.folderId.set(row.folderId ?? defaultFolderId(this.libraries().find((l) => l.id === row.libraryId)?.folders));
    this.monitorNewSeasons.set(row.monitorNewSeasons ?? null);
    this.qualityProfileId.set(row.qualityProfileId);
    this.languageProfileId.set(row.languageProfileId);
    this.libraryId.set(row.libraryId);
    this.wants.set(row.wants ?? []);
    this.modal()?.showModal();
  }

  /** A library picked in the dialog: its folders restart at the default one. */
  setLibrary(id: number | null): void {
    this.libraryId.set(id);
    this.folderId.set(defaultFolderId(this.libraries().find((l) => l.id === id)?.folders));
  }

  close(): void {
    this.modal()?.close();
    this.row.set(null);
  }

  /** What an approve sends: the dialog's fields, the folder only when its library has several. */
  approveBody(row: FliksRequestRow): ApproveBody {
    const libraryId = this.libraryId();
    const folders = this.libraries().find((l) => l.id === libraryId)?.folders ?? [];
    const folderId = this.folderId();
    // A library sent resets the row's folder, so it goes only when it changed.
    const moved = libraryId !== row.libraryId;
    return {
      ...(this.qualityProfileId() != null ? { qualityProfileId: this.qualityProfileId()! } : {}),
      ...(this.languageProfileId() != null ? { languageProfileId: this.languageProfileId()! } : {}),
      ...(moved && libraryId != null ? { libraryId } : {}),
      ...(folders.length > 1 && folderId != null && (moved || folderId !== (row.folderId ?? defaultFolderId(folders))) ? { folderId } : {}),
      ...(kindOf(row.mediaType).hasSeasons && this.monitorNewSeasons() != null ? { monitorNewSeasons: this.monitorNewSeasons()! } : {}),
    };
  }

  /** The update to send; the library only when it changed, so a plain profile edit
   *  does not re-run the backend's library access check. */
  changes(row: FliksRequestRow) {
    return {
      qualityProfileId: this.qualityProfileId() ?? undefined,
      languageProfileId: this.languageProfileId() ?? undefined,
      ...(this.libraryId() !== row.libraryId ? { libraryId: this.libraryId() } : {}),
      ...(wantFamiliesOf(row.mediaType).length ? { wants: this.wants() } : {}),
    };
  }
}

/** A manager's pending requests on one title with their approve, decline and edit calls, shared by the add previews. Built in an injection context. */
export class PendingRequestsFlow {
  private readonly requests = inject(RequestsService);
  private readonly router = inject(Router);
  private readonly navbar = inject(NavbarService);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);
  private destroyed = false;
  /** The request approved here whose title is being imported. */
  private importing: number | null = null;

  readonly rows = signal<FliksRequestRow[]>([]);
  readonly busyId = signal<number | null>(null);
  readonly decline: RequestDeclineFlow;
  readonly edit: RequestEditFlow;

  /** `reload` refreshes the page's request state once a call changed it. */
  constructor(
    private readonly kind: () => MediaType,
    declineModal: () => RequestDeclineModalComponent | undefined,
    editModal: () => RequestEditModalComponent | undefined,
    libraries: () => LibrarySummary[],
    private readonly reload: () => void,
  ) {
    const destroyRef = inject(DestroyRef);
    destroyRef.onDestroy(() => (this.destroyed = true));
    inject(SseService).on('request.changed').pipe(takeUntilDestroyed(destroyRef))
      .subscribe((e) => { if (e['requestId'] === this.importing) void this.follow(); });
    this.decline = new RequestDeclineFlow(declineModal);
    this.edit = new RequestEditFlow(editModal, libraries);
  }

  /** The title's pending add requests; bypasses the cache so an approve or decline shows on the next visit. A failed lookup leaves the Add button. */
  async load(key: TitleKey): Promise<void> {
    try {
      const page = await this.requests.list({ ...key, mediaType: this.kind(), status: 'pending', kind: 'add', limit: 50 }, { force: true });
      this.rows.set(page.data);
    } catch {
      /* the page stays as it was */
    }
  }

  /** The import runs after the answer, so the title's page opens once `request.changed` brings its media. */
  async approve(id: number): Promise<void> {
    this.busyId.set(id);
    this.importing = id;
    try {
      const approved = await this.requests.approve(id);
      if (!this.open(approved)) this.reload();
    } catch {
      this.importing = null; // surfaced by the global HTTP error interceptor
    } finally {
      this.busyId.set(null);
    }
  }

  private async follow(): Promise<void> {
    const row = await this.requests.get(this.importing!).catch(() => null);
    if (!row || row.id !== this.importing || this.open(row) || row.status !== 'pending') return;
    this.importing = null;
    this.reload();
  }

  /** The "not in the library yet" page is stale once the title is imported: replace it, so Back can't return to it. False while there is no media. */
  private open(row: FliksRequestRow): boolean {
    if (this.destroyed || this.importing === null) return true;
    const mediaId = row.media?.id;
    if (mediaId == null) return false;
    this.importing = null;
    this.navbar.markAsBackNavigation();
    void this.router.navigate(mediaDetailLink(row.mediaType, mediaId), { replaceUrl: true });
    return true;
  }

  async submitDecline(): Promise<void> {
    const id = this.decline.forId();
    if (id == null) return;
    this.busyId.set(id);
    try {
      await this.requests.decline(id, this.decline.reasonText());
      if (this.destroyed) return;
      this.decline.close();
      this.reload();
    } finally {
      this.busyId.set(null);
    }
  }

  async saveEdit(): Promise<void> {
    const row = this.edit.row();
    if (!row) return;
    this.edit.saving.set(true);
    try {
      await this.requests.update(row.id, this.edit.changes(row));
      if (this.destroyed) return;
      this.toast.success(this.translate.instant('requests.edit_success'));
      this.edit.close();
      this.reload();
    } finally {
      this.edit.saving.set(false);
    }
  }
}
