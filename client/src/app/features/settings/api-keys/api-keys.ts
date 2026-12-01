import { Component, OnInit, WritableSignal, computed, inject, signal } from '@angular/core';
import { DatePipe, NgTemplateOutlet } from '@angular/common';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { ApiKeyScopesComponent } from './api-key-scopes';
import { FULL_ACCESS, scopeLabel } from '../../../core/permissions';
import { parsePluginGrant } from '../../../core/utils/plugin-grant';
import { ModalComponent } from '../../../shared/components/modal';
import { ModalHeaderComponent } from '../../../shared/components/modal-header';
import { ModalFooterComponent } from '../../../shared/components/modal-footer';
import { InputFieldComponent } from '../../../shared/components/forms/input-field/input-field';
import { SelectFieldComponent } from '../../../shared/components/forms/select-field/select-field';
import { ApiKey, ApiKeysApiService, IssuedApiKey } from '../../../core/services/api/api-keys-api.service';
import { LibrariesApiService, Library } from '../../../core/services/api/libraries-api.service';
import { RolesApiService } from '../../../core/services/api/roles-api.service';
import { ConfirmationService } from '../../../core/services/confirmation.service';
import { ServerConfigService } from '../../../core/services/server-config.service';
import { ToastService } from '../../../core/services/toast.service';

/** Expiry choices of an API key, in days; `keep` leaves an edited key as it is. */
export const EXPIRY_CHOICES = ['never', '30', '90', '365'] as const;
export type ExpiryChoice = (typeof EXPIRY_CHOICES)[number] | 'keep';

export function expiryIso(choice: ExpiryChoice): string | null {
  if (choice === 'never' || choice === 'keep') return null;
  return new Date(Date.now() + Number(choice) * 86_400_000).toISOString();
}

const sameSet = <T>(a: T[], b: T[]) => a.length === b.length && a.every((x) => b.includes(x));

/** System-wide API keys of external services; the plaintext is shown once, at creation or renewal. */
@Component({
  selector: 'app-api-keys-settings',
  imports: [
    DatePipe,
    NgTemplateOutlet,
    TranslatePipe,
    InputFieldComponent,
    SelectFieldComponent,
    ApiKeyScopesComponent,
    ModalComponent,
    ModalHeaderComponent,
    ModalFooterComponent,
  ],
  templateUrl: './api-keys.html',
})
export class ApiKeysSettingsComponent implements OnInit {
  private readonly api = inject(ApiKeysApiService);
  private readonly librariesApi = inject(LibrariesApiService);
  private readonly rolesApi = inject(RolesApiService);
  private readonly confirmation = inject(ConfirmationService);
  private readonly toast = inject(ToastService);
  private readonly serverConfig = inject(ServerConfigService);
  private readonly translate = inject(TranslateService);

  readonly expiryChoices = EXPIRY_CHOICES;
  readonly keys = signal<ApiKey[]>([]);
  readonly libraries = signal<Library[]>([]);
  readonly pluginGrants = signal<string[]>([]);
  readonly issued = signal<IssuedApiKey | null>(null);
  readonly busy = signal(false);
  readonly creating = signal(false);

  readonly name = signal('');
  readonly scopes = signal<string[]>([]);
  readonly libraryIds = signal<number[]>([]);
  readonly expiry = signal<ExpiryChoice>('never');

  readonly editing = signal<ApiKey | null>(null);
  readonly editName = signal('');
  readonly editScopes = signal<string[]>([]);
  readonly editLibraryIds = signal<number[]>([]);
  readonly editExpiry = signal<ExpiryChoice>('keep');

  private readonly libraryNames = computed(() => new Map(this.libraries().map((l) => [l.id, l.name])));

  /** Plain-HTTP origins have no clipboard API. */
  readonly canCopy = !!navigator.clipboard;

  ngOnInit(): void {
    void this.load();
    this.librariesApi.list().then((l) => this.libraries.set(l)).catch(() => undefined);
    this.rolesApi
      .getPermissions()
      .then((p) => this.pluginGrants.set(p.filter((g) => parsePluginGrant(g))))
      .catch(() => undefined);
  }

  private async load(): Promise<void> {
    try {
      this.keys.set(await this.api.list());
    } catch {
      // The interceptor surfaces the error; an empty list would read as "no key".
    }
  }

