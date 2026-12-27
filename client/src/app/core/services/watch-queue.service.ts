import { HttpContext, HttpErrorResponse } from '@angular/common/http';
import { Injectable, Injector, computed, effect, inject, signal, untracked } from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { TranslateService } from '@ngx-translate/core';
import { SKIP_ERROR_TOAST, extractMessage } from '../interceptors/error.interceptor';
import { AddToPlaylistBody, Playlist, PlaylistItem, PlaylistsApiService } from './api/playlists-api.service';
import { AppResumeService } from './app-resume.service';
import { AuthService } from './auth.service';
import { MediaStartService } from './media-start.service';
import { NetworkService } from './network.service';
import { PlaybackSession } from './playback/playback-session';
import { RemoteService } from './remote.service';
import { SERVER_SINCE, ServerVersionService } from './server-version.service';
import { SseService } from './sse.service';
import { ToastAction, ToastService } from './toast.service';
import { TvService } from './tv.service';

const DUPLICATE = 'errors.media_already_in_playlist';

/** The account's video queue, a system playlist: the one reader and writer of it on this client. */
@Injectable({ providedIn: 'root' })
export class WatchQueueService {
  private readonly api = inject(PlaylistsApiService);
  private readonly auth = inject(AuthService);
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

  constructor() {
    const userId = computed(() => this.auth.user()?.id);
    effect(() => {
      userId();
      this.supported();
      untracked(() => {
        this.forget();
        void this.refresh();
      });
    });
    inject(SseService)
      .on('playlist.changed')
      .pipe(takeUntilDestroyed())
      .subscribe((e) => {
        const id = e['playlistId'] as number;
        if (id === this._playlist()?.id || !this.known.has(id)) void this.refresh();
      });
    // Also fires when a dropped event stream is dialled again.
    inject(AppResumeService).resume$.pipe(takeUntilDestroyed()).subscribe(() => void this.refresh());
  }

  async refresh(): Promise<void> {
    if (!this.auth.user() || !this.supported()) return;
    const generation = ++this.generation;
    try {
      const all = await this.api.list({ force: true });
      const queue = all.find((p) => p.queue === 'video') ?? null;
      const rows = queue ? await this.api.items(queue.id, { force: true }) : [];
      if (generation !== this.generation) return;
      this.known = new Set(all.map((p) => p.id));
      this._playlist.set(queue);
      this._rows.set(rows);
    } catch (err) {
      console.warn('[watch-queue] refresh failed', err);
    }
  }

  async add(target: AddToPlaylistBody): Promise<void> {
    // The interceptor has already told the user why a create failed.
    const queue = this._playlist()
      ?? (await this.api.create({ name: this.translate.instant('queue.title'), queue: 'video' }).catch(() => null));
    if (!queue) return;
    try {
      const { added } = await this.api.addItem(queue.id, target, new HttpContext().set(SKIP_ERROR_TOAST, true));
      if (added) this.toast.success(this.translate.instant('queue.added'), undefined, ...this.playAction());
      else this.toast.info(this.translate.instant('queue.already'));
    } catch (err) {
      const http = err as HttpErrorResponse;
      if (http.error?.message === DUPLICATE) this.toast.info(this.translate.instant('queue.already'));
      else this.toast.error(extractMessage(http, this.translate));
    }
    await this.refresh();
  }

  /** Play on the "added" toast, unless a video already plays or a TV remote would have to reach it. */
  private playAction(): ToastAction[] {
    if (this.tv.isTv() || this.injector.get(PlaybackSession).output()?.snapshot()) return [];
    const run = () => {
      const head = this._rows()[0];
      if (head) void this.injector.get(MediaStartService).playRow(head);
    };
    return [{ label: this.translate.instant('player.play'), run }];
  }

  remove(row: PlaylistItem): Promise<void> {
    return this.write((id) => this.api.removeItem(id, row.itemId));
  }

  /** A stale order is refused: the reload then shows the current one. */
  reorder(itemIds: number[]): Promise<void> {
    return this.write((id) => this.api.reorder(id, itemIds));
  }

  /** The next add recreates it. */
  clear(): Promise<void> {
    return this.write((id) => this.api.remove(id));
  }

  private async write(call: (id: number) => Promise<unknown>): Promise<void> {
    const queue = this._playlist();
    if (!queue) return;
    // The interceptor has already surfaced a refusal.
    await call(queue.id).catch(() => {});
    await this.refresh();
  }

  private forget(): void {
    this.generation++;
    this.known = new Set();
    this._playlist.set(null);
    this._rows.set([]);
  }
}
