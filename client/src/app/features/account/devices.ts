import { Component, OnInit, computed, inject, signal } from '@angular/core';
import { DatePipe } from '@angular/common';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { ApiKeyScopesComponent } from './api-key-scopes';
import { scopeLabel } from '../../core/permissions';
import { ModalComponent } from '../../shared/components/modal';
import { ModalHeaderComponent } from '../../shared/components/modal-header';
import { ModalFooterComponent } from '../../shared/components/modal-footer';
import { InputFieldComponent } from '../../shared/components/forms/input-field/input-field';
import { SelectFieldComponent } from '../../shared/components/forms/select-field/select-field';
import {
  DeviceToken,
  DeviceTokenKind,
  DeviceTokensApiService,
  IssuedDeviceToken,
} from '../../core/services/api/device-tokens-api.service';
import { ConfirmationService } from '../../core/services/confirmation.service';
import { ServerConfigService } from '../../core/services/server-config.service';
import { SERVER_SINCE, ServerVersionService } from '../../core/services/server-version.service';
import { ToastService } from '../../core/services/toast.service';

/** Expiry choices of an API key, in days; `keep` leaves an edited key as it is. */
export const EXPIRY_CHOICES = ['never', '30', '90', '365'] as const;
export type ExpiryChoice = (typeof EXPIRY_CHOICES)[number] | 'keep';

function expiryIso(choice: ExpiryChoice): string | null {
  if (choice === 'never' || choice === 'keep') return null;
  return new Date(Date.now() + Number(choice) * 86_400_000).toISOString();
}

/** Tokens for e-readers, reading apps and external services; the plaintext is shown once, at creation or renewal. */
@Component({
  selector: 'app-account-devices',
  imports: [
    DatePipe,
    TranslatePipe,
    InputFieldComponent,
    SelectFieldComponent,
    ApiKeyScopesComponent,
    ModalComponent,
    ModalHeaderComponent,
    ModalFooterComponent,
  ],
  templateUrl: './devices.html',
})
export class AccountDevicesComponent implements OnInit {
  private readonly api = inject(DeviceTokensApiService);
  private readonly confirmation = inject(ConfirmationService);
  private readonly toast = inject(ToastService);
  private readonly serverConfig = inject(ServerConfigService);
  private readonly translate = inject(TranslateService);
  private readonly serverVersion = inject(ServerVersionService);

  readonly kinds = computed<DeviceTokenKind[]>(() => [
    'opds',
    'kosync',
    'kobo',
    'subsonic',
    ...(this.serverVersion.supports(SERVER_SINCE.absApi) ? (['abs'] as const) : []),
    ...(this.serverVersion.supports(SERVER_SINCE.apiKeys) ? (['api'] as const) : []),
  ]);
  readonly expiryChoices = EXPIRY_CHOICES;
  readonly devices = signal<DeviceToken[]>([]);
  readonly issued = signal<IssuedDeviceToken | null>(null);
  readonly name = signal('');
  readonly kind = signal<DeviceTokenKind>('opds');
  readonly busy = signal(false);
  readonly scopes = signal<string[]>([]);
  readonly expiry = signal<ExpiryChoice>('never');
  readonly editing = signal<DeviceToken | null>(null);
  readonly editName = signal('');
  readonly editScopes = signal<string[]>([]);
  readonly editExpiry = signal<ExpiryChoice>('keep');

  ngOnInit(): void {
    void this.load();
  }

  private async load(): Promise<void> {
    try {
      this.devices.set(await this.api.list());
    } catch {
      // The interceptor surfaces the error; an empty list would read as "no device".
    }
  }

  async create(): Promise<void> {
    const name = this.name().trim();
    const isApi = this.kind() === 'api';
    if (!name || this.busy() || (isApi && !this.scopes().length)) return;
    this.busy.set(true);
    try {
      this.issued.set(
        isApi
          ? await this.api.create(name, 'api', { scopes: this.scopes(), expiresAt: expiryIso(this.expiry()) })
          : await this.api.create(name, this.kind()),
      );
      this.name.set('');
      this.scopes.set([]);
      this.expiry.set('never');
      await this.load();
    } catch {
      // Errors are surfaced by the global HTTP interceptor.
    } finally {
      this.busy.set(false);
    }
  }

