import { TestBed } from '@angular/core/testing';
import { provideZonelessChangeDetection, signal } from '@angular/core';
import { Router } from '@angular/router';
import { TranslateService } from '@ngx-translate/core';
import { describe, expect, it, vi } from 'vitest';
import { MediaService } from '../../core/services/api/media.service';
import { LikesApiService } from '../../core/services/api/likes-api.service';
import { CastService } from '../../core/services/cast.service';
import { DeviceService } from '../../core/services/device.service';
import { DownloadCacheService, type DownloadTask } from '../../core/services/download-cache.service';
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

function setup(isLocal: boolean, host: Record<string, unknown> = {}, downloads: DownloadTask[] = []) {
  const session = { partyActive: signal(false), isLocal: () => isLocal, output: () => undefined, play: vi.fn(async () => 'cast') };
  const stub = (token: unknown) => ({ provide: token, useValue: {} });
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      QueueController,
      PlaybackQueueService,
      PlayerStateService,
      { provide: PlaybackSession, useValue: session },
      { provide: PartyService, useValue: { party: () => null, drives: () => false } },
      { provide: Router, useValue: { navigate: vi.fn(), navigateByUrl: vi.fn(async () => true) } },
      { provide: TranslateService, useValue: { instant: (k: string) => k } },
      stub(PlayerSettingsService),
      stub(CastService),
      stub(DeviceService),
      stub(MediaService),
      { provide: OfflinePlaybackSyncService, useValue: { queue: vi.fn() } },
      { provide: PlaybackHeartbeat, useValue: { holdWatched: vi.fn(), releaseWatched: vi.fn() } },
      { provide: NavbarService, useValue: { markAsBackNavigation: vi.fn() } },
      stub(ToastService),
      stub(LikesApiService),
      { provide: DownloadCacheService, useValue: { load: () => downloads } },
      { provide: DownloadManagerService, useValue: {} },
    ],
  });
  const ctl = TestBed.inject(QueueController);
  ctl.attach({
    preRollActive: () => false,
    hasEngine: () => false,
    served: () => true,
    clearEdlEnded: () => {},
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
  return { ctl, session, queue };
}

describe('QueueController while another output plays', () => {
  it('plays the picked item on that output without opening the player route', async () => {
    const { ctl, session, queue } = setup(false);
    await ctl.playQueueItem(1);
    expect(queue.index()).toBe(1);
    expect(session.play).toHaveBeenCalledWith(
      { fileId: 12, mediaId: 1, episodeId: 2 },
      { fromStart: true, expand: false },
    );
  });

  it('follows the item an output switched to', () => {
    const { ctl, queue } = setup(false);
    ctl.followItem(1, 2);
    expect(queue.index()).toBe(1);
  });
});

describe('QueueController while a reload runs', () => {
  const inPlace = (reloadForEpisode: () => Promise<boolean>) => ({
    hasEngine: () => true,
    mediaId: () => 1,
    engineDuration: () => undefined,
    duration: () => 0,
    setBackdropUrl: () => {},
    reloadForEpisode,
  });

  const setupInPlace = (reloadForEpisode: () => Promise<boolean>) =>
    setup(true, inPlace(reloadForEpisode));

  it('playQueueItem switches without waiting for the running reload', async () => {
    const reloadForEpisode = vi.fn(async () => true);
    const { ctl, queue } = setupInPlace(reloadForEpisode);
    await ctl.playQueueItem(1);
    expect(queue.index()).toBe(1);
    expect(reloadForEpisode).toHaveBeenCalledExactlyOnceWith(12, 1, 2);
  });

  it('advance switches without waiting for the running reload', async () => {
    const reloadForEpisode = vi.fn(async () => true);
    const { ctl, queue } = setupInPlace(reloadForEpisode);
    await ctl.advance();
    expect(queue.index()).toBe(1);
    expect(reloadForEpisode).toHaveBeenCalledExactlyOnceWith(12, 1, 2);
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

  it('stays open when an item follows, autoplay or not', () => {
    expect(ended({ index: 0, autoPlayNext: false })).not.toHaveBeenCalled();
  });

  it('leaves a pre-roll and a party to pick what plays next', () => {
    expect(ended({ index: 1, preRoll: true })).not.toHaveBeenCalled();
    expect(ended({ index: 1, party: true })).not.toHaveBeenCalled();
  });
});

describe('QueueController auto-advance into an unavailable item', () => {
  it('closes once the switch finds nothing playable, not while it resolves', async () => {
    let resolve!: (m: null) => void;
    TestBed.overrideProvider(MediaService, { useValue: { getOne: () => new Promise((r) => (resolve = r)) } });
    TestBed.overrideProvider(ToastService, { useValue: { error: vi.fn() } });
    const close = vi.fn();
    const { ctl, queue } = setup(true, { close, mediaId: () => 0 });
    queue.start([{ mediaId: 1, mediaFileId: 11, title: 'a' }, { mediaId: 2, title: 'b' }], 0, { source: 'series', sourceId: 1, autoplay: true });
    TestBed.inject(PlayerStateService).ended.set(true);

    const advancing = ctl.advance(true);
    for (let i = 0; i < 10 && queue.index() !== 1; i++) await Promise.resolve();
    expect(queue.index()).toBe(1);
    ctl.autoAdvance();
    expect(close).not.toHaveBeenCalled();

    resolve(null);
    await advancing;
    expect(close).toHaveBeenCalledOnce();
    TestBed.resetTestingModule();
  });
});

describe('QueueController offline', () => {
  const dl = (id: number, episodeNumber: number) =>
    ({ id, mediaId: 1, episodeId: id, mediaFileId: 10 + id, status: 'ready', seasonNumber: 1, episodeNumber }) as DownloadTask;
  const offline = (media: unknown) => ({ served: () => false, media: () => media, mediaId: () => 1, episodeId: () => 1 });

  it('builds the series queue from the downloads without the media record', () => {
    const { ctl, queue } = setup(true, offline(null), [dl(2, 2), dl(1, 1)]);
    queue.clear();
    ctl.syncSeriesQueue();
    expect(queue.items().map((i) => i.mediaFileId)).toEqual([11, 12]);
    expect(ctl.upNext()?.episodeId).toBe(2);
  });

  it('has nothing next with a single download', () => {
    const { ctl, queue } = setup(true, offline(null), [dl(1, 1)]);
    ctl.syncSeriesQueue();
    expect(queue.active()).toBe(false);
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
