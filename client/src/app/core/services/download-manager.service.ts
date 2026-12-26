import { Injectable, inject, computed, effect, signal, untracked, type Signal } from '@angular/core';
import { OfflinePlaybackSyncService } from './offline-playback-sync.service';
import { merge } from 'rxjs';
import { TranslateService } from '@ngx-translate/core';
import { StreamingApiService } from './api/streaming-api.service';
import { MediaService, type Episode, type Media } from './api/media.service';
import { DownloadCacheService, type DownloadTask } from './download-cache.service';
import { isActive, type DownloadFailure, type DownloadStatus, isPausable, isTransferring, meanPercent } from './download-status';
import { AuthService } from './auth.service';
import type { MusicTrackRequest } from './audio-player/music-queue';
import { DownloadSettingsService } from './download-settings.service';
import { DownloadAssetsService } from './download-assets.service';
import { ImageCacheService } from './image-cache.service';
import { NetworkService } from './network.service';
import { ToastService } from './toast.service';
import { isPrepared, type DownloadTransport, type LocalCopy, type TransportEvent } from './download-transport/download-transport';
import { failureOfError } from './download-transport/failure';
import { VIDEO_TRANSPORT } from './download-transport/video-transport';
import { BookDownloadRefused, FilesDownloadTransport, bookTargetOf, type BookDownloadTarget } from './download-transport/files-download-transport';

/** Something to put on the device: a movie, or one episode of a series. */
export interface DownloadTarget {
  mediaId: number;
  episodeId?: number;
  /** Known file; resolved from the media when absent. */
  mediaFileId?: number;
  title: string;
  episodeLabel?: string;
  seasonNumber?: number;
  episodeNumber?: number;
  posterUrl: string | null;
  type: string;
}

/** `S01E02 Title`, the label stored on an episode download. */
export function episodeLabel(season: number, episode: number, title?: string | null): string {
  const code = `S${String(season).padStart(2, '0')}E${String(episode).padStart(2, '0')}`;
  return title ? `${code} ${title}` : code;
}

/** What downloading an episode takes; null without a file. */
export function episodeTarget(media: Media, season: number, episode: Episode): (DownloadTarget & { mediaFileId: number }) | null {
  const file = media.files?.find((f) => f.episodeId === episode.id);
  if (!file) return null;
  return {
    mediaId: media.id,
    episodeId: episode.id,
    mediaFileId: file.id,
    title: media.title,
    episodeLabel: episodeLabel(season, episode.episodeNumber, episode.title),
    seasonNumber: season,
    episodeNumber: episode.episodeNumber,
    posterUrl: media.posterUrl,
    type: media.type,
  };
}

/** Quality keys compare by height; `original` tops them all. */
const rungRank = (key: string) => (key === 'original' ? Infinity : parseInt(key, 10) || 0);

/** The wanted rung, else the best one below it, else the lowest on offer. */
export function pickRung<T extends { key: string }>(qualities: T[], key: string): T | undefined {
  const exact = qualities.find((q) => q.key === key);
  if (exact) return exact;
  const rank = rungRank(key);
  const byRank = [...qualities].sort((a, b) => rungRank(b.key) - rungRank(a.key));
  return byRank.find((q) => rungRank(q.key) <= rank) ?? byRank[byRank.length - 1];
}

/** The file's rung for a wanted key; without one, its best. */
export function rungFor<T extends { key: string }>(qualities: T[], key?: string): T | undefined {
  return key ? pickRung(qualities, key) : qualities[0];
}

export interface DownloadRate {
  bytesPerSecond: number;
  secondsLeft: number;
}

/** A transfer that failed on the network is tried again after this, on top of each reconnect. */
const NETWORK_RETRY_MS = 30_000;

