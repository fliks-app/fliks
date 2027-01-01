import { HttpErrorResponse } from '@angular/common/http';
import { Injectable, Injector, ProviderToken, computed, inject, linkedSignal, signal, untracked } from '@angular/core';
import { TranslateService } from '@ngx-translate/core';
import { buildSeriesQueueItems, playlistQueueItem, resolvePlayableFile } from '../../shared/utils/media-play.util';
import type { PlaylistItem } from './api/playlists-api.service';
import { NetworkService } from './network.service';
import { PlaybackAccess, type PlaybackMedia } from './playback/playback-access';
import { DeviceLibraryService } from './device-library.service';
import { PlayerSettingsService } from './player-settings.service';
import { PartyService } from './party/party.service';
import { ToastService } from './toast.service';
import { WatchQueueService } from './watch-queue.service';

/** An entry the player can navigate to; `mediaFileId` is resolved lazily (playlist items lack it), so it may be absent until load. */
export interface QueueItem {
  mediaId: number;
  episodeId?: number;
  mediaFileId?: number;
  title: string;
  episodeTitle?: string;
  fanartUrl?: string | null;
  stillUrl?: string | null;
  /** Set on a row of the account queue: its entry id there. */
  queueRow?: number;
}

/** Where the active queue came from: an explicit playlist, the episodes of the series currently playing
 *  (built from its loaded media), or a watch party's own queue (`sourceId` is the party id). */
export type QueueSource = 'playlist' | 'series' | 'party';

/** What the context is matched on: an episode, or the title itself. */
export type PlayingItem = Pick<QueueItem, 'mediaId' | 'episodeId'>;

function isSame(a: PlayingItem | null, b: PlayingItem): boolean {
  return !!a && a.mediaId === b.mediaId && (a.episodeId ?? null) === (b.episodeId ?? null);
}

function queueRowItem(row: PlaylistItem): QueueItem {
  return { ...playlistQueueItem(row), queueRow: row.itemId };
}

/** An ordered list and a cursor on it. The audio player keeps its own for book volumes. */
export class PlaybackList {
  protected readonly _items = signal<QueueItem[]>([]);
  protected readonly _index = signal(0);
  protected readonly _source = signal<QueueSource | null>(null);
  protected readonly _sourceId = signal<number | null>(null);
  protected readonly _autoplay = signal(false);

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

  /** Re-align the cursor to the playing item, looking forward first: a programme may repeat a title. */
  syncTo(mediaId: number, episodeId?: number): void {
    const item = { mediaId, episodeId };
    if (isSame(this.current(), item)) return;
    const items = this._items();
    const ahead = items.findIndex((it, i) => i > this._index() && isSame(it, item));
    const idx = ahead >= 0 ? ahead : items.findIndex((it) => isSame(it, item));
    if (idx >= 0) this._index.set(idx);
  }

  clear(): void {
    this._items.set([]);
    this._index.set(0);
    this._source.set(null);
    this._sourceId.set(null);
    this._autoplay.set(false);
  }
}

/** The list the playing item came from, and the one place that says what follows it. */
@Injectable({ providedIn: 'root' })
export class PlaybackQueueService extends PlaybackList {
  // Resolved on use, so the service stays cheap to inject.
  private readonly injector = inject(Injector);
  private readonly _playing = signal<PlayingItem | null>(null);
  readonly playing = this._playing.asReadonly();
  /** The context a queue row plays over, to resume after the queue. */
  private readonly _suspended = signal<QueueItem[] | null>(null);

  constructor() {
    super();
    // Another source's list must not chain after what plays next.
    inject(PlaybackAccess).beforeSwitch(() => this.playerClosed());
  }

