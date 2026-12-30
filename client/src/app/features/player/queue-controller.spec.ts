import { TestBed } from '@angular/core/testing';
import { effect, provideZonelessChangeDetection, signal } from '@angular/core';
import { Router } from '@angular/router';
import { TranslateService } from '@ngx-translate/core';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { MediaService } from '../../core/services/api/media.service';
import { NetworkService } from '../../core/services/network.service';
import { WatchQueueService } from '../../core/services/watch-queue.service';
import { LikesApiService } from '../../core/services/api/likes-api.service';
import { CastService } from '../../core/services/cast.service';
import { DeviceService } from '../../core/services/device.service';
import { DownloadCacheService } from '../../core/services/download-cache.service';
import { DownloadManagerService } from '../../core/services/download-manager.service';
import { OfflinePlaybackSyncService } from '../../core/services/offline-playback-sync.service';
import { NavbarService } from '../../core/services/navbar.service';
import { PartyService } from '../../core/services/party/party.service';
import { PlaybackQueueService } from '../../core/services/playback-queue.service';
import { PlaybackHeartbeat } from '../../core/services/playback/playback-heartbeat';
import { PlaybackSession } from '../../core/services/playback/playback-session';
import { PlayerSettingsService } from '../../core/services/player-settings.service';
import { PlayerStateService } from '../../core/services/player-state.service';
import { ToastService } from '../../core/services/toast.service';
import { QueueController } from './queue-controller';

function setup(isLocal: boolean, host: Record<string, unknown> = {}) {
  const session = { partyActive: signal(false), isLocal: () => isLocal, offPage: signal(false), output: () => undefined, play: vi.fn(async () => 'cast') };
  const stub = (token: unknown) => ({ provide: token, useValue: {} });
  const rows = signal<unknown[]>([]);
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      QueueController,
      PlaybackQueueService,
      PlayerStateService,
      { provide: PlaybackSession, useValue: session },
      { provide: PartyService, useValue: { party: () => null, active: () => false, drives: () => false } },
      { provide: NetworkService, useValue: { isOnline: () => true } },
      { provide: WatchQueueService, useValue: { rows, remove: vi.fn() } },
      { provide: Router, useValue: { navigate: vi.fn(), navigateByUrl: vi.fn(async () => true) } },
      { provide: TranslateService, useValue: { instant: (k: string) => k } },
      { provide: PlayerSettingsService, useValue: { settings: () => ({ autoPlayNext: false }) } },
      stub(CastService),
      stub(DeviceService),
      stub(MediaService),
      { provide: OfflinePlaybackSyncService, useValue: { queue: vi.fn() } },
      { provide: PlaybackHeartbeat, useValue: { holdWatched: vi.fn(), releaseWatched: vi.fn() } },
      { provide: NavbarService, useValue: { markAsBackNavigation: vi.fn() } },
      stub(ToastService),
      { provide: LikesApiService, useValue: { changed: () => null } },
      { provide: DownloadCacheService, useValue: { load: () => [] } },
      { provide: DownloadManagerService, useValue: {} },
    ],
  });
  const ctl = TestBed.inject(QueueController);
  ctl.attach({
    preRollActive: () => false,
    hasEngine: () => false,
    served: () => true,
    ...host,
  } as never);
  const queue = TestBed.inject(PlaybackQueueService);
  queue.start(
    [
      { mediaId: 1, episodeId: 1, mediaFileId: 11, title: 'a' },
      { mediaId: 1, episodeId: 2, mediaFileId: 12, title: 'b' },
    ],
    0,
    { source: 'series', sourceId: 1, autoplay: false },
  );
  return { ctl, session, queue, rows };
}

describe('QueueController while another output plays', () => {
  it('plays the picked item on that output without opening the player route', async () => {
    const { ctl, session } = setup(false);
    await ctl.playQueueItem(1);
    expect(session.play).toHaveBeenCalledWith(
      { fileId: 12, mediaId: 1, episodeId: 2 },
      { fromStart: true, expand: false },
    );
  });

});

