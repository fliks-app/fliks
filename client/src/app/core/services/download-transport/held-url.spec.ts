import { describe, expect, it, vi } from 'vitest';
import { URL_RENEW_MS, renewUrl } from './held-url';
import { failureOfError, failureOfStatus, heldFailure } from './failure';
import type { DownloadTask } from '../download-cache.service';
import type { StreamingApiService } from '../api/streaming-api.service';

const HOUR = 3600;
/** A stream token issued `age` seconds ago, with the server's 6 h of life. */
const token = (age: number) => {
  const iat = Math.floor(Date.now() / 1000) - age;
  return `h.${btoa(JSON.stringify({ iat, exp: iat + 6 * HOUR }))}.s`;
};
const task = (age: number) => ({ sessionId: 'old', hlsUrl: `/api/stream/1/master.m3u8?token=${token(age)}&sid=old` }) as DownloadTask;

async function renew(held: DownloadTask) {
  const stopSession = vi.fn(async () => undefined);
  const reopen = vi.fn(async () => ({ sessionId: 'new' }));
  const patch = await renewUrl(held, URL_RENEW_MS, { stopSession } as unknown as StreamingApiService, reopen, async () => 'fresh');
  return { patch, reopen, stopSession };
}

describe('renewUrl', () => {
  it('leaves a URL with time left alone', async () => {
    expect((await renew(task(HOUR))).patch).toBeNull();
  });

  it('keeps the session, on a new token, after a night', async () => {
    const { patch, reopen } = await renew(task(10 * HOUR));
    expect(patch).toEqual({ hlsUrl: '/api/stream/1/master.m3u8?token=fresh&sid=old' });
    expect(reopen).not.toHaveBeenCalled();
  });

  it('opens a new session once the old one cannot revive', async () => {
    const { patch, stopSession } = await renew(task(30 * HOUR));
    expect(patch).toEqual({ sessionId: 'new' });
    expect(stopSession).toHaveBeenCalledWith('old');
  });
});

describe('transfer failures', () => {
  it('waits on an expired URL, a capacity refusal and a silent server; the quota alone is the quota', () => {
    expect(heldFailure(task(10 * HOUR).hlsUrl, 'refused')).toBe('network');
    expect(heldFailure(task(HOUR).hlsUrl, 'refused')).toBe('refused');
    expect(failureOfStatus(429)).toBe('network');
    expect(failureOfStatus(410)).toBe('file_gone');
    expect(failureOfStatus(410, '{"code":"session_expired"}')).toBe('session_lost');
    expect(failureOfStatus(409, '{"code":"download_quota_reached"}')).toBe('quota');
    expect(failureOfStatus(409, '{"code":"download_restart"}')).toBe('unknown');
    expect(failureOfError({ name: 'HttpErrorResponse', status: 0 })).toBe('network');
  });
});
