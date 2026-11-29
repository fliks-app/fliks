import { Injectable, inject } from '@angular/core';
import { HttpClient } from '@angular/common/http';
import { firstValueFrom } from 'rxjs';
import { SERVER_SINCE, ServerVersionService } from '../server-version.service';

export interface ApiKey {
  id: number;
  name: string;
  scopes: string[];
  libraryIds: number[];
  createdAt: string;
  lastUsedAt: string | null;
  expiresAt: string | null;
}

/** The plaintext `token` comes back once, with its creation or renewal. */
export type IssuedApiKey = ApiKey & { token: string };

export interface ApiKeyFields {
  name: string;
  scopes: string[];
  libraryIds: number[];
  expiresAt: string | null;
}

/** System-wide keys of external services; admin only. */
@Injectable({ providedIn: 'root' })
export class ApiKeysApiService {
  private readonly http = inject(HttpClient);
  private readonly serverVersion = inject(ServerVersionService);

  /** Empty before `SERVER_SINCE.apiKeys`, which has no such route. */
  async list(): Promise<ApiKey[]> {
    if (!(await this.serverVersion.supportsWhenKnown(SERVER_SINCE.apiKeys))) return [];
    return firstValueFrom(this.http.get<ApiKey[]>('/api/admin/api-keys'));
  }

  create(body: Partial<ApiKeyFields> & Pick<ApiKeyFields, 'name' | 'scopes' | 'libraryIds'>) {
    return firstValueFrom(this.http.post<IssuedApiKey>('/api/admin/api-keys', body));
  }

  /** Changes a key without rotating its secret; `expiresAt: null` clears the expiry. */
  update(id: number, body: Partial<ApiKeyFields>) {
    return firstValueFrom(this.http.patch<ApiKey>(`/api/admin/api-keys/${id}`, body));
  }

  renew(id: number) {
    return firstValueFrom(this.http.post<IssuedApiKey>(`/api/admin/api-keys/${id}/renew`, {}));
  }

  revoke(id: number) {
    return firstValueFrom(this.http.delete<void>(`/api/admin/api-keys/${id}`));
  }
}
