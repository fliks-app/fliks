import { Injectable, Injector, computed, effect, inject, linkedSignal, signal, untracked } from '@angular/core';
import { DownloadCacheService } from './download-cache.service';
import { AccountStreamingApi } from './api/streaming-api.service';
import { PlaybackAccess } from './playback/playback-access';
import { NetworkService } from './network.service';
import { StorageScopeService } from './storage-scope.service';
import { AppResumeService } from './app-resume.service';
import { AutoDownloadService } from './auto-download.service';
import { ClockService } from './party/clock.service';
import { HttpErrorResponse } from '@angular/common/http';
import { invalidateResource } from '../interceptors/cache.interceptor';
import { isUnreachable } from '../interceptors/error.interceptor';
import { videoFinished } from '../utils/player.utils';
import { readDurable, writeDurable } from '../utils/preference-storage';
import type { DownloadTask } from './download-cache.service';

export interface PendingUpdate {
  mediaId: number;
  mediaFileId: number;
  episodeId?: number;
  /** A book edition item: two items of one work are two entries. */
  itemId?: number;
  /** Fields of a text beat beyond the time (`progression`, `locator`), sent as they are. */
  extra?: Record<string, unknown>;
  positionSeconds: number;
  durationSeconds: number;
  /** When the position was read, in server time. Lets a flush drop only what it
   *  actually sent, and orders an entry against the one that replaced it. */
  updatedAt: number;
  /** When the item was watched to the end, if a later position replaced that write before it was sent. */
  watchedAt?: number;
  /** The server's word on a book item; unset for what was read here. */
  completed?: boolean;
}

const STORAGE_KEY = 'fliks.offline.pendingPlayback';
/** Last position this device played, synced or not. Survives a flush, unlike
 *  the queue, so an offline replay still knows where to resume. */
const LAST_KNOWN_KEY = 'fliks.offline.lastPlayback';
const LAST_KNOWN_MAX = 300;

function entryKey(mediaId: number, episodeId?: number, itemId?: number): string {
  return `${mediaId}:${episodeId ?? ''}${itemId != null ? `:${itemId}` : ''}`;
}

const byEntry = (entries: PendingUpdate[]) =>
  new Map(entries.map((p) => [entryKey(p.mediaId, p.episodeId, p.itemId), p] as const));

/** A write younger than this is sent as it is made: the server stamps it, whatever this device's clock says. */
const LIVE_WRITE_MS = 5_000;

const BOOK_PULL_MS = 10 * 60_000;

/** The entry carries a "watched" the server has not had. */
function owesWatched(p: PendingUpdate): boolean {
  return p.itemId == null && (p.watchedAt != null || videoFinished(p.positionSeconds, p.durationSeconds));
}

/** A 4xx other than auth, timeout and rate limit: replaying the write can only fail again. */
export function refused(e: unknown): boolean {
  const status = (e as { status?: number } | null)?.status ?? 0;
  return status >= 400 && status < 500 && ![401, 403, 408, 429].includes(status);
}

/** Playback positions recorded on this device plus the queue the backend hasn't accepted, doubling as the local read model:
 *  callers overlay {@link queuedPositionFor}/{@link overlayProgress} on API progress, which the SWR cache returns stale after offline use. */
@Injectable({ providedIn: 'root' })
export class OfflinePlaybackSyncService {
  private readonly streamingApi = inject(AccountStreamingApi);
  private readonly network = inject(NetworkService);
  private readonly scope = inject(StorageScopeService);
  private readonly cache = inject(DownloadCacheService);
  private readonly appResume = inject(AppResumeService);
  private readonly injector = inject(Injector);
  private readonly clock = inject(ClockService);
  private readonly access = inject(PlaybackAccess);

  /** Re-read the moment the account changes: an effect would leave the last one's queue readable for a tick. */
  private readonly _pending = linkedSignal({ source: () => this.scope.scope(), computation: () => this.loadPending() });
  /** Queued positions not yet accepted by the server. */
  readonly pending = this._pending.asReadonly();

