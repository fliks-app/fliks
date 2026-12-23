import { Component, computed, inject, signal } from '@angular/core';
import { TvSelectDirective } from '../../../shared/directives/tv-select.directive';
import { FormsModule } from '@angular/forms';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { ToastService } from '../../../core/services/toast.service';
import { DownloadManagerService } from '../../../core/services/download-manager.service';
import { DownloadCacheService } from '../../../core/services/download-cache.service';
import { ConfirmationService } from '../../../core/services/confirmation.service';
import { ServerCacheService } from '../../../core/services/server-cache.service';
import {
  DEFAULT_QUALITY_CHOICES,
  DownloadSettingsService,
  MAX_CONCURRENT_CHOICES,
} from '../../../core/services/download-settings.service';
import { VIDEO_TRANSPORT } from '../../../core/services/download-transport/video-transport';
import { Capacitor } from '@capacitor/core';
import { AutoDownloadService } from '../../../core/services/auto-download.service';
import { DownloadRulesComponent } from '../../../shared/components/download-rules/download-rules';
import { DeviceService } from '../../../core/services/device.service';

@Component({
  selector: 'app-storage-settings',
  imports: [TvSelectDirective, FormsModule, TranslatePipe, DownloadRulesComponent],
  templateUrl: './storage-settings.html',
})
export class StorageSettingsPageComponent {
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);
  private readonly dlManager = inject(DownloadManagerService);
  private readonly dlCache = inject(DownloadCacheService);
  private readonly confirmation = inject(ConfirmationService);
  private readonly serverCache = inject(ServerCacheService);
  private readonly downloadSettings = inject(DownloadSettingsService);
  private readonly device = inject(DeviceService);
  readonly autoDownload = inject(AutoDownloadService);

  /** The desktop shell downloads through its own service, which this cap does
   *  not reach — don't offer a control that wouldn't do anything there. */
  readonly showConcurrency = !this.device.isDesktopNative();
  readonly concurrencyChoices = MAX_CONCURRENT_CHOICES;
  readonly maxConcurrent = this.downloadSettings.maxConcurrent;
  private readonly keepsOriginal = inject(VIDEO_TRANSPORT).keepsOriginal;
  /** Where the file is not kept, "original" means the same as best: not offered, shown as best. */
  readonly qualityChoices = DEFAULT_QUALITY_CHOICES.filter((c) => c !== 'original' || this.keepsOriginal);
  readonly defaultQuality = computed(() => {
    const quality = this.downloadSettings.defaultQuality();
    return quality === 'original' && !this.keepsOriginal ? '' : quality;
  });
  readonly wifiOnly = this.downloadSettings.wifiOnly;
  readonly autoNextVolume = this.downloadSettings.autoNextVolume;
  readonly autoDeleteBooks = this.downloadSettings.autoDeleteBooks;
  readonly showWifiOnly = Capacitor.isNativePlatform();

  onDefaultQualityChange(value: string) {
    this.downloadSettings.setDefaultQuality(value);
  }

  onWifiOnlyChange(value: boolean) {
    this.downloadSettings.setWifiOnly(value);
  }

  onAutoNextVolumeChange(value: boolean) {
    this.downloadSettings.setAutoNextVolume(value);
    void this.autoDownload.reconcile('settings');
  }

  onAutoDeleteBooksChange(value: boolean) {
    this.downloadSettings.setAutoDeleteBooks(value);
    void this.autoDownload.reconcile('settings');
  }

  onMaxConcurrentChange(value: number) {
    this.downloadSettings.setMaxConcurrent(value);
  }

  readonly clearing = signal(false);
  readonly deleting = signal(false);

  async clearCache() {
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

  async deleteAllDownloads() {
    const confirmed = await this.confirmation.confirm({
      title: this.translate.instant('common.confirm'),
      message: this.translate.instant('storage_settings.delete_downloads_confirm'),
      confirmLabel: this.translate.instant('common.delete'),
      variant: 'danger',
    });
    if (!confirmed) return;

    this.deleting.set(true);
    try {
      const tasks = this.dlCache.load();
      for (const task of tasks) {
        await this.dlManager.deleteDownload(task);
      }
      this.toast.success(this.translate.instant('storage_settings.downloads_deleted'));
    } catch {
      this.toast.error(this.translate.instant('common.error'));
    } finally {
      this.deleting.set(false);
    }
  }
}
