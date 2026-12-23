import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideTranslateService } from '@ngx-translate/core';
import { describe, expect, it } from 'vitest';
import { DownloadQualityModalComponent } from './download-quality-modal';
import { StreamingApiService } from '../../../core/services/api/streaming-api.service';
import { AuthService } from '../../../core/services/auth.service';
import { DownloadSettingsService } from '../../../core/services/download-settings.service';
import { DownloadNotificationService } from '../../../core/services/download-notification.service';
import { NetworkService } from '../../../core/services/network.service';
import { VIDEO_TRANSPORT } from '../../../core/services/download-transport/video-transport';

describe('DownloadQualityModalComponent', () => {
  it('refuses a rung the device has no room for, and says what the others leave', async () => {
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideTranslateService(),
        {
          provide: StreamingApiService,
          useValue: { getDownloadQualities: async () => [{ key: '1080p', estimatedSize: 6e9 }, { key: '480p', estimatedSize: 1e9 }] },
        },
        { provide: AuthService, useValue: {} },
        { provide: VIDEO_TRANSPORT, useValue: { keepsOriginal: false } },
        { provide: DownloadSettingsService, useValue: { defaultQuality: () => '' } },
        { provide: DownloadNotificationService, useValue: { getFreeSpace: async () => ({ freeBytes: 5e9, totalBytes: 1e10 }) } },
        { provide: NetworkService, useValue: { isOnline: () => true } },
      ],
    });
    const fixture = TestBed.createComponent(DownloadQualityModalComponent);
    await fixture.whenStable();
    const el: HTMLElement = fixture.nativeElement;
    el.querySelector('dialog')!.showModal = () => {};
    await fixture.componentInstance.open(1);
    await fixture.whenStable();
    const rung = (key: string) => [...el.querySelectorAll('button')].find((b) => b.textContent!.includes(key))!;
    expect(rung('1080p').disabled).toBe(true);
    expect(rung('1080p').textContent).toContain('downloads.failure_no_space');
    expect(rung('480p').disabled).toBe(false);
    expect(rung('480p').textContent).toContain('downloads.space_left');
  });

  it.each([
    ['keeps the file', true],
    ['saves it through the browser', false],
  ])('offers the original file for a batch only where the platform %s', async (_, keepsOriginal) => {
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideTranslateService(),
        { provide: StreamingApiService, useValue: { getDownloadQualities: async () => [{ key: '1080p' }] } },
        { provide: AuthService, useValue: {} },
        { provide: VIDEO_TRANSPORT, useValue: { keepsOriginal } },
        { provide: DownloadSettingsService, useValue: { defaultQuality: () => (keepsOriginal ? 'original' : '') } },
        { provide: DownloadNotificationService, useValue: { getFreeSpace: async () => null } },
        { provide: NetworkService, useValue: { isOnline: () => true } },
      ],
    });
    const fixture = TestBed.createComponent(DownloadQualityModalComponent);
    await fixture.whenStable();
    const el: HTMLElement = fixture.nativeElement;
    el.querySelector('dialog')!.showModal = () => {};
    await fixture.componentInstance.openBatch(1, { all: 2, unwatched: 2 });
    await fixture.whenStable();
    const file = [...el.querySelectorAll('button')].find((b) => b.textContent!.includes('downloads.original_file'));
    expect(!!file).toBe(keepsOriginal);
    if (file) expect(file.classList).toContain('btn-primary');
  });

  it.each([
    ['has its own button for the file', true, ['480p']],
    ['has not', false, ['original', '480p']],
  ])('lists the original rung only where the platform %s', async (_, keepsOriginal, keys) => {
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideTranslateService(),
        { provide: StreamingApiService, useValue: { getDownloadQualities: async () => [{ key: 'original' }, { key: '480p' }] } },
        { provide: AuthService, useValue: {} },
        { provide: VIDEO_TRANSPORT, useValue: { keepsOriginal } },
        { provide: DownloadSettingsService, useValue: { defaultQuality: () => '' } },
        { provide: DownloadNotificationService, useValue: { getFreeSpace: async () => null } },
        { provide: NetworkService, useValue: { isOnline: () => true } },
      ],
    });
    const fixture = TestBed.createComponent(DownloadQualityModalComponent);
    await fixture.whenStable();
    fixture.nativeElement.querySelector('dialog').showModal = () => {};
    await fixture.componentInstance.open(1);
    expect(fixture.componentInstance.qualities().map((q) => q.key)).toEqual(keys);
  });
});