  private readonly byKey = computed(() => byEntry(this._pending()));

  private readonly _sentCount = signal(0);
  /** Positions the server has accepted from the queue since start. */
  readonly sentCount = this._sentCount.asReadonly();

  /** The last positions by entry, read from storage once per account: rows ask on every progress tick. */
  private readonly lastKnown = linkedSignal({
    source: () => this.scope.scope(),
    computation: () => byEntry(this.read(LAST_KNOWN_KEY)),
  });

  /** When each downloaded book was last asked for, by account and item. */
  private readonly askedAt = new Map<string, number>();

  private flushing: Promise<void> | null = null;
  private rerun = false;

  constructor() {
    // Also runs on construction, flushing a queue stranded by a kill while offline (start-up online is no transition).
    // Also when a source with history comes back: what a reconnect during a share owed leaves then.
    effect(() => {
      if (this.network.isOnline() && this.owner() !== null) untracked(() => void this.reconnected());
    });

    // Reachability can recover with no status event of its own (server back up,
    // captive portal cleared) — a resume is the cheapest place to retry.
    this.appResume.resume$.subscribe(() => void this.reconnected());
  }

  private async reconnected(): Promise<void> {
    void this.clock.sync();
    await this.flush();
    await this.pullResumePoints();
  }

  /** Takes where downloaded titles were left elsewhere, so that they resume there offline. */
  async pullResumePoints(): Promise<void> {
    await Promise.all([this.pullVideoResumePoints(), this.pullBookResumePoints()]);
  }

  /** Where the server has a book item, kept for offline; null: not started. A rejection says nothing about it. */
  async pullItem(mediaId: number, itemId: number, fileId: number) {
    const owner = this.owner();
    const state = await this.streamingApi.getPlaybackState(mediaId, undefined, itemId, { silent: true });
    // A queued position stands.
    if (state && this.owner() === owner && !this.queuedPositionFor(mediaId, undefined, itemId)) {
      const { mediaFileId, positionSeconds, durationSeconds, progression, locator, completed, lastPlayedAt } = state;
      this.record({
        mediaId,
        itemId,
        mediaFileId: mediaFileId ?? fileId,
        positionSeconds,
        durationSeconds: durationSeconds ?? 0,
        completed: completed || undefined,
        extra: progression != null || locator ? { progression, locator } : undefined,
        updatedAt: Date.parse(lastPlayedAt),
      });
    }
    return state;
  }

  /** One at a time and not again for a while: a reconnect must not send a request per book at once. */
  private async pullBookResumePoints(): Promise<void> {
    const owner = this.owner();
    for (const t of this.cache.load()) {
      if (!t.book || t.status === 'failed' || t.media?.type === 'album') continue;
      const key = `${owner}|${t.book.itemId}`;
      if (Date.now() - (this.askedAt.get(key) ?? -BOOK_PULL_MS) < BOOK_PULL_MS) continue;
      if (this.owner() !== owner) return;
      this.askedAt.set(key, Date.now());
      try {
        await this.pullItem(t.mediaId, t.book.itemId, t.mediaFileId);
      } catch (e) {
        // Only an answer keeps the mark. A 500 is one too: it must not hold back the books after it.
        if (refused(e) || (e as { status?: number }).status === 500) continue;
        this.askedAt.delete(key);
        return;
      }
    }
  }

