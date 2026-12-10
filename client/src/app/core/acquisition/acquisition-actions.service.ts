import { Injectable, inject, signal } from '@angular/core';
import { HttpErrorResponse } from '@angular/common/http';
import { TranslateService } from '@ngx-translate/core';
import type { Transfer, WantAcquisition } from '../services/api/acquisition.model';
import type { AcquisitionAction, AcquisitionActionId } from '../../shared/utils/acquisition-status';
import { ReleaseGrabController } from '../../features/media-detail/release-grab-controller';
import { AcquisitionApiService, type AcquisitionQueueRow } from '../services/api/acquisition-api.service';
import { AuthService } from '../services/auth.service';
import { ConfirmationService } from '../services/confirmation.service';
import { ToastService } from '../services/toast.service';
import { WantsStore, aimedWants, type AcquisitionBase } from './acquisition';
import { AcquisitionModalsService } from './acquisition-modals.service';
import { PAGE_ACQUISITION_ACTIONS, acquisitionActionContext, type AcquisitionFacts } from './acquisition-view';

/** What an action of the status acts on: the unit and, for a series, its season and episode numbers. */
export interface AcquisitionActionContext {
  base: AcquisitionBase;
  seasonNumber?: number;
  episodeNumber?: number;
  /** The unit's newest transfer (an episode inside a pack passes its season's): the queue row actions act on. */
  transfer?: Transfer | null;
  /** Names the unit in the modals ("S03E05", an album title). */
  title?: string;
  /** The book want the unit stands for, whose transfer a replace names. */
  want?: Pick<WantAcquisition, 'family' | 'language'> | null;
}

const OPEN = ['queued', 'active', 'stalled', 'paused', 'importing', 'import_failed'] as const;
const IMPORT_FAILED = ['import_failed'] as const;
const FAILED_KINDS: readonly string[] = ['failed', 'import_failed'];

/** Runs the buttons of `app-acquisition-status`: release search and grab, queue actions, the history and import-detail modals.
 *  `monitor`, `request`, `notify`, `view_season` and `edit_profile` belong to the page and are never run here.
 *  The detail page provides its own instance, which is the one that reaches its `ReleaseGrabController`; elsewhere the searches do nothing. */
@Injectable({ providedIn: 'root' })
export class AcquisitionActionsService {
  private readonly api = inject(AcquisitionApiService);
  private readonly grabs = inject(ReleaseGrabController, { optional: true });
  private readonly wants = inject(WantsStore);
  private readonly modals = inject(AcquisitionModalsService);
  private readonly confirmation = inject(ConfirmationService);
  private readonly toast = inject(ToastService);
  private readonly auth = inject(AuthService);
  private readonly translate = inject(TranslateService);

  /** `replace`: the grab is made in place of the unit's transfer in flight, whose queue row it names. */
  async run(id: AcquisitionActionId, ctx: AcquisitionActionContext, replace = false): Promise<void> {
    try {
      await this.dispatch(id, ctx, replace);
    } catch (e) {
      // The error interceptor already toasted a failed request.
      if (!(e instanceof HttpErrorResponse)) throw e;
    }
  }

  async retryImport(row: AcquisitionQueueRow): Promise<void> {
    try {
      await this.api.retryImport(row.id);
      this.toast.success(this.translate.instant('acquisition.toast.retry_import'));
    } catch (e) {
      // The error interceptor already toasted it.
      if (!(e instanceof HttpErrorResponse)) throw e;
    }
  }

  /** Blocklists the row's release and searches the unit again; false when the user declines. */
  async changeRelease(row: AcquisitionQueueRow, base: AcquisitionBase): Promise<boolean> {
    if (!(await this.confirm('change_release', row))) return false;
    try {
      await this.api.cancel(row.id, true);
    } catch (e) {
      // The error interceptor already toasted it.
      if (e instanceof HttpErrorResponse) return false;
      throw e;
    }
    this.toast.success(this.translate.instant('acquisition.toast.change_release'));
    await this.grabs?.grabBest(base, this.aimed(base));
    return true;
  }