/** The download policy: the list, its states, retries and rules. Moving bytes is the transports' job. */
@Injectable({ providedIn: 'root' })
export class DownloadManagerService {
  private readonly video = inject(VIDEO_TRANSPORT);
  private readonly files = inject(FilesDownloadTransport);
  private readonly assets = inject(DownloadAssetsService);
  private readonly streamingApi = inject(StreamingApiService);
  private readonly mediaService = inject(MediaService);
  private readonly cache = inject(DownloadCacheService);
  private readonly auth = inject(AuthService);
  private readonly translate = inject(TranslateService);
  private readonly imageCache = inject(ImageCacheService);
  private readonly network = inject(NetworkService);
  private readonly playbackSync = inject(OfflinePlaybackSyncService);
  private readonly toast = inject(ToastService);
  /** Injected here so the native queue is capped from app start, before any download can be requested. */
  private readonly downloadSettings = inject(DownloadSettingsService);

  private nextLocalId = Date.now();

  /** The persisted task list, the one source every reader derives from; a task being deleted is already gone. */
  readonly tasks: Signal<DownloadTask[]> = computed(() => {
    const deleting = this.deleting();
    const tasks = this.cache.tasks();
    return deleting.size ? tasks.filter((t) => !deleting.has(t.id)) : tasks;
  });

  /** Bumped when {@link recover} finishes, so the auto-download reconciler runs
   *  after interrupted tasks are cleaned up instead of racing that pass. */
  readonly recoveredAt = signal(0);

  /** Ids mid-{@link deleteDownload}, so the native `removed` echo of our own removal isn't deleted twice. */
  private readonly deleting = signal<ReadonlySet<number>>(new Set());

  /** Ids whose `prepare` is running: each opens one server session. */
  private readonly beginning = new Set<number>();

  /** The last byte count of each running transfer, and the speed it gives. */
  private readonly samples = signal<ReadonlyMap<number, { at: number; bytes: number; rate: DownloadRate | null }>>(new Map());

  /** All running transfers together; null while no speed is known. */
  readonly totals = computed<DownloadRate | null>(() => {
    const rates = [...this.samples().values()].map((s) => s.rate).filter((r) => !!r);
    const bytesPerSecond = rates.reduce((n, r) => n + r.bytesPerSecond, 0);
    if (!bytesPerSecond) return null;
    const left = rates.reduce((n, r) => n + r.secondsLeft * r.bytesPerSecond, 0);
    return { bytesPerSecond, secondsLeft: left / bytesPerSecond };
  });

  readonly pausable = computed(() => this.tasks().filter((t) => !t.book && isPausable(t.status)));
  readonly paused = computed(() => this.tasks().filter((t) => t.status === 'paused'));
  /** Mean progress of the running transfers, in percent; null when none runs. */
  readonly percent = computed(() => meanPercent(this.tasks().filter((t) => isTransferring(t.status))));

  private readonly eventsSub = merge(this.video.events, this.files.events).subscribe((e) => this.onEvent(e));

  /** Session epoch already recovered, or -1. The task list is scoped to the
   *  (server, user) pair that owns it, so each session recovers once. */
  private recoveredEpoch = -1;

  private readonly authEffect = effect(() => {
    const epoch = this.auth.sessionEpoch();
    if (this.auth.isAuthenticated() && epoch !== this.recoveredEpoch) {
      this.recoveredEpoch = epoch;
      void this.recover(true);
    }
  });

  /** Reconcile again on reconnect. Rides the reachability signal rather than
   *  the DOM `online` event, which WKWebView never fires. */
  private readonly reconnectEffect = effect(() => {
    if (this.network.isOnline() && this.recoveredEpoch >= 0) void this.recover();
  });

  /** Offline mode holds the transfers; back online, or on a new link, the waiting ones go on. */
  private readonly reachEffect = effect(() => {
    this.network.reach();
    this.network.linkChanges();
    untracked(() => void this.followReach());
  });

  private retry: ReturnType<typeof setTimeout> | null = null;