  private async pullVideoResumePoints(): Promise<void> {
    const titles = this.cache.load().filter((t) => !t.book && t.status !== 'failed');
    if (!titles.length) return;
    const owner = this.scope.suffix();
    const items = await this.streamingApi.getContinueWatching(undefined, { force: true }).catch(() => []);
    if (this.scope.suffix() !== owner) return;
    for (const { mediaId, mediaFileId, positionSeconds, durationSeconds, lastPlayedAt, ...item } of items) {
      const episodeId = item.episodeId ?? undefined;
      // A queued position stands: for a series `lastPlayedAt` is its latest, not this episode's.
      if (!titles.some((t) => t.mediaId === mediaId && t.episodeId === episodeId) || this.queuedPositionFor(mediaId, episodeId)) continue;
      const updatedAt = Date.parse(lastPlayedAt);
      const held = this.resumePositionFor(mediaId, episodeId);
      if (positionSeconds <= 0 || (held && this.newer(held, updatedAt - 1))) continue;
      this.record({ mediaId, mediaFileId, episodeId, positionSeconds, durationSeconds, updatedAt });
    }
  }

  /** The account a write belongs to: captured before a request, then handed to {@link queue} or {@link record}.
   *  Null while the players read a source without history: nothing is kept, read back or replayed. */
  owner(): string | null {
    return this.access.allows().history ? this.scope.suffix() : null;
  }

  /** The date of a position read now: saved places are compared with the server's, so in its time. */
  now(): number {
    return this.clock.serverNow();
  }

  /** A date ahead of the server's is a wrong clock's (saved by an older version): it outranks nothing. */
  private newer(p: PendingUpdate, at: number): boolean {
    return p.updatedAt > at && p.updatedAt <= this.now();
  }

  /** Record a position the server hasn't got; `send` is false when the caller makes the request itself. */
  queue(update: Omit<PendingUpdate, 'updatedAt'> & { updatedAt?: number }, owner = this.owner(), send = true) {
    if (owner === null) return;
    const key = entryKey(update.mediaId, update.episodeId ?? undefined, update.itemId);
    const prev = this.pendingOf(owner).find((p) => entryKey(p.mediaId, p.episodeId, p.itemId) === key);
    const at = update.updatedAt ?? this.now();
    const known = this.knownOf(owner).find((p) => entryKey(p.mediaId, p.episodeId, p.itemId) === key);
    // A beat can fail after a later one was saved.
    if ([prev, known].some((p) => p && this.newer(p, at))) return;
    const entry = this.record({ ...update, updatedAt: at }, owner);
    // The last beat on leaving must not erase that the video was watched.
    if (prev && entry.itemId == null && !videoFinished(entry.positionSeconds, entry.durationSeconds)) {
      entry.watchedAt = prev.watchedAt ?? (videoFinished(prev.positionSeconds, prev.durationSeconds) ? prev.updatedAt : undefined);
    }
    const next = this.pendingOf(owner).filter((p) => entryKey(p.mediaId, p.episodeId, p.itemId) !== key);
    next.push(entry);
    this.setPending(next, owner);

    // Not for another account: the current one's queue could go out before its cookie is in place.
    if (send && owner === this.owner() && this.network.isOnline()) void this.flush();
  }

  /** Note a position the server already accepted: not a sync candidate, only keeps resume points usable offline. */
  record(update: Omit<PendingUpdate, 'updatedAt'> & { updatedAt?: number }, owner = this.owner()): PendingUpdate {
    const entry: PendingUpdate = {
      ...update,
      episodeId: update.episodeId ?? undefined,
      updatedAt: update.updatedAt ?? this.now(),
    };
    if (owner === null) return entry;
    const key = entryKey(entry.mediaId, entry.episodeId, entry.itemId);
    const known = this.knownOf(owner);
    const same = (p: PendingUpdate) => entryKey(p.mediaId, p.episodeId, p.itemId) === key;
    // An answer can come back after a later page was saved: it does not take the resume point back.
    if (!known.some((p) => same(p) && this.newer(p, entry.updatedAt))) {
      const kept = known.filter((p) => !same(p));
      kept.push(entry);
      // Oldest first, so the cap drops the least recently played.
      kept.sort((a, b) => a.updatedAt - b.updatedAt);
      this.saveLastKnown(kept.slice(-LAST_KNOWN_MAX), owner);
    }
    // The server has this position: an older queued one would overwrite it on reopen.
    const pending = this.pendingOf(owner);
    const rest = pending.filter(
      (p) => entryKey(p.mediaId, p.episodeId, p.itemId) !== key || this.newer(p, entry.updatedAt) || owesWatched(p),
    );
    if (rest.length !== pending.length) this.setPending(rest, owner);
    return entry;
  }