  /** The account queue; empty while a party drives, offline, and for a viewer without one. */
  private readonly accountQueue = computed<QueueItem[]>(() => {
    if (!this.use(PlaybackAccess).allows().queue || this.use(PartyService).drives() || !this.use(NetworkService).isOnline()) return [];
    return this.use(WatchQueueService).rows().map(queueRowItem);
  });
  /** Rows left or found unplayable here, forgotten once a refresh drops them. */
  private readonly gone = linkedSignal<PlaylistItem[], ReadonlySet<number>>({
    source: () => this.use(WatchQueueService).rows(),
    computation: (rows, previous) => new Set(rows.map((r) => r.itemId).filter((id) => previous?.value.has(id))),
  });
  /** The rows still to play: the playing one stays listed until it is finished or skipped. */
  readonly waiting = computed(() =>
    this.accountQueue().filter((row) => !isSame(this._playing(), row) && !this.gone().has(row.queueRow!)),
  );
  /** Rows left for another title: still listed, but they do not chain again by themselves. */
  private readonly passed = signal<ReadonlySet<number>>(new Set());
  private readonly chain = computed(() => this.waiting().filter((row) => !this.passed().has(row.queueRow!)));

  /** True while the context's cursor is what plays, not a queue row over it. */
  readonly onContext = computed(() => {
    const playing = this._playing();
    return !playing || isSame(this.current(), playing);
  });

  private readonly contextNext = computed<QueueItem | null>(() => {
    // A list registered ahead of its first load says nothing of the item still playing.
    if (!this.onContext() && this._source() !== 'party' && this._suspended() !== this._items()) return null;
    return this.peekNext();
  });

  /** What follows the playing item: the account queue first, then its context. */
  readonly upNext = computed<QueueItem | null>(() => this.chain()[0] ?? this.contextNext());

  /** The per-playlist flag for a playlist, else the global setting (series episodes). */
  private readonly contextAutoplay = computed<boolean>(() =>
    this._source() === 'playlist'
      ? this._autoplay()
      : this.injector.get(PlayerSettingsService).settings().autoPlayNext,
  );
  /** A queued title always chains. */
  readonly autoplayNext = computed(() => this.chain().length > 0 || this.contextAutoplay());

  /** Resolved on use and outside the reading computed: a service may register effects as it is built. */
  private use<T>(token: ProviderToken<T>): T {
    return untracked(() => this.injector.get(token));
  }

  isQueued(item: PlayingItem): boolean {
    return this.accountQueue().some((row) => isSame(item, row));
  }

  /** Marks `item` as playing and aligns the context on it; true when the context stays under it instead. */
  private enter(item: PlayingItem): boolean {
    // The same item over the same context is a remount, whatever the queue says by then.
    const again = isSame(this._playing(), item) && this._suspended() === this._items();
    const left = this._playing();
    const leftRow = left && !isSame(left, item) ? this.accountQueue().find((row) => isSame(left, row)) : undefined;
    if (leftRow) this.passed.update((ids) => new Set(ids).add(leftRow.queueRow!));
    this._playing.set({ mediaId: item.mediaId, episodeId: item.episodeId });
    if (isSame(this.current(), item)) return again;
    const keepable = this.active() && this._source() !== 'party';
    const queued = keepable && (again || this.isQueued(item));
    // A queued episode further ahead moves its series forward; nothing else moves a context from the queue.
    const ahead = this._source() === 'series' && this._items().findIndex((it) => isSame(it, item)) > this._index();
    if (!queued || ahead) {
      this.syncTo(item.mediaId, item.episodeId);
      return false;
    }
    this._suspended.set(this._items());
    // A playlist whose next row plays from the queue has played it too.
    if (this._source() === 'playlist' && isSame(this._items()[this._index() + 1], item)) this._index.update((i) => i + 1);
    return true;
  }

  /** Puts the row of `item` out of the rule; call the answer with whether the next item loaded. */
  leaving(item: PlayingItem | null): (loaded: boolean) => void {
    // Only a row of the queue this source may read.
    const store = item && this.accountQueue().some((q) => isSame(item, q)) ? this.use(WatchQueueService) : null;
    const row = store?.rows().find((r) => isSame(item, queueRowItem(r)));
    if (!item || !store || !row) return () => {};
    this.hide(row.itemId);
    return (loaded) => {
      if (loaded) void store.remove(row, { silent: true });
      else if (isSame(this._playing(), item)) this.gone.update((ids) => new Set([...ids].filter((id) => id !== row.itemId)));
    };
  }

  hide(rowId: number): void {
    this.gone.update((ids) => new Set(ids).add(rowId));
  }

  /** The viewer closed the player: the context and what was left there are forgotten. */
  playerClosed(): void {
    this._playing.set(null);
    this.gone.set(new Set());
    this.passed.set(new Set());
    if (this._source() !== 'party') this.clear();
  }

