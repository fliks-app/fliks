import { Injectable, Injector, inject } from '@angular/core';
import { HttpClient, HttpContext } from '@angular/common/http';
import { firstValueFrom } from 'rxjs';
import { SKIP_ERROR_TOAST } from '../../interceptors/error.interceptor';

export interface Passkey {
  id: number | string;
  name: string;
  createdAt: string;
  lastUsedAt: string | null;
}

export interface PasskeyStart {
  state: string;
  publicKey: Record<string, unknown>;
  url?: string;
}
import { SERVER_SINCE, ServerVersionService } from '../server-version.service';

const BASE = '/api/auth/passkeys';
const quiet = new HttpContext().set(SKIP_ERROR_TOAST, true);

@Injectable({ providedIn: 'root' })
export class PasskeysApiService {
  private readonly http = inject(HttpClient);
  private readonly injector = inject(Injector);

  /** Empty before `SERVER_SINCE.passkeys`, which has no such route. */
  async list() {
    if (!(await this.supported())) return [];
    return firstValueFrom(this.http.get<Passkey[]>(BASE));
  }

  rename(id: Passkey['id'], name: string) {
    return firstValueFrom(this.http.patch<Passkey>(`${BASE}/${id}`, { name }));
  }

  remove(id: Passkey['id']) {
    return firstValueFrom(this.http.delete<void>(`${BASE}/${id}`));
  }

  /** Quiet: the caller reports a missing password itself. `returnTo` starts a handoff. */
  registerStart(currentPassword?: string, returnTo?: string) {
    return firstValueFrom(
      this.http.post<PasskeyStart>(`${BASE}/register/start`, { currentPassword: currentPassword || undefined, returnTo }, { context: quiet }),
    );
  }

  /** `quiet` for the autofill request, which starts on page load. A handoff sends `returnTo` and `challenge`. */
  loginStart(quiet = false, handoff?: { returnTo: string; challenge: string }) {
    return firstValueFrom(
      this.http.post<PasskeyStart>(`${BASE}/login/start`, handoff ?? {}, { context: new HttpContext().set(SKIP_ERROR_TOAST, quiet) }),
    );
  }

  ceremony(state: string) {
    return firstValueFrom(this.http.post<{ kind: 'login' | 'register'; publicKey: Record<string, unknown> }>(`${BASE}/ceremony`, { state }, { context: quiet }));
  }

  /** In page: the login body or the new passkey; handoff: `{redirect}`. */
  finish<T>(state: string, credential: unknown, opts: { name?: string; quiet?: boolean } = {}) {
    return firstValueFrom(
      this.http.post<T>(`${BASE}/ceremony/finish`, { state, credential, name: opts.name }, { context: new HttpContext().set(SKIP_ERROR_TOAST, !!opts.quiet) }),
    );
  }

  /** Admin view of another user's passkeys; quiet, the section just stays hidden without access. */
  async listForUser(userId: number) {
    if (!(await this.supported())) return [];
    return firstValueFrom(this.http.get<Passkey[]>(`/api/users/${userId}/passkeys`, { context: quiet }));
  }

  // Resolved late: AuthService injects this service, and ServerVersionService injects AuthService.
  private supported() {
    return this.injector.get(ServerVersionService).supportsWhenKnown(SERVER_SINCE.passkeys);
  }

  /** Quiet: the caller reports the failure. */
  exchange<T>(body: { state: string; code: string; verifier: string }) {
    return firstValueFrom(this.http.post<T>(`${BASE}/login/exchange`, body, { context: quiet }));
  }

  removeForUser(userId: number, id: Passkey['id']) {
    return firstValueFrom(this.http.delete<void>(`/api/users/${userId}/passkeys/${id}`));
  }
}
