import { BrandingService } from '../../core/services/branding.service';
import { SeasonalService } from '../../shared/seasonal/seasonal.service';
import { SeasonBadgeComponent } from '../../shared/seasonal/season-badge';
import { Component, DestroyRef, signal, inject, computed } from '@angular/core';
import { HttpErrorResponse } from '@angular/common/http';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { ReactiveFormsModule, FormBuilder, Validators } from '@angular/forms';
import { ActivatedRoute, Router } from '@angular/router';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { extractMessage } from '../../core/interceptors/error.interceptor';
import { AuthService } from '../../core/services/auth.service';
import { KeyboardOverlayService } from '../../core/services/keyboard-overlay.service';
import { oidcErrorText } from '../../core/services/oidc';
import { ToastService } from '../../core/services/toast.service';
import { isPasskeyCancel } from '../../core/utils/webauthn';
import { ServerConfigService } from '../../core/services/server-config.service';
import { SsoButtonsComponent } from '../../shared/components/sso-buttons';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../shared/icons';

const CONDITIONAL_RENEW_MS = 4 * 60_000;

@Component({
  selector: 'app-login',
  imports: [SeasonBadgeComponent, ReactiveFormsModule, TranslatePipe, SsoButtonsComponent, LucideDynamicIcon],
  templateUrl: './login.html',
})
export class LoginComponent {
  protected readonly icons = icons;
  private readonly auth = inject(AuthService);
  protected readonly brand = inject(BrandingService);
  protected readonly seasonal = inject(SeasonalService);
  private readonly router = inject(Router);
  private readonly fb = inject(FormBuilder);
  private readonly translate = inject(TranslateService);
  private readonly serverConfig = inject(ServerConfigService);
  private readonly route = inject(ActivatedRoute);
  private readonly toast = inject(ToastService);
  private conditional: AbortController | null = null;
  private renewal: ReturnType<typeof setInterval> | undefined;
  readonly passkeyMode = this.auth.passkeyMode;
  readonly passwordReset = this.auth.passwordReset;
  /** The keyboard slides over the page and the card follows it up, instead of the WebView resizing at once. */
  protected readonly keyboard = inject(KeyboardOverlayService);

  readonly canChangeServer = this.serverConfig.canChangeServer;
  readonly serverHost = computed(() => {
    try {
      return new URL(this.serverConfig.serverUrl()).host;
    } catch {
      return '';
    }
  });

  readonly error = signal('');
  readonly loading = signal(false);
  private readonly hasAccounts = signal(true);
  /** False when the picker is turned off or would be empty: it would bounce back here. */
  readonly canPickUser = computed(() => this.auth.userPicker() && this.hasAccounts());

  /** `?username=` from the user picker locks the field to the chosen account; else falls back to the active server's last username. */
  private readonly presetUsername = this.route.snapshot.queryParamMap.get('username');
  readonly usernameLocked = !!this.presetUsername;

  readonly form = this.fb.nonNullable.group({
    // Disabled, not read-only: iOS still focuses and selects a read-only field.
    username: [
      {
        value: this.presetUsername ?? this.serverConfig.lastUsernameForActiveServer() ?? '',
        disabled: this.usernameLocked,
      },
      Validators.required,
    ],
    password: ['', Validators.required],
  });

  /** Open once an administrator asked for the password form behind the SSO buttons. */
  readonly adminSignIn = signal(!!this.presetUsername);
  readonly sso = this.auth.ssoProviders;
  /** With `passwordLogin = admins` the page leads with SSO and folds the form, unless no button can work here. */
  readonly passwordFolded = computed(
    () => this.auth.passwordLogin() === 'admins' && this.sso().length > 0 && !this.adminSignIn(),
  );

  private readonly destroyRef = inject(DestroyRef);

