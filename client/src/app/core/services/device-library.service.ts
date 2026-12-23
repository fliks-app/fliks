import { Injectable, computed, inject } from '@angular/core';
import { DownloadCacheService, downloadEpisode } from './download-cache.service';
import { DownloadManagerService } from './download-manager.service';
import { OfflinePlaybackSyncService } from './offline-playback-sync.service';
import { groupDownloads, type ShowGroup } from './downloads-grouping';
import { afterLastWatched } from '../utils/after-last-watched';
import { toSeriesQueue } from '../../shared/utils/media-play.util';
import type { QueueItem } from './playback-queue.service';

/** What is on the device: the downloads by show and season, with where each was left. */
@Injectable({ providedIn: 'root' })
export class DeviceLibraryService {
  private readonly cache = inject(DownloadCacheService);
  private readonly manager = inject(DownloadManagerService);
  private readonly sync = inject(OfflinePlaybackSyncService);

  readonly entries = computed(() => groupDownloads(this.manager.tasks()));

  /** A series' finished downloads as queue items: the series as the device knows it without the server. */
  episodeQueue(mediaId: number): QueueItem[] {
    const ready = this.cache.load().filter((t) => t.mediaId === mediaId && t.episodeId != null && t.status === 'ready');
    const episodes = ready.map((t) => ({ ...downloadEpisode(t), episodeId: t.episodeId!, mediaFileId: t.mediaFileId }));
    return toSeriesQueue({ mediaId, title: ready[0]?.media?.title ?? '' }, episodes);
  }

  /** The finished episode to watch next: the first unwatched one after the last watched. */
  nextUp(show: ShowGroup) {
    const ready = show.tasks.filter((t) => t.status === 'ready');
    return afterLastWatched(ready, (t) => this.sync.progressFor(t).watched)[0] ?? null;
  }
}
