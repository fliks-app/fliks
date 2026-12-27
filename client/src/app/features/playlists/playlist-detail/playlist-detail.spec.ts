import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { ActivatedRoute, Router, convertToParamMap } from '@angular/router';
import { TranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { describe, expect, it, vi } from 'vitest';
import { PartyApiService } from '../../../core/services/api/party-api.service';
import { PlaylistsApiService } from '../../../core/services/api/playlists-api.service';
import { SocialApiService } from '../../../core/services/api/social-api.service';
import { StreamingApiService } from '../../../core/services/api/streaming-api.service';
import { AudioPlayerService } from '../../../core/services/audio-player/audio-player.service';
import { AuthService } from '../../../core/services/auth.service';
import { AutoDownloadService } from '../../../core/services/auto-download.service';
import { CardActionsService } from '../../../core/services/card-actions.service';
import { ConfirmationService } from '../../../core/services/confirmation.service';
import { MediaStartService } from '../../../core/services/media-start.service';
import { MusicDownloadsService } from '../../../core/services/music-downloads.service';
import { PartyService } from '../../../core/services/party/party.service';
import { ToastService } from '../../../core/services/toast.service';
import { TvService } from '../../../core/services/tv.service';
import { WatchQueueService } from '../../../core/services/watch-queue.service';
import { PlaylistDetailComponent } from './playlist-detail';

// An episode after a film after an episode of the same series: a series block would regroup them.
const ROWS = [
  { itemId: 1, media: { id: 10 }, episode: { id: 100, episodeNumber: 2 } },
  { itemId: 2, media: { id: 20 }, episode: null },
  { itemId: 3, media: { id: 10 }, episode: { id: 101, episodeNumber: 1 } },
];
const QUEUE = { id: 7, name: 'Queue', queue: 'video', role: 'owner', posters: [] };

async function setup() {
  const watchQueue = { playlist: signal(QUEUE), rows: signal(ROWS), refresh: vi.fn(), reorder: vi.fn(), remove: vi.fn(), clear: vi.fn() };
  const api = { get: vi.fn(async () => QUEUE), items: vi.fn(async () => ROWS), reorder: vi.fn(), m3uSupported: () => true };
  const mediaStart = { playRow: vi.fn(), startFromPlaylist: vi.fn() };
  TestBed.configureTestingModule({
    providers: [
      { provide: ActivatedRoute, useValue: { paramMap: of(convertToParamMap({ id: '7' })) } },
      { provide: Router, useValue: { navigate: vi.fn() } },
      { provide: PlaylistsApiService, useValue: api },
      { provide: WatchQueueService, useValue: watchQueue },
      { provide: MediaStartService, useValue: mediaStart },
      { provide: AuthService, useValue: { user: signal({ id: 1 }), sharingDisabled: signal(false) } },
      { provide: TranslateService, useValue: { instant: (k: string) => k } },
      ...[ToastService, ConfirmationService, TvService, StreamingApiService, AutoDownloadService, SocialApiService, PartyService,
        AudioPlayerService, MusicDownloadsService, PartyApiService, CardActionsService].map((provide) => ({ provide, useValue: {} })),
    ],
  }).overrideComponent(PlaylistDetailComponent, { set: { template: '', imports: [] } });
  const fixture = TestBed.createComponent(PlaylistDetailComponent);
  fixture.detectChanges();
  await fixture.whenStable();
  return { page: fixture.componentInstance, watchQueue, api, mediaStart };
}

describe('PlaylistDetailComponent in queue mode', () => {
  it('offers to clear it and nothing about a playlist of your own', async () => {
    const { page } = await setup();
    expect(page['menuActions']().map((a) => a.labelKey)).toEqual(['queue.clear']);
    expect(page['title']()).toBe('queue.title');
  });

  it('lists the rows flat, in play order, and reorders them through the store', async () => {
    const { page, watchQueue, api } = await setup();
    expect(page.orderedItems().map((i) => i.itemId)).toEqual([1, 2, 3]);
    page.moveGroup(2, -1);
    expect(watchQueue.reorder).toHaveBeenCalledWith([1, 3, 2]);
    expect(api.reorder).not.toHaveBeenCalled();
    watchQueue.rows.set([ROWS[1]]);
    expect(page.items().map((i) => i.itemId)).toEqual([2]);
  });

  it('follows the queue the next add makes after a clear elsewhere', async () => {
    const { page, watchQueue } = await setup();
    watchQueue.playlist.set({ ...QUEUE, id: 9 });
    expect(page.playlist()?.id).toBe(9);
  });

  it('does not reload the deleted id when the queue is cleared', async () => {
    const { watchQueue, api } = await setup();
    watchQueue.playlist.set(null as any);
    TestBed.tick();
    expect(api.get).toHaveBeenCalledTimes(1);
  });

  it('plays a row on its own, the head for Play', async () => {
    const { page, mediaStart } = await setup();
    page.playFrom(ROWS[2] as any);
    page.playAll();
    expect(mediaStart.playRow.mock.calls.map((c) => c[0].itemId)).toEqual([3, 1]);
    expect(mediaStart.startFromPlaylist).not.toHaveBeenCalled();
  });
});
