import { Injectable, computed, inject } from '@angular/core';
import { DownloadCacheService, downloadEpisode } from './download-cache.service';
import { DownloadManagerService } from './download-manager.service';
import { OfflinePlaybackSyncService } from './offline-playback-sync.service';
import { groupDownloads, type ShowGroup } from './downloads-grouping';
import { afterLastWatched } from '../utils/after-last-watched';
import { toSeriesQueue } from '../../shared/utils/media-play.util';
import type { QueueItem } from './playback-queue.service';

export const STALE_DAYS = 60;

/** What is on the device: the downloads by show and season, with where each was left. */
@Injectable({ providedIn: 'root' })
export class DeviceLibraryService {
  private readonly cache = inject(DownloadCacheService);
  private readonly manager = inject(DownloadManagerService);
  private readonly sync = inject(OfflinePlaybackSyncService);

  readonly entries = computed(() => groupDownloads(this.manager.tasks()));

  private readonly ready = computed(() => this.manager.tasks().filter((t) => t.status === 'ready'));
  private readonly videos = computed(() => this.ready().filter((t) => !t.book).map((task) => ({ task, ...this.sync.progressFor(task) })));
  /** `entries` without what is still on its way. */
  readonly readyEntries = computed(() => groupDownloads(this.ready()));
  readonly continueWatching = computed(() => this.videos().filter((v) => v.positionS > 0 && !v.watched));
  readonly watched = computed(() => this.videos().filter((v) => v.watched).map((v) => v.task));
  /** Unwatched, and neither downloaded nor played for {@link STALE_DAYS}. */
  readonly stale = computed(() => {
    const since = Date.now() - STALE_DAYS * 86_400_000;
    return this.videos()
      .filter((v) => !v.watched && Math.max(v.openedAt ?? 0, Date.parse(v.task.createdAt) || v.task.id) < since)
      .map((v) => v.task);
  });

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
