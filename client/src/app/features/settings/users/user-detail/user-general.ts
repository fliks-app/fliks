import {
  Component,
  computed,
  signal,
  inject,
  OnInit,
} from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TvSelectDirective } from '../../../../shared/directives/tv-select.directive';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import {
  UsersApiService,
  UpdateUserBody,
  UserRow,
  passwordErrorMessage,
} from '../../../../core/services/api/users-api.service';
import {
  LibrariesApiService,
  Library,
} from '../../../../core/services/api/libraries-api.service';
import { Passkey, PasskeysApiService } from '../../../../core/services/api/passkeys-api.service';
import { OidcApiService } from '../../../../core/services/api/oidc-api.service';
import { LimitsFieldsComponent } from '../../limits/limits-fields';
import { LimitKey, UserLimits } from '../../../../core/services/api/roles-api.service';
import { UserDetailState } from './user-detail.state';
import { AuthService } from '../../../../core/services/auth.service';
import { ToastService } from '../../../../core/services/toast.service';
import { ConfirmationService } from '../../../../core/services/confirmation.service';
import { LucideIconComponent } from '../../../../shared/components/lucide-icon';
import { SERVER_SINCE, ServerVersionService } from '../../../../core/services/server-version.service';
import type { MediaType } from '../../../../core/enums/media-type.enum';
import { KIND_REGISTRY, MEDIA_KINDS } from '../../../../core/media-kinds';

type QuotaKey = `${MediaType}QuotaLimit` | 'quotaPeriodDays';
const KIND_QUOTAS = MEDIA_KINDS.map((k) => ({ key: `${k}QuotaLimit` as const, label: KIND_REGISTRY[k].requestLabelKey }));
const QUOTA_KEYS: QuotaKey[] = [...KIND_QUOTAS.map((q) => q.key), 'quotaPeriodDays'];

function quotasOf(user: UserRow): Record<QuotaKey, number> {
  const q = Object.fromEntries(KIND_QUOTAS.map(({ key }) => [key, user[key] ?? 0]));
  return { ...q, quotaPeriodDays: user.quotaPeriodDays ?? 7 } as Record<QuotaKey, number>;
}

@Component({
  selector: 'app-user-general',
  imports: [TvSelectDirective, FormsModule, TranslatePipe, LucideIconComponent, LimitsFieldsComponent],
  templateUrl: './user-general.html',
})
export class UserGeneralComponent implements OnInit {
  private readonly api = inject(UsersApiService);
  private readonly oidcApi = inject(OidcApiService);
  private readonly passkeysApi = inject(PasskeysApiService);
  readonly passkeys = signal<Passkey[]>([]);
  private readonly librariesApi = inject(LibrariesApiService);
  private readonly translate = inject(TranslateService);
  readonly state = inject(UserDetailState);
  private readonly toast = inject(ToastService);
  /** Changing a role grants its permissions, so the server keeps it behind `roles.manage`. */
  private readonly auth = inject(AuthService);
  private readonly confirmation = inject(ConfirmationService);
  readonly canAssignRole = this.auth.hasPermission('roles.manage');
  private readonly versions = inject(ServerVersionService);
  readonly whatsNew = computed(() => this.versions.supports(SERVER_SINCE.whatsNew));
  /** Changing one's own password or e-mail proves the current one; an admin resetting another user's does not. */
  readonly isSelf = computed(() => this.state.user()?.id === this.auth.user()?.id);
  /** Not on one's own page, and only an admin signs out an admin. */
  readonly canSignOutEverywhere = computed(
    () => !this.isSelf() && (!this.state.user()?.isAdmin || !!this.auth.user()?.isAdmin),
  );

  readonly saving = signal(false);
  /** Name of the provider that sets role, admin and libraries from groups, else null. */
  readonly managedBy = computed(() => {
    const user = this.state.user();
    if (user?.accessManagedBy == null) return null;
    return user.identities?.find((i) => i.providerId === user.accessManagedBy)?.name ?? '';
  });


  readonly formUsername = signal('');
  readonly formCurrentPassword = signal('');
  readonly formPassword = signal('');
  readonly formEmail = signal('');
  readonly formRoleId = signal<number | null>(null);
  readonly formIsAdmin = signal(false);
  readonly formEnabled = signal(true);
  readonly formRequirePasswordChange = signal(false);
  readonly formWhatsNew = signal(true);
  /** A Set for O(1) checkbox toggles; converted to a sorted array on save. */
  readonly formLibraryIds = signal<ReadonlySet<number>>(new Set());
  readonly libraries = signal<Library[]>([]);
  /** Request quotas as typed: a limit counts requests per period, 0 is unlimited. */
  readonly formQuotas = signal<Record<QuotaKey, number>>(quotasOf({} as UserRow));
  protected readonly quotaKinds = KIND_QUOTAS;
  readonly formLimits = signal<UserLimits | null>(null);

  ngOnInit() {
    const user = this.state.user();
    if (user) {
      this.formUsername.set(user.username);
      this.formEmail.set(user.email ?? '');
      this.formRoleId.set(user.roleId);
      this.formIsAdmin.set(user.isAdmin ?? false);
      this.formEnabled.set(user.enabled);
      this.formRequirePasswordChange.set(user.requirePasswordChange ?? false);
      this.formWhatsNew.set(user.whatsNewEnabled ?? true);
      this.formLibraryIds.set(new Set(user.libraryIds ?? []));
      this.formQuotas.set(quotasOf(user));
      this.formLimits.set(user.limits ?? null);
    }
    void this.loadLibraries();
    void this.loadPasskeys();
  }

