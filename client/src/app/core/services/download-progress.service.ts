import { HttpClient } from '@angular/common/http';
import { Injectable, computed, inject, signal } from '@angular/core';
import { firstValueFrom } from 'rxjs';
import { MediaType } from '../enums/media-type.enum';
import { DownloadProgressState, ProgressPhase } from '../enums/download-progress-state.enum';
import { foldLeaves } from '../../shared/utils/download-format';
import { kindOf } from '../media-kinds';
import type { DownloadWant } from './api/acquisition.model';
import { SERVER_SINCE, ServerVersionService } from './server-version.service';

/** Identifies one download within a season: `ref:<r>` is the reporter's identity (two releases of one episode stay two leaves),
 *  `pending:<scope>` is the placeholder a grab puts up before any download exists. */
export type LeafKey = `ref:${string}` | `pending:${string}`;

/** One in-flight download contributing to a media's download progress. */
export interface DownloadLeaf {
  /** The reporter's identity of the download (`search:<groupId>:<itemId>` for a search). */
  ref?: string;
  percent: number; // 0–100
  state: ProgressPhase;
  /** The episode this download is for, when it names one. Held on the leaf
   *  rather than in its key, which identifies the download itself. */
  episodeNumber?: number;
  /** This download's own speed and ETA, per leaf because concurrent episodes tick independently. */
  dlspeed?: number;
  eta?: number;
  /** Bytes of the release, null while unknown. */
  size?: number | null;
  /** The items this download covers (album tracks); absent means the whole media. */
  itemIds?: number[];
  /** The queue row behind it, null while none is; absent from a server before 7.9.0. */
  queueId?: number | null;
  want?: DownloadWant;
}

export interface SeasonProgress {
  leaves: Map<LeafKey, DownloadLeaf>;
}

/** Live download progress for one media, keyed by `mediaId`; a series holds per-(season, leaf) progress in `seasons` and the folded
 *  rollup in `state`/`percent`, a movie folds straight onto the entry. */
export interface MediaDownloadProgress {
  mediaId: number;
  mediaType: MediaType;
  percent: number | null; // active-weighted mean; null when nothing is active
  state: ProgressPhase; // dominant state across all leaves
  dlspeed: number;
  eta: number;
  seasons?: Map<number, SeasonProgress>;
  /** A flat media (movie, album): its downloads, to place each on the items it covers. */
  leaves?: DownloadLeaf[];
}

/** One download inside a `download.progress` snapshot. */
export interface DownloadProgressItem {
  ref: string;
  seasonNumber?: number;
  episodeNumber?: number;
  progress: number; // 0–1
  dlspeed: number;
  eta: number;
  size?: number | null;
  state: DownloadProgressState;
  itemIds?: number[];
  queueId?: number | null;
  want?: DownloadWant;
}

/** Payload of `download.progress`: every download in flight for one media, as a replacement, never a delta.
 *  Absence is removal, and an empty `downloads` retires the media. */
export interface DownloadProgressEvent {
  mediaId: number;
  mediaType: MediaType;
  downloads: DownloadProgressItem[];
}

/** Folds every season leaf into the media-level state, percent, speed and ETA (callers pass at least one leaf).
 *  Speed sums across concurrent downloads; ETA is the longest. */
function rollupSeasons(seasons: Map<number, SeasonProgress>): {
  state: ProgressPhase;
  percent: number | null;
  dlspeed: number;
  eta: number;
} {
  const leaves: DownloadLeaf[] = [];
  for (const sp of seasons.values()) {
    for (const l of sp.leaves.values()) leaves.push(l);
  }
  const f = foldLeaves(leaves);
  return {
    state: f.state || 'active',
    percent: f.percent,
    dlspeed: leaves.reduce((a, l) => a + (l.dlspeed ?? 0), 0),
    eta: leaves.reduce((a, l) => Math.max(a, l.eta ?? 0), 0),
  };
}

function toLeaf(d: DownloadProgressItem): DownloadLeaf {
  return {
    ref: d.ref,
    size: d.size ?? null,
    percent: Math.round(d.progress * 100),
    state: d.state,
    episodeNumber: d.episodeNumber,
    dlspeed: d.dlspeed,
    eta: d.eta,
    queueId: d.queueId,
    ...(d.itemIds ? { itemIds: d.itemIds } : {}),
    ...(d.want ? { want: d.want } : {}),
  };
}

