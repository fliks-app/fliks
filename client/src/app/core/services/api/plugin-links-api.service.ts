import { Injectable, inject } from '@angular/core';
import { HttpClient } from '@angular/common/http';
import { firstValueFrom } from 'rxjs';
import type { AccountLinkConfigPage } from '@fliks/plugin-ui';
import { SERVER_SINCE, ServerVersionService } from '../server-version.service';

/** The viewer's consent to a plugin's watched-state calls. */
export interface PluginLink {
  pluginId: string;
  linkedAt: string;
}

export interface LinkStatus {
  linked: boolean;
  syncedAt?: string;
  count?: number;
  options?: Record<string, boolean>;
}

export interface DeviceStart {
  userCode: string;
  verificationUrl: string;
  /** Seconds between two polls. */
  interval: number;
  /** Seconds the code stays valid. */
  expiresIn: number;
}

export interface LinkPoll {
  status: 'pending' | 'linked' | 'expired' | 'denied';
  interval?: number;
}

/** The consent rows of the core and the routes an `account-link` page declares on its plugin. */
@Injectable({ providedIn: 'root' })
export class PluginLinksApiService {
  private readonly http = inject(HttpClient);
  private readonly serverVersion = inject(ServerVersionService);

  /** Empty before `SERVER_SINCE.connectedAccounts`, which has no such route. */
  async list(): Promise<PluginLink[]> {
    if (!(await this.serverVersion.supportsWhenKnown(SERVER_SINCE.connectedAccounts))) return [];
    return firstValueFrom(this.http.get<PluginLink[]>('/api/me/plugin-links'));
  }

  link(pluginId: string) {
    return firstValueFrom(this.http.post<PluginLink>(`/api/me/plugin-links/${encodeURIComponent(pluginId)}`, {}));
  }

  unlink(pluginId: string) {
    return firstValueFrom(this.http.delete<void>(`/api/me/plugin-links/${encodeURIComponent(pluginId)}`));
  }

  status(pluginId: string, page: AccountLinkConfigPage) {
    return firstValueFrom(this.http.get<LinkStatus>(this.url(pluginId, page.routes.status)));
  }

  start(pluginId: string, page: AccountLinkConfigPage, body: { apiKey?: string } = {}) {
    return firstValueFrom(this.http.post<DeviceStart & { linked?: boolean }>(this.url(pluginId, page.routes.start), body));
  }

  poll(pluginId: string, page: AccountLinkConfigPage) {
    return firstValueFrom(this.http.post<LinkPoll>(this.url(pluginId, page.routes.poll ?? ''), {}));
  }

  setOption(pluginId: string, page: AccountLinkConfigPage, key: string, on: boolean) {
    return firstValueFrom(this.http.post<unknown>(this.url(pluginId, page.routes.options ?? ''), { [key]: on }));
  }

  disconnect(pluginId: string, page: AccountLinkConfigPage) {
    return firstValueFrom(this.http.post<unknown>(this.url(pluginId, page.routes.disconnect), {}));
  }

  private url(pluginId: string, route: string): string {
    return `/api/plugins/${encodeURIComponent(pluginId)}${route}`;
  }
}
