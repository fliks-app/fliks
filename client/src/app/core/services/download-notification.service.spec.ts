import { TestBed } from '@angular/core/testing';
import { describe, expect, it, vi } from 'vitest';
import { DownloadNotificationService } from './download-notification.service';

vi.mock('@capacitor/core', () => ({
  Capacitor: { isNativePlatform: () => true, getPlatform: () => 'android', isPluginAvailable: () => true },
  registerPlugin: () => ({
    addListener: () => Promise.resolve({ remove: () => Promise.resolve() }),
    consumeOpenDownloads: () => Promise.resolve({ pending: false }),
    getDownloads: () => Promise.reject(new Error('unreadable')),
  }),
  WebPlugin: class {},
}));

describe('DownloadNotificationService.getDownloads', () => {
  it('rejects a failed read instead of answering an empty device', async () => {
    await expect(TestBed.inject(DownloadNotificationService).getDownloads()).rejects.toThrow('unreadable');
  });
});
