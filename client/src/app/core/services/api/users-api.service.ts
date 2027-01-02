import { Injectable, inject } from '@angular/core';
import { HttpClient, HttpContext, HttpErrorResponse } from '@angular/common/http';
import { TranslateService } from '@ngx-translate/core';
import { firstValueFrom } from 'rxjs';
import { ProfileVisibility } from '../auth.service';
import type { MediaType } from '../../enums/media-type.enum';
import { SKIP_ERROR_TOAST } from '../../interceptors/error.interceptor';
import type { EffectiveLimits, UserLimits } from './roles-api.service';
import { serverMessage } from '../../utils/server-message';

/** The server's English reply to a wrong `currentPassword`. */
const CURRENT_PASSWORD_WRONG = 'Current password is incorrect';

/** The toast text of a failed own-password change, `account.current_password_wrong` for a wrong current password. */
export function passwordErrorMessage(err: unknown, translate: TranslateService): string {
  const wrong =
    err instanceof HttpErrorResponse && err.status === 400 && err.error?.message === CURRENT_PASSWORD_WRONG;
  return wrong
    ? translate.instant('account.current_password_wrong')
    : serverMessage(err, translate, 'account.save_error');
}

/** Requests allowed per `quotaPeriodDays`, by kind; 0 is unlimited. */
export type QuotaLimits = Partial<Record<`${MediaType}QuotaLimit`, number>>;

export interface UserRow extends QuotaLimits {
  id: number;
  username: string;
  email?: string | null;
  roleId: number | null;
  role: string | null;
  isAdmin: boolean;
  /** Permissions held through the role; `manage:all` for an admin. */
  permissions?: string[];
  enabled: boolean;
  requirePasswordChange: boolean;
  homeLayout?: UpdateUserBody['homeLayout'];
  createdAt: string;
  lastLogin: string | null;
  libraryIds: number[];
  quotaPeriodDays?: number;
  /** Linked SSO providers. */
  identities?: { providerId: number; name: string }[];
  /** Provider that manages the role, admin flag and libraries from groups, else null. */
  accessManagedBy?: number | null;
  /** False for an account that only signs in with SSO. */
  hasPassword?: boolean;
  /** Absent from a server older than `SERVER_SINCE.whatsNew`. */
  whatsNewEnabled?: boolean;
  limits?: UserLimits;
  /** What the user would get without their own overrides: the role, else the defaults. */
  inheritedLimits?: EffectiveLimits;
}

export interface CreateUserBody {
  username: string;
  /** Optional: without one the account signs in with SSO (first login adopts it by verified email). */
  password?: string;
  email?: string;
  roleId?: number;
  enabled?: boolean;
  libraryIds?: number[];
}

export interface UpdateUserBody extends QuotaLimits {
  username?: string;
  password?: string;
  /** null removes it. */
  email?: string | null;
  /** Required when changing one's own password or e-mail. */
  currentPassword?: string;
  roleId?: number;
  isAdmin?: boolean;
  enabled?: boolean;
  requirePasswordChange?: boolean;
  libraryIds?: number[];
  quotaPeriodDays?: number;
  /** Partial overrides; null on a key goes back to the role. */
  limits?: Partial<UserLimits>;
  /** Self-editable: preferred library display order (library ids). */
  libraryOrder?: number[];
  /** Self-editable: library ids hidden from the home page and sidebar. */
  hiddenLibraryIds?: number[];
  /** Self-editable: home zones of every device; null turns the sync off. */
  homeLayout?: { key: string; visible: boolean }[] | null;
  /** Self-editable: social profile discoverability. */
  profileVisibility?: ProfileVisibility;
  /** Self-editable: expose derived top-genres on the public profile. */
  shareTastes?: boolean;
  /** Self-editable: expose personal recommendations on the public profile. */
  shareRecommendations?: boolean;
  /** Self-editable: expose recently-watched on the public profile. */
  shareWatchHistory?: boolean;
  /** Self-editable: expose liked content on the public profile. */
  shareLikes?: boolean;
  /** Self-editable: expose activity statistics on the public profile. */
  shareStats?: boolean;
  /** Self-editable: opt out of the whole social/sharing layer. */
  shareDisabled?: boolean;
  /** Self-editable: apply the `.edl` sidecar during playback. */
  edlEnabled?: boolean;
  edlAutoSkipCommercials?: boolean;
  /** Self-editable: mask what would spoil an unwatched episode. */
  hideSpoilers?: boolean;
  /** Self-editable: blur unwatched episode stills and the episode backdrop. */
  spoilerHideStills?: boolean;
  /** Self-editable: blur unwatched episode synopses. */
  spoilerHideOverviews?: boolean;
  /** Self-editable: replace unwatched episode names with their number. */
  spoilerHideTitles?: boolean;
  /** Self-editable: one playback per account, followed and taken over from any device. */
  sessionSync?: boolean;
  /** Self-editable: kinds the session covers; null = every kind. */
  sessionKinds?: MediaType[] | null;
  /** Self-editable: push categories muted on every device. */
  pushMuted?: string[];
  /** Self-editable: show the what's-new popup after an update. */
  whatsNewEnabled?: boolean;
  /** Self-editable: newest client version whose notes the account has seen. */
  whatsNewSeen?: string;
}

/** Aggregated stats payload for the admin user-detail Statistics tab. */
export interface UserStats {
  playback: {
    totalWatchTimeSeconds: number;
    moviesWatched: number;
    seriesStarted: number;
    episodesWatched: number;
    lastPlayedAt: string | null;
  };
  requests: {
    pending: number;
    approved: number;
    declined: number;
  };
  activity: {
    lastActiveAt: string | null;
    memberSince: string;
  };
}

@Injectable({ providedIn: 'root' })
export class UsersApiService {
  private readonly http = inject(HttpClient);

  list() {
    return firstValueFrom(this.http.get<UserRow[]>('/api/users'));
  }

  getStats(id: number) {
    return firstValueFrom(this.http.get<UserStats>(`/api/users/${id}/stats`));
  }

  create(body: CreateUserBody) {
    return firstValueFrom(this.http.post<UserRow>('/api/users', body));
  }

  /** Binds an import's external user (`seerr`, `emby:<server id>`) to a Fliks account. */
  mapImported(body: { provider: string; externalId: string; userId: number }) {
    return firstValueFrom(this.http.post<{ ok: boolean }>('/api/imports/user-mappings', body));
  }

  get(id: number) {
    return firstValueFrom(this.http.get<UserRow>(`/api/users/${id}`));
  }

  update(id: number, body: UpdateUserBody, opts?: { skipErrorToast?: boolean }) {
    const context = new HttpContext().set(SKIP_ERROR_TOAST, opts?.skipErrorToast ?? false);
    return firstValueFrom(this.http.put<UserRow>(`/api/users/${id}`, body, { context }));
  }

  /** Revokes every session of the user, on every device. */
  signOutEverywhere(id: number) {
    return firstValueFrom(this.http.delete<void>(`/api/users/${id}/sessions`));
  }

  remove(id: number) {
    return firstValueFrom(this.http.delete<void>(`/api/users/${id}`));
  }

  /** Upload a new avatar for the current user (a cropped, square JPEG blob). */
  uploadAvatar(image: Blob) {
    const form = new FormData();
    form.append('file', image, 'avatar.jpg');
    return firstValueFrom(
      this.http.post<{ avatar: string | null }>('/api/users/me/avatar', form),
    );
  }

  /** Remove the current user's avatar. */
  deleteAvatar() {
    return firstValueFrom(
      this.http.delete<{ avatar: string | null }>('/api/users/me/avatar'),
    );
  }
}
