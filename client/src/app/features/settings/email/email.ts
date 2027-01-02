import { Component, OnDestroy, OnInit, computed, inject, signal } from '@angular/core';
import { NgTemplateOutlet } from '@angular/common';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { InputFieldComponent } from '../../../shared/components/forms/input-field/input-field';
import { SelectFieldComponent } from '../../../shared/components/forms/select-field/select-field';
import { EmailDevicesApiService, MailAccount } from '../../../core/services/api/email-devices-api.service';
import { SettingsApiService, settingsSecretsSet } from '../../../core/services/api/settings-api.service';
import { ServerConfigService } from '../../../core/services/server-config.service';
import { SERVER_SINCE, ServerVersionService } from '../../../core/services/server-version.service';
import { ToastService } from '../../../core/services/toast.service';
import { TvService } from '../../../core/services/tv.service';
import { IS_STANDALONE_BUNDLE } from '../../../core/utils/standalone-bundle';
import { LoadFailedComponent } from '../../../shared/components/load-failed/load-failed';

const DEFAULT_MAX_MB = '50';
const GMAIL_HOST = 'smtp.gmail.com';
/** Where the page that hands over Google's code is served from. */
const SIGN_IN_ORIGIN = 'https://fliks.media';

type MailSource = 'google' | 'smtp';

interface SignIn {
  state: string;
  url: string;
  /** Null when no window could be opened: the admin opens the link and pastes the code. */
  popup: Window | null;
}

