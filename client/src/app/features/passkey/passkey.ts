import { Component, OnInit, inject, signal } from '@angular/core';
import { HttpErrorResponse } from '@angular/common/http';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { extractMessage } from '../../core/interceptors/error.interceptor';
import { PasskeysApiService } from '../../core/services/api/passkeys-api.service';
import { createPasskey, getPasskey, isPasskeyCancel, passkeyDeviceName } from '../../core/utils/webauthn';

/** Server-hosted page of a passkey handoff: runs the ceremony for the `state` in the fragment, then redirects to the app. */
@Component({
  selector: 'app-passkey',
  imports: [TranslatePipe],
  templateUrl: './passkey.html',
})
export class PasskeyComponent implements OnInit {
  private readonly api = inject(PasskeysApiService);
  private readonly translate = inject(TranslateService);
  private readonly state = new URLSearchParams(location.hash.slice(1)).get('state') ?? '';
  private ceremony: Awaited<ReturnType<PasskeysApiService['ceremony']>> | null = null;

  readonly loading = signal(true);
  readonly busy = signal(false);
  readonly kind = signal<'login' | 'register'>('login');
  readonly error = signal('');
  /** A spent or unknown state cannot be retried. */
  readonly dead = signal(false);

  async ngOnInit(): Promise<void> {
    try {
      if (!this.state) throw new Error('state');
      this.ceremony = await this.api.ceremony(this.state);
      this.kind.set(this.ceremony.kind);
    } catch (err) {
      this.dead.set(true);
      this.error.set(this.messageOf(err));
    } finally {
      this.loading.set(false);
    }
  }

  async run(): Promise<void> {
    if (!this.ceremony || this.busy()) return;
    this.busy.set(true);
    this.error.set('');
    const register = this.ceremony.kind === 'register';
    let credential: unknown;
    try {
      credential = register ? await createPasskey(this.ceremony.publicKey) : await getPasskey(this.ceremony.publicKey);
    } catch (err) {
      if (!isPasskeyCancel(err)) this.error.set(this.messageOf(err));
      this.busy.set(false);
      return;
    }
    try {
      const { redirect } = await this.api.finish<{ redirect: string }>(this.state, credential, {
        name: register ? passkeyDeviceName() : undefined,
        quiet: true,
      });
      location.replace(redirect);
    } catch (err) {
      // The server spends the state on a failed finish: retrying would only say it expired.
      this.dead.set(true);
      this.error.set(this.messageOf(err));
    } finally {
      this.busy.set(false);
    }
  }

  private messageOf(err: unknown): string {
    return err instanceof HttpErrorResponse ? extractMessage(err, this.translate) : this.translate.instant('passkey.failed');
  }
}
