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
import { AccountStreamingApi, StreamingApiService } from './api/streaming-api.service';
import { PlaylistsApiService } from './api/playlists-api.service';

vi.mock('@capacitor/core', () => ({
  Capacitor: { isNativePlatform: () => true, getPlatform: () => 'android', isPluginAvailable: () => false, convertFileSrc: (s: string) => s },
  registerPlugin: () => ({}),
  WebPlugin: class {},
}));

describe('AutoDownloadService.reconcile', () => {
  afterEach(() => TestBed.resetTestingModule());

  let account = 'srv::1';
  const createMany = vi.fn(async () => ({ started: 0, failed: 0, skipped: 0 }));
  const items = vi.fn(async () => []);

  function setup(): AutoDownloadService {
    localStorage.clear();
    account = 'srv::1';
    const none = async () => undefined;
    TestBed.configureTestingModule({
      providers: [
        { provide: TvService, useValue: { isTv: () => false } },
        { provide: AuthService, useValue: { isAuthenticated: () => account === 'srv::1' } },
        { provide: AppResumeService, useValue: { resume$: new Subject() } },
        { provide: DownloadManagerService, useValue: { createMany, recoveredAt: signal(0) } },
        { provide: DownloadCacheService, useValue: { load: () => [] } },
        { provide: DownloadSettingsService, useValue: { autoNextVolume: () => false, defaultQuality: () => '' } },
        { provide: FinishedDownloadsService, useValue: { removeFinishedBooks: none, removeWatchedAuto: none } },
        { provide: StorageScopeService, useValue: { scope: () => account, suffix: () => account, canPersist: () => true } },
        { provide: MediaService, useValue: {} },
        { provide: AccountStreamingApi, useExisting: StreamingApiService },
      { provide: StreamingApiService, useValue: {} },
        { provide: PlaylistsApiService, useValue: { list: async () => [{ id: 3, role: 'owner' }], items } },
      ],
    });
    return TestBed.inject(AutoDownloadService);
  }

  it('downloads nothing once the account changed while the playlists were read', async () => {
    const service = setup();
    items.mockImplementationOnce(async () => {
      account = 'srv::2';
      return [];
    });
    service.setAutoDownload(3, true);
    await service.reconcile();
    expect(items).toHaveBeenCalled();
    expect(createMany).not.toHaveBeenCalled();
  });

  it('keeps a playlist switch to the account that set it, and adopts an unscoped one once', () => {
    const service = setup();
    service.setAutoDownload(3, true);
    account = 'srv::2';
    expect(service.isAutoDownload(3)).toBe(false);
    localStorage.setItem('fliks.playlists.autoDownload', '{"4":true}');
    TestBed.tick();
    expect(service.isAutoDownload(4)).toBe(true);
    expect(localStorage.getItem('fliks.playlists.autoDownload')).toBe('');
  });
});