  openEdit(device: DeviceToken): void {
    this.editName.set(this.translate.instant(device.name));
    this.editScopes.set(device.scopes ?? []);
    this.editExpiry.set('keep');
    this.editing.set(device);
  }

  async saveEdit(): Promise<void> {
    const device = this.editing();
    const name = this.editName().trim();
    if (!device || !name || !this.editScopes().length || this.busy()) return;
    this.busy.set(true);
    try {
      const body: Parameters<DeviceTokensApiService['update']>[1] = { name };
      const before = device.scopes ?? [];
      const after = this.editScopes();
      if (after.length !== before.length || after.some((s) => !before.includes(s))) body.scopes = after;
      if (this.editExpiry() !== 'keep') body.expiresAt = expiryIso(this.editExpiry());
      await this.api.update(device.id, body);
      this.editing.set(null);
      this.toast.success(this.translate.instant('device_tokens.saved'));
      await this.load();
    } catch {
      // Errors are surfaced by the global HTTP interceptor.
    } finally {
      this.busy.set(false);
    }
  }

  expired(device: DeviceToken): boolean {
    return !!device.expiresAt && Date.parse(device.expiresAt) <= Date.now();
  }

  scopeLabels(device: DeviceToken): string {
    return (device.scopes ?? []).map((s) => scopeLabel(this.translate, s)).join(', ');
  }

  /** A ready request against the version route, which any valid key may call. */
  curlExample(token: string): string {
    const url = new URL(this.serverConfig.resolveUrl('/api/system/version'), location.origin).href;
    return `curl -H "X-Api-Key: ${token}" ${url}`;
  }

  async renew(device: DeviceToken): Promise<void> {
    const ok = await this.confirmation.confirm({
      title: this.translate.instant('device_tokens.renew_title'),
      message: this.translate.instant('device_tokens.renew_message'),
      confirmLabel: this.translate.instant('device_tokens.renew'),
      variant: 'warning',
    });
    if (!ok) return;
    try {
      this.issued.set(await this.api.renew(device.id));
      this.toast.success(this.translate.instant('device_tokens.renewed'));
      await this.load();
    } catch {
      // Errors are surfaced by the global HTTP interceptor.
    }
  }

  async revoke(device: DeviceToken): Promise<void> {
    const ok = await this.confirmation.confirm({
      title: this.translate.instant('device_tokens.revoke_title'),
      message: this.translate.instant('device_tokens.revoke_message'),
      confirmLabel: this.translate.instant('device_tokens.revoke'),
      variant: 'danger',
    });
    if (!ok) return;
    try {
      await this.api.revoke(device.id);
      if (this.issued()?.id === device.id) this.issued.set(null);
      this.devices.update((l) => l.filter((d) => d.id !== device.id));
      this.toast.success(this.translate.instant('device_tokens.revoked'));
    } catch {
      // Errors are surfaced by the global HTTP interceptor.
    }
  }

  /** The line to put in `.kobo/Kobo/Kobo eReader.conf`. */
  koboEndpoint(token: string): string {
    return `api_endpoint=${new URL(this.serverConfig.resolveUrl(`/kobo/${token}`), location.origin).href}`;
  }

  /** The address a music app is given: the origin, with no path. */
  subsonicServer(): string {
    return new URL(this.serverConfig.resolveUrl('/'), location.origin).origin;
  }

  /** The address an Audiobookshelf app is given: the origin and the `/abs` base path. */
  absServer(): string {
    return `${this.subsonicServer()}/abs`;
  }

  /** Whether the server serves `/abs`, which gates the audiobook section. */
  readonly absSupported = computed(() => this.serverVersion.supports(SERVER_SINCE.absApi));

  /** One click: an app password named after the app, shown once like any new token. */
  async createAbsPassword(): Promise<void> {
    if (this.busy()) return;
    this.busy.set(true);
    try {
      this.issued.set(await this.api.create(this.translate.instant('device_tokens.abs_default_name'), 'abs'));
      await this.load();
    } catch {
      // Errors are surfaced by the global HTTP interceptor.
    } finally {
      this.busy.set(false);
    }
  }

  /** Plain-HTTP origins have no clipboard API. */
  readonly canCopy = !!navigator.clipboard;

  async copy(token: string): Promise<void> {
    try {
      await navigator.clipboard.writeText(token);
      this.toast.success(this.translate.instant('device_tokens.copied'));
    } catch {
      // Clipboard denied: the token stays readable on screen.
    }
  }
}
