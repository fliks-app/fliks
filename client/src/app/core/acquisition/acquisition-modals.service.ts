import { Injectable, signal } from '@angular/core';
import type { AcquisitionQueueRow } from '../services/api/acquisition-api.service';
import type { AcquisitionActionContext } from './acquisition-actions.service';

export type AcquisitionModal =
  | { kind: 'history'; ctx: AcquisitionActionContext }
  | { kind: 'import_detail'; ctx: AcquisitionActionContext; row: AcquisitionQueueRow; manual: boolean }
  | { kind: 'download'; ctx: AcquisitionActionContext };

/** Which acquisition modal the page's `app-acquisition-modals` shows; one at a time. */
@Injectable({ providedIn: 'root' })
export class AcquisitionModalsService {
  readonly current = signal<AcquisitionModal | null>(null);

  openHistory(ctx: AcquisitionActionContext): void {
    this.current.set({ kind: 'history', ctx });
  }

  openImportDetail(ctx: AcquisitionActionContext, row: AcquisitionQueueRow, manual = false): void {
    this.current.set({ kind: 'import_detail', ctx, row, manual });
  }

  openDownloadDetail(ctx: AcquisitionActionContext): void {
    this.current.set({ kind: 'download', ctx });
  }

  close(): void {
    this.current.set(null);
  }
}
