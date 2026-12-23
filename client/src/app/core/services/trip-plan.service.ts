import { Injectable, inject } from '@angular/core';
import { MediaService, type Media } from './api/media.service';
import { StreamingApiService, type ContinueWatchingItem } from './api/streaming-api.service';
import { DownloadCacheService } from './download-cache.service';
import { isActive } from './download-status';
import { DownloadNotificationService } from './download-notification.service';
import { DownloadSettingsService } from './download-settings.service';
import { DownloadManagerService, episodeTarget, rungFor, type DownloadTarget } from './download-manager.service';
import { pickNextEpisodes } from './auto-download-series';
import { TRIP_RESERVE_BYTES, planTrip, type TripCandidate, type TripPlan, type TripSize } from './trip-plan';

/** Size estimates asked of the server together. */
const AT_ONCE = 4;

/** What there is to watch next and what fits, read once per opening of the screen. */
export interface TripPool {
  started: TripCandidate[];
  series: TripCandidate[][];
  freeBytes: number | null;
  /** What the trip may take: the free space less the reserve and what running downloads still need. */
  budgetBytes: number;
  sizes: Map<number, TripSize>;
}

@Injectable({ providedIn: 'root' })
export class TripPlanService {
  private readonly streaming = inject(StreamingApiService);
  private readonly media = inject(MediaService);
  private readonly cache = inject(DownloadCacheService);
  private readonly downloads = inject(DownloadManagerService);
  private readonly settings = inject(DownloadSettingsService);
  private readonly notif = inject(DownloadNotificationService);

  async load(): Promise<TripPool> {
    const [all, space] = await Promise.all([this.streaming.getContinueWatching(undefined, { force: true }), this.notif.getFreeSpace()]);
    const items = all.filter((i) => i.mediaType === 'movie' || i.mediaType === 'series');
    const seriesIds = [...new Set(items.filter((i) => i.episodeId != null).map((i) => i.mediaId))];
    const shows = new Map(
      (await Promise.all(seriesIds.map((id) => this.show(id)))).filter((s) => !!s).map((s) => [s.media.id, s]),
    );
    const started = items
      .filter((i) => i.positionSeconds >= 5)
      .map((i) => this.startedTarget(i, shows.get(i.mediaId)?.media))
      .filter((c) => !!c);
    const series = [...shows.values()].map(({ media, watched }) =>
      pickNextEpisodes(media, watched, Infinity).map((t) => this.candidate(t, runtimeOf(media, t.mediaFileId))),
    );
    const freeBytes = space?.freeBytes ?? null;
    const budgetBytes = freeBytes === null ? Infinity : freeBytes - TRIP_RESERVE_BYTES - (await this.pendingBytes());
    return { started, series, freeBytes, budgetBytes, sizes: new Map() };
  }

  /** Sizes are asked only for what a plan takes, a few at a time, until every pick has one. */
  async plan(pool: TripPool, targetSeconds: number): Promise<TripPlan> {
    for (;;) {
      const plan = planTrip(pool.started, pool.series, targetSeconds, (id) => pool.sizes.get(id), pool.budgetBytes);
      const unasked = plan.picks.filter((p) => !pool.sizes.has(p.mediaFileId)).slice(0, AT_ONCE);
      if (!unasked.length) return plan;
      const quality = this.settings.defaultQuality();
      await Promise.all(unasked.map(async (p) => pool.sizes.set(p.mediaFileId, await this.size(p.mediaFileId, quality))));
    }
  }

  start(targets: DownloadTarget[]) {
    return this.downloads.createMany(targets, this.settings.defaultQuality());
  }

  private size(mediaFileId: number, quality: string): Promise<TripSize> {
    // The server estimates rungs only.
    if (this.downloads.wantsFile(quality)) return Promise.resolve('unknown');
    return this.streaming
      .getDownloadQualities(mediaFileId)
      .then((qualities): TripSize => {
        const rung = rungFor(qualities, quality);
        if (!rung) return 'unavailable';
        return rung.estimatedSize > 0 ? rung.estimatedSize : 'unknown';
      })
      // A passing error must not drop the title, nor leave a hole in a series.
      .catch((): TripSize => 'unknown');
  }

  private async pendingBytes(): Promise<number> {
    const running = this.cache.load().filter((t) => isActive(t.status));
    let bytes = 0;
    for (let i = 0; i < running.length; i += AT_ONCE) {
      const left = running.slice(i, i + AT_ONCE).map(async (t) => {
        if (t.bytesTotal) return Math.max(0, t.bytesTotal - (t.bytesDone ?? 0));
        const size = t.book ? 'unknown' : await this.size(t.mediaFileId, t.quality);
        return typeof size === 'number' ? size * (1 - t.progress / 100) : 0;
      });
      bytes += (await Promise.all(left)).reduce((n, b) => n + b, 0);
    }
    return bytes;
  }

  private async show(id: number): Promise<{ media: Media; watched: Set<number> } | null> {
    try {
      const [media, watched] = await Promise.all([this.media.getOne(id, { force: true }), this.streaming.getWatchedEpisodeIds(id)]);
      return { media, watched: new Set(watched) };
    } catch {
      return null;
    }
  }

  /** The title as it was left, in the version it was watched in. */
  private startedTarget(item: ContinueWatchingItem, show: Media | undefined): TripCandidate | null {
    const left = item.durationSeconds - item.positionSeconds;
    if (item.episodeId == null) {
      const { mediaId, mediaFileId, posterUrl } = item;
      return this.candidate({ mediaId, mediaFileId, title: item.mediaTitle, posterUrl, type: item.mediaType }, left);
    }
    for (const s of show?.seasons ?? []) {
      const episode = s.episodes?.find((e) => e.id === item.episodeId);
      const target = episode && episodeTarget(show!, s.seasonNumber, episode);
      if (target) return this.candidate({ ...target, mediaFileId: item.mediaFileId }, left);
    }
    return null;
  }

  private candidate(target: DownloadTarget & { mediaFileId: number }, secondsLeft: number): TripCandidate {
    return { ...target, secondsLeft, onDevice: this.downloads.isOnDevice(target) };
  }
}

/** The file's own duration, else the series' usual runtime. */
function runtimeOf(media: Media, mediaFileId: number): number {
  return media.files?.find((f) => f.id === mediaFileId)?.streamInfo?.durationSeconds || (media.runtime ?? 0) * 60;
}