  private async dispatch(id: AcquisitionActionId, ctx: AcquisitionActionContext, replace: boolean): Promise<void> {
    const { base } = ctx;
    const row = replace ? await this.rowFor(ctx, OPEN) : null;
    if (replace && !row) return this.noTransfer();
    // A replace acts for its transfer's want only.
    const wants = () => this.aimed(base, row ? ctx.want : null);
    switch (id) {
      case 'search':
        if (row && !(await this.confirmReplace(row))) return;
        return this.grabs?.grabBest(base, wants(), row?.id);
      case 'manual_search':
      case 'view_releases':
        // The modal shows its own loading: the button is free again once it is open.
        void this.grabs?.search(base, wants(), row?.id);
        return;
      case 'history':
        return this.modals.openHistory(ctx);
      case 'details': {
        const t = ctx.transfer;
        if (t?.queueId != null && FAILED_KINDS.includes(t.kind) && this.auth.hasPermission('queue.manage')) {
          return this.modals.openImportDetail(ctx, t.queueId, await this.rowOf(ctx.base.mediaId, t));
        }
        const row = await this.rowFor(ctx, OPEN);
        return row ? this.modals.openTransfer(row) : this.noTransfer();
      }
      case 'cancel':
      case 'cancel_pack': {
        if (!this.canManage()) return;
        const row = await this.rowFor(ctx, OPEN);
        if (!row) return this.noTransfer();
        if (!(await this.confirm(id, row))) return;
        await this.api.cancel(row.id, false);
        this.toast.success(this.translate.instant('acquisition.toast.cancelled'));
        return;
      }
      case 'change_release': {
        if (!this.canManage()) return;
        const row = await this.rowFor(ctx, OPEN);
        if (!row) return this.noTransfer();
        await this.changeRelease(row, base);
        return;
      }
      case 'retry_import': {
        if (!this.canManage()) return;
        const row = await this.rowFor(ctx, IMPORT_FAILED);
        return row ? this.retryImport(row) : this.noTransfer();
      }
      case 'manual_import': {
        if (!this.canManage()) return;
        const row = await this.rowFor(ctx, IMPORT_FAILED);
        return row ? this.modals.openImportDetail(ctx, row.id, row, true) : this.noTransfer();
      }
      default:
        return;
    }
  }

  private aimed(base: AcquisitionBase, own?: Pick<WantAcquisition, 'family' | 'language'> | null) {
    return aimedWants({ level: base.level, wants: this.wants.wantsOf(base.mediaId) }, own ?? undefined);
  }

  private noTransfer(): void {
    this.toast.warning(this.translate.instant('acquisition.toast.no_transfer'));
  }

  private confirm(kind: 'cancel' | 'cancel_pack' | 'change_release', row: AcquisitionQueueRow): Promise<boolean> {
    const t = (k: string, p?: object) => this.translate.instant(`acquisition.confirm.${k}`, p);
    return this.confirmation.confirm({
      title: t(`${kind}_title`),
      message: t(`${kind}_message`, { release: row.sourceTitle }),
      confirmLabel: t(`${kind}_yes`),
      variant: 'danger',
    });
  }

  private confirmReplace(row: AcquisitionQueueRow): Promise<boolean> {
    const t = (k: string, p?: object) => this.translate.instant(`acquisition.confirm.${k}`, p);
    return this.confirmation.confirm({
      title: t('replace_title'),
      message: t('replace_message', { release: row.sourceTitle }),
      confirmLabel: t('replace_yes'),
      variant: 'warning',
    });
  }

  private canManage(): boolean {
    if (this.auth.hasPermission('queue.manage')) return true;
    this.toast.warning(this.translate.instant('acquisition.toast.not_allowed'));
    return false;
  }

  /** The transfer's queue row among the media's open rows; null when there is none or the caller lacks `media.grab`. */
  async rowOf(mediaId: number, transfer: Transfer | null | undefined): Promise<AcquisitionQueueRow | null> {
    const id = transfer?.queueId;
    if (id == null || !this.auth.hasPermission('media.grab')) return null;
    return (await this.api.queue(mediaId)).find((r) => r.id === id) ?? null;
  }

  /** The open queue row of the unit's transfer, in one of `states`. */
  private async rowFor(ctx: AcquisitionActionContext, states: readonly string[]): Promise<AcquisitionQueueRow | null> {
    const row = await this.rowOf(ctx.base.mediaId, ctx.transfer);
    return row && states.includes(row.state) ? row : null;
  }
}

/** The buttons of a host: one run at a time per unit and action; the page's own actions go to `page`. Call in an injection context. */
export function acquisitionRunner(page?: (id: AcquisitionActionId) => void) {
  const service = inject(AcquisitionActionsService);
  const running = signal<ReadonlySet<string>>(new Set());
  const key = (a: AcquisitionAction, f: AcquisitionFacts) => `${f.groupId ?? ''}:${f.itemId ?? ''}:${a.id}`;
  return {
    busy: (a: AcquisitionAction, f: AcquisitionFacts) => running().has(key(a, f)),
    async run(a: AcquisitionAction, f: AcquisitionFacts): Promise<void> {
      if (page && PAGE_ACQUISITION_ACTIONS.has(a.id)) return page(a.id);
      const k = key(a, f);
      if (running().has(k)) return;
      running.update((s) => new Set(s).add(k));
      try {
        await service.run(a.id, acquisitionActionContext(f), a.replaces);
      } finally {
        running.update((s) => {
          const next = new Set(s);
          next.delete(k);
          return next;
        });
      }
    },
  };
}
