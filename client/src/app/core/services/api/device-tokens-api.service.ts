import { Injectable, inject } from '@angular/core';
import { HttpClient } from '@angular/common/http';
import { firstValueFrom } from 'rxjs';
import { SERVER_SINCE, ServerVersionService } from '../server-version.service';

export type DeviceTokenKind = 'opds' | 'kosync' | 'kobo' | 'subsonic' | 'api' | 'abs';

export interface DeviceToken {
  id: number;
  name: string;
  kind: DeviceTokenKind;
  createdAt: string;
  lastUsedAt: string | null;
  /** Permission strings of an `api` key, null for the other kinds. */
  scopes: string[] | null;
  /** ISO instant after which an `api` key is refused, null when it never expires. */
  expiresAt: string | null;
}

/** One row of the admin list of every owner's API keys. */
export interface AdminApiKey {
  id: number;
  name: string;
  scopes: string[];
  createdAt: string;
  lastUsedAt: string | null;
  expiresAt: string | null;
  owner: { id: number; username: string };
}

export interface ApiKeyFields {
  scopes: string[];
  expiresAt: string | null;
}

/** The plaintext `token` comes back once, with its creation or renewal. */
export type IssuedDeviceToken = DeviceToken & { token: string };

/** Credentials of readers and sync apps that cannot log in. */
@Injectable({ providedIn: 'root' })
export class DeviceTokensApiService {
  private readonly http = inject(HttpClient);
  private readonly serverVersion = inject(ServerVersionService);

  list() {
    return firstValueFrom(this.http.get<DeviceToken[]>('/api/device-tokens'));
  }

  create(name: string, kind: DeviceTokenKind, apiKey?: ApiKeyFields) {
    return firstValueFrom(
      this.http.post<IssuedDeviceToken>('/api/device-tokens', { name, kind, ...apiKey }),
    );
  }

  /** Changes a key without rotating its secret. */
  update(id: number, body: Partial<ApiKeyFields> & { name?: string }) {
    return firstValueFrom(this.http.patch<DeviceToken>(`/api/device-tokens/${id}`, body));
  }

  /** Empty before `SERVER_SINCE.apiKeys`, which has no such route. */
  async listAllApiKeys() {
    if (!(await this.serverVersion.supportsWhenKnown(SERVER_SINCE.apiKeys))) return [];
    return firstValueFrom(this.http.get<AdminApiKey[]>('/api/admin/api-keys'));
  }

  revokeApiKey(id: number) {
    return firstValueFrom(this.http.delete<void>(`/api/admin/api-keys/${id}`));
  }

  renew(id: number) {
    return firstValueFrom(
      this.http.post<IssuedDeviceToken>(`/api/device-tokens/${id}/renew`, {}),
    );
  }

  revoke(id: number) {
    return firstValueFrom(this.http.delete<void>(`/api/device-tokens/${id}`));
  }
}
