import { describe, expect, it, vi } from 'vitest';
import { openDownloadSession } from './download-transport';
import type { DownloadTask } from '../download-cache.service';
import type { StreamingApiService } from '../api/streaming-api.service';

const source = { width: 1920, height: 1080, crop: { x: 0, y: 140, width: 1920, height: 800 } };
const open = (pi: object) =>
  openDownloadSession({ getPlaybackInfo: async () => pi } as unknown as StreamingApiService, {} as never, { mediaFileId: 1 } as DownloadTask);

describe('openDownloadSession, offline crop metadata', () => {
  it('keeps the rectangle and source size for a copy stream', async () => {
    const { fields } = await open({ videoCopyStream: true, source });
    expect(fields.offlineCrop).toEqual({ x: 0, y: 140, width: 1920, height: 800, sourceWidth: 1920, sourceHeight: 1080 });
  });

  it('keeps nothing for a re-encode, the server already cropped it', async () => {
    const { fields } = await open({ videoCopyStream: false, source });
    expect(fields.offlineCrop).toBeUndefined();
  });

  it.each([
    ['original', false],
    ['1080p', undefined],
  ])('asks for a remux only for the %s rung', async (quality, supportsDirectPlay) => {
    const getPlaybackInfo = vi.fn(async () => ({}));
    await openDownloadSession({ getPlaybackInfo } as unknown as StreamingApiService, {} as never, { mediaFileId: 1, quality } as DownloadTask);
    const profile = (getPlaybackInfo.mock.calls[0] as unknown[])[1] as { supportsDirectPlay?: boolean };
    expect(profile.supportsDirectPlay).toBe(supportsDirectPlay);
  });
});
