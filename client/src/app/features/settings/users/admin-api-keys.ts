import { Component, OnInit, inject, signal } from '@angular/core';
import { DatePipe } from '@angular/common';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { AdminApiKey, DeviceTokensApiService } from '../../../core/services/api/device-tokens-api.service';
import { ConfirmationService } from '../../../core/services/confirmation.service';
import { ToastService } from '../../../core/services/toast.service';
import { scopeLabel } from '../../account/api-key-scopes';

/** Every user's API keys, with revocation; shown on the users page to `users.manage`. */
@Component({
  selector: 'app-admin-api-keys',
  imports: [DatePipe, TranslatePipe],
  templateUrl: './admin-api-keys.html',
})
export class AdminApiKeysComponent implements OnInit {
  private readonly api = inject(DeviceTokensApiService);
  private readonly confirmation = inject(ConfirmationService);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);

  readonly keys = signal<AdminApiKey[]>([]);

  ngOnInit(): void {
    void this.load();
  }

  private async load(): Promise<void> {
    try {
      this.keys.set(await this.api.listAllApiKeys());
    } catch {
      // The interceptor surfaces the error; an empty list would read as "no key".
    }
  }

  expired(key: AdminApiKey): boolean {
    return !!key.expiresAt && Date.parse(key.expiresAt) <= Date.now();
  }

  scopeLabels(key: AdminApiKey): string {
    return key.scopes.map((s) => scopeLabel(this.translate, s)).join(', ');
  }

  async revoke(key: AdminApiKey): Promise<void> {
    const ok = await this.confirmation.confirm({
      title: this.translate.instant('device_tokens.admin_revoke_title'),
      message: this.translate.instant('device_tokens.admin_revoke_message', { name: key.name, username: key.owner.username }),
      confirmLabel: this.translate.instant('device_tokens.revoke'),
      variant: 'danger',
    });
    if (!ok) return;
    try {
      await this.api.revokeApiKey(key.id);
      this.keys.update((l) => l.filter((k) => k.id !== key.id));
      this.toast.success(this.translate.instant('device_tokens.revoked'));
    } catch {
      // Errors are surfaced by the global HTTP interceptor.
    }
  }
}
