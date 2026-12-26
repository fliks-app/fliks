import { TestBed } from '@angular/core/testing';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { DesktopDownloadTransport } from './desktop-download-transport';
import { StreamingApiService } from '../api/streaming-api.service';
import { AuthService } from '../auth.service';
import { BrowserDeviceProfileService } from '../browser-device-profile.service';
import { DownloadCacheService, type DownloadTask } from '../download-cache.service';
import type { DesktopDownloadStatus } from '../../plugins/desktop-downloader.bridge';
import type { TransportEvent } from './download-transport';

const shell = {
  status: (_: unknown) => {},
  fileUrl: vi.fn(async (_: string): Promise<string | null> => null),
  start: vi.fn(async (_: { url: string }) => {}),
  onStatus: (cb: (s: unknown) => void) => (shell.status = cb),
};

const expired = `h.${btoa(JSON.stringify({ iat: 0, exp: 1 }))}.s`;
const task = { id: 1, mediaFileId: 9, quality: 'original', progress: 30, hlsUrl: `/api/stream/9?download=1&token=${expired}` } as DownloadTask;

function setup() {
  vi.stubGlobal('fliksDownloader', shell);
  TestBed.configureTestingModule({
    providers: [
      { provide: StreamingApiService, useValue: {} },
      { provide: AuthService, useValue: { ensureStreamToken: async () => 'fresh' } },
      { provide: BrowserDeviceProfileService, useValue: {} },
      { provide: DownloadCacheService, useValue: { scopeSuffix: () => 's' } },
    ],
  });
  return TestBed.inject(DesktopDownloadTransport);
}

describe('DesktopDownloadTransport, a URL past its token', () => {
  afterEach(() => vi.unstubAllGlobals());

  it('resumes on a new token, and waits instead of failing when it was refused', async () => {
    const transport = setup();
    const events: TransportEvent[] = [];
    transport.events.subscribe((e) => events.push(e));

    expect(await transport.resume(task)).toEqual({ hlsUrl: '/api/stream/9?download=1&token=fresh' });
    expect(shell.start.mock.calls[0][0].url).toBe('/api/stream/9?download=1&token=fresh');

    await transport.start(task);
    shell.status({ id: '1', state: 'error', message: 'HTTP 401', failure: 'refused' } satisfies DesktopDownloadStatus);
    expect(events.at(-1)).toEqual({ id: 1, type: 'failed', failure: 'network' });
  });
});

describe('DesktopDownloadTransport, sidecars', () => {
  afterEach(() => vi.unstubAllGlobals());

  it('has no page URL for a sidecar the shell cannot look for', async () => {
    const transport = setup();
    shell.fileUrl.mockRejectedValue(new Error('unreadable'));
    expect(await transport.sidecars.pageUrl('9-en')).toBeNull();
  });
});
