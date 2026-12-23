import { TestBed } from '@angular/core/testing';
import { afterEach, describe, expect, it } from 'vitest';
import { TripPlanService, type TripPool } from './trip-plan.service';
import { MediaService } from './api/media.service';
import { StreamingApiService } from './api/streaming-api.service';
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
        { provide: StreamingApiService, useValue: { getDownloadQualities: () => Promise.reject(new Error('502')) } },
        { provide: DownloadSettingsService, useValue: { defaultQuality: () => '' } },
        { provide: MediaService, useValue: {} },
        { provide: DownloadCacheService, useValue: {} },
        { provide: DownloadManagerService, useValue: {} },
        { provide: DownloadNotificationService, useValue: {} },
      ],
    });
    const pool: TripPool = { started: [film], series: [], freeBytes: null, budgetBytes: Infinity, sizes: new Map() };
    const plan = await TestBed.inject(TripPlanService).plan(pool, 3600);
    expect(plan.picks).toEqual([{ ...film, bytes: null }]);
  });
});