  async create(): Promise<void> {
    const name = this.name().trim();
    if (!name || !this.scopes().length || this.busy()) return;
    this.busy.set(true);
    try {
      this.issued.set(
        await this.api.create({
          name,
          scopes: this.scopes(),
          libraryIds: this.libraryIds(),
          expiresAt: expiryIso(this.expiry()),
        }),
      );
      this.creating.set(false);
      this.name.set('');
      this.scopes.set([]);
      this.libraryIds.set([]);
      this.expiry.set('never');
      await this.load();
    } catch {
      // Errors are surfaced by the global HTTP interceptor.
    } finally {
      this.busy.set(false);
    }
  }

  toggleLibrary(selected: WritableSignal<number[]>, id: number): void {
    selected.update((s) => (s.includes(id) ? s.filter((x) => x !== id) : [...s, id]));
  }

  openEdit(key: ApiKey): void {
    this.editName.set(key.name);
    this.editScopes.set(key.scopes);
    this.editLibraryIds.set(key.libraryIds);
    this.editExpiry.set('keep');
    this.editing.set(key);
  }

  async saveEdit(): Promise<void> {
    const key = this.editing();
    const name = this.editName().trim();
    if (!key || !name || !this.editScopes().length || this.busy()) return;
    const body: Parameters<ApiKeysApiService['update']>[1] = {};
    if (name !== key.name) body.name = name;
    if (!sameSet(this.editScopes(), key.scopes)) body.scopes = this.editScopes();
    if (!sameSet(this.editLibraryIds(), key.libraryIds)) body.libraryIds = this.editLibraryIds();
    if (this.editExpiry() !== 'keep') body.expiresAt = expiryIso(this.editExpiry());
    this.busy.set(true);
    try {
      if (Object.keys(body).length) await this.api.update(key.id, body);
      this.editing.set(null);
      this.toast.success(this.translate.instant('settings.api_keys.saved'));
      await this.load();
    } catch {
      // Errors are surfaced by the global HTTP interceptor.
    } finally {
      this.busy.set(false);
    }
  }

  expired(key: ApiKey): boolean {
    return !!key.expiresAt && Date.parse(key.expiresAt) <= Date.now();
  }

  scopeLabels(key: ApiKey): string {
    const full = () => this.translate.instant('settings.api_keys.scope_full');
    return key.scopes.map((s) => (s === FULL_ACCESS ? full() : scopeLabel(this.translate, s))).join(', ');
  }

  libraryLabels(key: ApiKey): string {
    const names = this.libraryNames();
    return key.libraryIds.map((id) => names.get(id) ?? `#${id}`).join(', ');
  }

  /** A ready request against the version route, which any valid key may call. */
  curlExample(token: string): string {
    const url = new URL(this.serverConfig.resolveUrl('/api/system/version'), location.origin).href;
    return `curl -H "X-Api-Key: ${token}" ${url}`;
  }

  async renew(key: ApiKey): Promise<void> {
    const ok = await this.confirmation.confirm({
      title: this.translate.instant('settings.api_keys.renew_title'),
      message: [
        this.translate.instant('settings.api_keys.renew_message'),
        ...(this.expired(key) ? [this.translate.instant('settings.api_keys.renew_expired')] : []),
      ].join(' '),
      confirmLabel: this.translate.instant('settings.api_keys.renew'),
      variant: 'warning',
    });
    if (!ok) return;
    try {
      this.issued.set(await this.api.renew(key.id));
      this.toast.success(this.translate.instant('settings.api_keys.renewed'));
      await this.load();
    } catch {
      // Errors are surfaced by the global HTTP interceptor.
    }
  }

  async revoke(key: ApiKey): Promise<void> {
    const ok = await this.confirmation.confirm({
      title: this.translate.instant('settings.api_keys.revoke_title'),
      message: this.translate.instant('settings.api_keys.revoke_message', { name: key.name }),
      confirmLabel: this.translate.instant('settings.api_keys.revoke'),
      variant: 'danger',
    });
    if (!ok) return;
    try {
      await this.api.revoke(key.id);
      if (this.issued()?.id === key.id) this.issued.set(null);
      this.keys.update((l) => l.filter((k) => k.id !== key.id));
      this.toast.success(this.translate.instant('settings.api_keys.revoked'));
    } catch {
      // Errors are surfaced by the global HTTP interceptor.
    }
  }

  async copy(text: string): Promise<void> {
    try {
      await navigator.clipboard.writeText(text);
      this.toast.success(this.translate.instant('common.copied'));
    } catch {
      // Clipboard denied: the token stays readable on screen.
    }
  }
}
