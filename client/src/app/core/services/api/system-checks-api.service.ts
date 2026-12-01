import { Injectable, inject, signal } from '@angular/core';
import { HttpClient } from '@angular/common/http';
import { firstValueFrom } from 'rxjs';

export interface SystemCheck {
  key: string;
  state: 'warn' | 'error';
  /** Selects the sentence `system.checks.<code>`; a code this client lacks falls back to a generic one. */
  code: string;
  params: Record<string, string | number>;
  /** A client route, or null when there is nowhere to go. */
  link: string | null;
  since: string;
}

export interface SystemChecksReport {
  checkedAt: string | null;
  /** Only the checks that are not ok, errors first. */
  checks: SystemCheck[];
}

@Injectable({ providedIn: 'root' })
export class SystemChecksApiService {
  private readonly http = inject(HttpClient);

  /** The last report read, shared by the attention list and the dashboard's counters. */
  readonly report = signal<SystemChecksReport | null>(null);

  async get() {
    const r = await firstValueFrom(this.http.get<SystemChecksReport>('/api/system/checks'));
    this.report.set(r);
    return r;
  }

  async run() {
    const r = await firstValueFrom(this.http.post<SystemChecksReport>('/api/system/checks/run', {}));
    this.report.set(r);
    return r;
  }
}