  /** Speed and time left of a running transfer, null while unknown; reads a signal. */
  rate(taskId: number): DownloadRate | null {
    return this.samples().get(taskId)?.rate ?? null;
  }

  // ===== PUBLIC API =====

  // State is set before the platform call, so an event raised during the call lands after it.
  async pauseDownload(task: DownloadTask): Promise<void> {
    this.update(task.id, 'paused', task.progress);
    if (isPrepared(task)) await this.transportOf(task).pause(task);
  }

  async resumeDownload(task: DownloadTask): Promise<void> {
    if (this.network.reach() === 'offline_mode') {
      this.update(task.id, 'waiting_network', task.progress);
      return;
    }
    if (!isPrepared(task)) {
      this.update(task.id, 'preparing', 0);
      await this.begin(task.id).catch((e) => this.update(task.id, 'failed', 0, { failure: failureOfError(e) as DownloadFailure }));
      return;
    }
    this.update(task.id, 'downloading', task.progress);
    const changed = await this.transportOf(task)
      .resume(task)
      .catch((e) => {
        console.warn('[DL] resume failed:', e);
        return null;
      });
    if (changed) {
      if (Object.keys(changed).length) this.patch(task.id, changed);
      return;
    }
    this.update(task.id, task.status, task.progress);
    if (task.status === 'waiting_network') this.retryLater();
  }

  /** Lets one transfer use mobile data despite Wi-Fi only, where the platform holds transfers for it. */
  async allowMobileDataOnce(taskId: number): Promise<void> {
    const task = this.find(taskId);
    if (task) await this.video.allowMobileData?.(task);
  }

  /** The playable local copy of a download, or null. */
  localSource(task: DownloadTask): Promise<LocalCopy | null> {
    return this.transportOf(task).localSource(task).catch(() => null);
  }

  /** The URL the player opens a saved subtitle from, or null. */
  playerFileUrl(key: string): Promise<string | null> {
    return this.video.sidecars.playerUrl(key);
  }

  pageFileUrl(key: string): Promise<string | null> {
    return this.video.sidecars.pageUrl(key);
  }

  meterRaw(fileId: number): Promise<void> {
    return this.files.meterRaw(fileId);
  }

  /** Sequentially download each target not already on device, at `rungKey` when the file offers it, else the nearest lower rung
   *  (no key: the file's best). Failures are counted, not thrown, so one bad file doesn't stop the batch. */
  async createMany(
    targets: DownloadTarget[],
    rungKey?: string,
    opts?: { auto?: boolean; stop?: () => boolean },
  ): Promise<{ started: number; failed: number; skipped: number }> {
    const medias = new Map<number, Media | null>();
    const session = this.auth.sessionEpoch();
    const halted = () => this.auth.sessionEpoch() !== session || !!opts?.stop?.();
    let started = 0;
    let failed = 0;
    let skipped = 0;
    for (const t of targets) {
      if (halted()) break;
      try {
        const fileId = t.mediaFileId ?? (await this.resolveFileId(t, medias));
        if (!fileId) continue;
        if (halted()) break;
        if (this.isOnDevice({ ...t, mediaFileId: fileId })) {
          skipped++;
          continue;
        }
        await this.createDownload(fileId, rungKey ?? '', t.title, t.episodeLabel, {
          mediaId: t.mediaId,
          posterUrl: t.posterUrl,
          type: t.type,
          episodeId: t.episodeId,
          seasonNumber: t.seasonNumber,
          episodeNumber: t.episodeNumber,
          auto: opts?.auto,
        });
        started++;
      } catch {
        failed++;
      }
    }
    return { started, failed, skipped };
  }

