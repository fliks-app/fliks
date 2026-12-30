import { HttpContext, HttpErrorResponse } from '@angular/common/http';
import { Injectable, Injector, computed, effect, inject, signal, untracked } from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { TranslateService } from '@ngx-translate/core';
import type { CacheRead } from '../interceptors/cache.interceptor';
import { SKIP_ERROR_TOAST, extractMessage } from '../interceptors/error.interceptor';
import { AddToPlaylistBody, Playlist, PlaylistItem, PlaylistsApiService } from './api/playlists-api.service';
import { AppResumeService } from './app-resume.service';
import { AuthService } from './auth.service';
import { ConfirmationService } from './confirmation.service';
import { MediaStartService } from './media-start.service';
import { NetworkService } from './network.service';
import { PlaybackSession } from './playback/playback-session';
import { RemoteService } from './remote.service';
import { sameTarget } from './remote-target-id';
import { SERVER_SINCE, ServerVersionService } from './server-version.service';
import { SseService } from './sse.service';
import { ToastAction, ToastService } from './toast.service';
import { TvService } from './tv.service';

const DUPLICATE = 'errors.media_already_in_playlist';
/** A write's answer and its own event land together: one read serves both. */
const MERGE_MS = 100;

/** The account's video queue, a system playlist: the one reader and writer of it on this client. */
@Injectable({ providedIn: 'root' })
export class WatchQueueService {
  private readonly api = inject(PlaylistsApiService);
  private readonly auth = inject(AuthService);
  private readonly confirmation = inject(ConfirmationService);
  private readonly network = inject(NetworkService);
  private readonly remote = inject(RemoteService);
  private readonly serverVersion = inject(ServerVersionService);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);
  private readonly tv = inject(TvService);
  /** The player services are read on use: they read the queue themselves. */
  private readonly injector = inject(Injector);

  private readonly _playlist = signal<Playlist | null>(null);
  private readonly _rows = signal<PlaylistItem[]>([]);
  readonly playlist = this._playlist.asReadonly();
  readonly rows = this._rows.asReadonly();

  private readonly supported = computed(() => this.serverVersion.supports(SERVER_SINCE.watchQueue));
  /** An add goes to this account's queue, which another account's device does not play. */
  readonly offered = computed(
    () => this.supported() && this.network.isOnline() && !this.remote.observedTarget()?.ownerUsername,
  );

  /** Ids of the last list read: an event naming another one may be a new queue (first add, or after a clear). */
  private known = new Set<number>();
  private generation = 0;
  /** What the next read must cover; `rows` when only the queue's own content changed. */
  private wanted: 'rows' | 'all' | null = null;
  private reading: Promise<void> | null = null;
  /** A network answer is shown: a late cached one must not replace it. */
  private fresh = false;

  constructor() {
    const sse = inject(SseService);
    const userId = computed(() => this.auth.user()?.id);
    effect(() => {
      userId();
      this.supported();
      untracked(() => {
        this.forget();
        // No stream yet: paint from the cache, the read on connect brings the truth.
        if (sse.connected()) void this.refresh();
        else void this.paint();
      });
    });
    sse
      .on('playlist.changed')
      .pipe(takeUntilDestroyed())
      .subscribe((e) => {
        const id = e['playlistId'] as number;
        if (id === this._playlist()?.id) void this.refresh('rows');
        else if (!this.known.has(id)) void this.refresh();
      });
    // Changes made while no stream was open sent this client no event.
    effect(() => {
      if (sse.connected()) untracked(() => void this.refresh());
    });
    // Progress moves without a `playlist.changed`. Admins also hear other accounts' stops, which move nothing here.
    sse.stopped.pipe(takeUntilDestroyed()).subscribe(({ targetId }) => {
      const other = this.remote.targets().find((t) => sameTarget(t.targetId, targetId))?.ownerUsername;
      if (this._playlist() && !other) void this.refresh('rows');
    });
    // Also fires when a dropped event stream is dialled again.
    inject(AppResumeService).resume$.pipe(takeUntilDestroyed()).subscribe(() => void this.refresh());
  }

  /** Calls made before a read starts share it; one made during it gets one more. */
  refresh(scope: 'rows' | 'all' = 'all'): Promise<void> {
    if (!this.auth.user() || !this.supported()) return Promise.resolve();
    if (scope === 'all' || !this.wanted) this.wanted = scope;
    return (this.reading ??= this.drain());
  }

  private async drain(): Promise<void> {
    await new Promise((resolve) => setTimeout(resolve, MERGE_MS));
    while (this.wanted) {
      const scope = this.wanted;
      this.wanted = null;
      await this.read(scope);
    }
    this.reading = null;
  }

  private paint(): Promise<void> {
    return this.auth.user() && this.supported() ? this.read('all', { known: true }) : Promise.resolve();
  }

  private async read(scope: 'rows' | 'all', opts: CacheRead = { force: true }): Promise<void> {
    const generation = this.generation;
    try {
      const id = this._playlist()?.id;
      if (scope === 'rows' && id != null) {
        // A failure may be a queue cleared elsewhere: the full read below finds out.
        const rows = await this.rowsOf(id, opts).catch(() => null);
        if (generation !== this.generation) return;
        if (rows) return this.show(rows);
      }
      const all = await this.api.list(opts);
      const queue = all.find((p) => p.queue === 'video') ?? null;
      const rows = queue ? await this.rowsOf(queue.id, opts) : [];
      if (generation !== this.generation || (opts.known && this.fresh)) return;
      this.known = new Set(all.map((p) => p.id));
      this._playlist.set(queue);
      this.show(rows, !opts.known);
    } catch (err) {
      console.warn('[watch-queue] refresh failed', err);
    }
  }

  private show(rows: PlaylistItem[], fresh = true): void {
    this.fresh ||= fresh;
    this._rows.set(rows);
  }

  private rowsOf(id: number, opts: CacheRead): Promise<PlaylistItem[]> {
    return this.api.items(id, opts, new HttpContext().set(SKIP_ERROR_TOAST, true));
  }

  async add(target: AddToPlaylistBody): Promise<void> {
    let queue = this._playlist() ?? (await this.open());
    if (!queue) return;
    const post = (id: number) => this.api.addItem(id, target, new HttpContext().set(SKIP_ERROR_TOAST, true));
    try {
      const { added, playable } = await post(queue.id).catch(async (err: HttpErrorResponse) => {
        if (err.status !== 404) throw err;
        // Cleared since the last read: find the new queue, or make one, and try once more.
        this.empty();
        queue = await this.open();
        if (!queue) throw err;
        return post(queue.id);
      });
      // The rows are read first: Play needs the head of a queue this add may have just made.
      await this.refresh(this._playlist() ? 'rows' : 'all');
      if (added) this.toast.success(this.translate.instant('queue.added'), undefined, ...this.playAction());
      else this.toast.info(this.translate.instant(playable === 0 ? 'queue.nothing' : 'queue.already'));
      return;
    } catch (err) {
      const http = err as HttpErrorResponse;
      if (http.error?.message === DUPLICATE) this.toast.info(this.translate.instant('queue.already'));
      else this.toast.error(extractMessage(http, this.translate));
    }
    await this.refresh(this._playlist() ? 'rows' : 'all');
  }

  /** Find-or-create. The interceptor has already told the user why it failed. */
  private open(): Promise<Playlist | null> {
    return this.api.create({ name: this.translate.instant('queue.title'), queue: 'video' }).catch(() => null);
  }

  /** Play on the "added" toast, unless a video already plays or a TV remote would have to reach it. */
  private playAction(): ToastAction[] {
    const session = this.injector.get(PlaybackSession);
    if (this.tv.isTv() || session.videoPlaying()) return [];
    const run = () => {
      // A video may have started since the toast appeared.
      const rows = this._rows();
      if (rows.length && !session.videoPlaying()) void this.injector.get(MediaStartService).playFirst(rows);
    };
    return [{ label: this.translate.instant('player.play'), run }];
  }

  /** `silent` for a skip: the progress write may have removed the row already. */
  remove(row: PlaylistItem, opts: { silent?: boolean } = {}): Promise<void> {
    const context = opts.silent ? new HttpContext().set(SKIP_ERROR_TOAST, true) : undefined;
    return this.write((id) => this.api.removeItem(id, row.itemId, context));
  }

  /** A stale order is refused: the reload then shows the current one. */
  reorder(itemIds: number[]): Promise<void> {
    return this.write((id) => this.api.reorder(id, itemIds));
  }

  /** Asks first; false when declined. The next add recreates it. */
  async clear(): Promise<boolean> {
    const confirmed = await this.confirmation.confirm({
      title: this.translate.instant('queue.clear'),
      message: this.translate.instant('queue.clear_confirm'),
      confirmLabel: this.translate.instant('queue.clear'),
      variant: 'danger',
    });
    if (confirmed) await this.write((id) => this.api.remove(id).then(() => this.empty()));
    return confirmed;
  }

  private async write(call: (id: number) => Promise<unknown>): Promise<void> {
    const queue = this._playlist();
    if (!queue) return;
    // The interceptor has already surfaced a refusal. A new array undoes the page's optimistic edit,
    // even when the reread answers the same cached body or fails too.
    await call(queue.id).catch(() => this._rows.update((rows) => [...rows]));
    await this.refresh(this._playlist() ? 'rows' : 'all');
  }

  private forget(): void {
    this.known = new Set();
    this.empty();
  }

  /** Drops the queue shown, and any read of it still in flight. */
  private empty(): void {
    this.generation++;
    this.fresh = false;
    this._playlist.set(null);
    this._rows.set([]);
  }
}
