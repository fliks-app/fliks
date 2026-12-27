import { Injectable, Injector, computed, inject, signal } from '@angular/core';
import { TranslateService } from '@ngx-translate/core';
import { buildSeriesQueueItems, resolvePlayableFile } from '../../shared/utils/media-play.util';
import { Media, MediaService } from './api/media.service';
import { DeviceLibraryService } from './device-library.service';
import { PlayerSettingsService } from './player-settings.service';
import { ToastService } from './toast.service';

/** An entry the player can navigate to; `mediaFileId` is resolved lazily (playlist items lack it), so it may be absent until load. */
export interface QueueItem {
  mediaId: number;
  episodeId?: number;
  mediaFileId?: number;
  title: string;
  episodeTitle?: string;
  fanartUrl?: string | null;
  stillUrl?: string | null;
}

/** Where the active queue came from: an explicit playlist, the episodes of the series currently playing
 *  (built from its loaded media), or a watch party's own queue (`sourceId` is the party id). */
export type QueueSource = 'playlist' | 'series' | 'party';

/** What the context is matched on: an episode, or the title itself. */
export type PlayingItem = Pick<QueueItem, 'mediaId' | 'episodeId'>;

function isSame(a: PlayingItem | null, b: PlayingItem): boolean {
  return !!a && a.mediaId === b.mediaId && (a.episodeId ?? null) === (b.episodeId ?? null);
}

/** The list the playing item came from, and the one place that says what follows it. */
@Injectable({ providedIn: 'root' })
export class PlaybackQueueService {
  // Resolved on use: the audio player holds this queue too and needs none of them.
  private readonly injector = inject(Injector);
  private readonly _items = signal<QueueItem[]>([]);
  private readonly _index = signal(0);
  private readonly _source = signal<QueueSource | null>(null);
  private readonly _sourceId = signal<number | null>(null);
  private readonly _autoplay = signal(false);

  /** True while a queue is driving playback. */
  readonly active = computed(() => this._items().length > 0);
  /** The ordered queue items (read-only view for the queue UI). */
  readonly items = computed(() => this._items());
  /** Cursor position of the item currently playing. */
  readonly index = computed(() => this._index());
  /** Id of the source that built the queue (e.g. the playlist id). */
  readonly sourceId = computed(() => this._sourceId());
  readonly source = computed(() => this._source());
  /** Whether the source wants back-to-back playback. */
  readonly autoplay = computed(() => this._autoplay());

  /** The item after the cursor; null when nothing follows. */
  readonly upNext = computed<QueueItem | null>(() => (this.active() ? this.peekNext() : null));

  /** The per-playlist flag for a playlist, else the global setting (series episodes). */
  readonly autoplayNext = computed<boolean>(() =>
    this._source() === 'playlist'
      ? this._autoplay()
      : this.injector.get(PlayerSettingsService).settings().autoPlayNext,
  );

  /** Begin a queue. `startIndex` is the item being launched; -1 puts the cursor before the first item. */
  start(
    items: QueueItem[],
    startIndex: number,
    opts: { source: QueueSource; sourceId: number; autoplay: boolean },
  ): void {
    this._items.set(items);
    this._index.set(Math.max(-1, Math.min(startIndex, items.length - 1)));
    this._source.set(opts.source);
    this._sourceId.set(opts.sourceId);
    this._autoplay.set(opts.autoplay);
  }

  /** The item currently playing, per the cursor. */
  current(): QueueItem | null {
    return this._items()[this._index()] ?? null;
  }

  /** The item after the cursor, or null on the last item. */
  peekNext(): QueueItem | null {
    return this._items()[this._index() + 1] ?? null;
  }

  /** Move the cursor forward and return the new current item (or null). */
  advance(): QueueItem | null {
    if (this._index() >= this._items().length - 1) return null;
    this._index.update((i) => i + 1);
    return this.current();
  }