  private async resolveFileId(t: DownloadTarget, medias: Map<number, Media | null>): Promise<number | null> {
    let media = medias.get(t.mediaId);
    if (media === undefined) {
      media = await this.mediaService.getOne(t.mediaId).catch(() => null);
      medias.set(t.mediaId, media);
    }
    const files = media?.files ?? [];
    const file =
      t.episodeId != null
        ? files.find((f) => f.episodeId === t.episodeId)
        : (files.find((f) => f.episodeId == null) ?? files[0]);
    return file?.id ?? null;
  }

  /** True when a (non-failed) download of this file, or of the same title in another version, exists. */
  isOnDevice({ mediaFileId, mediaId, episodeId }: Pick<DownloadTarget, 'mediaFileId' | 'mediaId' | 'episodeId'>): boolean {
    return this.cache.load().some(
      (t) =>
        t.status !== 'failed' &&
        !t.book &&
        (t.mediaFileId === mediaFileId || (t.mediaId === mediaId && (t.episodeId ?? null) === (episodeId ?? null))),
    );
  }

  /** The live (non-failed) download of a music track, if any. */
  trackTask(itemId: number): DownloadTask | undefined {
    return this.cache.load().find((t) => t.book?.track && t.book.itemId === itemId && t.status !== 'failed');
  }

  /** Puts each track not already on the device, in order; a refusal (Wi-Fi only) stops the batch, other failures are counted. */
  async createTracks(tracks: readonly MusicTrackRequest[]): Promise<{ started: number; failed: number; skipped: number }> {
    let started = 0;
    let failed = 0;
    let skipped = 0;
    for (const track of tracks) {
      if (this.trackTask(track.itemId)) {
        skipped++;
        continue;
      }
      const failedBefore = this.cache.load().find((t) => t.book?.track && t.book.itemId === track.itemId);
      if (failedBefore) await this.deleteDownload(failedBefore);
      try {
        await this.createBookDownload({
          mediaId: track.mediaId,
          itemId: track.itemId,
          family: 'audio',
          format: null,
          fileIds: [],
          title: track.albumTitle,
          posterUrl: track.coverUrl,
          artist: track.artists,
          coverUrl: track.coverUrl,
          track,
        });
        started++;
      } catch (err) {
        if (err instanceof BookDownloadRefused) throw err;
        failed++;
      }
    }
    return { started, failed, skipped };
  }

  async createDownload(
    mediaFileId: number,
    quality: string,
    title: string,
    episode?: string,
    meta?: {
      mediaId?: number;
      posterUrl?: string | null;
      type?: string;
      episodeId?: number;
      seasonNumber?: number;
      episodeNumber?: number;
      /** Set by the auto-download reconciler; enables auto-delete-after-watched. */
      auto?: boolean;
    },
  ): Promise<DownloadTask> {
    const task: DownloadTask = {
      id: this.nextLocalId++,
      mediaId: meta?.mediaId ?? 0,
      episodeId: meta?.episodeId,
      seasonNumber: meta?.seasonNumber,
      episodeNumber: meta?.episodeNumber,
      mediaFileId,
      quality,
      status: 'preparing',
      progress: 0,
      episodeLabel: episode,
      auto: meta?.auto,
      createdAt: new Date().toISOString(),
      media: { id: meta?.mediaId ?? 0, title, posterUrl: meta?.posterUrl ?? null, type: meta?.type ?? '' },
    };

    this.persistTask(task);
    await this.begin(task.id).catch(async (err) => {
      await this.deleteDownload(task);
      throw err;
    });
    return this.find(task.id) ?? task;
  }

