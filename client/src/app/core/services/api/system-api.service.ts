import { Injectable, inject } from '@angular/core';
import { HttpClient } from '@angular/common/http';
import { firstValueFrom } from 'rxjs';

export interface DiskSpaceEntry {
  path: string;
  label: string | null;
  freeSpace: number;
  totalSpace: number;
}

/** Library folders grouped by the filesystem they live on; absent from an older server. */
export interface FilesystemEntry {
  fs: string;
  label: string | null;
  freeSpace: number;
  totalSpace: number;
  /** Bytes of media files added in the last 30 days (gross: deletions and optimize savings not subtracted). */
  addedBytes30d: number;
}

export interface StatsReport {
  pendingRequests: number;
  diskSpace: DiskSpaceEntry[];
  filesystems?: FilesystemEntry[];
}

export interface ServiceStatus {
  ok: boolean;
  message?: string;
  /** Time of the database probe; absent from an older server. */
  latencyMs?: number;
}

export interface HealthReport {
  version: string;
  uptimeSeconds: number;
  database: ServiceStatus;
  installedPlugins: number;
  runningPlugins: number;
  restartSupervisor: string | null;
  confPersistent?: boolean;
  dataPersistent?: boolean;
  dbSuperuser?: boolean;
  dbLimited?: boolean;
  dbGaps?: string[];
  lanAddresses?: string[];
  /** Errors and warnings logged in the last 24 h, each flag meaning the count is a floor; absent from an older server. */
  logs?: { errors24h: number; warnings24h: number; errorsCapped?: boolean; warningsCapped?: boolean; since?: string };
}

@Injectable({ providedIn: 'root' })
export class SystemApiService {
  private readonly http = inject(HttpClient);

  stats() {
    return firstValueFrom(this.http.get<StatsReport>('/api/system/stats'));
  }

  health() {
    return firstValueFrom(this.http.get<HealthReport>('/api/system/health'));
  }
}
