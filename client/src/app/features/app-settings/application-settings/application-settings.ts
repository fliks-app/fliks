import { Component, computed, inject, signal } from '@angular/core';
import { RouterLink } from '@angular/router';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { UsersApiService } from '../../../core/services/api/users-api.service';
import { AppUpdateService } from '../../../core/services/app-update.service';
import { AuthService } from '../../../core/services/auth.service';
import { DeviceService } from '../../../core/services/device.service';
import { ServerCacheService } from '../../../core/services/server-cache.service';
import { ServerConfigService } from '../../../core/services/server-config.service';
import { SERVER_SINCE, ServerVersionService } from '../../../core/services/server-version.service';
import { ToastService } from '../../../core/services/toast.service';
import { ToggleFieldComponent } from '../../../shared/components/forms/toggle-field/toggle-field';
import { GeneralSettingsPageComponent } from '../general-settings/general-settings';
import { UpdateSettingsPageComponent } from '../update-settings/update-settings';

/** The app itself: its updates, its window, its server and its cache. */
@Component({
  selector: 'app-application-settings',
  imports: [RouterLink, TranslatePipe, ToggleFieldComponent, GeneralSettingsPageComponent, UpdateSettingsPageComponent],
  templateUrl: './application-settings.html',
})
export class ApplicationSettingsPageComponent {
  private readonly api = inject(UsersApiService);
  private readonly auth = inject(AuthService);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);
  private readonly versions = inject(ServerVersionService);
  private readonly update = inject(AppUpdateService);
  private readonly serverCache = inject(ServerCacheService);
  protected readonly device = inject(DeviceService);

  protected readonly selfUpdates = computed(() => this.device.isDesktopNative() || this.update.mode() === 'android');
  protected readonly canChangeServer = inject(ServerConfigService).canChangeServer;
  protected readonly showWhatsNew = computed(() => this.versions.supports(SERVER_SINCE.whatsNew));
  protected readonly whatsNew = signal(this.auth.user()?.whatsNewEnabled ?? true);
  protected readonly clearing = signal(false);

  protected async setWhatsNew(value: boolean): Promise<void> {
    const user = this.auth.user();
    if (!user) return;
    this.whatsNew.set(value);
    try {
      await this.api.update(user.id, { whatsNewEnabled: value });
      this.auth.patchUser({ whatsNewEnabled: value });
      this.toast.success(this.translate.instant('common.saved'));
    } catch {
      this.whatsNew.set(!value);
    }
  }

  protected async clearCache() {
    this.clearing.set(true);
    try {
      await this.serverCache.clearAll();
      this.toast.success(this.translate.instant('storage_settings.cache_cleared'));
    } catch {
      this.toast.error(this.translate.instant('common.error'));
    } finally {
      this.clearing.set(false);
    }
  }
}
