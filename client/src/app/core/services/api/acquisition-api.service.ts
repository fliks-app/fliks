import { Injectable, inject } from '@angular/core';
import { HttpClient, HttpContext } from '@angular/common/http';
import { firstValueFrom } from 'rxjs';
import { SKIP_ERROR_TOAST } from '../../interceptors/error.interceptor';
import { SERVER_SINCE, ServerVersionService } from '../server-version.service';
import type { ImportReport, JournalPage } from './acquisition.model';

/** One open row of `GET /api/acquisition/queue`. */
export interface AcquisitionQueueRow {
  id: number;
  state: string;
  sourceTitle: string;
  size: number | null;
  statusMessage: string | null;
  quality: string;
  source: string;
  method: string;
  infoUrl: string | null;
  date: string;
}

export interface JournalQuery {
  groupId?: number | null;
  itemId?: number | null;
  page: number;
  pageSize: number;
}

@Injectable({ providedIn: 'root' })
export class AcquisitionApiService {
  private readonly http = inject(HttpClient);
  private readonly serverVersion = inject(ServerVersionService);

  private hasStatus(): Promise<boolean> {
    return this.serverVersion.supportsWhenKnown(SERVER_SINCE.acquisitionStatus);
  }

  async journal(mediaId: number, q: JournalQuery): Promise<JournalPage> {
    if (!(await this.hasStatus())) return { items: [], total: 0 };
    const params: Record<string, number> = { page: q.page, pageSize: q.pageSize };
    if (q.groupId != null) params['groupId'] = q.groupId;
    if (q.itemId != null) params['itemId'] = q.itemId;
    return firstValueFrom(this.http.get<JournalPage>(`/api/media/${mediaId}/acquisition-journal`, { params }));
  }

  /** The open queue rows of one media (admins). */
  async queue(mediaId: number): Promise<AcquisitionQueueRow[]> {
    const res = await firstValueFrom(
      this.http.get<{ data: AcquisitionQueueRow[] }>('/api/acquisition/queue', { params: { mediaId, pageSize: 100 } }),
    );
    return res.data;
  }

  /** A hint panel: a failure leaves the modal with the error alone. */
  async importReport(queueId: number): Promise<ImportReport> {
    if (!(await this.hasStatus())) return { files: [], log: [] };
    return firstValueFrom(
      this.http.post<ImportReport>(`/api/acquisition/queue/${queueId}/import-report`, {}, { context: new HttpContext().set(SKIP_ERROR_TOAST, true) }),
    );
  }

  /** 204 once the plugin has taken the files; a host refusal is a 409 the modal shows itself. */
  async manualImport(queueId: number, files: string[]): Promise<void> {
    if (!(await this.hasStatus())) return;
    return firstValueFrom(
      this.http.post<void>(`/api/acquisition/queue/${queueId}/manual-import`, { files }, { context: new HttpContext().set(SKIP_ERROR_TOAST, true) }),
    );
  }

  retryImport(queueId: number): Promise<void> {
    return firstValueFrom(this.http.post<void>(`/api/acquisition/queue/${queueId}/retry-import`, {}));
  }

  pause(queueId: number): Promise<void> {
    return firstValueFrom(this.http.post<void>(`/api/acquisition/queue/${queueId}/pause`, {}));
  }

  resume(queueId: number): Promise<void> {
    return firstValueFrom(this.http.post<void>(`/api/acquisition/queue/${queueId}/resume`, {}));
  }

  /** `search` has the server look for another release of the same unit. */
  cancel(queueId: number, blocklist: boolean, search = false): Promise<void> {
    return firstValueFrom(this.http.delete<void>(`/api/acquisition/queue/${queueId}`, { params: { blocklist, search } }));
  }
}
