import { TestBed } from '@angular/core/testing';
import { describe, expect, it, vi } from 'vitest';
import { MediaService } from '../api/media.service';
import { StreamingApiService } from '../api/streaming-api.service';
import { SubtitlesApiService } from '../api/subtitles-api.service';
import { AuthService } from '../auth.service';
import { ServerConfigService } from '../server-config.service';
import { StorageScopeService } from '../storage-scope.service';
import { PlaybackAccess } from './playback-access';

function setup({ native = false, accessToken = 'acc' as string | null } = {}) {
  const auth = {
    playbackToken: 'latest',
    accessToken,
    playbackTokenFor: vi.fn((id: number) => `tok-${id}`),
    ensureStreamToken: vi.fn(async (): Promise<string | null> => 'st'),
    getCastInfo: vi.fn(async () => ({ token: 'c', streamBaseUrl: 'b' })),
  };
  const streaming = {
    getEdl: vi.fn(async () => []),
    getPlaybackState: vi.fn(async () => null),
    updatePlaybackState: vi.fn(async () => null),
    positionRequest: vi.fn(() => ({ url: 'u', init: {} })),
  };
  const media = { getOne: vi.fn(async () => ({ id: 1 })), getFileOwner: vi.fn(async () => ({ mediaId: 1, episodeId: null })) };
  const subtitles = { getForMedia: vi.fn(async (): Promise<{ id: number; relativePath: string | null }[]> => []) };
  TestBed.resetTestingModule();
  TestBed.configureTestingModule({
    providers: [
      { provide: AuthService, useValue: auth },
      { provide: StreamingApiService, useValue: streaming },
      { provide: MediaService, useValue: media },
      { provide: SubtitlesApiService, useValue: subtitles },
      { provide: StorageScopeService, useValue: { suffix: () => 'srv::1', canPersist: () => true } },
      { provide: ServerConfigService, useValue: { isNative: native, resolveUrl: (p: string) => (native ? `https://srv${p}` : p) } },
    ],
  });
  return { access: TestBed.inject(PlaybackAccess), auth, streaming, media, subtitles };
}

describe('PlaybackAccess, the signed-in account', () => {
  it('allows everything', () => {
    const allows = setup().access.allows();
    expect(Object.values(allows).every(Boolean)).toBe(true);
  });

  it('hands out the account stream tokens', async () => {
    const { access, auth } = setup();
    expect(access.token).toBe('latest');
    expect(access.tokenFor(7)).toBe('tok-7');
    expect(await access.ensureStreamToken(7)).toBe('st');
    expect(auth.ensureStreamToken).toHaveBeenCalledWith(7);
  });

  it('falls back to the access token for the native beat only', async () => {
    const { access, auth } = setup();
    expect(await access.backgroundToken(7)).toBe('st');
    auth.ensureStreamToken.mockResolvedValueOnce(null);
    expect(await access.backgroundToken(7)).toBe('acc');
  });

  it('asks for Cast credentials of one file', async () => {
    const { access, auth } = setup();
    expect(await access.castInfo(7)).toEqual({ token: 'c', streamBaseUrl: 'b' });
    expect(auth.getCastInfo).toHaveBeenCalledWith(7);
  });

  it('sends the cookie on web and the bearer on a standalone bundle', () => {
    expect(setup().access.requestAuth()).toEqual({ headers: {}, credentials: 'include' });
    expect(setup({ native: true }).access.requestAuth()).toEqual({ headers: { Authorization: 'Bearer acc' } });
    expect(setup({ native: true, accessToken: null }).access.requestAuth()).toEqual({ headers: {} });
  });

  it('puts the token in the query of a stream URL', () => {
    const { access } = setup();
    expect(access.credentialUrl('/api/stream/7', 'sid=s', 'a b')).toBe('/api/stream/7?token=a+b&sid=s');
    expect(access.credentialUrl('/api/stream/7', '', 't')).toBe('/api/stream/7?token=t');
    expect(access.credentialUrl('/api/stream/7', 'sid=s', null)).toBe('/api/stream/7?sid=s');
    expect(access.credentialUrl('/api/stream/7', '', null)).toBe('/api/stream/7');
  });

  it('names tokens in URLs on a standalone bundle only', () => {
    expect(setup().access.sendsToken).toBe(false);
    expect(setup({ native: true }).access.sendsToken).toBe(true);
  });

  it('keeps device data under the account scope', () => {
    const { access } = setup();
    expect(access.storageSuffix()).toBe('srv::1');
    expect(access.canPersist()).toBe(true);
  });

  it('says which library subtitles are sidecar files', async () => {
    const { access, subtitles } = setup();
    subtitles.getForMedia.mockResolvedValueOnce([{ id: 1, relativePath: 'a.srt' }, { id: 2, relativePath: null }]);
    expect((await access.subtitles(1)).map((s) => s.external)).toEqual([true, false]);
  });

  it('reads media, file owner, subtitles and EDL from the library routes', async () => {
    const { access, media, subtitles, streaming } = setup();
    await access.media(1);
    await access.media(2, { silent: true });
    expect(media.getOne.mock.calls).toEqual([[1], [2, { silent: true }]]);
    await access.fileOwner(7);
    expect(media.getFileOwner).toHaveBeenCalledWith(7);
    await access.subtitles(1, { force: true });
    expect(subtitles.getForMedia).toHaveBeenCalledWith(1, { force: true });
    await access.edl(7);
    expect(streaming.getEdl).toHaveBeenCalledWith(7);
  });

  it('reads and writes the server position', async () => {
    const { access, streaming } = setup({ native: true });
    await access.readPosition(1, 2);
    expect(streaming.getPlaybackState).toHaveBeenCalledWith(1, 2, undefined, { silent: true });
    await access.readPosition(1, undefined, 9);
    expect(streaming.getPlaybackState).toHaveBeenLastCalledWith(1, undefined, 9, { silent: true });
    const payload = { positionSeconds: 3, durationSeconds: 10, mediaFileId: 7 };
    await access.writePosition(1, payload);
    expect(streaming.updatePlaybackState).toHaveBeenCalledWith(1, payload);
    expect(access.positionRequest(1)).toEqual({ url: 'u', init: {} });
    expect(access.positionUrl(1)).toBe('https://srv/api/playback/media/1/state');
  });
});
