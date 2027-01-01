import { Component, ElementRef, OnInit, computed, effect, inject, signal, viewChild } from '@angular/core';
import { HttpErrorResponse } from '@angular/common/http';
import { DatePipe } from '@angular/common';
import { FormsModule } from '@angular/forms';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { OidcApiService, OidcIdentity } from '../../core/services/api/oidc-api.service';
import { UsersApiService, passwordErrorMessage } from '../../core/services/api/users-api.service';
import { AuthSession, SessionsApiService } from '../../core/services/api/sessions-api.service';
import { Passkey, PasskeysApiService } from '../../core/services/api/passkeys-api.service';
import { AuthService } from '../../core/services/auth.service';
import { ConfirmationService } from '../../core/services/confirmation.service';
import { TvService } from '../../core/services/tv.service';
import { ToastService } from '../../core/services/toast.service';
import { parseDeviceLabel } from '../../core/utils/format-device-label';
import { isPasskeyCancel } from '../../core/utils/webauthn';
import { CollapseComponent } from '../../shared/components/collapse/collapse';
import { CollapsibleSectionComponent } from '../../shared/components/collapsible-section/collapsible-section';
import { DropdownMenuComponent } from '../../shared/components/dropdown-menu';
import { ModalComponent } from '../../shared/components/modal';
import { ModalFooterComponent } from '../../shared/components/modal-footer';
import { ModalHeaderComponent } from '../../shared/components/modal-header';
import { icons } from '../../shared/icons';

/** The server's translation key for a sensitive change that needs a fresh sign-in. */
const RECENT_SIGN_IN = 'account.recent_sign_in_required';

@Component({
  selector: 'app-account',
  imports: [
    CollapseComponent,
    CollapsibleSectionComponent,
    DatePipe,
    DropdownMenuComponent,
    FormsModule,
    LucideDynamicIcon,
    ModalComponent,
    ModalFooterComponent,
    ModalHeaderComponent,
    TranslatePipe,
  ],
  templateUrl: './account.html',
})
export class AccountComponent implements OnInit {
  private readonly api = inject(UsersApiService);
  private readonly sessionsApi = inject(SessionsApiService);
  private readonly auth = inject(AuthService);
  private readonly translate = inject(TranslateService);
  private readonly toast = inject(ToastService);
  private readonly confirmation = inject(ConfirmationService);
  private readonly oidcApi = inject(OidcApiService);
  private readonly passkeysApi = inject(PasskeysApiService);
  private readonly tv = inject(TvService);

  protected readonly icons = icons;
  readonly saving = signal(false);
  readonly editingPassword = signal(false);
  readonly formCurrentPassword = signal('');
  readonly linkPassword = signal('');
  readonly formPassword = signal('');
  readonly formPasswordConfirm = signal('');
  readonly sessions = signal<AuthSession[]>([]);

  readonly email = computed(() => this.auth.user()?.email ?? '');
  readonly editingEmail = signal(false);
  readonly savingEmail = signal(false);
  readonly formEmail = signal('');
  readonly emailPassword = signal('');

  readonly mismatch = computed(
    () => !!this.formPasswordConfirm() && this.formPassword() !== this.formPasswordConfirm(),
  );

  readonly identities = signal<OidcIdentity[]>([]);
  readonly hasPassword = signal(true);
  readonly linking = signal<number | null>(null);
  /** With password login restricted to admins, a non-admin has no use for a password. */
  readonly passwordHidden = computed(
    () => this.auth.passwordLogin() === 'admins' && !this.auth.user()?.isAdmin,
  );
  /** Providers this shell can complete and the user is not linked to yet. */
  private readonly unlinked = computed(() => {
    const linked = new Set(this.identities().map((i) => i.providerId));
    return this.auth.ssoProviders().filter((p) => !linked.has(p.id));
  });
  /** A link started from another host name could not come back to this session. */
  readonly linkBlocked = computed(() => this.auth.ssoOtherOrigin() && this.unlinked().length > 0);
  readonly linkable = computed(() => (this.auth.ssoOtherOrigin() ? [] : this.unlinked()));
  readonly passkeys = signal<Passkey[]>([]);
  readonly renaming = signal<{ id: Passkey['id']; name: string } | null>(null);
  readonly addingPasskey = signal(false);
  readonly passkeyPassword = signal('');
  /** Adding one asks for the password first, on an account that has one. */
  readonly confirmingPasskey = signal(false);
  readonly passkeyMode = this.auth.passkeyMode;
  private readonly renameInput = viewChild<ElementRef<HTMLInputElement>>('renameInput');
  private readonly focusRename = effect(() => this.renameInput()?.nativeElement.focus());
  readonly showPasskeys = computed(() => !this.tv.isTv() && (this.passkeys().length > 0 || this.auth.passkeysEnabled()));
  readonly lastMethod = computed(() => this.identities().length === 1 && !this.hasPassword());

  async ngOnInit() {
    void this.loadSessions();
    await this.auth.oidcInfo();
    await this.loadIdentities();
    await this.loadPasskeys();
  }

  private async loadPasskeys() {
    try {
      this.passkeys.set(await this.passkeysApi.list());
    } catch {
      this.passkeys.set([]);
    }
  }