/** Build a media entry from one snapshot. A series groups by season; a movie folds flat. */
function toEntry(e: DownloadProgressEvent): MediaDownloadProgress | null {
  if (!e.downloads.length) return null;

  if (!kindOf(e.mediaType).hasSeasons) {
    const leaves = e.downloads.map(toLeaf);
    const f = foldLeaves(leaves);
    return {
      leaves,
      mediaId: e.mediaId,
      mediaType: e.mediaType,
      percent: f.percent,
      state: f.state || 'active',
      dlspeed: e.downloads.reduce((a, d) => a + d.dlspeed, 0),
      eta: e.downloads.reduce((a, d) => Math.max(a, d.eta), 0),
    };
  }

  const seasons = new Map<number, SeasonProgress>();
  for (const d of e.downloads) {
    // A series download not attributed to a season can't be placed; merging it onto another leaf would misattribute its percent.
    if (d.seasonNumber == null) continue;
    const leaves = seasons.get(d.seasonNumber)?.leaves ?? new Map<LeafKey, DownloadLeaf>();
    leaves.set(`ref:${d.ref}`, toLeaf(d));
    seasons.set(d.seasonNumber, { leaves });
  }
  if (!seasons.size) return null;
  return {
    mediaId: e.mediaId,
    mediaType: e.mediaType,
    seasons,
    ...rollupSeasons(seasons),
  };
}

/** App-wide store of in-flight download progress, fed by `download.progress` SSE events; status is derived on read via `download-format`.
 *  Snapshots are replaced per media. */
@Injectable({ providedIn: 'root' })
export class DownloadProgressService {
  /** Server truth. Never merged into, only replaced per media. */
  private readonly reported = signal<Map<number, MediaDownloadProgress>>(new Map());

  readonly progress = this.reported.asReadonly();

  private readonly http = inject(HttpClient);
  private readonly serverVersion = inject(ServerVersionService);
  /** Media a snapshot arrived for since the stream connected: a later read of the server's state must not replace them. */
  private readonly touched = new Set<number>();
  /** Reread the media of an open page, by media id. */
  private readonly readers = new Map<number, () => Promise<unknown>>();
  /** Snapshots waiting for their page's reread, the newest per media. */
  private readonly held = new Map<number, DownloadProgressEvent>();

  /** Drop everything, for the SSE connect snapshot: `hydrate` re-states whatever is still in flight,
   *  and anything that ended while the stream was down never will. */
  reset(): void {
    if (this.reported().size) this.reported.set(new Map());
    this.touched.clear();
    this.held.clear();
  }

  /** Has a snapshot that ends one of this media's downloads wait for `read`: the end and what the server says of the unit show together. */
  rereadOnEnd(mediaId: number, read: () => Promise<unknown>): () => void {
    this.readers.set(mediaId, read);
    return () => {
      if (this.readers.get(mediaId) === read) this.readers.delete(mediaId);
    };
  }

  /** Reads what is in flight now: snapshots are pushed on change only, so a client that connects late learns the rest here. */
  async hydrate(): Promise<void> {
    if (!(await this.serverVersion.supportsWhenKnown(SERVER_SINCE.downloadProgress))) return;
    let snapshots: DownloadProgressEvent[];
    try {
      snapshots = await firstValueFrom(this.http.get<DownloadProgressEvent[]>('/api/acquisition/progress'));
    } catch {
      return;
    }
    for (const e of snapshots) {
      if (!this.touched.has(e.mediaId)) this.applyProgress(e);
    }
  }

  /** Apply one media's snapshot, replacing whatever was held for it. */
  applyProgress(e: DownloadProgressEvent): void {
    this.touched.add(e.mediaId);
    const read = this.readers.get(e.mediaId);
    if (this.held.has(e.mediaId)) this.held.set(e.mediaId, e);
    else if (read && this.ends(e)) void this.holdFor(read, e);
    else this.store(e);
  }

  private async holdFor(read: () => Promise<unknown>, e: DownloadProgressEvent): Promise<void> {
    this.held.set(e.mediaId, e);
    await read().catch(() => undefined);
    const newest = this.held.get(e.mediaId);
    this.held.delete(e.mediaId);
    if (!newest) return;
    this.store(e);
    // One that came meanwhile may end more than the read knew of.
    if (newest !== e) this.applyProgress(newest);
  }

  /** Whether a download held now is absent from the snapshot. */
  private ends(e: DownloadProgressEvent): boolean {
    const cur = this.reported().get(e.mediaId);
    const leaves = cur?.seasons ? [...cur.seasons.values()].flatMap((s) => [...s.leaves.values()]) : (cur?.leaves ?? []);
    const kept = new Set(e.downloads.map((d) => d.ref));
    return leaves.some((l) => !kept.has(l.ref!));
  }

  private store(e: DownloadProgressEvent): void {
    const entry = toEntry(e);

    this.reported.update((prev) => {
      if (!entry) {
        if (!prev.has(e.mediaId)) return prev;
        const next = new Map(prev);
        next.delete(e.mediaId);
        return next;
      }
      return new Map(prev).set(e.mediaId, entry);
    });
  }
}
