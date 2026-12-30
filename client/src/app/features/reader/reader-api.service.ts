import { Injectable, inject } from '@angular/core';
import { HttpClient, HttpContext } from '@angular/common/http';
import { firstValueFrom } from 'rxjs';
import { TranslateService } from '@ngx-translate/core';
import { HttpFetcher, Link, Manifest, Publication, type FetchImplementation, type Locator } from '@readium/shared';
import { NetworkService } from '../../core/services/network.service';
import { OfflineBookStoreService } from '../../core/services/offline-book-store.service';
import { OfflinePlaybackSyncService } from '../../core/services/offline-playback-sync.service';
import { SseService } from '../../core/services/sse.service';
import { StreamingApiService } from '../../core/services/api/streaming-api.service';
import { ToastService } from '../../core/services/toast.service';
import { SKIP_ERROR_TOAST } from '../../core/interceptors/error.interceptor';

/** The item being read: its media, its id and the file whose beat carries the progress. */
export interface ReaderTarget {
  mediaId: number;
  itemId: number;
  fileId: number;
  /** Storage key of the copy on the device, when the book was downloaded. */
  localKey?: string;
}

/** Where a reader stands: `progression` 0..1 over the whole book, `locator` a Readium locator (or a PDF page). */
export interface ReaderProgress {
  progression: number;
  locator: Record<string, unknown>;
}

export interface ProgressSave {
  target: ReaderTarget;
  progress: ReaderProgress;
  at: number;
  owner: string;
}

export interface OpenedPublication {
  publication: Publication;
  positions: Locator[];
}

/** Every server call of the reader:
 *  - `/api/books/{itemId}/pub/*`: Readium manifest, positions and sanitised resources (EPUB);
 *  - `PUT /api/playback/media/{mediaId}/state`: the progression and locator of the item. */
@Injectable({ providedIn: 'root' })
export class ReaderApiService {
  private readonly http = inject(HttpClient);
  private readonly store = inject(OfflineBookStoreService);
  private readonly network = inject(NetworkService);
  private readonly sync = inject(OfflinePlaybackSyncService);
  private readonly streaming = inject(StreamingApiService);
  private readonly sse = inject(SseService);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);
  /** Items whose saved place could not be read: nothing read now may replace it. */
  private readonly unknown = new Set<number>();

  manifestUrl(itemId: number): string {
    return this.store.manifestUrl(itemId);
  }

  async open(itemId: number): Promise<OpenedPublication> {
    const selfUrl = this.manifestUrl(itemId);
    const fetcher = new HttpFetcher(this.authedFetch, selfUrl);
    const json = await fetcher.get(new Link({ href: 'manifest.json' })).readAsJSON();
    const manifest = Manifest.deserialize(json);
    if (!manifest) throw new Error('Invalid publication manifest');
    manifest.setSelfLink(selfUrl);
    const publication = new Publication({ manifest, fetcher });
    return { publication, positions: await publication.positionsFromManifest() };
  }

  /** A chapter's markup with its resources left as written: its text needs none of them. */
  async markup(itemId: number, link: Link): Promise<string> {
    const url = link.toURL(this.manifestUrl(itemId));
    if (!url) throw new Error(`Invalid href ${link.href}`);
    const res = await this.store.fetch(url, undefined, false);
    if (!res.ok) throw new Error(`${res.status} ${url}`);
    return res.text();
  }

  /** Lets go of what the chapters of the book held while it was open. */
  release(itemId: number): void {
    this.store.release(itemId);
  }

  /** Null when the user has not started the item. Without the server, the last position this device saved. */
  async loadProgress(t: ReaderTarget): Promise<Partial<ReaderProgress> | null> {
    this.unknown.delete(t.itemId);
    const local = () => (this.sync.resumePositionFor(t.mediaId, undefined, t.itemId)?.extra as Partial<ReaderProgress> | undefined) ?? null;
    if (!this.network.isOnline()) return local();
    // Replayed first: the server's playedAt guard orders it against progress from another device. An entry still queued is the newest this device has.
    await this.sync.flush();
    const queued = this.sync.queuedPositionFor(t.mediaId, undefined, t.itemId)?.extra as Partial<ReaderProgress> | undefined;
    if (queued) return queued;
    try {
      return await this.sync.pullItem(t.mediaId, t.itemId, t.fileId);
    } catch {
      const kept = local();
      // Unknown is not "not started".
      if (!kept) {
        this.unknown.add(t.itemId);
        this.toast.error(this.translate.instant('reader.position_not_saved'));
      }
      return kept;
    }
  }

  /** A report dated, and given to its account, when the page was read. */
  stamp(target: ReaderTarget, progress: ReaderProgress): ProgressSave {
    return { target, progress, at: this.sync.now(), owner: this.sync.owner() };
  }

  /** Queued on the device before anything is sent: a hung or killed request loses nothing. */
  queueProgress(s: ProgressSave): void {
    if (this.unknown.has(s.target.itemId)) return;
    this.sync.queue(this.entry(s), s.owner, false);
  }

  /** A text beat names the item and carries no time; the server finishes the item at 0.99. A queued one it does not take is replayed later. */
  async saveProgress(s: ProgressSave): Promise<void> {
    const { mediaId, itemId, fileId } = s.target;
    // Ask again: saving starts once the server says there is no place to lose.
    if (this.unknown.has(itemId) && this.network.isOnline() && s.owner === this.sync.owner()) {
      if (await this.sync.pullItem(mediaId, itemId, fileId)) return;
      this.unknown.delete(itemId);
      this.queueProgress(s);
    }
    if (!this.sendable(s)) return;
    await firstValueFrom(this.http.put<void>(`/api/playback/media/${s.target.mediaId}/state`, this.beat(s), { context: silent() }));
    this.sync.record(this.entry(s), s.owner);
  }

  /** A save for a page going away: a keepalive request outlives the unload, which an HttpClient call does not. */
  saveProgressOnExit(s: ProgressSave): void {
    this.queueProgress(s);
    if (!this.sendable(s)) return;
    const { url, init } = this.streaming.positionRequest(s.target.mediaId);
    fetch(url, { ...init, body: JSON.stringify(this.beat(s)) })
      .then((r) => {
        if (r.ok) this.sync.record(this.entry(s), s.owner);
      })
      .catch(() => undefined);
  }

  private sendable(s: ProgressSave): boolean {
    return this.network.isOnline() && s.owner === this.sync.owner() && !this.unknown.has(s.target.itemId);
  }

  private entry({ target, progress, at }: ProgressSave) {
    return { mediaId: target.mediaId, mediaFileId: target.fileId, itemId: target.itemId, positionSeconds: 0, durationSeconds: 0, extra: { ...progress }, updatedAt: at };
  }

  private beat({ target, progress }: ProgressSave) {
    return { positionSeconds: 0, durationSeconds: 0, mediaFileId: target.fileId, itemId: target.itemId, sseConnectionId: this.sse.connectionId(), ...progress };
  }

  /** The toolkit's own fetches: a stored resource of a downloaded book, else the network with the app's credentials. */
  private readonly authedFetch: FetchImplementation = (input, init) => this.store.fetch(input, init);
}

/** A resume lookup or a background save failing must not toast over a page being read. */
const silent = () => new HttpContext().set(SKIP_ERROR_TOAST, true);