  /** Jump the cursor to an explicit index (used when the user picks an item in
   *  the queue list). Out-of-range indices are ignored. */
  setIndex(index: number): void {
    if (index >= 0 && index < this._items().length) this._index.set(index);
  }

  /** Re-align the cursor to the playing item; a cursor already on it stays, as a programme may repeat a title. */
  syncTo(mediaId: number, episodeId?: number): void {
    const item = { mediaId, episodeId };
    if (isSame(this.current(), item)) return;
    const idx = this._items().findIndex((it) => isSame(it, item));
    if (idx >= 0) this._index.set(idx);
  }

  /** What follows `item`; null unless the cursor is on it. */
  upNextFor(item: PlayingItem): QueueItem | null {
    return isSame(this.current(), item) ? this.upNext() : null;
  }

  /** A player opens on `item`: only the context its launcher named survives. */
  open(item: PlayingItem, from: { playlistId?: number; partyId?: number } = {}): void {
    const source = this._source();
    const named = source === 'playlist' ? from.playlistId : source === 'party' ? from.partyId : undefined;
    if (named && named === this._sourceId()) this.syncTo(item.mediaId, item.episodeId);
    else this.clear();
  }

  /** An item starts, with its series record at hand (the downloads stand in for it offline): a playlist
   *  or a party that holds it follows, else its series becomes the context. */
  itemStarts(item: PlayingItem, media: Media | null, served = true): void {
    if (this.follow(item)) return;
    const items = media
      ? buildSeriesQueueItems(media)
      : served ? [] : this.injector.get(DeviceLibraryService).episodeQueue(item.mediaId);
    const idx = items.findIndex((it) => it.episodeId === item.episodeId);
    if (!item.episodeId || idx < 0 || items.length <= 1) return this.clear();
    this.start(items, idx, { source: 'series', sourceId: items[idx].mediaId, autoplay: false });
  }

  /** {@link itemStarts} for an output that holds no media record; `stillPlaying` drops a late answer. */
  async itemStartsUnloaded(item: PlayingItem, stillPlaying: () => boolean): Promise<void> {
    if (this.follow(item)) return;
    const media = item.episodeId
      ? await this.injector.get(MediaService).getOne(item.mediaId, { silent: true }).catch((err) => {
          console.warn('[playback-queue] series lookup failed', item.mediaId, err);
          return null;
        })
      : null;
    if (stillPlaying()) this.itemStarts(item, media);
  }

  /** True when the playlist or party the context came from holds `item`, so there is nothing to build. */
  private follow(item: PlayingItem): boolean {
    this.syncTo(item.mediaId, item.episodeId);
    // A party's programme is the server's, even before it lists the item.
    return this._source() === 'party' || (this._source() === 'playlist' && isSame(this.current(), item));
  }

  /** Series items carry their file id; playlist items resolve it lazily from the media. */
  async resolveFileId(item: QueueItem): Promise<number | null> {
    if (item.mediaFileId != null) return item.mediaFileId;
    const media = await this.injector.get(MediaService).getOne(item.mediaId, { silent: true }).catch(() => null);
    return media ? (resolvePlayableFile(media, item.episodeId)?.id ?? null) : null;
  }

  /** The first item after the cursor with a playable file, without moving to it; a toast when the
   *  ones left have none. */
  async nextPlayable(): Promise<{ index: number; item: QueueItem; mediaFileId: number } | null> {
    const items = this._items();
    const from = this._index() + 1;
    for (let index = from; index < items.length; index++) {
      const mediaFileId = await this.resolveFileId(items[index]);
      // Another launch replaced the context meanwhile.
      if (this._items() !== items) return null;
      if (mediaFileId != null) return { index, item: items[index], mediaFileId };
    }
    if (from < items.length) {
      this.injector.get(ToastService).error(this.injector.get(TranslateService).instant('player.next_unavailable'));
    }
    return null;
  }

  clear(): void {
    this._items.set([]);
    this._index.set(0);
    this._source.set(null);
    this._sourceId.set(null);
    this._autoplay.set(false);
  }
}
