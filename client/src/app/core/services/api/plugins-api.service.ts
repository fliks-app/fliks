import { Injectable, inject } from '@angular/core';
import { HttpClient } from '@angular/common/http';
import { firstValueFrom } from 'rxjs';
import { SERVER_SINCE, ServerVersionService } from '../server-version.service';

export type PluginKind = 'data' | 'process';
/** Mirrors backend `TrustOutcome` (`archive/trust-store.ts`). */
export type PluginTrust = 'official' | 'unverified' | 'unsigned';
export type PluginOrigin = 'catalog' | 'manual' | 'bundled';
export type PluginStatus = 'active' | 'failed';

export type PluginUpdatePolicy = 'auto' | 'ask' | 'never';

export interface PluginSummary {
  pluginId: string;
  name: string;
  version: string;
  kind: PluginKind;
  origin: PluginOrigin;
  status: PluginStatus;
  statusReason: string | null;
  signature: PluginTrust;
  verifiedByKeyId: string | null;
  enabled: boolean;
  /** `process` only — null for `data`, which has no supervisor. */
  processState?: string | null;
  statusMessage?: string;
  /** An update the unattended path did not install, with the reason. */
  heldUpdate?: { version: string; reason: 'new-scopes' | 'failed'; detail: string };
  updatePolicy: PluginUpdatePolicy;
  description: string;
  author: string;
  homepage: string | null;
  /** Same strings as the inspect report's `capabilities`. */
  capabilities: string[];
  /** `description` translated by the manifest's i18n, per locale. */
  descriptions: Record<string, string>;
}

/** Mirrors backend `ProcessPluginMetrics` (`supervisor/plugin-supervisor.ts`). */
export interface ProcessPluginMetrics {
  hostCallCount: number;
  hostCallFailureCount: number;
  hostCallP95Ms: number | null;
  restartCount: number;
  eventDropCount: number;
  residentSetSizeBytes: number | null;
}

/** One job a plugin declares, from `GET /plugins/{id}/jobs`. */
export interface PluginJob {
  name: string;
  labelKey: string;
  cron: string;
  triggerable: boolean;
  nextRun: string | null;
  active: boolean;
}

/** Mirrors backend `PluginMetricsEntry` (`plugins.controller.ts`). `metrics` is null for a `data`
 *  plugin, or a `process` plugin that isn't running. */
export interface PluginMetricsEntry {
  pluginId: string;
  kind: PluginKind;
  metrics: ProcessPluginMetrics | null;
}

/** Mirrors backend `PluginInspectReport`. A refusal carries `refusalCode`/`detail` and nothing else. */
export interface PluginInspectReport {
  installable: boolean;
  refusalCode?: string;
  detail?: string;
  stagingId?: string;
  sha256?: string;
  id?: string;
  name?: string;
  version?: string;
  kind?: PluginKind;
  signature?: PluginTrust;
  signedByKeyId?: string;
  capabilities?: string[];
  compatible?: boolean;
}

export interface PluginInstallResult {
  pluginId: string;
  version: string;
  status: PluginStatus;
  reason?: string;
  detail?: string;
}

/** Mirrors backend `PluginSourceSummary` (`plugin-sources.controller.ts`) — never the raw `publicKey` bytes. */
export interface PluginSourceRow {
  id: number;
  url: string;
  enabled: boolean;
  hasPinnedKey: boolean;
  lastRefreshedAt: string | null;
  lastRefreshError: string | null;
  pluginCount: number;
}

export type CatalogRefreshResult = { ok: true } | { ok: false; reason: string; detail: string };

/** Mirrors backend `CatalogVersionEntry` (`catalog/catalog.ts`) — `zipUrl`/`sha256` pass through unread. */
export interface CatalogVersionEntry {
  version: string;
  pluginApi: number;
  fliks: string;
  /** Rule 12 permissions of this version; absent on a catalog that publishes no manifest. */
  capabilities?: string[];
  [key: string]: unknown;
}

export interface CatalogHiddenSummary {
  count: number;
  minFliksVersion: string | null;
}

/** Mirrors backend `FilteredCatalogEntry`. */
export interface CatalogPluginEntry {
  id: string;
  name: string;
  description: string;
  author: string;
  kind: PluginKind;
  logo?: string;
  /** Optional: a plugin with none is placed by its capabilities. */
  category?: string;
  installable: CatalogVersionEntry[];
  hidden: CatalogHiddenSummary | null;
}

/** One plugin a cached catalog offers, with the source it came from. */
export interface CatalogueRow {
  sourceId: number;
  sourceUrl: string;
  plugin: CatalogPluginEntry;
  /** The highest installable version: core sorts `installable` oldest to newest. */
  latestVersion: string | null;
}

export interface PluginSourceCatalog {
  cachedCatalog: { plugins: CatalogPluginEntry[] } | null;
  lastRefreshedAt: string | null;
  lastRefreshError: string | null;
}

@Injectable({ providedIn: 'root' })
export class PluginsApiService {
  private readonly http = inject(HttpClient);
  private readonly serverVersion = inject(ServerVersionService);