  /** Position the server has not seen yet, or null. Overlay it on API reads:
   *  by construction it is newer than anything they can return. */
  queuedPositionFor(mediaId: number, episodeId?: number, itemId?: number): PendingUpdate | null {
    if (this.owner() === null) return null;
    return this.byKey().get(entryKey(mediaId, episodeId ?? undefined, itemId)) ?? null;
  }

  /** Layer queued positions over a server-sourced progress list. */
  overlayProgress<
    T extends {
      mediaId: number;
      episodeId: number | null;
      positionSeconds: number;
      durationSeconds: number;
      progressPercent: number;
    },
  >(items: T[]): T[] {
    const queued = this.byKey();
    if (!queued.size) return items;
    return items.map((item) => {
      const q = queued.get(entryKey(item.mediaId, item.episodeId ?? undefined));
      if (!q) return item;
      const durationSeconds = q.durationSeconds || item.durationSeconds;
      return {
        ...item,
        positionSeconds: q.positionSeconds,
        durationSeconds,
        progressPercent: durationSeconds
          ? Math.min(100, (q.positionSeconds / durationSeconds) * 100)
          : item.progressPercent,
      };
    });
  }

  /** Best resume point known without the server: the queued position if there
   *  is one, else the last one this device played. */
  resumePositionFor(mediaId: number, episodeId?: number, itemId?: number): PendingUpdate | null {
    if (this.owner() === null) return null;
    const queued = this.queuedPositionFor(mediaId, episodeId, itemId);
    const key = entryKey(mediaId, episodeId ?? undefined, itemId);
    const known = this.lastKnown().get(key) ?? null;
    return queued && (!known || queued.updatedAt >= known.updatedAt) ? queued : known;
  }

  /** Where this device left a download, for the list and its cards; reads signals. */
  progressFor(task: DownloadTask): { positionS: number; percent: number; watched: boolean; openedAt?: number; watchedSince?: number } {
    const known = this.resumePositionFor(task.mediaId, task.episodeId, task.book?.itemId);
    if (!known) return { positionS: 0, percent: 0, watched: false };
    const { positionSeconds: positionS, watchedAt, updatedAt } = known;
    const duration = known.durationSeconds || task.durationS || 0;
    const finished = videoFinished(positionS, duration);
    return {
      positionS,
      percent: duration ? Math.min(100, (positionS / duration) * 100) : 0,
      watched: !!watchedAt || finished,
      openedAt: updatedAt,
      watchedSince: watchedAt ?? (finished ? updatedAt : undefined),
    };
  }

  /** A "watched" the server has not had for this item: a newer position sent first would get it dropped. */
  owesWatched(mediaId: number, episodeId?: number): boolean {
    const p = this.queuedPositionFor(mediaId, episodeId);
    return !!p && owesWatched(p);
  }

  /** Push the queue; a call during a pass joins it and schedules one more, so mid-flush entries are neither stranded nor sent twice. */
  flush(): Promise<void> {
    if (this.owner() === null) return Promise.resolve();
    if (this.flushing) {
      this.rerun = true;
      return this.flushing;
    }
    this.flushing = (async () => {
      try {
        do {
          this.rerun = false;
          await this.runFlush();
        } while (this.rerun);
      } finally {
        this.flushing = null;
      }
    })();
    return this.flushing;
  }

