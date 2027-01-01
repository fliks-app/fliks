import { provideZonelessChangeDetection, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BrowserDeviceProfileService } from '../browser-device-profile.service';
import { AccountSource } from '../playback/account-source';
import { MediaService } from '../api/media.service';
import { AccountStreamingApi, StreamingApiService } from '../api/streaming-api.service';
import { ServerConfigService } from '../server-config.service';
import { StorageScopeService } from '../storage-scope.service';
import { AudioPlayerService } from './audio-player.service';
import { MusicCastOutput } from './music-cast-output';
import { PlaybackSession } from '../playback/playback-session';
import { SessionSyncService } from '../session-sync.service';
import { RemoteService } from '../remote.service';
import { MusicApiService } from '../api/music-api.service';
import { OfflinePlaybackSyncService } from '../offline-playback-sync.service';
import type { RemoteCommand } from '../sse.service';
import { Subject } from 'rxjs';
import { PlayerStateService } from '../player-state.service';
import type { EngineTraits } from '../engine-traits';

const info = {
  playMethod: 'DirectPlay',
  playUrl: '/api/stream/7/parts/0',
  mediaFileId: 7,
  sessionId: 'sid',
  startAtSeconds: 0,
  durationSeconds: 30,
  parts: [
    { index: 0, playUrl: '/api/stream/7/parts/0', offsetS: 0, durationS: 10, contentType: 'audio/mpeg' },
    { index: 1, playUrl: '/api/stream/7/parts/1', offsetS: 10, durationS: 20, contentType: 'audio/mpeg' },
  ],
};

const partyRouter = signal<((c: never, p: string) => boolean) | null>(null);
const offPage = signal(false);
const stopVideo = vi.fn();
let traits: EngineTraits = { supportsAbr: true, supportsDirectPlay: true };

