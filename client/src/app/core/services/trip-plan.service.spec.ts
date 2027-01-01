import { TestBed } from '@angular/core/testing';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { TripPlanService, type TripPool } from './trip-plan.service';
import { MediaService } from './api/media.service';
import { AccountStreamingApi, StreamingApiService } from './api/streaming-api.service';
import { DownloadCacheService } from './download-cache.service';
import { DownloadManagerService } from './download-manager.service';
import { DownloadNotificationService } from './download-notification.service';
import { DownloadSettingsService } from './download-settings.service';
import type { TripCandidate } from './trip-plan';

const film = { mediaFileId: 1, mediaId: 1, title: 'T', posterUrl: null, type: 'movie', secondsLeft: 60, onDevice: false } as TripCandidate;

describe('TripPlanService.plan', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('keeps a title, without a size, when asking for it fails', async () => {
    TestBed.configureTestingModule({
      providers: [
        { provide: AccountStreamingApi, useExisting: StreamingApiService },
      { provide: StreamingApiService, useValue: { getDownloadQualities: () => Promise.reject(new Error('502')) } },
        { provide: DownloadSettingsService, useValue: { defaultQuality: () => '' } },
        { provide: MediaService, useValue: {} },
        { provide: DownloadCacheService, useValue: {} },
        { provide: DownloadManagerService, useValue: { wantsFile: () => false } },
        { provide: DownloadNotificationService, useValue: {} },
      ],
    });
    const pool: TripPool = { started: [film], series: [], freeBytes: null, budgetBytes: Infinity, sizes: new Map() };
    const plan = await TestBed.inject(TripPlanService).plan(pool, 3600);
    expect(plan.picks).toEqual([{ ...film, bytes: null }]);
  });

  it('gives no size to a title downloaded as its original file', async () => {
    const getDownloadQualities = vi.fn(async () => [{ key: '1080p', estimatedSize: 9 }]);
    TestBed.configureTestingModule({
      providers: [
        { provide: AccountStreamingApi, useExisting: StreamingApiService },
      { provide: StreamingApiService, useValue: { getDownloadQualities } },
        { provide: DownloadSettingsService, useValue: { defaultQuality: () => 'original' } },
        { provide: MediaService, useValue: {} },
        { provide: DownloadCacheService, useValue: {} },
        { provide: DownloadManagerService, useValue: { wantsFile: () => true } },
        { provide: DownloadNotificationService, useValue: {} },
      ],
    });
    const pool: TripPool = { started: [film], series: [], freeBytes: null, budgetBytes: Infinity, sizes: new Map() };
    const plan = await TestBed.inject(TripPlanService).plan(pool, 3600);
    expect(plan.picks).toEqual([{ ...film, bytes: null }]);
    expect(getDownloadQualities).not.toHaveBeenCalled();
  });
});