  private async loadIdentities() {
    try {
      const res = await this.oidcApi.identities();
      this.identities.set(res.identities);
      this.hasPassword.set(res.hasPassword);
    } catch {
      this.identities.set([]);
    }
  }

  async link(providerId: number) {
    this.linking.set(providerId);
    try {
      await this.auth.oidcSignIn(providerId, { link: true, currentPassword: this.linkPassword() });
    } catch (err) {
      this.failedSensitive(err);
    } finally {
      this.linking.set(null);
    }
  }

  /** A recent-sign-in refusal offers the sign-in again, then comes back here. */
  private failedSensitive(err: unknown) {
    const message = passwordErrorMessage(err, this.translate);
    if (err instanceof HttpErrorResponse && err.status === 403 && err.error?.message === RECENT_SIGN_IN) {
      this.toast.info(message, 8000, {
        label: this.translate.instant('account.sign_in_again'),
        run: () => {
          this.auth.returnAfterSignIn('/settings/security');
          void this.auth.logout({ keepDownloads: true });
        },
      });
    } else {
      this.toast.error(message);
    }
  }

  closePasskeyForm() {
    this.passkeyPassword.set('');
    this.confirmingPasskey.set(false);
  }

  async addPasskey() {
    this.addingPasskey.set(true);
    try {
      if (await this.auth.passkeyRegister(this.passkeyPassword())) {
        this.closePasskeyForm();
        this.toast.success(this.translate.instant('passkey.added'));
        await this.loadPasskeys();
      }
    } catch (err) {
      if (isPasskeyCancel(err)) return;
      if (err instanceof HttpErrorResponse) this.failedSensitive(err);
      else this.toast.error(this.translate.instant('passkey.failed'));
    } finally {
      this.addingPasskey.set(false);
    }
  }

  async renamePasskey() {
    const r = this.renaming();
    if (!r?.name.trim()) return;
    try {
      await this.passkeysApi.rename(r.id, r.name.trim());
      this.renaming.set(null);
      await this.loadPasskeys();
    } catch {
      // handled by global error interceptor
    }
  }

  async removePasskey(p: Passkey) {
    const ok = await this.confirmation.confirm({
      title: this.translate.instant('passkey.delete_title'),
      message: this.translate.instant('passkey.delete_message', { name: p.name }),
      confirmLabel: this.translate.instant('common.delete'),
      variant: 'danger',
    });
    if (!ok) return;
    try {
      await this.passkeysApi.remove(p.id);
      await this.loadPasskeys();
    } catch {
      // handled by global error interceptor
    }
  }

  async unlink(providerId: number) {
    try {
      await this.oidcApi.unlink(providerId);
      await this.loadIdentities();
    } catch {
      // handled by global error interceptor
    }
  }

  private async loadSessions(): Promise<void> {
    try {
      this.sessions.set(await this.sessionsApi.list());
    } catch {
      // The interceptor surfaces the error; an empty list would read as "no device".
    }
  }

  toggleEmailForm() {
    this.formEmail.set(this.email());
    this.emailPassword.set('');
    this.editingEmail.update((open) => !open);
  }

  async saveEmail() {
    const user = this.auth.user();
    if (!user) return;
    this.savingEmail.set(true);
    try {
      await this.api.update(
        user.id,
        { email: this.formEmail().trim() || null, currentPassword: this.emailPassword() || undefined },
        { skipErrorToast: true },
      );
      await this.auth.refreshUser();
      this.toggleEmailForm();
      this.toast.success(this.translate.instant('account.email_saved'));
    } catch (err) {
      this.failedSensitive(err);
    } finally {
      this.savingEmail.set(false);
    }
  }

  /** Nothing typed survives a close. */
  togglePasswordForm() {
    this.formCurrentPassword.set('');
    this.formPassword.set('');
    this.formPasswordConfirm.set('');
    this.editingPassword.update((open) => !open);
  }

  async save() {
    const user = this.auth.user();
    if (!user || !this.formPassword() || this.mismatch()) return;

    this.saving.set(true);
    try {
      await this.api.update(
        user.id,
        { password: this.formPassword(), currentPassword: this.formCurrentPassword() || undefined },
        { skipErrorToast: true },
      );
      this.togglePasswordForm();
      this.toast.success(this.translate.instant('account.save_success'));
      void this.loadSessions();
      void this.loadIdentities();
    } catch (err) {
      this.failedSensitive(err);
    } finally {
      this.saving.set(false);
    }
  }

  deviceLabel(session: AuthSession): string {
    const label = parseDeviceLabel(session.userAgent);
    return label
      ? this.translate.instant(label.key, label.params)
      : this.translate.instant('account.sessions.unknown_device');
  }

  async revoke(session: AuthSession): Promise<void> {
    const ok = await this.confirmation.confirm({
      title: this.translate.instant('account.sessions.revoke_title'),
      message: this.translate.instant('account.sessions.revoke_message'),
      confirmLabel: this.translate.instant('account.sessions.revoke'),
      variant: 'danger',
    });
    if (!ok) return;
    try {
      await this.sessionsApi.revoke(session.id);
      this.sessions.update((l) => l.filter((s) => s.id !== session.id));
      this.toast.success(this.translate.instant('account.sessions.revoked'));
    } catch {
      // Errors are surfaced by the global HTTP interceptor.
    }
  }
}