  /** Opens the server session of a queued task and hands it to the platform. No answer leaves it waiting; a refusal throws. */
  private async begin(id: number): Promise<void> {
    const task = this.find(id);
    if (!task || this.beginning.has(id)) return;
    this.beginning.add(id);
    try {
      const fields = await this.openSession(task).catch((err: unknown) => {
        if (failureOfError(err) !== 'network') throw err;
        return null;
      });
      const wanted = () => this.tasks().find((t) => t.id === id && t.status === 'preparing');
      if (!fields) {
        if (wanted()) {
          this.update(id, 'waiting_network', 0);
          this.retryLater();
        }
        return;
      }
      // The copy this one replaces goes only now: a wait of hours must not lose it.
      if (wanted()) {
        for (const prev of this.cache.load().filter((t) => t.mediaFileId === task.mediaFileId && t.id < id)) await this.deleteDownload(prev);
      }
      const held = wanted();
      // Deleted, paused or held meanwhile: the session goes, and a resume opens another.
      if (!held || this.network.reach() === 'offline_mode') {
        if (fields.sessionId) this.streamingApi.stopSession(fields.sessionId).catch(() => {});
        if (held) this.update(id, 'waiting_network', 0);
        return;
      }
      this.patch(id, fields);
      await this.video.start({ ...held, ...fields });
      void this.assets.fetch(id);
      void this.playbackSync.pullResumePoints();
      this.sync();
    } finally {
      this.beginning.delete(id);
    }
  }

  /** The file itself rather than a rung: the server's quality list does not name it. */
  wantsFile(quality: string): boolean {
    return quality === 'original' && this.video.keepsOriginal;
  }

  /** The server session, at the rung the file offers for the one asked: a download queued unanswered gets its rung here too. */
  private async openSession(task: DownloadTask): Promise<Partial<DownloadTask>> {
    if (this.wantsFile(task.quality)) return this.video.prepare(task);
    const rung = rungFor(await this.streamingApi.getDownloadQualities(task.mediaFileId), task.quality);
    if (!rung) throw new Error('no download quality');
    return { quality: rung.key, ...(await this.video.prepare({ ...task, quality: rung.key })) };
  }

  /** Puts a book edition on the device, in the background: no HLS, the files are kept as they are on the server. */
  async createBookDownload(t: BookDownloadTarget, opts?: { auto?: boolean }): Promise<DownloadTask> {
    const id = this.nextLocalId++;
    const owner = this.cache.scopeSuffix();
    const { book, mediaFileId } = await this.files.describe(t, id);
    const task: DownloadTask = {
      id,
      mediaId: t.mediaId,
      mediaFileId,
      quality: t.format ?? (t.track ? 'original' : 'file'),
      status: 'preparing',
      progress: 0,
      auto: opts?.auto,
      createdAt: new Date().toISOString(),
      book,
      episodeLabel: t.track?.title,
      media: { id: t.mediaId, title: t.title, posterUrl: t.posterUrl, type: t.track ? 'album' : 'book' },
    };
    // Another account by now: the row stays with the one that asked, to retry.
    if (this.cache.scopeSuffix() !== owner) {
      this.cache.restore(owner, { ...task, status: 'failed', failure: 'unknown' });
      return task;
    }
    this.persistTask(task);
    this.assets.pinArtwork(id, t.posterUrl);
    void this.playbackSync.pullResumePoints();
    await this.files.start(task);
    return task;
  }

  /** Reruns a failed download from its metadata; the dead task is dropped first because its id lives in the daemon and any partial bundle. */
  async retryDownload(task: DownloadTask): Promise<DownloadTask> {
    const owner = this.cache.scopeSuffix();
    await this.deleteDownload(task);
    // Another account by now: the retry is not theirs to send.
    if (this.cache.scopeSuffix() !== owner) {
      this.cache.restore(owner, task);
      return task;
    }
    const again = task.book
      ? this.createBookDownload(bookTargetOf(task), { auto: task.auto })
      : this.createDownload(task.mediaFileId, task.quality, task.media?.title ?? '', task.episodeLabel, {
          mediaId: task.mediaId,
          posterUrl: task.media?.posterUrl ?? null,
          type: task.media?.type,
          episodeId: task.episodeId,
          seasonNumber: task.seasonNumber,
          episodeNumber: task.episodeNumber,
          auto: task.auto,
        });
    return again.catch((e) => {
      const why = failureOfError(e);
      // `network` and `session_lost` describe a transfer under way, not an ended one.
      const failure = why === 'network' || why === 'session_lost' ? 'unknown' : why;
      // A refused retry keeps the row, with why.
      this.cache.restore(owner, { ...task, status: 'failed', progress: 0, sessionId: undefined, failure });
      throw e;
    });
  }