  private async runFlush() {
    const owner = this.scope.suffix();
    const pending = this._pending();
    if (!pending.length) return;
    // A switch mid-pass would send the rest with the next account's credentials.
    const left = () => this.scope.suffix() !== owner;

    const sent: PendingUpdate[] = [];
    for (const update of pending) {
      if (left()) break;
      try {
        if (update.watchedAt) {
          await this.streamingApi.updatePlaybackState(update.mediaId, {
            positionSeconds: update.durationSeconds,
            durationSeconds: update.durationSeconds,
            mediaFileId: update.mediaFileId,
            episodeId: update.episodeId,
            playedAt: update.watchedAt,
          });
          if (left()) break;
        }
        await this.streamingApi.updatePlaybackState(update.mediaId, {
          ...update.extra,
          itemId: update.itemId,
          positionSeconds: update.positionSeconds,
          durationSeconds: update.durationSeconds,
          mediaFileId: update.mediaFileId,
          episodeId: update.episodeId,
          playedAt: this.stampFor(update),
        });
        sent.push(update);
        this._sentCount.update((n) => n + 1);
      } catch (e) {
        // An entry the server always refuses would block the queue for good: drop it and go on.
        if (refused(e)) {
          console.warn('Dropping a playback position the server refuses', update.mediaId, e);
          sent.push(update);
          continue;
        }
        // No answer: the rest would fail too. Any other failure keeps this entry and lets the others through.
        if (isUnreachable(e as HttpErrorResponse)) break;
      }
    }
    if (!sent.length) return;

    // Filter the live queue, not the snapshot: queue() may have replaced an entry mid-PUT and the newer position must survive.
    const sentByKey = new Map(sent.map((u) => [entryKey(u.mediaId, u.episodeId, u.itemId), u] as const));
    this.setPending(
      this.pendingOf(owner).filter((p) => {
        const s = sentByKey.get(entryKey(p.mediaId, p.episodeId, p.itemId));
        return !s || p.updatedAt > s.updatedAt;
      }),
      owner,
    );

    // Continue-watching and the resume points come out of the SWR cache, which
    // still holds the positions we just superseded.
    await invalidateResource('/api/playback');
    // Lazy so the sync service does not instantiate auto-download at startup.
    void this.injector.get(AutoDownloadService).reconcile('offline-sync');
  }

  /** When the server should date a queued write; unset for one it can date itself. */
  private stampFor(update: PendingUpdate): number | undefined {
    const live = owesWatched(update) && !update.watchedAt && this.now() - update.updatedAt < LIVE_WRITE_MS;
    return live ? undefined : update.updatedAt || undefined;
  }

  private read(key: string, owner = this.scope.suffix()): PendingUpdate[] {
    try {
      const raw: PendingUpdate[] = JSON.parse(readDurable(`${key}.${owner}`) ?? '[]');
      return raw.map((p) => ({ ...p, updatedAt: p.updatedAt ?? 0 }));
    } catch {
      return [];
    }
  }

  /** Another account's lists are only in storage: theirs is written where they will read it. */
  private write(key: string, entries: PendingUpdate[], owner: string) {
    if (owner !== this.owner() || this.scope.canPersist()) writeDurable(`${key}.${owner}`, JSON.stringify(entries));
  }

  private loadPending(): PendingUpdate[] {
    return this.read(STORAGE_KEY);
  }

  private pendingOf(owner: string): PendingUpdate[] {
    return owner === this.owner() ? this._pending() : this.read(STORAGE_KEY, owner);
  }

  private knownOf(owner: string): PendingUpdate[] {
    return owner === this.owner() ? [...untracked(this.lastKnown).values()] : this.read(LAST_KNOWN_KEY, owner);
  }

  private setPending(pending: PendingUpdate[], owner: string) {
    if (owner === this.owner()) this._pending.set(pending);
    this.write(STORAGE_KEY, pending, owner);
  }

  private saveLastKnown(entries: PendingUpdate[], owner: string) {
    this.write(LAST_KNOWN_KEY, entries, owner);
    if (owner === this.owner()) this.lastKnown.set(byEntry(entries));
  }
}