  constructor() {
    this.keyboard.enter();
    this.destroyRef.onDestroy(() => {
      this.keyboard.leave();
      this.conditional?.abort();
      clearInterval(this.renewal);
    });
    // The route is reused when a failed sign-in lands here again, so the error is read from the stream.
    this.route.queryParamMap.pipe(takeUntilDestroyed()).subscribe((q) => {
      if (!q.get('oidcError') && !q.get('state')) return;
      if (q.get('oidcError')) this.error.set(oidcErrorText(this.translate, q.get('oidcError')));
      // The message is shown once: keep `oidcError` (and the provider's logout `state`) out of the history entry.
      void this.router.navigate([], {
        queryParams: { oidcError: null, state: null },
        queryParamsHandling: 'merge',
        replaceUrl: true,
      });
    });
    void this.startSso();
    void this.auth
      .listUsersPublic()
      .then((users) => this.hasAccounts.set(users.length > 0 || this.auth.resumableSessions().length > 0))
      .catch(() => undefined);
  }

  /** `?sso=<id>` is the origin redirect of the SSO button; else the configured auto-launch. */
  private async startSso(): Promise<void> {
    const query = this.route.snapshot.queryParamMap;
    const wanted = Number(query.get('sso'));
    await this.auth.oidcInfo();
    if (this.destroyRef.destroyed) return;
    void this.startConditional();
    if (wanted) {
      // Out of the history entry, so coming back from the provider page does not start it again.
      await this.router.navigate([], { queryParams: { sso: null }, queryParamsHandling: 'merge', replaceUrl: true });
      await this.auth.oidcBegin(wanted).catch(() => undefined);
      return;
    }
    this.auth.oidcAutoLaunch(query.get('autoLaunch') === '0' || !!query.get('oidcError'));
  }

  /** Browser autofill offers the passkeys next to the username field; its server ceremony lives 5 minutes, so it is renewed. */
  private async startConditional(): Promise<void> {
    if (this.passkeyMode() !== 'page' || !(await PublicKeyCredential.isConditionalMediationAvailable?.())) return;
    if (this.destroyRef.destroyed) return;
    this.restartConditional();
    this.renewal = setInterval(() => this.restartConditional(), CONDITIONAL_RENEW_MS);
  }

  private restartConditional(): void {
    this.conditional?.abort();
    const ctl = (this.conditional = new AbortController());
    this.auth
      .passkeySignIn(ctl.signal)
      .then((signedIn) => signedIn && this.router.navigateByUrl(this.auth.takeSignInReturn(), { replaceUrl: true }))
      .catch((err) => {
        if (ctl.signal.aborted) return;
        if (err instanceof HttpErrorResponse && err.error?.key === 'passkey.expired') this.restartConditional();
        else this.passkeyFailed(err);
      });
  }

  async passkeySignIn(): Promise<void> {
    this.conditional?.abort();
    this.error.set('');
    try {
      if (await this.auth.passkeySignIn()) await this.router.navigateByUrl(this.auth.takeSignInReturn(), { replaceUrl: true });
    } catch (err) {
      this.passkeyFailed(err);
    }
  }

  /** Server refusals are already toasted by the interceptor; a dismissed prompt is silent. */
  private passkeyFailed(err: unknown): void {
    if (err instanceof HttpErrorResponse || isPasskeyCancel(err)) return;
    this.toast.error(this.translate.instant('passkey.failed'));
  }

  async onSubmit() {
    if (this.form.invalid) return;

    this.loading.set(true);
    this.error.set('');

    const { username, password } = this.form.getRawValue();
    try {
      await this.auth.login(username.trim(), password, true);
      this.loading.set(false);
      void this.router.navigateByUrl(this.auth.takeSignInReturn(), { replaceUrl: true });
    } catch (err: unknown) {
      this.loading.set(false);
      this.error.set(
        err instanceof HttpErrorResponse
          ? extractMessage(err, this.translate)
          : this.translate.instant('login.error_detail', { detail: (err as Error)?.message ?? String(err) }),
      );
    }
  }

  /** Keep the stored server URL and sessions: /setup is a picker, not a reset. */
  changeServer() {
    void this.router.navigate(['/setup']);
  }

  forgotPassword() {
    const login = this.form.getRawValue().username.trim();
    void this.router.navigate(['/reset-password'], { queryParams: { login: login || null } });
  }

  goToQuickConnect() {
    void this.router.navigate(['/quick-connect']);
  }

  goToSelectUser() {
    void this.router.navigate(['/select-user'], { queryParams: { autoLaunch: 0 } });
  }
}
