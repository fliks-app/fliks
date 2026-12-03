import { Injectable, inject } from '@angular/core';
import { HttpClient } from '@angular/common/http';
import { firstValueFrom } from 'rxjs';
import { SERVER_SINCE, ServerVersionService } from '../server-version.service';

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
}

/** The video engine as the server sees it; keys are absent when unknown. */
export interface EngineReport {
  state: 'off' | 'up' | 'down';
  version?: string;
  ffmpegVersion?: string;
  /** `slotsUsed`: software playback plus the background jobs on the CPU budget; GPU work is per device. */
  load?: { playbackRuns: number; slotsUsed: number; ffmpegSlots: number; saturated: boolean; devices: { name: string; playbackReads: number; optimizeRuns: number }[] };
  nodes?: { up: number; total: number };
}

export interface EgressPoint {
  t: number;
  totalBytes: number;
  /** Bytes sent outside the home during the interval; `totalBytes - wanBytes` is the rest. */
  wanBytes: number;
}

/** Media bytes sent per interval, oldest first; no points right after a restart. */
export interface EgressReport {
  intervalSeconds: number;
  since: number;
  uploadMbps?: number;
  points: EgressPoint[];
}

@Injectable({ providedIn: 'root' })
export class SystemApiService {
  private readonly http = inject(HttpClient);
  private readonly serverVersion = inject(ServerVersionService);

  stats() {
    return firstValueFrom(this.http.get<StatsReport>('/api/system/stats'));
  }

  health() {
    return firstValueFrom(this.http.get<HealthReport>('/api/system/health'));
  }

  restart() {
    return firstValueFrom(this.http.post('/api/system/restart', {}));
  }

  /** `null` before `SERVER_SINCE.dashboard`, which has no such route. */
  async engine(): Promise<EngineReport | null> {
    if (!(await this.serverVersion.supportsWhenKnown(SERVER_SINCE.dashboard))) return null;
    return firstValueFrom(this.http.get<EngineReport>('/api/system/engine'));
  }

  /** `null` before `SERVER_SINCE.dashboard`, which has no such route. */
  async egress(hours = 24): Promise<EgressReport | null> {
    if (!(await this.serverVersion.supportsWhenKnown(SERVER_SINCE.dashboard))) return null;
    return firstValueFrom(this.http.get<EgressReport>('/api/system/egress', { params: { hours } }));
  }
}