  private async loadPasskeys() {
    const user = this.state.user();
    if (!user) return;
    try {
      this.passkeys.set(await this.passkeysApi.listForUser(user.id));
    } catch {
      this.passkeys.set([]);
    }
  }

  async removePasskey(p: Passkey) {
    const user = this.state.user();
    if (!user) return;
    const ok = await this.confirmation.confirm({
      title: this.translate.instant('passkey.delete_title'),
      message: this.translate.instant('passkey.delete_message', { name: p.name }),
      confirmLabel: this.translate.instant('common.delete'),
      variant: 'danger',
    });
    if (!ok) return;
    try {
      await this.passkeysApi.removeForUser(user.id, p.id);
      await this.loadPasskeys();
    } catch {
      // handled by global error interceptor
    }
  }

  private async loadLibraries() {
    try {
      this.libraries.set(await this.librariesApi.list());
    } catch {
      // Empty list is acceptable — admin can still save other fields.
    }
  }

  setQuota(key: QuotaKey, value: number | null) {
    const min = key === 'quotaPeriodDays' ? 1 : 0;
    this.formQuotas.update((q) => ({ ...q, [key]: Math.max(min, Math.floor(Number(value ?? min))) }));
  }

  /** Only the quota fields that changed: they need `users.manage`, which a plain edit must not demand. */
  private changedQuotas(user: UserRow): Partial<Record<QuotaKey, number>> {
    const form = this.formQuotas();
    const before = quotasOf(user);
    return Object.fromEntries(QUOTA_KEYS.filter((k) => form[k] !== before[k]).map((k) => [k, form[k]]));
  }

  /** Only the overrides that changed; null sends a key back to the role. */
  private changedLimits(user: UserRow): Partial<UserLimits> | undefined {
    const form = this.formLimits();
    const before = user.limits;
    if (!form || !before) return undefined;
    const keys = (Object.keys(form) as LimitKey[]).filter((k) => form[k] !== before[k]);
    return keys.length ? Object.fromEntries(keys.map((k) => [k, form[k]])) : undefined;
  }

  toggleLibrary(id: number, checked: boolean) {
    const next = new Set(this.formLibraryIds());
    if (checked) next.add(id);
    else next.delete(id);
    this.formLibraryIds.set(next);
  }

  isLibrarySelected(id: number): boolean {
    return this.formLibraryIds().has(id);
  }

  /** Revokes every session of the user. */
  async signOutEverywhere() {
    const user = this.state.user();
    if (!user) return;
    const ok = await this.confirmation.confirm({
      title: this.translate.instant('settings.users.sign_out_everywhere_title'),
      message: this.translate.instant('settings.users.sign_out_everywhere_message', { name: user.username }),
      confirmLabel: this.translate.instant('settings.users.sign_out_everywhere'),
      variant: 'danger',
    });
    if (!ok) return;
    try {
      await this.api.signOutEverywhere(user.id);
      this.toast.success(this.translate.instant('settings.users.signed_out', { name: user.username }));
    } catch {
      // Errors are surfaced by the global HTTP interceptor.
    }
  }

  async unlink(providerId: number) {
    const user = this.state.user();
    if (!user) return;
    try {
      await this.oidcApi.unlinkUser(user.id, providerId);
      // The managed state follows the identity: take the server's view.
      this.state.user.set(await this.api.get(user.id));
    } catch {
      // handled by global error interceptor
    }
  }

  async save() {
    const user = this.state.user();
    if (!user) return;
    this.saving.set(true);
    const managed = this.managedBy() !== null;
    const body: UpdateUserBody = {
      username: this.formUsername().trim() || undefined,
      roleId: this.canAssignRole && !managed ? (this.formRoleId() ?? undefined) : undefined,
      isAdmin: managed ? undefined : this.formIsAdmin(),
      enabled: this.formEnabled(),
      requirePasswordChange: this.formRequirePasswordChange(),
      whatsNewEnabled: this.whatsNew() ? this.formWhatsNew() : undefined,
      libraryIds: managed ? undefined : [...this.formLibraryIds()].sort((a, b) => a - b),
      ...this.changedQuotas(user),
      limits: this.changedLimits(user),
    };
    const email = this.formEmail().trim() || null;
    if (email !== (user.email || null)) body.email = email;
    if (this.formPassword()) body.password = this.formPassword();
    const ownSensitive = this.isSelf() && (!!body.password || body.email !== undefined);
    if (ownSensitive && this.formCurrentPassword()) body.currentPassword = this.formCurrentPassword();
    try {
      const updated = await this.api.update(user.id, body, { skipErrorToast: ownSensitive });
      this.state.user.set(updated);
      this.formLimits.set(updated.limits ?? null);
      this.formCurrentPassword.set('');
      this.formPassword.set('');
      this.toast.success(this.translate.instant('settings.users.save_success'));
    } catch (err) {
      // The interceptor toasts every other failure; a wrong current password reads translated here.
      if (ownSensitive) this.toast.error(passwordErrorMessage(err, this.translate));
    } finally {
      this.saving.set(false);
    }
  }
}
