import { Injectable, inject } from '@angular/core';
import { HttpClient } from '@angular/common/http';
import { firstValueFrom } from 'rxjs';

/** Per-role limits; a number of null is unlimited. */
export interface RoleLimits {
  maxStreams: number | null;
  maxTranscodes: number | null;
  maxBitrateKbps: number | null;
  maxHeight: number | null;
  /** 0 allows all ages only; null is no age limit. */
  maxAge: number | null;
  downloadsConcurrent: number | null;
  downloadsPerPeriod: number | null;
  downloadPeriodDays: number | null;
  downloadRateKbps: number | null;
  unratedVisible: boolean;
  downloadsAllowed: boolean;
  /** Absent on a server older than shares, which refuses them. */
  shareMembers?: boolean;
  sharePublic?: boolean;
}

export type LimitKey = keyof RoleLimits;

/** A user's overrides: null on a key inherits the role. */
export type UserLimits = { [K in keyof RoleLimits]: RoleLimits[K] | null };

export type LimitSource = 'role' | 'user' | 'default';

/** Resolved limits with the source of each value. */
export interface EffectiveLimits extends RoleLimits {
  source: Record<LimitKey, LimitSource>;
}

export interface RoleRow {
  id: number;
  name: string;
  permissions: string[];
  isDefault: boolean;
  defaultLibraryIds: number[];
  limits: RoleLimits;
}

export interface CreateRoleBody {
  name: string;
  permissions: string[];
  isDefault?: boolean;
  defaultLibraryIds?: number[];
  limits?: Partial<UserLimits>;
}

export interface UpdateRoleBody {
  name?: string;
  permissions?: string[];
  isDefault?: boolean;
  defaultLibraryIds?: number[];
  limits?: Partial<UserLimits>;
}

@Injectable({ providedIn: 'root' })
export class RolesApiService {
  private readonly http = inject(HttpClient);

  list() {
    return firstValueFrom(this.http.get<RoleRow[]>('/api/roles'));
  }

  get(id: number) {
    return firstValueFrom(this.http.get<RoleRow>(`/api/roles/${id}`));
  }

  getPermissions() {
    return firstValueFrom(this.http.get<string[]>('/api/roles/permissions'));
  }

  create(body: CreateRoleBody) {
    return firstValueFrom(this.http.post<RoleRow>('/api/roles', body));
  }

  update(id: number, body: UpdateRoleBody) {
    return firstValueFrom(this.http.put<RoleRow>(`/api/roles/${id}`, body));
  }

  remove(id: number) {
    return firstValueFrom(this.http.delete<void>(`/api/roles/${id}`));
  }
}
