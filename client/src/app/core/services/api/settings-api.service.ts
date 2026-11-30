import { Injectable, Injector, inject } from '@angular/core';
import { HttpClient, HttpContext } from '@angular/common/http';
import { SKIP_ERROR_TOAST } from '../../interceptors/error.interceptor';
import { firstValueFrom } from 'rxjs';
import { SECRETS_SET_KEY } from '@fliks/plugin-ui';
import { SERVER_SINCE, ServerVersionService } from '../server-version.service';

export interface AppSetting {
  key: string;
  value: string | null;
}

/** Keys of the secret settings the server holds a value for but does not return. */
export function settingsSecretsSet(all: Record<string, unknown>): string[] {
  const v = all[SECRETS_SET_KEY];
  return Array.isArray(v) ? v.map(String) : [];
}

export interface ImageLinksStatus {
  keyless: {
    acceptedUntil: string | null;
    last24h: { served: number; refused: number };
    last7d: { served: number; refused: number };
    lastAt: string | null;
    agents: { agent: string; hits: number; lastAt: string }[];
  };
  keys: { createdAt: string; previousAcceptedUntil: string | null };
  absIds: { createdAt: string };
}

@Injectable({ providedIn: 'root' })
export class SettingsApiService {
  private readonly http = inject(HttpClient);
  private readonly injector = inject(Injector);

  /** The image links routes exist from this release; an older server answers 404. The version service is
   *  read on first use, so a caller that never asks does not trigger its version request. */
  imageLinksSupported() {
    return this.injector.get(ServerVersionService).supports(SERVER_SINCE.imageLinks);
  }

  /** `quiet` suppresses the error toast for a caller that renders its own failed state. */
  getAll(quiet = false) {
    return firstValueFrom(
      this.http.get<Record<string, string | null>>('/api/settings', {
        context: new HttpContext().set(SKIP_ERROR_TOAST, quiet),
      }),
    );
  }

  get(key: string) {
    return firstValueFrom(this.http.get<AppSetting>(`/api/settings/${key}`));
  }

  set(key: string, value: string) {
    return firstValueFrom(this.http.put<AppSetting>(`/api/settings/${key}`, { value }));
  }

  setBulk(settings: Record<string, string | null>) {
    return firstValueFrom(this.http.put<{ ok: boolean }>('/api/settings', { data: settings }));
  }

  /** `quiet`: a server without the endpoint leaves the card hidden instead of toasting. */
  imageLinks(quiet = false) {
    return firstValueFrom(
      this.http.get<ImageLinksStatus>('/api/settings/image-links', {
        context: new HttpContext().set(SKIP_ERROR_TOAST, quiet),
      }),
    );
  }

  endKeyless() {
    return firstValueFrom(this.http.post<ImageLinksStatus>('/api/settings/image-links/end-keyless', null));
  }

  rotateImageKey(revokePrevious: boolean) {
    return firstValueFrom(this.http.post<ImageLinksStatus>('/api/settings/image-links/rotate', { revokePrevious }));
  }

  resetAbsIds() {
    return firstValueFrom(this.http.post<ImageLinksStatus>('/api/settings/image-links/reset-abs-ids', null));
  }

  uploadBrandingLogo(image: File) {
    const form = new FormData();
    form.append('file', image, image.name);
    return firstValueFrom(this.http.post('/api/settings/branding/logo', form));
  }

  deleteBrandingLogo() {
    return firstValueFrom(this.http.delete('/api/settings/branding/logo'));
  }

  delete(key: string) {
    return firstValueFrom(this.http.delete<void>(`/api/settings/${key}`));
  }
}
