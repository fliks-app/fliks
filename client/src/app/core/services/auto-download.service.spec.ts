import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { Subject } from 'rxjs';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { AutoDownloadService } from './auto-download.service';
import { AuthService } from './auth.service';
import { TvService } from './tv.service';
import { AppResumeService } from './app-resume.service';
import { DownloadManagerService } from './download-manager.service';
import { DownloadCacheService } from './download-cache.service';
import { DownloadSettingsService } from './download-settings.service';
import { FinishedDownloadsService } from './finished-downloads.service';
import { StorageScopeService } from './storage-scope.service';
import { MediaService } from './api/media.service';
import { StreamingApiService } from './api/streaming-api.service';
import { PlaylistsApiService } from './api/playlists-api.service';

vi.mock('@capacitor/core', () => ({
  Capacitor: { isNativePlatform: () => true, getPlatform: () => 'android', isPluginAvailable: () => false, convertFileSrc: (s: string) => s },
  registerPlugin: () => ({}),
  WebPlugin: class {},
}));

describe('AutoDownloadService.reconcile', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('downloads nothing once the account changed while the playlists were read', async () => {
    let account = 'srv::1';
    const createMany = vi.fn(async () => ({ started: 0, failed: 0, skipped: 0 }));
    const none = async () => undefined;
    const items = vi.fn(async () => {
      account = 'srv::2';
      return [];
    });
    TestBed.configureTestingModule({
      providers: [
        { provide: TvService, useValue: { isTv: () => false } },
        { provide: AuthService, useValue: { isAuthenticated: () => account === 'srv::1' } },
        { provide: AppResumeService, useValue: { resume$: new Subject() } },
        { provide: DownloadManagerService, useValue: { createMany, recoveredAt: signal(0) } },
        { provide: DownloadCacheService, useValue: { load: () => [] } },
        { provide: DownloadSettingsService, useValue: { autoNextVolume: () => false, defaultQuality: () => '' } },
        { provide: FinishedDownloadsService, useValue: { removeFinishedBooks: none, removeWatchedAuto: none } },
        { provide: StorageScopeService, useValue: { scope: () => account, suffix: () => account } },
        { provide: MediaService, useValue: {} },
        { provide: StreamingApiService, useValue: {} },
        { provide: PlaylistsApiService, useValue: { list: async () => [{ id: 3, role: 'owner' }], items } },
      ],
    });
    const service = TestBed.inject(AutoDownloadService);
    service.setAutoDownload(3, true);
    await service.reconcile();
    expect(items).toHaveBeenCalled();
    expect(createMany).not.toHaveBeenCalled();
  });
});
