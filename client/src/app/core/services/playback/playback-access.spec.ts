import { TestBed } from '@angular/core/testing';
import { describe, expect, it, vi } from 'vitest';
import { MediaService } from '../api/media.service';
import { StreamingApiService } from '../api/streaming-api.service';
import { SubtitlesApiService } from '../api/subtitles-api.service';
import { AuthService } from '../auth.service';
import { ServerConfigService } from '../server-config.service';
import { StorageScopeService } from '../storage-scope.service';
import { AccountSource } from './account-source';
import { PlaybackAccess } from './playback-access';
import { PLAYBACK_SOURCE } from './playback-source';

function setup({ native = false, accessToken = 'acc' as string | null } = {}) {
  const auth = {
    playbackToken: 'latest',
    accessToken,
    playbackTokenFor: vi.fn((id: number) => `tok-${id}`),
    ensureStreamToken: vi.fn(async (): Promise<string | null> => 'st'),
    getCastInfo: vi.fn(async () => ({ token: 'c', streamBaseUrl: 'b' })),
    user: () => ({ id: 3 }),
    hasServerFeature: (f: string) => f === 'sessionReplaces',
  };
  const streaming = {
    getEdl: vi.fn(async () => []),
    getPlaybackState: vi.fn(async () => null),
    updatePlaybackState: vi.fn(async () => null),
    positionRequest: vi.fn(() => ({ url: 'u', init: {} })),
  };
  const media = { getOne: vi.fn(async () => ({ id: 1 })), getFileOwner: vi.fn(async () => ({ mediaId: 1, episodeId: null })) };
  const subtitles = { getForMedia: vi.fn(async () => []) };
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
  return { access: TestBed.inject(AccountSource), players: TestBed.inject(PlaybackAccess), auth, streaming, media, subtitles };
}

describe('AccountSource', () => {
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

  it('hands the native beat its URL and a token that falls back to the access token', async () => {
    const { access, auth } = setup({ native: true });
    const beat = access.backgroundBeat(1, 7, { positionSeconds: 3 });
    expect(beat.url).toBe('https://srv/api/playback/media/1/state');
    expect(beat.body).toEqual({ positionSeconds: 3 });
    expect(await beat.token()).toBe('st');
    auth.ensureStreamToken.mockResolvedValueOnce(null);
    expect(await beat.token()).toBe('acc');
  });

  it('names the account as the sender, its route and its server features', () => {
    const { access } = setup();
    expect([access.castOwner, access.playerPath, access.nativeAudio, access.keepsPlaying()]).toEqual([3, '/watch', true, true]);
    expect(access.hasFeature('sessionReplaces')).toBe(true);
    expect(access.context().get(PLAYBACK_SOURCE)).toBe(access);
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
  });

  it('writes the position of a leaving page with a request that outlives it', async () => {
    const { access, streaming } = setup();
    const send = vi.fn(async () => ({ ok: true }));
    vi.stubGlobal('fetch', send);
    expect(await access.writePositionOnExit(1, { positionSeconds: 3, durationSeconds: 10, mediaFileId: 7 })).toBe(true);
    expect(streaming.positionRequest).toHaveBeenCalledWith(1, access);
    expect(send).toHaveBeenCalledWith('u', { body: '{"positionSeconds":3,"durationSeconds":10,"mediaFileId":7}' });
    send.mockRejectedValueOnce(new Error('offline'));
    expect(await access.writePositionOnExit(1, { positionSeconds: 3, durationSeconds: 10, mediaFileId: 7 })).toBe(false);
    vi.unstubAllGlobals();
  });
});

describe('PlaybackAccess', () => {
  it('hands the players the account until another source takes over', () => {
    const { players, access } = setup();
    expect(players.current()).toBe(access);
    expect(players.allows()).toBe(access.allows());
  });

  it('stops what plays before it switches, once', async () => {
    const { players, access } = setup();
    const other = { ...access, allows: () => ({ ...access.allows(), sync: false }) } as unknown as AccountSource;
    const seen: unknown[] = [];
    players.beforeSwitch(() => seen.push(players.current()));
    await players.use(other);
    await players.use(other);
    expect(seen).toEqual([access]);
    expect(players.current()).toBe(other);
    expect(players.allows().sync).toBe(false);
  });
});

describe('PlaybackAccess.use, under pressure', () => {
  const other = (access: AccountSource) => ({ ...access }) as unknown as AccountSource;

  it('lets a switch made during another one win', async () => {
    const { players, access } = setup();
    let release!: () => void;
    players.beforeSwitch(() => new Promise<void>((done) => (release = done)));
    const first = players.use(other(access));
    await new Promise((done) => setTimeout(done));
    const second = players.use(access);
    release();
    expect([await first, await second]).toEqual([false, true]);
    expect(players.current()).toBe(access);
  });

  it('stops nothing for a switch that was taken back before it began', async () => {
    const { players, access } = setup();
    const stop = vi.fn();
    players.beforeSwitch(stop);
    const first = players.use(other(access));
    const second = players.use(access);
    expect([await first, await second]).toEqual([false, true]);
    expect(stop).not.toHaveBeenCalled();
  });

  it('is not blocked by a stop that rejects or throws', async () => {
    const { players, access } = setup();
    const last = vi.fn();
    players.beforeSwitch(() => Promise.reject(new Error('no')));
    players.beforeSwitch(() => {
      throw new Error('no');
    });
    players.beforeSwitch(last);
    const next = other(access);
    expect(await players.use(next)).toBe(true);
    expect(last).toHaveBeenCalled();
    expect(await players.use(access)).toBe(true);
  });
});
