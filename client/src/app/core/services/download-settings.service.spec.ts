import { TestBed } from '@angular/core/testing';
import { afterEach, describe, expect, it } from 'vitest';
import { DownloadSettingsService } from './download-settings.service';
import { DownloadNotificationService } from './download-notification.service';
import { VIDEO_TRANSPORT } from './download-transport/video-transport';

describe('DownloadSettingsService "original"', () => {
  afterEach(() => localStorage.clear());

  it.each([
    [true, 'original', true],
    [false, '', false],
  ])('where the platform keeps the file: %s', (keepsOriginal, read, offered) => {
    localStorage.setItem('downloads.defaultQuality', 'original');
    TestBed.configureTestingModule({
      providers: [
        { provide: VIDEO_TRANSPORT, useValue: { keepsOriginal } },
        { provide: DownloadNotificationService, useValue: { setMaxConcurrentDownloads() {}, setWifiOnly() {} } },
      ],
    });
    const settings = TestBed.inject(DownloadSettingsService);
    expect(settings.defaultQuality()).toBe(read);
    expect(settings.qualityChoices().includes('original')).toBe(offered);
  });
});