  /** Signing out: the account's downloads leave the device with their native entries, bytes and server sessions. */
  async deleteAll(): Promise<void> {
    for (const task of this.cache.load()) await this.deleteDownload(task).catch(() => {});
  }

  async deleteDownload(task: DownloadTask) {
    this.deleting.update((s) => new Set(s).add(task.id));
    this.imageCache.unpin(`dl:${task.id}`);
    try {
      const others = this.cache.load().filter((t) => t.id !== task.id);
      await this.transportOf(task).remove(task, others);
      if (task.sessionId) this.streamingApi.stopSession(task.sessionId).catch(() => {});
      await this.assets.remove(task, others);
      this.cache.remove(task.id);
      this.forgetRate(task.id);
    } finally {
      this.deleting.update((s) => {
        const next = new Set(s);
        next.delete(task.id);
        return next;
      });
    }
  }

  /** Running transfers last: each one held frees a slot, which starts the next one still waiting. */
  pauseAll(): void {
    const running = (t: DownloadTask) => Number(t.status === 'downloading');
    for (const t of [...this.pausable()].sort((a, b) => running(a) - running(b))) void this.pauseDownload(t);
  }

  resumeAll(): void {
    for (const t of this.paused()) void this.resumeDownload(t);
  }

  // ===== STATES =====

  private transportOf(task: DownloadTask): DownloadTransport {
    return task.book ? this.files : this.video;
  }

  private onEvent(event: TransportEvent): void {
    const task = this.find(event.id);
    if (!task) return;
    if (event.type === 'progress') {
      this.applyProgress(task, event);
      return;
    }
    if (event.type === 'removed') {
      void this.deleteDownload(task);
    } else if (event.type === 'done') {
      this.complete(task);
    } else if (event.failure === 'network') {
      if (task.status === 'paused') return;
      this.update(task.id, 'waiting_network', task.progress);
      this.retryLater();
    } else if (event.failure === 'session_lost') {
      void this.restartSession(task);
    } else {
      if (event.failure === 'quota') this.toast.error(this.translate.instant('downloads.quota_reached'));
      // A transfer cannot tell: a failed run 404s, a removed file is refused. Only the server knows.
      const doubtful = !task.book && (event.failure === 'file_gone' || event.failure === 'refused');
      this.update(task.id, 'failed', 0, { failure: doubtful && event.failure === 'file_gone' ? 'unknown' : event.failure });
      if (doubtful) void this.confirmFileGone(task);
    }
    this.sync();
  }

  private async confirmFileGone({ id, mediaFileId }: DownloadTask): Promise<void> {
    try {
      await this.streamingApi.getDownloadQualities(mediaFileId);
    } catch (e) {
      if (failureOfError(e) !== 'file_gone' || this.find(id)?.status !== 'failed') return;
      this.update(id, 'failed', 0, { failure: 'file_gone' });
      this.sync();
    }
  }

  /** The server dropped the session: once the platform let go of the transfer, it begins again from zero. */
  private async restartSession(task: DownloadTask, progress = task.progress): Promise<void> {
    if (!isPrepared(task)) return;
    this.hold(task, 0, {
      hlsUrl: undefined,
      sessionId: undefined,
      downloadToken: undefined,
      bytesDone: undefined,
      bytesTotal: undefined,
      playableUntilS: undefined,
    });
    try {
      await this.transportOf(task).remove(task, this.cache.load().filter((t) => t.id !== task.id));
    } catch (e) {
      console.warn('[DL] lost session not cleared:', e);
      this.retryLater();
      return;
    }
    const next = this.find(task.id);
    if (next?.status !== 'waiting_network') return;
    // Lost again before any byte: the retry timer, not a loop.
    if (progress > 0) await this.resumeDownload(next);
    else this.retryLater();
  }