describe('QueueController while a reload runs', () => {
  const inPlace = (reloadForEpisode: () => Promise<boolean>) => ({
    hasEngine: () => true,
    mediaId: () => 1,
    mediaFileId: () => 11,
    episodeId: () => 1,
    engineDuration: () => undefined,
    duration: () => 0,
    setBackdropUrl: () => {},
    reloadForEpisode,
  });

  const setupInPlace = (reloadForEpisode: () => Promise<boolean>) =>
    setup(true, inPlace(reloadForEpisode));

  it('playQueueItem switches without waiting for the running reload', async () => {
    const reloadForEpisode = vi.fn(async () => true);
    const { ctl } = setupInPlace(reloadForEpisode);
    await ctl.playQueueItem(1);
    expect(reloadForEpisode).toHaveBeenCalledExactlyOnceWith(12, 1, 2);
  });

  it('advance switches without waiting for the running reload', async () => {
    const reloadForEpisode = vi.fn(async () => true);
    const { ctl } = setupInPlace(reloadForEpisode);
    await ctl.advance();
    expect(reloadForEpisode).toHaveBeenCalledExactlyOnceWith(12, 1, 2);
  });

  it('leaves the URL alone while the player runs without its page', async () => {
    const reloadForEpisode = vi.fn(async () => true);
    const { ctl, session } = setupInPlace(reloadForEpisode);
    session.offPage.set(true);
    await ctl.advance();
    expect(reloadForEpisode).toHaveBeenCalledOnce();
    expect(TestBed.inject(Router).navigate).not.toHaveBeenCalled();
  });

  it('opens the next page over the current one when a download cannot switch in place', async () => {
    const { ctl, session } = setup(true, { ...inPlace(vi.fn()), served: () => false });
    session.offPage.set(true);
    await ctl.advance();
    const router = TestBed.inject(Router);
    expect(router.navigateByUrl).not.toHaveBeenCalled();
    expect(vi.mocked(router.navigate).mock.calls[0][1]).not.toHaveProperty('replaceUrl');
  });

  it('openPartyItem returns what the switch returns', async () => {
    const item = { mediaId: 1, mediaFileId: 12, episodeId: 2 };
    const ok = setupInPlace(async () => true);
    expect(await ok.ctl.openPartyItem(item)).toBe(true);
    TestBed.resetTestingModule();
    const cut = setupInPlace(async () => false);
    expect(await cut.ctl.openPartyItem(item)).toBe(false);
  });
});

describe('QueueController at the natural end', () => {
  const ended = (opts: { index: number; autoPlayNext?: boolean; preRoll?: boolean; party?: boolean }) => {
    TestBed.overrideProvider(PlayerSettingsService, { useValue: { settings: () => ({ autoPlayNext: opts.autoPlayNext ?? true }) } });
    const close = vi.fn();
    const { ctl, session, queue } = setup(true, { close, preRollActive: () => !!opts.preRoll });
    session.partyActive.set(!!opts.party);
    if (opts.index < 0) queue.clear();
    else queue.setIndex(opts.index);
    TestBed.inject(PlayerStateService).ended.set(true);
    ctl.autoAdvance();
    TestBed.resetTestingModule();
    return close;
  };

  it('closes the player when nothing follows', () => {
    expect(ended({ index: 1 })).toHaveBeenCalledOnce();
    expect(ended({ index: -1 })).toHaveBeenCalledOnce();
  });

  it('acts once per end: a title queued afterwards starts nothing', () => {
    const { ctl, queue, rows } = setup(true);
    const state = TestBed.inject(PlayerStateService);
    const advance = vi.spyOn(ctl, 'advance').mockResolvedValue();
    TestBed.runInInjectionContext(() => effect(() => ctl.autoAdvance()));
    state.ended.set(true);
    TestBed.tick();
    rows.set([{ itemId: 9, media: { id: 3 }, episode: null }]);
    TestBed.tick();
    expect(queue.autoplayNext()).toBe(true);
    expect(advance).not.toHaveBeenCalled();
    TestBed.resetTestingModule();
  });

  it('stays open when an item follows, autoplay or not', () => {
    expect(ended({ index: 0, autoPlayNext: false })).not.toHaveBeenCalled();
  });

  it('leaves a pre-roll and a party to pick what plays next', () => {
    expect(ended({ index: 1, preRoll: true })).not.toHaveBeenCalled();
    expect(ended({ index: 1, party: true })).not.toHaveBeenCalled();
  });
});