/** The account the server mails from: a connected Gmail account, or an SMTP server whose password is write-only. */
@Component({
  selector: 'app-email-settings',
  imports: [NgTemplateOutlet, LoadFailedComponent, TranslatePipe, InputFieldComponent, SelectFieldComponent],
  templateUrl: './email.html',
  host: { '(window:message)': 'onMessage($event)' },
})
export class EmailSettingsComponent implements OnInit, OnDestroy {
  private readonly settings = inject(SettingsApiService);
  private readonly api = inject(EmailDevicesApiService);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);
  private readonly serverConfig = inject(ServerConfigService);
  private readonly tv = inject(TvService);
  private readonly serverVersion = inject(ServerVersionService);

  readonly loading = signal(true);
  readonly loadFailed = signal(false);
  readonly busy = signal(false);
  readonly host = signal('');
  readonly port = signal('');
  readonly security = signal('starttls');
  readonly username = signal('');
  readonly password = signal('');
  readonly passwordStored = signal(false);
  private readonly savedHost = signal('');
  readonly from = signal('');
  readonly maxMb = signal(DEFAULT_MAX_MB);
  readonly testTo = signal('');
  readonly testResult = signal<{ ok: boolean; message: string } | null>(null);

  readonly account = signal<MailAccount | null>(null);
  readonly signIn = signal<SignIn | null>(null);
  readonly pasting = signal(false);
  readonly code = signal('');
  readonly canConnect = computed(() => !!this.account()?.googleAvailable && !this.tv.isTv());
  readonly sources: MailSource[] = ['google', 'smtp'];
  private readonly choice = signal<MailSource | null>(null);
  /** What the page shows; a connected account always wins, as on the server. */
  readonly source = computed(() => (this.account()?.address ? 'google' : this.canConnect() ? this.choice() : 'smtp'));
  readonly canTest = computed(() =>
    this.account()?.address ? !this.account()?.disconnected : this.source() === 'smtp' && !!this.savedHost(),
  );
  readonly gmailHost = computed(() => this.host().trim().toLowerCase() === GMAIL_HOST);

  ngOnInit(): void {
    void this.load();
  }

  ngOnDestroy(): void {
    this.endSignIn();
  }

  async load(): Promise<void> {
    this.loading.set(true);
    this.loadFailed.set(false);
    try {
      const gmail = this.serverVersion.supports(SERVER_SINCE.mailAccount);
      const [all, account] = await Promise.all([this.settings.getAll(true), gmail ? this.api.account() : null]);
      this.account.set(account);
      this.host.set(all['smtp_host'] ?? '');
      this.savedHost.set(this.host().trim().toLowerCase());
      this.choice.set(this.savedHost() ? 'smtp' : null);
      this.port.set(all['smtp_port'] ?? '');
      this.security.set(all['smtp_security'] || 'starttls');
      this.username.set(all['smtp_username'] ?? '');
      this.from.set(all['smtp_from'] ?? '');
      this.maxMb.set(all['smtp_max_attachment_mb'] || DEFAULT_MAX_MB);
      this.passwordStored.set(settingsSecretsSet(all).includes('smtp_password'));
    } catch {
      this.loadFailed.set(true);
    } finally {
      this.loading.set(false);
    }
  }

  choose(source: MailSource): void {
    this.endSignIn();
    this.choice.set(source);
  }

  async connect(): Promise<void> {
    if (this.busy()) return;
    this.endSignIn();
    // Opened in the click itself, or the browser blocks it.
    const popup = IS_STANDALONE_BUNDLE ? null : window.open('', 'fliks-mail', 'popup,width=520,height=680');
    this.busy.set(true);
    try {
      const origin = IS_STANDALONE_BUNDLE ? new URL(this.serverConfig.serverUrl()).origin : location.origin;
      const { url, state } = await this.api.connectAccount(origin);
      if (popup) popup.location.href = url;
      this.pasting.set(!popup);
      this.signIn.set({ state, url, popup });
    } catch {
      popup?.close();
    } finally {
      this.busy.set(false);
    }
  }

  onMessage(e: MessageEvent): void {
    const data = e.data as { state?: unknown; code?: unknown } | null;
    const current = this.signIn();
    if (!current || e.origin !== SIGN_IN_ORIGIN || data?.state !== current.state) return;
    if (typeof data.code === 'string') void this.finish(data.code);
  }

  async finish(code: string): Promise<void> {
    const current = this.signIn();
    if (!current || !code.trim() || this.busy()) return;
    this.busy.set(true);
    try {
      this.account.set(await this.api.finishAccount(current.state, code.trim()));
      this.testResult.set(null);
      this.toast.success(this.translate.instant('settings.email.google_connected'));
    } catch {
      // Errors are surfaced by the global HTTP interceptor.
    } finally {
      this.busy.set(false);
      // A code works once: after a failure the admin signs in again.
      this.endSignIn();
    }
  }

  endSignIn(): void {
    this.signIn()?.popup?.close();
    this.signIn.set(null);
    this.pasting.set(false);
    this.code.set('');
  }

  async disconnect(): Promise<void> {
    if (this.busy()) return;
    this.busy.set(true);
    try {
      await this.api.disconnectAccount();
      this.account.update((a) => a && { ...a, address: null, disconnected: false });
      this.choice.set(this.savedHost() ? 'smtp' : null);
      this.testResult.set(null);
    } catch {
      // Errors are surfaced by the global HTTP interceptor.
    } finally {
      this.busy.set(false);
    }
  }

  useGmail(): void {
    this.host.set(GMAIL_HOST);
    this.port.set('587');
    this.security.set('starttls');
  }

  async save(): Promise<void> {
    if (this.busy()) return;
    this.busy.set(true);
    try {
      if (this.gmailHost() && !this.from().trim()) this.from.set(this.username().trim());
      // A blank password keeps the stored one, unless the host changed: the server then drops it.
      await this.settings.setBulk({
        smtp_host: this.host().trim(),
        smtp_port: this.port().trim(),
        smtp_security: this.security(),
        smtp_username: this.username().trim(),
        smtp_password: this.password(),
        smtp_from: this.from().trim(),
        smtp_max_attachment_mb: this.maxMb().trim(),
      });
      const host = this.host().trim().toLowerCase();
      const hostChanged = host !== this.savedHost();
      this.passwordStored.update((s) => (s && !hostChanged) || !!this.password());
      this.savedHost.set(host);
      this.password.set('');
      this.toast.success(this.translate.instant('settings.email.saved'));
    } catch {
      // Errors are surfaced by the global HTTP interceptor.
    } finally {
      this.busy.set(false);
    }
  }

  async test(): Promise<void> {
    const to = this.testTo().trim();
    if (!to || this.busy()) return;
    this.busy.set(true);
    this.testResult.set(null);
    try {
      this.testResult.set(await this.api.test(to));
    } catch {
      // Errors are surfaced by the global HTTP interceptor.
    } finally {
      this.busy.set(false);
    }
  }
}