  /** Waits to be started again; a paused one stays paused. */
  private hold(task: DownloadTask, progress: number, change?: Partial<DownloadTask>): void {
    this.update(task.id, task.status === 'paused' ? 'paused' : 'waiting_network', progress, change);
  }

  private retryLater(): void {
    this.retry ??= setTimeout(() => {
      this.retry = null;
      void this.followReach();
    }, NETWORK_RETRY_MS);
  }

  private applyProgress(task: DownloadTask, event: Extract<TransportEvent, { type: 'progress' }>): void {
    if (task.status === 'ready') return;
    // Held for offline mode: what the platform still reports, its own pause included, is not the user's.
    const held = task.status === 'waiting_network' && (this.network.reach() === 'offline_mode' || event.state === 'paused');
    const { bytesDone, bytesTotal, playableUntilS } = event;
    this.update(task.id, held ? 'waiting_network' : event.state, event.progress, {
      ...(bytesDone != null && { bytesDone }),
      ...(bytesTotal != null && { bytesTotal }),
      ...(playableUntilS != null && { playableUntilS }),
    });
    if (!held && bytesDone != null) this.measure(task.id, bytesDone, bytesTotal);
  }

  private complete(task: DownloadTask): void {
    if (task.status === 'ready') return;
    this.update(task.id, 'ready', 100);
    if (!task.book) void this.assets.fetch(task.id);
    void this.persistSize(task.id);
  }

  private async followReach(): Promise<void> {
    this.video.serverDown?.(this.network.reach() === 'server_down');
    // Nothing moves before the session's list is reconciled; recovery calls back here.
    if (this.recoveredEpoch < 0) return;
    const reach = this.network.reach();
    for (const { id } of this.cache.load()) {
      // Read again: another pass may have moved it while this one waited on the platform.
      const task = this.find(id);
      if (!task) continue;
      if (reach === 'offline_mode') {
        if (!isActive(task.status) || task.status === 'paused' || task.status === 'waiting_network') continue;
        this.update(task.id, 'waiting_network', task.progress);
        if (isPrepared(task)) await this.transportOf(task).pause(task);
      } else if (reach === 'online' && task.status === 'waiting_network') {
        await this.resumeDownload(task);
      }
    }
  }

  private measure(taskId: number, bytes: number, total?: number): void {
    const at = Date.now();
    const last = this.samples().get(taskId);
    if (last && at - last.at < 1000) return;
    let rate = last?.rate ?? null;
    if (last && total && bytes > last.bytes) {
      const now = ((bytes - last.bytes) * 1000) / (at - last.at);
      const bytesPerSecond = rate ? rate.bytesPerSecond * 0.7 + now * 0.3 : now;
      rate = { bytesPerSecond, secondsLeft: Math.max(0, total - bytes) / bytesPerSecond };
    }
    this.samples.update((m) => new Map(m).set(taskId, { at, bytes, rate }));
  }

  private forgetRate(taskId: number): void {
    if (!untracked(this.samples).has(taskId)) return;
    this.samples.update((m) => {
      const next = new Map(m);
      next.delete(taskId);
      return next;
    });
  }

  private find(taskId: number): DownloadTask | undefined {
    return this.cache.load().find((t) => t.id === taskId);
  }

  private sync(): void {
    this.video.sync?.(this.cache.load().filter((t) => isActive(t.status)));
  }

  /** Keeps what the finished download occupies on the task, so the list shows it without asking the platform per row. */
  private async persistSize(taskId: number) {
    const task = this.find(taskId);
    if (!task) return;
    const bytes = await this.transportOf(task).size(task).catch(() => null);
    if (bytes) this.patch(taskId, { sizeBytes: bytes });
  }

