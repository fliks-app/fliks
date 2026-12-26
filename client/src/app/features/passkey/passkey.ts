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
  /** An expired or unknown state cannot be retried: the app starts a new one. */
  readonly dead = signal(false);

  async ngOnInit(): Promise<void> {
    await this.load();
    this.loading.set(false);
  }

  private async load(): Promise<void> {
    try {
      if (!this.state) throw new Error('state');
      this.ceremony = await this.api.ceremony(this.state);
      this.kind.set(this.ceremony.kind);
      this.error.set('');
    } catch (err) {
      if (err instanceof HttpErrorResponse && err.status !== 400) this.error.set(this.messageOf(err));
      else this.expire();
    }
  }

  async run(): Promise<void> {
    if (this.busy() || this.dead()) return;
    this.busy.set(true);
    if (!this.ceremony) await this.load();
    if (!this.ceremony) {
      this.busy.set(false);
      return;
    }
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
        name: register ? passkeyDeviceName(this.translate.instant('passkey.default_name')) : undefined,
        quiet: true,
      });
      location.replace(redirect);
    } catch (err) {
      // A refused passkey keeps the request on the server; only an expired one ends the page.
      if (err instanceof HttpErrorResponse && err.error?.key === 'passkey.expired') this.expire();
      else this.error.set(this.messageOf(err));
    } finally {
      this.busy.set(false);
    }
  }

  private expire(): void {
    this.dead.set(true);
    this.error.set(this.translate.instant('passkey.expired_app'));
  }

  private messageOf(err: unknown): string {
    return err instanceof HttpErrorResponse ? extractMessage(err, this.translate) : this.translate.instant('passkey.failed');
  }
}