describe('QueueController auto-advance taken over by another item', () => {
  it('neither closes the player nor loads the old next', async () => {
    let resolve!: (m: null) => void;
    TestBed.overrideProvider(MediaService, { useValue: { getOne: () => new Promise((r) => (resolve = r)) } });
    const close = vi.fn();
    const reloadForEpisode = vi.fn(async () => true);
    const { ctl, queue } = setup(true, { close, mediaId: () => 0, reloadForEpisode, hasEngine: () => true });
    queue.start([{ mediaId: 1, mediaFileId: 11, title: 'a' }, { mediaId: 2, title: 'b' }], 0, { source: 'playlist', sourceId: 1, autoplay: true });

    const advancing = ctl.advance(true);
    // Another device sends a film.
    queue.open({ mediaId: 7 });
    resolve(null);
    await advancing;
    expect(close).not.toHaveBeenCalled();
    expect(reloadForEpisode).not.toHaveBeenCalled();
    TestBed.resetTestingModule();
  });
});

describe('QueueController auto-advance into an unavailable item', () => {
  it('closes once the switch finds nothing playable, not while it resolves', async () => {
    let resolve!: (m: null) => void;
    TestBed.overrideProvider(MediaService, { useValue: { getOne: () => new Promise((r) => (resolve = r)) } });
    TestBed.overrideProvider(ToastService, { useValue: { error: vi.fn() } });
    TestBed.overrideProvider(PlayerSettingsService, { useValue: { settings: () => ({ autoPlayNext: true }) } });
    const close = vi.fn();
    const { ctl, queue } = setup(true, { close, mediaId: () => 0 });
    queue.start([{ mediaId: 1, mediaFileId: 11, title: 'a' }, { mediaId: 2, title: 'b' }], 0, { source: 'series', sourceId: 1, autoplay: true });
    TestBed.inject(PlayerStateService).ended.set(true);

    const advancing = ctl.advance(true);
    ctl.autoAdvance();
    expect(close).not.toHaveBeenCalled();

    resolve(null);
    await advancing;
    expect(close).toHaveBeenCalledOnce();
    TestBed.resetTestingModule();
  });
});

describe('QueueController marking the item watched', () => {
  const playing = (offlinePlayback: boolean) => ({
    served: () => !offlinePlayback,
    hasEngine: () => !offlinePlayback,
    mediaId: () => 1,
    mediaFileId: () => 11,
    episodeId: () => 1,
    engineDuration: () => 1000,
    duration: () => 0,
    setBackdropUrl: () => {},
    reloadForEpisode: async () => true,
  });

  it.each([
    ['a download', true],
    ['a stream', false],
  ])('queues the end and holds it for the beats left when Next leaves %s', async (_, offlinePlayback) => {
    const { ctl } = setup(true, playing(offlinePlayback));
    await ctl.advance();
    expect(TestBed.inject(OfflinePlaybackSyncService).queue).toHaveBeenCalledExactlyOnceWith({
      mediaId: 1,
      mediaFileId: 11,
      episodeId: 1,
      positionSeconds: 1000,
      durationSeconds: 1000,
    });
    expect(TestBed.inject(PlaybackHeartbeat).holdWatched).toHaveBeenCalledExactlyOnceWith(11, 1, 1000);
    expect(TestBed.inject(PlaybackHeartbeat).releaseWatched).not.toHaveBeenCalled();
  });

  it('lets the position through again when Next opens nothing', async () => {
    const { ctl, queue } = setup(true, playing(false));
    queue.start(
      [
        { mediaId: 1, episodeId: 1, mediaFileId: 11, title: 'a' },
        { mediaId: 2, title: 'gone' },
      ],
      0,
      { source: 'playlist', sourceId: 1, autoplay: false },
    );
    TestBed.inject(MediaService).getOne = vi.fn(async () => Promise.reject(new Error('gone')));
    TestBed.inject(ToastService).error = vi.fn();
    await ctl.advance();
    expect(TestBed.inject(PlaybackHeartbeat).releaseWatched).toHaveBeenCalledTimes(1);
  });
});