  list() {
    return firstValueFrom(this.http.get<PluginSummary[]>('/api/plugins'));
  }

  metrics() {
    return firstValueFrom(this.http.get<PluginMetricsEntry[]>('/api/plugins/metrics'));
  }

  inspect(file: File) {
    const form = new FormData();
    form.append('file', file);
    return firstValueFrom(
      this.http.post<PluginInspectReport>('/api/plugins/import/inspect', form),
    );
  }

  confirm(stagingId: string, sha256: string) {
    return firstValueFrom(
      this.http.post<PluginInstallResult>('/api/plugins/import/confirm', { stagingId, sha256 }),
    );
  }

  discardStaged(stagingId: string) {
    return firstValueFrom(this.http.delete<void>(`/api/plugins/import/${stagingId}`));
  }

  exportData(pluginId: string, includeSecrets: boolean) {
    return firstValueFrom(
      this.http.get(`/api/plugins/${pluginId}/export`, {
        params: includeSecrets ? { includeSecrets: true } : {},
        responseType: 'blob',
      }),
    );
  }

  uninstall(pluginId: string, deleteData = false) {
    const params: Record<string, string> = deleteData ? { deleteData: 'true' } : {};
    return firstValueFrom(this.http.delete<void>(`/api/plugins/${pluginId}`, { params }));
  }

  /** Row count per table of the plugin's schema. */
  dataUsage(pluginId: string) {
    return firstValueFrom(
      this.http.get<{ tables: { name: string; rows: number }[] }>(`/api/plugins/${pluginId}/data-usage`),
    );
  }

  /** Empty before `SERVER_SINCE.pluginJobs`, which has no such route. */
  async jobs(pluginId: string): Promise<PluginJob[]> {
    if (!(await this.serverVersion.supportsWhenKnown(SERVER_SINCE.pluginJobs))) return [];
    return firstValueFrom(this.http.get<PluginJob[]>(`/api/plugins/${pluginId}/jobs`));
  }

  runJob(pluginId: string, name: string) {
    return firstValueFrom(this.http.post<{ ok: true }>(`/api/plugins/${pluginId}/jobs/${encodeURIComponent(name)}/run`, {}));
  }

  disable(pluginId: string) {
    return firstValueFrom(this.http.post<PluginSummary>(`/api/plugins/${pluginId}/disable`, {}));
  }

  setUpdatePolicy(pluginId: string, policy: PluginUpdatePolicy) {
    return firstValueFrom(this.http.put<PluginSummary>(`/api/plugins/${pluginId}/update-policy`, { policy }));
  }

  enable(pluginId: string) {
    return firstValueFrom(this.http.post<PluginSummary>(`/api/plugins/${pluginId}/enable`, {}));
  }

  listSources() {
    return firstValueFrom(this.http.get<PluginSourceRow[]>('/api/plugins/sources'));
  }

  createSource(dto: { url: string; publicKey?: string; enabled?: boolean }) {
    return firstValueFrom(this.http.post<PluginSourceRow>('/api/plugins/sources', dto));
  }

  updateSource(id: number, dto: { url?: string; publicKey?: string | null; enabled?: boolean }) {
    return firstValueFrom(this.http.put<PluginSourceRow>(`/api/plugins/sources/${id}`, dto));
  }

  deleteSource(id: number) {
    return firstValueFrom(this.http.delete<void>(`/api/plugins/sources/${id}`));
  }

  refreshSource(id: number) {
    return firstValueFrom(this.http.post<CatalogRefreshResult>(`/api/plugins/sources/${id}/refresh`, {}));
  }

  getSourceCatalog(id: number) {
    return firstValueFrom(this.http.get<PluginSourceCatalog>(`/api/plugins/sources/${id}/catalog`));
  }

  /** Every cached catalog merged; a source whose catalog fails to load contributes nothing. */
  async catalogue(): Promise<{ sources: PluginSourceRow[]; rows: CatalogueRow[] }> {
    const sources = await this.listSources();
    const catalogs = await Promise.all(sources.map((s) => this.getSourceCatalog(s.id).catch(() => null)));
    const rows = sources.flatMap((source, i) =>
      (catalogs[i]?.cachedCatalog?.plugins ?? []).map((plugin) => ({
        sourceId: source.id,
        sourceUrl: source.url,
        plugin,
        latestVersion: plugin.installable.at(-1)?.version ?? null,
      })),
    );
    return { sources, rows };
  }

  inspectFromCatalog(sourceId: number, pluginId: string, version: string) {
    return firstValueFrom(
      this.http.post<PluginInspectReport>(`/api/plugins/sources/${sourceId}/inspect`, { pluginId, version }),
    );
  }

  /** `<img src>` only — never fetched and inlined as trusted markup (the route is `sandbox`-CSP'd SVG/PNG bytes). */
  logoUrl(pluginId: string): string {
    return `/api/plugins/${pluginId}/logo`;
  }

  /** `<img src>` only: the logo of a catalogue entry, fetched by the server from the cached catalogue. */
  catalogLogoUrl(sourceId: number, pluginId: string): string {
    return `/api/plugins/sources/${sourceId}/catalog/${pluginId}/logo`;
  }
}
