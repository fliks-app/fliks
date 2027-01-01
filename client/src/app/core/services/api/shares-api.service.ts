import { HttpClient, HttpContext } from '@angular/common/http';
import { Injectable, inject } from '@angular/core';
import { firstValueFrom } from 'rxjs';
import type { MediaType } from '../../enums/media-type.enum';
import { CacheRead, cacheHeaders } from '../../interceptors/cache.interceptor';
import { SKIP_ERROR_TOAST } from '../../interceptors/error.interceptor';
import { SERVER_SINCE, ServerVersionService } from '../server-version.service';

/** A whole title, one of its seasons (`groupId`) or one episode, track, edition or issue (`itemId`). */
export interface ShareTarget {
  mediaId: number;
  groupId?: number;
  itemId?: number;
}

export interface ShareUser {
  id: number;
  username: string;
  avatar: string | null;
}

export interface SharedTitle extends ShareTarget {
  title: string;
  subtitle: string | null;
  posterUrl: string | null;
  type: MediaType;
}

export interface Share {
  id: number;
  kind: 'link' | 'members';
  name: string;
  message: string | null;
  targets: (SharedTitle & { available: boolean })[];
  members: ShareUser[];
  url: string | null;
  hasPassword: boolean;
  expiresAt: string | null;
  maxViewers: number;
  opens: number;
  lastOpenedAt: string | null;
  createdAt: string;
  state: 'active' | 'expired' | 'suspended';
  owner?: ShareUser;
}

export interface ShareOptions {
  linkPasswordRequired: boolean;
  linkMaxDays: number | null;
  linkBaseUrl: string;
  linkBaseLocal: boolean;
}

export interface ReceivedShare {
  id: number;
  name: string;
  message: string | null;
  from: ShareUser;
  createdAt: string;
  expiresAt: string | null;
  targets: (SharedTitle & { inLibrary: boolean; liked: boolean })[];
}

export interface ShareBody {
  kind: Share['kind'];
  message?: string;
  targets: ShareTarget[];
  memberIds?: number[];
  password?: string;
  expiresAt?: string;
  maxViewers?: number;
}

export type ShareChanges = Partial<{
  message: string | null;
  memberIds: number[];
  password: string | null;
  expiresAt: string | null;
  maxViewers: number;
}>;

@Injectable({ providedIn: 'root' })
export class SharesApiService {
  private readonly http = inject(HttpClient);
  private readonly serverVersion = inject(ServerVersionService);

  supported(): boolean {
    return this.serverVersion.supports(SERVER_SINCE.shares);
  }

  /** `all`: everyone's shares, for `shares.manage`. */
  list(all = false) {
    return firstValueFrom(
      this.http.get<{ items: Share[]; options: ShareOptions }>('/api/shares', {
        ...(all && { params: { all: 'true' } }),
        headers: cacheHeaders({ force: true }),
      }),
    );
  }

  /** The dialog reports its refusals itself. */
  create(body: ShareBody) {
    return firstValueFrom(this.http.post<Share>('/api/shares', body, { context: new HttpContext().set(SKIP_ERROR_TOAST, true) }));
  }

  update(id: number, changes: ShareChanges) {
    return firstValueFrom(this.http.patch<Share>(`/api/shares/${id}`, changes));
  }

  renewLink(id: number) {
    return firstValueFrom(this.http.post<Share>(`/api/shares/${id}/renew-link`, {}));
  }

  remove(id: number) {
    return firstValueFrom(this.http.delete<void>(`/api/shares/${id}`));
  }

  received(opts: CacheRead = {}) {
    return firstValueFrom(this.http.get<ReceivedShare[]>('/api/shares/received', { headers: cacheHeaders(opts) }));
  }

  dismiss(id: number) {
    return firstValueFrom(this.http.post<void>(`/api/shares/${id}/dismiss`, {}));
  }
}