describe('AudioPlayerService', () => {
  const getItemPlaybackInfo = vi.fn();
  const updatePlaybackState = vi.fn();
  const stopSession = vi.fn();

  beforeEach(() => {
    offPage.set(false);
    stopVideo.mockClear();
    partyRouter.set(null);
    traits = { supportsAbr: true, supportsDirectPlay: true };
    localStorage.clear();
    getItemPlaybackInfo.mockResolvedValue(info);
    updatePlaybackState.mockResolvedValue(null);
    stopSession.mockResolvedValue(undefined);
    vi.spyOn(HTMLMediaElement.prototype, 'play').mockResolvedValue();
    vi.spyOn(HTMLMediaElement.prototype, 'pause').mockImplementation(() => undefined);
    vi.spyOn(HTMLMediaElement.prototype, 'load').mockImplementation(() => undefined);
    TestBed.configureTestingModule({
      providers: [
      { provide: RemoteService, useValue: { registerLoader: vi.fn(), playTarget: () => null, validated: new Subject<RemoteCommand>(), markApplied: vi.fn(), lastAppliedCmdId: signal<string | null>(null) } },
      { provide: MusicApiService, useValue: { trackRequests: vi.fn(async () => []) } },
      { provide: SessionSyncService, useValue: { registerPlayer: () => () => {}, registerResumer: () => () => {}, handleSuperseded: vi.fn() } },
        provideZonelessChangeDetection(),
        { provide: PlaybackSession, useValue: { offPage, stop: stopVideo, toParty: (c: never, p: string) => partyRouter()?.(c, p) ?? false } },
        { provide: PlayerStateService, useValue: { volume: signal(1) } },
        { provide: AccountStreamingApi, useExisting: StreamingApiService },
      {
          provide: StreamingApiService,
          useValue: {
            getItemPlaybackInfo,
            updatePlaybackState,
            stopSession,
            buildPlayUrl: (pi: { playUrl: string }) => pi.playUrl,
            positionRequest: () => ({ url: '/x', init: {} }),
            stopSessionRequest: (sid: string) => ({ url: `/stop/${sid}`, init: { method: 'DELETE' } }),
          },
        },
        { provide: MusicCastOutput, useValue: { attach: () => () => {}, active: signal(false), isConnected: signal(false), hasNext: () => false, dropNext: () => {}, clearStems: () => {}, stop: () => {}, release: () => {} } },
        { provide: BrowserDeviceProfileService, useValue: { getProfile: () => ({}), engineTraits: () => traits } },
        { provide: MediaService, useValue: {} },
        { provide: ServerConfigService, useValue: { resolveUrl: (u: string) => u, serverUrl: () => '' } },
        { provide: StorageScopeService, useValue: { scope: () => 's', suffix: () => 's', canPersist: () => true } },
      ],
    });
  });

  afterEach(() => vi.restoreAllMocks());

  const req = { mediaId: 1, itemId: 5, title: 'Book' };

  it('stops the video left on a receiver when it starts', async () => {
    const audio = TestBed.inject(AudioPlayerService);
    offPage.set(true);
    TestBed.tick();
    expect(stopVideo).not.toHaveBeenCalled();
    await audio.play(req);
    TestBed.tick();
    expect(stopVideo).toHaveBeenCalled();
  });

  it('offers crossfade only where tracks can Direct Play', () => {
    traits = { supportsAbr: true, supportsDirectPlay: false };
    expect(TestBed.inject(AudioPlayerService).canCrossfade()).toBe(false);
  });

  it('offers crossfade on a Direct Play engine', () => {
    expect(TestBed.inject(AudioPlayerService).canCrossfade()).toBe(true);
  });

  it('opens the item session and lays its parts on one timeline with a chapter per part', async () => {
    const audio = TestBed.inject(AudioPlayerService);
    await audio.play(req);
    expect(getItemPlaybackInfo).toHaveBeenCalledWith(5, {}, {});
    expect(audio.duration()).toBe(30);
    expect(audio.chapters().map((c) => c.start)).toEqual([0, 10]);
    expect(audio.track()?.title).toBe('Book');
    expect(audio.loading()).toBe(false);
  });

  it('ends its session when the page unloads, so a reload finds it parked', async () => {
    const audio = TestBed.inject(AudioPlayerService);
    await audio.play(req);
    const fetch = vi.spyOn(globalThis, 'fetch').mockResolvedValue(new Response(null));
    window.dispatchEvent(new Event('pagehide'));
    expect(fetch).toHaveBeenCalledWith('/stop/sid', { method: 'DELETE' });
  });

  it('pauses and banks the position when a TV hides the app', async () => {
    const audio = TestBed.inject(AudioPlayerService);
    await audio.play(req);
    const fetch = vi.spyOn(globalThis, 'fetch').mockResolvedValue(new Response(null));
    const pause = vi.spyOn(audio, 'pause');
    vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('hidden');
    (audio as unknown as { onTvHidden(): void }).onTvHidden();
    expect(pause).toHaveBeenCalledOnce();
    expect(fetch).toHaveBeenCalledWith('/x', expect.objectContaining({ body: expect.any(String) }));
    expect(fetch).not.toHaveBeenCalledWith('/stop/sid', expect.anything());
  });

  it('never pauses an item that is already playing when asked to play it again', async () => {
    const audio = TestBed.inject(AudioPlayerService);
    await audio.play(req);
    const el = (audio as unknown as { els: HTMLAudioElement[] }).els[0];
    vi.spyOn(el, 'paused', 'get').mockReturnValue(false);
    (HTMLMediaElement.prototype.pause as unknown as { mockClear(): void }).mockClear?.();
    await audio.play(req);
    expect(HTMLMediaElement.prototype.pause).not.toHaveBeenCalled();
  });

  it('seeks across parts onto the active element and saves the position with the item id', async () => {
    const audio = TestBed.inject(AudioPlayerService);
    await audio.play(req);
    await audio.seek(15);
    expect(audio.position()).toBe(15);
    expect((audio as unknown as { partIndex: number }).partIndex).toBe(1);
    expect(updatePlaybackState).toHaveBeenLastCalledWith(
      1,
      expect.objectContaining({ itemId: 5, mediaFileId: 7, positionSeconds: 15, durationSeconds: 30, sessionId: 'sid' }),
    );
  });

  it('keeps a seek made before the metadata loaded instead of restoring the resume point', async () => {
    vi.spyOn(HTMLMediaElement.prototype, 'canPlayType').mockReturnValue('maybe');
    getItemPlaybackInfo.mockResolvedValue({ ...info, startAtSeconds: 8 });
    const audio = TestBed.inject(AudioPlayerService);
    await audio.play(req);
    await audio.seek(3);
    const el = (audio as unknown as { els: HTMLAudioElement[] }).els[0];
    el.dispatchEvent(new Event('loadedmetadata'));
    expect(el.currentTime).toBe(3);
  });

  it('pauses at the end of the chapter when the sleep timer asks for it', async () => {
    const audio = TestBed.inject(AudioPlayerService);
    await audio.play(req);
    audio.setSleep('chapter');
    expect(audio.sleep()).toEqual({ kind: 'chapter', end: 10 });
    const el = (audio as unknown as { els: HTMLAudioElement[] }).els[0];
    el.currentTime = 9.9;
    el.dispatchEvent(new Event('timeupdate'));
    expect(audio.sleep()).toBeNull();
    expect(HTMLMediaElement.prototype.pause).toHaveBeenCalled();
  });

  it('keeps bookmarks per item, in order', async () => {
    const audio = TestBed.inject(AudioPlayerService);
    await audio.play(req);
    await audio.seek(20);
    audio.addBookmark();
    await audio.seek(5);
    audio.addBookmark();
    expect(audio.bookmarks().map((b) => b.position)).toEqual([5, 20]);
    audio.removeBookmark(audio.bookmarks()[0]);
    expect(audio.bookmarks().map((b) => b.position)).toEqual([20]);
    await audio.close();
    await audio.play(req);
    expect(audio.bookmarks().map((b) => b.position)).toEqual([20]);
  });

  it('ends the session and clears the player on close', async () => {
    const audio = TestBed.inject(AudioPlayerService);
    await audio.play(req);
    await audio.close();
    expect(stopSession).toHaveBeenCalledWith('sid');
    expect(audio.track()).toBeNull();
  });

  const element = (a: AudioPlayerService) => (a as unknown as { els: HTMLAudioElement[] }).els[0];

  it('publishes the resume point from the first beat', async () => {
    updatePlaybackState.mockClear();
    getItemPlaybackInfo.mockResolvedValue({ ...info, startAtSeconds: 8 });
    const audio = TestBed.inject(AudioPlayerService);
    await audio.play(req);
    TestBed.tick();
    await audio.close();
    expect(updatePlaybackState).toHaveBeenCalled();
    expect(updatePlaybackState.mock.calls.filter((c) => c[1].positionSeconds !== 8)).toEqual([]);
  });

  const two = [{ startSeconds: 0 }, { startSeconds: 900 }];
  it.each([
    ['at 92 %', [{ positionSeconds: 920 }], [], 920],
    ['at 98 %', [{ positionSeconds: 980 }], [], 0],
    ['inside the last chapter', [{ positionSeconds: 920 }], two, 0],
    ['the server calls finished', [{ positionSeconds: 500, completed: true }], two, 0],
    ['saved here since the server called it finished', [{ positionSeconds: 500, completed: true }, { positionSeconds: 400 }], two, 400],
  ])('resumes a downloaded book offline: %s', async (_, saves, chapters, expected) => {
    const audio = TestBed.inject(AudioPlayerService);
    const local = { book: { durationSeconds: 1000, chapters }, parts: [{ url: '/local', offset: 0, duration: 1000 }], mediaFileId: 7 };
    vi.spyOn(audio as unknown as { localParts: () => Promise<unknown> }, 'localParts').mockResolvedValue(local);
    getItemPlaybackInfo.mockRejectedValueOnce(new Error('no answer'));
    for (const save of saves) TestBed.inject(OfflinePlaybackSyncService).record({ mediaId: 1, itemId: 5, mediaFileId: 7, durationSeconds: 1000, ...save });
    await audio.play(req);
    expect(audio.position()).toBe(expected);
  });

  it('never applies it where the engine ignores the listener signal', async () => {
    getItemPlaybackInfo.mockResolvedValueOnce({ ...info, startAtSeconds: 8 });
    const audio = TestBed.inject(AudioPlayerService);
    const listen = EventTarget.prototype.addEventListener;
    // Chromium below 90.
    const spy = vi.spyOn(HTMLMediaElement.prototype, 'addEventListener').mockImplementation(function (this: HTMLMediaElement, type: string, fn: EventListenerOrEventListenerObject) {
      listen.call(this, type, fn, { once: true });
    });
    await audio.play(req);
    await audio.play({ ...req, itemId: 6 });
    element(audio).dispatchEvent(new Event('loadedmetadata'));
    spy.mockRestore();
    expect(element(audio).currentTime).toBe(0);
  });

  it('never applies the resume point of an unfinished load to the next item', async () => {
    getItemPlaybackInfo.mockResolvedValueOnce({ ...info, startAtSeconds: 8 });
    const audio = TestBed.inject(AudioPlayerService);
    await audio.play(req);
    await audio.play({ ...req, itemId: 6 });
    element(audio).dispatchEvent(new Event('loadedmetadata'));
    expect(element(audio).currentTime).toBe(0);
  });

  it('reopens a failed source on play, and keeps the place while that fails too', async () => {
    const audio = TestBed.inject(AudioPlayerService);
    await audio.play(req);
    await audio.seek(15);
    element(audio).dispatchEvent(new Event('error'));
    getItemPlaybackInfo.mockClear();
    getItemPlaybackInfo.mockRejectedValueOnce(new Error('down'));
    for (const calls of [1, 2]) {
      audio.toggle();
      await new Promise((r) => setTimeout(r));
      expect(getItemPlaybackInfo).toHaveBeenCalledTimes(calls);
      expect(audio.track()?.itemId).toBe(5);
      // Nothing to seek in while the reopen failed.
      if (calls === 1) await audio.seek(20);
      expect(audio.position()).toBe(15);
    }
  });

  it.each([
    ['plays on the token it still holds', 'held', 30],
    ['fails the track with no usable token', null, 0],
  ])('%s when none can be minted', async (_name, held, duration) => {
    const account = TestBed.inject(AccountSource);
    Object.defineProperty(account, 'sendsToken', { value: true });
    vi.spyOn(account, 'ensureStreamToken').mockResolvedValue(null);
    vi.spyOn(account, 'tokenFor').mockReturnValue(held);
    const audio = TestBed.inject(AudioPlayerService);
    await audio.play(req);
    expect(audio.duration()).toBe(duration);
  });
});