const queuedFilm = { itemId: 8, media: { id: 4, title: 'q', fanartUrl: null }, episode: null };

describe('QueueController with a queue row', () => {
  afterEach(() => TestBed.resetTestingModule());

  const films = () => {
    TestBed.overrideProvider(MediaService, { useValue: { getOne: vi.fn(async () => ({ id: 4, files: [{ id: 44 }] })) } });
    TestBed.overrideProvider(PlayerSettingsService, { useValue: { settings: () => ({ autoPlayNext: true }) } });
    return setup(false, { mediaId: () => 1, episodeId: () => 1, engineDuration: () => undefined, duration: () => 0 });
  };

  it('lists the waiting rows before the context', () => {
    const { ctl, rows } = films();
    rows.set([queuedFilm]);
    expect(ctl.queueItems().map((i) => i.mediaId)).toEqual([4, 1, 1]);
    expect(ctl.queueIndex()).toBe(1);
  });

  it('plays a picked row from where it was left', async () => {
    const { ctl, session, rows } = films();
    rows.set([queuedFilm]);
    await ctl.playQueueItem(0);
    expect(session.play).toHaveBeenCalledWith(expect.objectContaining({ fileId: 44, mediaId: 4 }), { fromStart: false, expand: false });
  });

  it('takes a skipped row off the queue', async () => {
    const { ctl, queue, rows } = films();
    rows.set([queuedFilm]);
    queue.itemStarts({ mediaId: 4 }, null);
    await ctl.advance();
    expect(TestBed.inject(WatchQueueService).remove).toHaveBeenCalledExactlyOnceWith(queuedFilm, { silent: true });
  });

  it('marks a skipped film watched only when it counts as finished', async () => {
    let position = 300;
    const { ctl, session, queue, rows } = setup(false, { mediaId: () => 4, mediaFileId: () => 44, episodeId: () => undefined, engineDuration: () => 3600, duration: () => 0 });
    Object.assign(session, { output: () => ({ position: () => position, duration: () => 3600 }) });
    rows.set([queuedFilm]);
    queue.itemStarts({ mediaId: 4 }, null);
    const synced = TestBed.inject(OfflinePlaybackSyncService).queue;
    await ctl.advance();
    expect(synced).not.toHaveBeenCalled();
    position = 3590;
    await ctl.advance();
    expect(synced).toHaveBeenCalledOnce();
  });

  it('leaves a title still in its credits open when nothing that follows can load', async () => {
    const close = vi.fn();
    const { ctl, rows } = setup(false, { mediaId: () => 1, mediaFileId: () => 11, episodeId: () => 1, engineDuration: () => undefined, duration: () => 0, close });
    rows.set([queuedFilm]);
    vi.spyOn(TestBed.inject(PlaybackQueueService), 'nextPlayable').mockResolvedValue(null);
    await ctl.advance(true);
    expect(close).not.toHaveBeenCalled();
    TestBed.inject(PlayerStateService).ended.set(true);
    await ctl.advance(true);
    expect(close).toHaveBeenCalledOnce();
  });

  it('drops a pick that another item took over', async () => {
    const { ctl, session, queue, rows } = films();
    rows.set([queuedFilm]);
    const picking = ctl.playQueueItem(0);
    queue.open({ mediaId: 7 });
    await picking;
    expect(session.play).not.toHaveBeenCalled();
  });
});