  /** A player opens on `item`: only the context its launcher named, or one it plays over, survives. */
  open(item: PlayingItem, from: { playlistId?: number; partyId?: number } = {}): void {
    const source = this._source();
    const named = source === 'playlist' ? from.playlistId : source === 'party' ? from.partyId : undefined;
    if (!this.enter(item) && !(named && named === this._sourceId())) this.clear();
  }

  /** An item starts, with its series record at hand (the downloads stand in for it offline): a playlist
   *  or a party that holds it follows, else its series becomes the context. */
  itemStarts(item: PlayingItem, media: PlaybackMedia | null, served = true): void {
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
    const context = this._items();
    const media = item.episodeId
      ? await this.injector.get(PlaybackAccess).current().media(item.mediaId, { silent: true }).catch((err) => {
          console.warn('[playback-queue] series lookup failed', item.mediaId, err);
          return null;
        })
      : null;
    // A launch made meanwhile owns the context now.
    if (this._items() === context && stillPlaying()) this.itemStarts(item, media);
  }

  /** True when the playlist or party the context came from keeps it, so there is nothing to build. */
  private follow(item: PlayingItem): boolean {
    const over = this.enter(item);
    const source = this._source();
    if ((source === 'playlist' || source === 'party') && isSame(this.current(), item)) return true;
    // A live party's programme is the server's, even before it lists the item.
    if (source === 'party') return this.injector.get(PartyService).active();
    return over;
  }

  /** Runs a launch that changes the context; one that throws leaves the item still playing its own. */
  async launching<T>(change: () => void, launch: () => Promise<T>): Promise<T> {
    const [items, index, source, sourceId, autoplay] = [this._items(), this._index(), this._source(), this._sourceId(), this._autoplay()];
    change();
    const changed = this._items();
    try {
      return await launch();
    } catch (err) {
      if (this._items() === changed) {
        this._items.set(items);
        this._index.set(index);
        this._source.set(source);
        this._sourceId.set(sourceId);
        this._autoplay.set(autoplay);
      }
      throw err;
    }
  }

  /** Series items carry their file id; playlist items resolve it lazily from the media.
   *  Null when there is no file, undefined when the server did not answer. */
  async resolveFileId(item: QueueItem): Promise<number | null | undefined> {
    if (item.mediaFileId != null) return item.mediaFileId;
    try {
      const media = await this.injector.get(PlaybackAccess).current().media(item.mediaId, { silent: true });
      return resolvePlayableFile(media, item.episodeId)?.id ?? null;
    } catch (err) {
      return (err as HttpErrorResponse).status === 404 ? null : undefined;
    }
  }

  /** The first waiting row, else context item, with a playable file; {@link itemStarts} moves the cursor to it.
   *  Null (with a toast) when none is left to play, 'superseded' when another item took over meanwhile. */
  async nextPlayable(auto = false): Promise<{ item: QueueItem; mediaFileId: number } | 'superseded' | null> {
    const [items, index, playing] = [this._items(), this._index(), this._playing()];
    const superseded = () => this._items() !== items || this._index() !== index || this._playing() !== playing;
    // An automatic chain that fell past the queue keeps the context's own rule.
    const context = this.contextNext() && (!auto || this.contextAutoplay()) ? items.slice(index + 1) : [];
    // A row the queue has just played is passed over, however far the unplayable ones push it.
    const candidates = [...this.chain(), ...context.filter((item) => !playing || !isSame(item, playing))];
    let skippedRow = false;
    for (const item of candidates) {
      const mediaFileId = await this.resolveFileId(item);
      if (superseded()) return 'superseded';
      if (mediaFileId == null) {
        if (item.queueRow != null) {
          skippedRow = true;
          if (mediaFileId === null) this.hide(item.queueRow);
        }
        continue;
      }
      if (skippedRow) this.tellUnavailable();
      return { item, mediaFileId };
    }
    if (candidates.length) this.tellUnavailable();
    return null;
  }

  private tellUnavailable(): void {
    this.injector.get(ToastService).error(this.injector.get(TranslateService).instant('player.next_unavailable'));
  }
}