  private patch(taskId: number, change: Partial<DownloadTask>): void {
    this.cache.save(this.cache.load().map((t) => (t.id === taskId ? { ...t, ...change } : t)));
  }

  private persistTask(task: DownloadTask) {
    this.cache.save([...this.cache.load().filter((t) => t.id !== task.id), task]);
  }

  /** The signal updates on every call; a repeated in-flight status only trails its localStorage write. */
  private update(taskId: number, status: DownloadStatus, progress: number, change?: Partial<DownloadTask>) {
    const tasks = this.cache.load();
    const current = tasks.find((t) => t.id === taskId);
    if (!current) return;
    if (status !== 'downloading') this.forgetRate(taskId);
    const lazy = current.status === status && isActive(status);
    const settledSid = status === 'ready' || status === 'failed' ? current.sessionId : undefined;
    const next = { ...current, ...change, status, progress, ...(settledSid && { sessionId: undefined }) };
    this.cache.save(tasks.map((t) => (t === current ? next : t)), lazy);
    if (settledSid) this.streamingApi.stopSession(settledSid).catch(() => {});
  }

  // ===== RECOVERY =====

  /** Aligns the list with what the platform holds. `onStartup` drops the dead automatic downloads, which are fetched again. */
  private async recover(onStartup = false) {
    // Only what was listed before the snapshot is judged: a newer task is not in it.
    const listed = this.cache.load();
    // A platform that cannot say what it holds judges nothing: the next pass will.
    const read = await Promise.all([this.video.reconcile(), this.files.reconcile()]).catch((e) => {
      console.warn('[DL] recovery skipped:', e);
      return null;
    });
    if (!read) return;
    const [video, files] = read;

    for (const { id } of listed) {
      const task = this.find(id);
      if (!task || task.status === 'failed') continue;
      // The platform never had it. One the app died preparing waits, and `followReach` begins it.
      if (!isPrepared(task) && task.status !== 'ready') {
        if (task.status === 'preparing' && !this.beginning.has(id)) this.update(id, 'waiting_network', 0);
        continue;
      }
      // An unreadable store judges nothing: the next pass reads it again.
      const held = await (task.book ? files : video)(task).catch(() => null);
      if (!held) continue;
      if (held.kind === 'done') this.complete(task);
      else if (held.kind === 'running') this.applyProgress(task, { id: task.id, type: 'progress', state: held.status, progress: held.progress });
      else if (held.kind === 'session_lost') await this.restartSession(task, held.progress);
      else await this.lose(task, onStartup);
    }

    // Downloads that finished before sizes were recorded.
    for (const t of this.cache.load()) {
      if (t.status === 'ready' && t.sizeBytes == null) void this.persistSize(t.id);
    }

    this.sync();
    this.recoveredAt.update((n) => n + 1);
    void this.assets.fetchAll(this.cache.load().filter((t) => !t.book && t.status !== 'failed' && isPrepared(t)));
    await this.followReach();
  }

  /** The platform no longer has a task. */
  private async lose(task: DownloadTask, onStartup: boolean): Promise<void> {
    if (task.status === 'ready') {
      // Some of a book's files can outlive the one that went missing.
      if (task.book) await this.transportOf(task).remove(task, this.cache.load().filter((t) => t.id !== task.id));
      this.cache.remove(task.id);
      return;
    }
    const transport = this.transportOf(task);
    if (transport.restartable) {
      // The bytes are kept: `followReach` starts it again on them.
      this.hold(task, task.progress);
      return;
    }
    if (onStartup && task.auto) {
      await this.deleteDownload(task);
      return;
    }
    // Cancelled so it cannot race the fresh one the user asks for.
    await transport.remove(task, this.cache.load().filter((t) => t.id !== task.id));
    this.update(task.id, 'failed', 0, { failure: 'unknown' });
  }
}
