import { TestBed } from '@angular/core/testing';
import { TranslateService } from '@ngx-translate/core';
import { signal } from '@angular/core';
import { afterEach, describe, expect, it } from 'vitest';
import { StorageSettingsPageComponent } from './storage-settings';
import { ToastService } from '../../../core/services/toast.service';
import { DownloadManagerService } from '../../../core/services/download-manager.service';
import { DownloadCacheService } from '../../../core/services/download-cache.service';
import { ConfirmationService } from '../../../core/services/confirmation.service';
import { ServerCacheService } from '../../../core/services/server-cache.service';
import { DownloadSettingsService } from '../../../core/services/download-settings.service';
import { AutoDownloadService } from '../../../core/services/auto-download.service';
import { DeviceService } from '../../../core/services/device.service';
import { VIDEO_TRANSPORT } from '../../../core/services/download-transport/video-transport';

describe('StorageSettingsPageComponent "original"', () => {
  afterEach(() => TestBed.resetTestingModule());

  it.each([
    [true, 'original', true],
    [false, '', false],
  ])('where the platform keeps the file: %s', (keepsOriginal, shown, offered) => {
    const none = [ToastService, TranslateService, DownloadManagerService, DownloadCacheService, ConfirmationService, ServerCacheService, AutoDownloadService];
    TestBed.configureTestingModule({
      providers: [
        ...none.map((provide) => ({ provide, useValue: {} })),
        { provide: DownloadSettingsService, useValue: { defaultQuality: signal('original') } },
        { provide: DeviceService, useValue: { isDesktopNative: () => keepsOriginal } },
        { provide: VIDEO_TRANSPORT, useValue: { keepsOriginal } },
      ],
    });
    const page = TestBed.runInInjectionContext(() => new StorageSettingsPageComponent());
    expect(page.defaultQuality()).toBe(shown);
    expect(page.qualityChoices.includes('original')).toBe(offered);
  });
});
