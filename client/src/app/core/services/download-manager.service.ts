import { Injectable, inject, computed, effect, signal, type Signal } from '@angular/core';
import { Capacitor } from '@capacitor/core';
import { StreamingApiService, type PlaybackInfoResponse } from './api/streaming-api.service';
import { audioExtension } from './audio-direct-play';
import { SubtitlesApiService } from './api/subtitles-api.service';
import { MediaService, type Media } from './api/media.service';
import { isImageBasedSubtitleCodec, isSingleFileImageSubtitle } from '../utils/subtitle-codecs';
import { embeddedSubtitleTag, embeddedSubtitleTitle, subtitleTrackKey } from '../utils/subtitle-tracks';
import { OfflineStorageService } from './offline-storage.service';
import { DownloadCacheService, DownloadTask, type OfflineBook, type OfflineSubtitle } from './download-cache.service';
import { OfflineBookStoreService } from './offline-book-store.service';
import { DownloadNotificationService, type NativeDownloadEvent } from './download-notification.service';
import { heldStatus, isActive, type DownloadStatus } from './download-status';
import { AuthService } from './auth.service';
import type { MusicTrackRequest } from './audio-player/music-queue';
import { BrowserDeviceProfileService } from './browser-device-profile.service';
import { TranslateService } from '@ngx-translate/core';
import { formatSubtitleLabel, offlineCropOf } from '../utils/player.utils';
import { AppSettingsService } from './app-settings.service';
import { DownloadSettingsService } from './download-settings.service';
import { ImageCacheService } from './image-cache.service';
import { NetworkService } from './network.service';
import { PushService } from './push.service';
import { ToastService } from './toast.service';
import { type ImageSize, ImageUrls } from '../pipes/resolve-url.pipe';
import {
  desktopDownloaderOrNull,
  type DesktopDownloadStatus,
} from '../plugins/desktop-downloader.bridge';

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

/** A book download the device or the settings rule out; its message is already translated for a toast. */
export class BookDownloadRefused extends Error {}

/** An edition of a book to put on the device: the readable file of a text edition, or the parts of an audio item. */
export interface BookDownloadTarget {
  mediaId: number;
  itemId: number;
  family: 'text' | 'audio';
  format: string | null;
  fileIds: number[];
  title: string;
  posterUrl: string | null;
  artist?: string;
  coverUrl?: string | null;
  /** A music track: its original file is kept whatever the device would play. */
  track?: MusicTrackRequest;
}

/** `S01E02 Title`, the label stored on an episode download. */
export function episodeLabel(season: number, episode: number, title?: string | null): string {
  const code = `S${String(season).padStart(2, '0')}E${String(episode).padStart(2, '0')}`;
  return title ? `${code} ${title}` : code;
}

/** Quality keys compare by height; `original` tops them all. */
const DOWNLOAD_TOKEN_RENEW_MS = 24 * 3600 * 1000;

const rungRank = (key: string) => (key === 'original' ? Infinity : parseInt(key, 10) || 0);

/** The wanted rung, else the best one below it, else the lowest on offer. */
export function pickRung<T extends { key: string }>(qualities: T[], key: string): T | undefined {
  const exact = qualities.find((q) => q.key === key);
  if (exact) return exact;
  const rank = rungRank(key);
  const byRank = [...qualities].sort((a, b) => rungRank(b.key) - rungRank(a.key));
  return byRank.find((q) => rungRank(q.key) <= rank) ?? byRank[byRank.length - 1];
}

/** Single entry point for downloads, fully client-side: ExoPlayer / AVAssetDownloadURLSession on native,
 *  Shaka offline storage on web, DownloadCacheService (localStorage) for UI tracking. */
@Injectable({ providedIn: 'root' })
export class DownloadManagerService {
  private readonly isNative = Capacitor.isNativePlatform();
  /** Electron desktop backend: download the original file to disk, play via mpv. */
  private readonly downloader = desktopDownloaderOrNull();
  private get isDesktop(): boolean {
    return !!this.downloader;
  }
  private readonly streamingApi = inject(StreamingApiService);
  private readonly subtitlesApi = inject(SubtitlesApiService);
  private readonly mediaService = inject(MediaService);
  private readonly storage = inject(OfflineStorageService);
  private readonly books = inject(OfflineBookStoreService);
  private readonly cache = inject(DownloadCacheService);
  private readonly notif = inject(DownloadNotificationService);
  private readonly auth = inject(AuthService);
  private readonly deviceProfile = inject(BrowserDeviceProfileService);
  private readonly translate = inject(TranslateService);
  private readonly appSettings = inject(AppSettingsService);
  private readonly imageCache = inject(ImageCacheService);
  /** Injected here so the native queue is capped from app start, before any
   *  download can be requested. */
  private readonly downloadSettings = inject(DownloadSettingsService);
  private readonly images = inject(ImageUrls);
  private readonly network = inject(NetworkService);
  private readonly push = inject(PushService);
  private readonly toast = inject(ToastService);

  private readonly titles = new Map<number, { title: string; episode?: string }>();
  private nextLocalId = Date.now();

  // Web downloads each spin up a hidden player + Shaka store, so they honour
  // the same cap as the native queue; there the OS daemon enforces it instead.
  private webActive = 0;
  private readonly webQueue: Array<() => void> = [];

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

  // --- Native: ExoPlayer DownloadManager events ---
  // The bridge only emits on native, and gates its own calls, so neither needs a platform check here.
  private readonly nativeSub = this.notif.nativeEvents.subscribe((event) => this.onNativeEvent(event));

  private onNativeEvent(event: NativeDownloadEvent) {
    const taskId = Number(event.id) || 0;
    if (event.type === 'failed') {
      this.updateTaskStatus(taskId, 'failed', 0);
    } else if (event.type === 'complete') {
      this.updateTaskStatus(taskId, 'ready', 100);
      // Pre-download subtitles for offline playback (fire-and-forget)
      void this.preDownloadSubtitles(taskId);
      void this.persistSize(taskId);
    } else if (event.type === 'removed') {
      const task = this.cache.load().find((t) => t.id === taskId);
      if (task && !this.deleting().has(taskId)) void this.deleteDownload(task);
    } else {
      this.persistProgress(taskId, event.progress, event.state);
    }
    if (event.type !== 'progress') this.syncActivityCopy();
  }

  /** Promotes the persisted status out of `preparing` once the OS daemon owns the task ({@link recover} would cancel it otherwise). */
  private persistProgress(taskId: number, progress: number, state?: string) {
    if (this.cache.load().find((t) => t.id === taskId)?.status === 'ready') return;
    this.updateTaskStatus(taskId, heldStatus(state) ?? 'downloading', progress);
  }

  /** Hands the Android notifications their wording; native persists it, so a restarted service keeps the language. */
  private syncNotificationCopy() {
    const t = (key: string, params?: object) => this.translate.instant(`downloads.${key}`, params);
    this.notif.setNotificationCopy({
      channelName: t('notif_channel_name'),
      channelDescription: t('notif_channel_description'),
      progress: t('notif_progress'),
      paused: t('notif_paused'),
      complete: t('notif_complete'),
      failed: t('notif_failed'),
      activeCount: t('notif_active_count', { count: '%d' }),
      timeLeft: t('notif_time_left', { time: '%s' }),
      pause: t('notif_pause'),
      resume: t('notif_resume'),
      cancel: t('notif_cancel'),
      waitingWifi: t('notif_waiting_wifi'),
    });
  }

  /** Refreshes the copy on the iOS Live Activity covering the queue; the wording must come from here (ngx-translate, unreachable from the widget).
   *  An empty queue retires the card, the only reliable moment to clear one stranded by a force-quit. */
  private syncActivityCopy() {
    this.syncNotificationCopy();
    if (Capacitor.getPlatform() !== 'ios') return;
    const active = this.cache
      .load()
      .filter((t) => isActive(t.status));
    if (!active.length) {
      this.notif.dismissActivity();
      return;
    }
    const only = active[0];
    const title = only.media?.title ?? '';
    this.notif.setActivityCopy({
      headline:
        active.length === 1
          ? (only.episodeLabel ? `${title} · ${only.episodeLabel}` : title)
          : this.translate.instant('downloads.notif_active_count', { count: active.length }),
      detail: this.translate.instant('downloads.notif_progress'),
      stale: this.translate.instant('downloads.notif_stale'),
      complete: this.translate.instant('downloads.notif_complete'),
      failed: this.translate.instant('downloads.notif_failed'),
    });
  }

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

  constructor() {
    this.downloader?.onStatus((s) => this.onDesktopStatus(s));
  }

  /** Map a desktop (Electron) download status event onto the in-flight task it names (the desktop id is the task id).
   *  Progress drives the badge; done pre-fetches subtitles. */
  private onDesktopStatus(s: DesktopDownloadStatus): void {
    const task = this.cache.load().find((t) => String(t.id) === s.id && isActive(t.status));
    if (!task) return;
    if (s.state === 'progress') {
      const pct = s.total > 0 ? Math.round((s.received / s.total) * 100) : 0;
      this.updateTaskStatus(task.id, task.status === 'paused' ? 'paused' : 'downloading', pct);
    } else if (s.state === 'paused') {
      return;
    } else if (s.state === 'done') {
      this.updateTaskStatus(task.id, 'ready', 100);
      void this.preDownloadSubtitles(task.id);
      void this.persistSize(task.id);
    } else {
      this.updateTaskStatus(task.id, 'failed', 0);
    }
  }

  // ===== PUBLIC API =====

  /** Held web downloads: Shaka's request filter awaits the gate, so stored segments survive while the tab lives. */
  private readonly webGates = new Map<number, { promise: Promise<void>; open: () => void }>();

  // State is set before the platform call, so a native event raised during the call lands after it.
  async pauseDownload(task: DownloadTask): Promise<void> {
    this.updateTaskStatus(task.id, 'paused', task.progress);
    if (this.isDesktop) {
      await this.downloader!.pause(String(task.id));
    } else if (this.isNative) {
      await this.notif.pauseDownload(String(task.id));
    } else if (!this.webGates.has(task.id)) {
      let open!: () => void;
      const promise = new Promise<void>((r) => (open = r));
      this.webGates.set(task.id, { promise, open });
    }
  }

  async resumeDownload(task: DownloadTask): Promise<void> {
    if (this.isDesktop && !task.hlsUrl) return;
    this.updateTaskStatus(task.id, 'downloading', task.progress);
    if (this.isDesktop) {
      // Main keeps no paused state: a fresh start skips what is already on disk.
      void this.downloader!.start({
        id: String(task.id),
        url: task.hlsUrl!,
        quality: task.quality,
        filename: task.episodeLabel ? `${task.media?.title} - ${task.episodeLabel}` : (task.media?.title ?? ''),
      });
    } else if (this.isNative) {
      if (task.downloadToken && task.downloadToken.expiresAt - Date.now() < DOWNLOAD_TOKEN_RENEW_MS) await this.renewNative(task);
      else await this.notif.resumeDownload(String(task.id));
    } else {
      this.webGates.get(task.id)?.open();
      this.webGates.delete(task.id);
    }
  }

  /** Sequentially download each target not already on device, at `rungKey` when the file offers it, else the nearest lower rung
   *  (no key: the file's best). Failures are counted, not thrown, so one bad file doesn't stop the batch. */
  async createMany(
    targets: DownloadTarget[],
    rungKey?: string,
    opts?: { auto?: boolean; stop?: () => boolean },
  ): Promise<{ started: number; failed: number; skipped: number }> {
    const medias = new Map<number, Media | null>();
    let started = 0;
    let failed = 0;
    let skipped = 0;
    for (const t of targets) {
      if (opts?.stop?.()) break;
      try {
        const fileId = t.mediaFileId ?? (await this.resolveFileId(t, medias));
        if (!fileId) continue;
        if (this.isOnDevice(fileId)) {
          skipped++;
          continue;
        }
        const qualities = await this.streamingApi.getDownloadQualities(fileId);
        const quality = rungKey ? pickRung(qualities, rungKey) : qualities[0];
        if (!quality) continue;
        await this.createDownload(fileId, quality.key, t.title, t.episodeLabel, {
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

  /** True when a (non-failed) download for this file already exists. */
  isOnDevice(mediaFileId: number): boolean {
    return this.cache.load().some((t) => t.mediaFileId === mediaFileId && t.status !== 'failed');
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
    const taskId = this.nextLocalId++;
    const task: DownloadTask = {
      id: taskId,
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

    // Desktop keeps one offline copy per file (keyed by mediaFileId), so a new download replaces the prior one.
    if (this.isDesktop) {
      for (const prev of this.cache
        .load()
        .filter((t) => t.mediaFileId === mediaFileId)) {
        await this.deleteDownload(prev);
      }
    }

    // Desktop and web bake the stream token into the URL; the native daemon gets a download token below.
    if (!this.isNative) await this.auth.ensureStreamToken(mediaFileId);

    // Desktop original: fetch the untouched container to disk via the raw ?download=1 route and play it with mpv; no HLS session.
    if (this.isDesktop && quality === 'original') {
      await this.auth.mintDownloadToken(mediaFileId);
      const url = this.streamingApi.getOriginalDownloadUrl(mediaFileId);
      task.hlsUrl = url;
      task.offlineEdl = await this.streamingApi.getEdl(mediaFileId).catch(() => []);
      this.titles.set(taskId, { title, episode });
      this.persistTask(task);
      void this.downloader!.start({
        id: String(taskId),
        url,
        filename: episode ? `${title} - ${episode}` : title,
      });
      this.updateTaskStatus(taskId, 'downloading', 0);
      return task;
    }

    // Live session as in playback: HLS segment routes resolve the codec variant from ?sid= and reject (410) without one.
    const playbackInfo = await this.streamingApi.getPlaybackInfo(
      mediaFileId,
      this.deviceProfile.getProfile(),
      undefined,
      undefined,
      quality,
      undefined,
      /* download */ true,
    );
    if (this.isNative) task.downloadToken = (await this.auth.mintDownloadToken(mediaFileId)) ?? undefined;
    const hlsUrl = this.streamingApi.resolveDownloadUrl(mediaFileId, quality, playbackInfo, task.downloadToken?.token);
    task.hlsUrl = hlsUrl;
    task.sessionId = playbackInfo.sessionId;
    task.offlineCrop = offlineCropOf(playbackInfo);
    task.offlineEdl = playbackInfo.edl;
    task.offlineMarkers = playbackInfo.markers;

    this.titles.set(taskId, { title, episode });
    this.persistTask(task);

    if (this.isDesktop) {
      // Desktop, transcoded rung: mirror the HLS bundle to disk and play it
      // offline via mpv (the local master.m3u8) — like the native offline flow.
      void this.downloader!.start({
        id: String(taskId),
        url: hlsUrl,
        quality,
        filename: episode ? `${title} - ${episode}` : title,
      });
      this.updateTaskStatus(taskId, 'downloading', 0);
    } else if (this.isNative) {
      this.startNative(task, hlsUrl);
      if (!meta?.auto) void this.push.askInContext('download');
    } else {
      this.enqueueWeb(task, hlsUrl);
    }

    return task;
  }

  /** Hands the transfer to the OS daemon with its pre-translated copy: the native side never hardcodes text. */
  private startNative(task: DownloadTask, hlsUrl: string): void {
    this.syncNotificationCopy();
    const title = task.media?.title ?? '';
    this.notif.startDownload(String(task.id), hlsUrl, task.downloadToken?.token ?? '', {
      notifTitle: task.episodeLabel ? `${title} · ${task.episodeLabel}` : title,
      notifProgress: this.translate.instant('downloads.notif_progress'),
      notifStale: this.translate.instant('downloads.notif_stale'),
      notifComplete: this.translate.instant('downloads.notif_complete'),
      notifFailed: this.translate.instant('downloads.notif_failed'),
    });
    this.syncActivityCopy();
  }

  /** A paused transfer holds the URL and token it started with: past this margin of the token's life it restarts on a fresh session. */
  private async renewNative(task: DownloadTask): Promise<void> {
    const info = await this.streamingApi.getPlaybackInfo(
      task.mediaFileId,
      this.deviceProfile.getProfile(),
      undefined,
      undefined,
      task.quality,
      undefined,
      /* download */ true,
    );
    const downloadToken = await this.auth.mintDownloadToken(task.mediaFileId);
    const hlsUrl = this.streamingApi.resolveDownloadUrl(task.mediaFileId, task.quality, info, downloadToken?.token);
    const staleSid = task.sessionId;
    await this.notif.removeDownload(String(task.id));
    const next: DownloadTask = { ...task, hlsUrl, sessionId: info.sessionId, downloadToken: downloadToken ?? undefined, status: 'downloading', progress: 0 };
    this.persistTask(next);
    if (staleSid) this.streamingApi.stopSession(staleSid).catch(() => {});
    this.startNative(next, hlsUrl);
  }

  /** Puts a book edition on the device, in the background: no HLS, the files are kept as they are on the server. */
  async createBookDownload(t: BookDownloadTarget, opts?: { auto?: boolean }): Promise<DownloadTask> {
    if (this.isNative && this.downloadSettings.wifiOnly() && this.network.connectionType() === 'cellular') {
      throw new BookDownloadRefused(this.translate.instant('books_work.offline_wifi_only'));
    }
    const described = await this.describeBook(t);
    const { mediaFileId, urls } = described;
    const id = this.nextLocalId++;
    // Files are keyed by task, so a run that outlives its deletion never touches a newer task's files.
    const book = { ...described.book, files: described.book.files.map((f) => ({ ...f, key: `${id}-${f.key}` })) };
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
    this.persistTask(task);
    const abort = new AbortController();
    this.bookRuns.set(task.id, abort);
    this.enqueue(() => this.handleBookDownload(task, urls, abort.signal));
    return task;
  }

  /** The files of an edition with their span on the item timeline, and how to fetch each. An audio item answers its parts and chapters. */
  /** Raw downloads open no session: the token mint is the host route that meters them, so a refusal arrives as its coded error. */
  async meterRaw(fileId: number): Promise<void> {
    await this.auth.mintDownloadToken(fileId);
    await this.auth.ensureStreamToken(fileId);
  }

  private async describeBook(t: BookDownloadTarget): Promise<{ book: OfflineBook; mediaFileId: number; urls: (i: number) => Promise<string> }> {
    const base = { itemId: t.itemId, family: t.family, format: t.format, artist: t.artist, coverUrl: t.coverUrl, track: t.track };
    /** Stored audio keeps its extension, which a native player reads the format from. */
    const named = (key: string, info: PlaybackInfoResponse) => {
      const ext = audioExtension(info.contentType);
      return ext ? `${key}.${ext}` : key;
    };
    if (t.track) {
      const info = await this.streamingApi.getItemPlaybackInfo(t.itemId, this.deviceProfile.getProfile());
      if (info.sessionId) this.streamingApi.stopSession(info.sessionId).catch(() => undefined);
      const durationS = info.durationSeconds || t.track.durationSeconds || 0;
      return {
        mediaFileId: info.mediaFileId,
        book: { ...base, files: [{ key: named(String(t.itemId), info), offsetS: 0, durationS }], durationSeconds: durationS },
        urls: async () => {
          await this.meterRaw(info.mediaFileId);
          return this.streamingApi.getOriginalDownloadUrl(info.mediaFileId);
        },
      };
    }
    if (t.family === 'text') {
      const fileId = t.fileIds[0];
      return {
        mediaFileId: fileId,
        book: { ...base, files: [{ key: String(fileId), offsetS: 0, durationS: 0 }] },
        urls: async () => {
          await this.meterRaw(fileId);
          return this.streamingApi.getOriginalDownloadUrl(fileId);
        },
      };
    }
    const info = await this.streamingApi.getItemPlaybackInfo(t.itemId, this.deviceProfile.getProfile());
    if (info.sessionId) this.streamingApi.stopSession(info.sessionId).catch(() => undefined);
    // The original parts are what is stored: a profile that would transcode them has nothing to keep.
    if (info.playMethod !== 'DirectPlay') throw new BookDownloadRefused(this.translate.instant('books_work.offline_audio_unplayable'));
    const parts = info.parts?.length ? info.parts : [{ index: 0, playUrl: info.playUrl, offsetS: 0, durationS: info.durationSeconds ?? 0 }];
    return {
      mediaFileId: info.mediaFileId,
      book: {
        ...base,
        files: parts.map((p, i) => ({ key: named(`${t.itemId}-${i}`, info), offsetS: p.offsetS, durationS: p.durationS })),
        chapters: info.chapters,
        durationSeconds: info.durationSeconds,
      },
      urls: async (i) => {
        await this.meterRaw(info.mediaFileId);
        return this.streamingApi.buildPlayUrl({ playMethod: 'DirectPlay', playUrl: parts[i].playUrl });
      },
    };
  }

  /** Ids of book downloads running in this page, so a recovery pass does not mistake them for ones a restart killed. */
  private readonly bookRuns = new Map<number, AbortController>();

  private async handleBookDownload(task: DownloadTask, urls: (i: number) => Promise<string>, signal: AbortSignal) {
    if (signal.aborted) return;
    const book = task.book!;
    const set = (progress: number) => this.updateTaskStatus(task.id, 'downloading', Math.round(progress * 100));
    this.updateTaskStatus(task.id, 'downloading', 0);
    try {
      let bytes = 0;
      if (book.family === 'text' && book.format === 'epub') {
        bytes = await this.books.storeEpub(book.itemId, set, signal);
      } else {
        for (const [i, f] of book.files.entries()) {
          signal.throwIfAborted();
          bytes += await this.books.storeFile(book, f.key, await urls(i), (p) => set((i + p) / book.files.length), signal);
        }
      }
      signal.throwIfAborted();
      this.cache.save(this.cache.load().map((t) => (t.id === task.id ? { ...t, sizeBytes: bytes } : t)));
      this.updateTaskStatus(task.id, 'ready', 100);
      this.prefetchArtwork(task.id, task.media?.posterUrl, null, null);
    } catch (err) {
      // An EPUB's resources are keyed by item, not task: a dead run leaves them to a live task of the same item.
      const epub = book.family === 'text' && book.format === 'epub';
      const heir = signal.aborted && this.cache.load().some((x) => x.id !== task.id && x.book?.itemId === book.itemId && x.status !== 'failed');
      if (!(epub && heir)) await this.books.remove(book);
      if (!signal.aborted) {
        console.error('[DL] book download failed:', err);
        if (String((err as Error)?.message).startsWith('429 ')) this.toast.error(this.translate.instant('errors.downloads_at_capacity'));
        this.updateTaskStatus(task.id, 'failed', 0);
      }
    } finally {
      this.bookRuns.delete(task.id);
    }
  }

  /** Reruns a failed download from its metadata; the dead task is dropped first because its id lives in the daemon and any partial bundle. */
  async retryDownload(task: DownloadTask): Promise<DownloadTask> {
    await this.deleteDownload(task);
    if (task.book) {
      return this.createBookDownload(
        {
          mediaId: task.mediaId,
          itemId: task.book.itemId,
          family: task.book.family,
          format: task.book.format,
          fileIds: [task.mediaFileId],
          title: task.media?.title ?? '',
          posterUrl: task.media?.posterUrl ?? null,
          artist: task.book.artist,
          coverUrl: task.book.coverUrl,
          track: task.book.track,
        },
        { auto: task.auto },
      );
    }
    return this.createDownload(
      task.mediaFileId,
      task.quality,
      task.media?.title ?? '',
      task.episodeLabel,
      {
        mediaId: task.mediaId,
        posterUrl: task.media?.posterUrl ?? null,
        type: task.media?.type,
        episodeId: task.episodeId,
        seasonNumber: task.seasonNumber,
        episodeNumber: task.episodeNumber,
        auto: task.auto,
      },
    );
  }

  /** Signing out: the account's downloads leave the device with their native entries, bytes and server sessions. */
  async deleteAll(): Promise<void> {
    for (const task of this.cache.load()) await this.deleteDownload(task).catch(() => {});
  }

  async deleteDownload(task: DownloadTask) {
    this.deleting.update((s) => new Set(s).add(task.id));
    this.imageCache.unpin(`dl:${task.id}`);
    try {
      this.webGates.get(task.id)?.open();
      this.webGates.delete(task.id);
      if (task.book) {
        this.bookRuns.get(task.id)?.abort();
        this.bookRuns.delete(task.id);
        await this.dropBookFiles(task);
        this.cache.remove(task.id);
        return;
      }
      await this.notif.removeDownload(String(task.id));
      if (task.sessionId) this.streamingApi.stopSession(task.sessionId).catch(() => {});
      // Media, Shaka URI and VTTs are keyed by mediaFileId and shared with any
      // sibling task for the same file — only remove them when none remains.
      const sharedElsewhere = this.cache
        .load()
        .some(
          (t) =>
            t.id !== task.id &&
            t.mediaFileId === task.mediaFileId &&
            t.status !== 'failed',
        );
      if (!sharedElsewhere) {
        await this.storage.delete(`download-${task.mediaFileId}`);
        for (const sub of task.offlineSubtitles ?? []) {
          await this.storage.deleteSmallFile(sub.key);
        }
      }
      this.cache.remove(task.id);
      this.titles.delete(task.id);
    } finally {
      this.deleting.update((s) => {
        const next = new Set(s);
        next.delete(task.id);
        return next;
      });
    }
  }

  // ===== WEB PATH =====

  /** Run a web or book download now if under the concurrency cap, else queue it. */
  private enqueueWeb(task: DownloadTask, hlsUrl: string) {
    this.enqueue(() => this.handleWebDownload(task, hlsUrl));
  }

  private enqueue(job: () => Promise<void>) {
    const run = async () => {
      this.webActive++;
      try {
        await job();
      } finally {
        this.webActive--;
        this.webQueue.shift()?.();
      }
    };
    if (this.webActive < this.downloadSettings.maxConcurrent()) {
      void run();
    } else {
      this.webQueue.push(() => void run());
    }
  }

  /** Web offline download via Shaka's offline storage. */
  private async handleWebDownload(task: DownloadTask, hlsUrl: string) {
    const downloadId = task.id;

    const offlineUri = this.storage.getShakaOfflineUri(task.mediaFileId);
    if (offlineUri) {
      return;
    }

    const info = this.titles.get(downloadId);
    const title = info?.title ?? task.media?.title ?? 'Download';
    this.updateTaskStatus(downloadId, 'downloading', 0);

    try {
      const storedUri = await this.storage.shakaStore(
        hlsUrl,
        task.mediaFileId,
        { title, episode: info?.episode },
        () => this.webGates.get(downloadId)?.promise,
        (progress) => {
          const pct = Math.round(progress * 100);
          const held = this.cache.load().find((t) => t.id === downloadId)?.status === 'paused';
          this.updateTaskStatus(downloadId, held ? 'paused' : 'downloading', pct);
        },
      );

      if (storedUri) {
        this.updateTaskStatus(downloadId, 'ready', 100);
        void this.preDownloadSubtitles(downloadId);
        void this.persistSize(downloadId);
      } else {
        throw new Error('Shaka offline store returned null');
      }
    } catch (err) {
      console.error('[DL] Shaka offline store failed:', err);
      if ((err as { data?: unknown[] })?.data?.[1] === 429) this.toast.error(this.translate.instant('errors.downloads_at_capacity'));
      this.updateTaskStatus(downloadId, 'failed', 0);
    }
  }

  // ===== HELPERS =====

  /** What an offline copy of a subtitle is: text as WebVTT; a bitmap, for an engine that loads one as a file,
   *  the track itself (a `.sup`, or the server's Matroska copy of an embedded track). */
  private offlineSubtitleUrl(
    fileId: number,
    sub: { id: number; codec?: string | null; streamIndex?: number | null; relativePath?: string | null },
  ): string | null {
    if (isImageBasedSubtitleCodec(sub.codec)) {
      if (!this.deviceProfile.engineTraits().sideloadsImageSubtitles) return null;
      if (sub.streamIndex != null) return this.streamingApi.getEmbeddedSubtitleDownloadUrl(fileId, sub.streamIndex);
      return sub.relativePath && isSingleFileImageSubtitle(sub.codec)
        ? this.streamingApi.getSubtitleDownloadUrl(fileId, sub.id)
        : null;
    }
    if (sub.streamIndex != null) return this.streamingApi.getEmbeddedSubtitleUrl(fileId, sub.streamIndex);
    return sub.relativePath ? this.streamingApi.getSubtitleUrl(fileId, sub.id) : null;
  }

  /** Download the subtitle files for offline playback. Called after the media download completes. */
  private async preDownloadSubtitles(taskId: number) {
    const task = this.cache.load().find((t) => t.id === taskId);
    if (!task?.mediaId || !task.mediaFileId) return;
    try {
      const allSubs = await this.subtitlesApi.getForMedia(task.mediaId);
      const subs = allSubs.filter((s) => s.mediaFileId === task.mediaFileId);
      const media = await this.mediaService.getOne(task.mediaId).catch(() => null);
      const si = (media?.files?.find((f: any) => f.id === task.mediaFileId) as any)?.streamInfo;
      const save = (patch: (t: DownloadTask) => Partial<DownloadTask>) =>
        this.cache.save(this.cache.load().map((t) => (t.id === taskId ? { ...t, ...patch(t) } : t)));
      const logoUrl = media?.logoUrl ?? null;
      this.prefetchArtwork(task.id, task.media?.posterUrl, media?.fanartUrl ?? null, logoUrl);
      // Audio stream info feeds the offline audio track picker.
      save((t) => ({
        offlineSubtitles: [],
        ...(si?.audio?.length > 1 ? { audioStreams: si.audio } : {}),
        ...(t.media ? { media: { ...t.media, logoUrl } } : {}),
      }));
      const offlineSubs: OfflineSubtitle[] = [];
      // Text first, each saved as it lands: the server reads the whole video for every bitmap track.
      const ordered = [...subs].sort(
        (a, b) => Number(isImageBasedSubtitleCodec(a.codec)) - Number(isImageBasedSubtitleCodec(b.codec)),
      );
      for (const row of ordered) {
        const sub = {
          ...row,
          title: embeddedSubtitleTitle(row, si?.subtitles),
          languageTag: embeddedSubtitleTag(row, si?.subtitles),
        };
        const url = this.offlineSubtitleUrl(task.mediaFileId, sub);
        if (!url) continue;
        const key = `sub-${task.mediaFileId}-${sub.id}`;
        // Only record the subtitle if its file was actually written: a dangling
        // entry makes offline playback attach a subtitle track that renders nothing.
        const stored = await this.storage.downloadSmallFile(url, key);
        const tasks = this.cache.load();
        if (!tasks.some((t) => t.id === taskId)) {
          // Deleted meanwhile: its cleanup ran without this file.
          if (stored && !tasks.some((t) => t.mediaFileId === task.mediaFileId && t.status !== 'failed')) {
            await this.storage.deleteSmallFile(key);
          }
          return;
        }
        if (!stored) continue;
        offlineSubs.push({
          key,
          language: sub.language,
          // Same normalized label as online playback (localized language name +
          // HI/Forced) instead of the raw language code.
          label: formatSubtitleLabel(sub, this.translate, offlineSubs.length + 1, {
            showFormat: this.appSettings.showSubtitleFormat(),
          }),
          forced: sub.forced,
          hearingImpaired: !!sub.hearingImpaired,
          codec: sub.codec,
          relativePath: sub.relativePath,
          providerType: sub.providerType,
          title: sub.title,
          languageTag: sub.languageTag,
          trackKey: subtitleTrackKey(sub)?.key,
        });
        save(() => ({ offlineSubtitles: [...offlineSubs] }));
      }
    } catch (e) {
      console.warn('[DL] Failed to pre-download subtitles:', e);
    }
  }

  private artworkUrls(posterUrl?: string | null, fanartUrl?: string | null, logoUrl?: string | null): string[] {
    const wanted: [string | null | undefined, ImageSize][] = [
      [posterUrl, 'thumb'],
      [posterUrl, 'medium'],
      [fanartUrl, 'medium'],
      [logoUrl, 'medium'],
    ];
    return wanted.filter(([url]) => !!url).map(([url, size]) => this.images.resolve(url!, size));
  }

  /** Pins the artwork on disk so the downloads page and detail header render offline. */
  private prefetchArtwork(taskId: number, posterUrl?: string | null, fanartUrl?: string | null, logoUrl?: string | null) {
    const urls = this.artworkUrls(posterUrl, fanartUrl, logoUrl);
    this.imageCache.pin(`dl:${taskId}`, urls);
    for (const url of urls) void this.imageCache.prefetch(url);
  }

  /** The downloads page: fetches the media of each ready download and swaps in its current artwork. */
  async refreshAllArtwork() {
    const ids = new Set(this.cache.load().filter((t) => t.status === 'ready' && !t.book && t.mediaId).map((t) => t.mediaId));
    for (const id of ids) {
      const media = await this.mediaService.getOne(id).catch(() => null);
      if (media) await this.refreshArtwork(media);
    }
  }

  /** A fresh media DTO carries the current (re-keyed) artwork URLs: store them, then swap them into the downloads
   *  of that title and pin them, so what the task points at is on disk. */
  async refreshArtwork(media: { id: number; posterUrl?: string | null; fanartUrl?: string | null; logoUrl?: string | null }) {
    const posterUrl = media.posterUrl ?? null;
    const logoUrl = media.logoUrl ?? null;
    const urls = this.artworkUrls(posterUrl, media.fanartUrl, logoUrl);
    for (const task of this.cache.load().filter((t) => t.mediaId === media.id && t.media && t.status === 'ready')) {
      if (task.media!.posterUrl === posterUrl && (task.media!.logoUrl ?? null) === logoUrl) continue;
      const stored = await Promise.all(urls.map((u) => this.imageCache.prefetch(u)));
      if (!stored.every(Boolean)) continue;
      this.imageCache.pin(`dl:${task.id}`, urls);
      this.cache.save(
        this.cache.load().map((t) => (t.id === task.id && t.media ? { ...t, media: { ...t.media, posterUrl, logoUrl } } : t)),
      );
    }
  }

  /** Measure what the finished download occupies and keep it on the task, so
   *  the list can show it without a per-row trip to the platform. */
  private async persistSize(taskId: number) {
    const task = this.cache.load().find((t) => t.id === taskId);
    if (!task) return;
    const bytes = await this.storage.sizeBytes(`download-${task.mediaFileId}`);
    if (!bytes) return;
    this.cache.save(
      this.cache.load().map((t) => (t.id === taskId ? { ...t, sizeBytes: bytes } : t)),
    );
  }

  private persistTask(task: DownloadTask) {
    this.cache.save([
      ...this.cache.load().filter((t) => t.id !== task.id),
      task,
    ]);
  }

  /** The signal updates on every call; a repeated in-flight status only trails its localStorage write. */
  private updateTaskStatus(taskId: number, status: DownloadStatus, progress: number) {
    const tasks = this.cache.load();
    const current = tasks.find((t) => t.id === taskId);
    if (!current) return;
    const lazy = current.status === status && isActive(status);
    const settledSid = status === 'ready' || status === 'failed' ? current.sessionId : undefined;
    const next = { ...current, status, progress, ...(settledSid && { sessionId: undefined }) };
    this.cache.save(tasks.map((t) => (t === current ? next : t)), lazy);
    if (settledSid) this.streamingApi.stopSession(settledSid).catch(() => {});
  }

  /** Re-syncs one in-flight task with the native daemon; true when it still owns the task (live or finished).
   *  `getDownloads` omits completed items (ExoPlayer drops them), so finished-while-dead needs the `isDownloaded` probe. */
  private async reconcileNative(
    task: DownloadTask,
    nativeById: Map<string, { id: string; progress: number; state: string }>,
  ): Promise<boolean> {
    const native = nativeById.get(String(task.id));
    if (native && native.state !== 'failed' && native.state !== 'removing') {
      if (native.state === 'completed') {
        this.updateTaskStatus(task.id, 'ready', 100);
        void this.preDownloadSubtitles(task.id);
      } else {
        // Anything held but not transferring reads as queued (ExoPlayer also parks `stopped` / `restarting`).
        this.updateTaskStatus(
          task.id,
          heldStatus(native.state) ?? (native.state === 'downloading' ? 'downloading' : 'queued'),
          native.progress,
        );
      }
      return true;
    }
    if (await this.notif.isDownloaded(String(task.id))) {
      this.updateTaskStatus(task.id, 'ready', 100);
      void this.preDownloadSubtitles(task.id);
      return true;
    }
    return false;
  }

  /** The files of a task; an EPUB is keyed by item, so a live task of the same item keeps it. */
  private async dropBookFiles(t: DownloadTask) {
    const epub = t.book!.family === 'text' && t.book!.format === 'epub';
    const shared = this.cache.load().some((x) => x.id !== t.id && x.book?.itemId === t.book!.itemId && x.status !== 'failed');
    if (!(epub && shared)) await this.books.remove(t.book!);
  }

  /** A book download runs in this page (no OS daemon): one still marked in flight at start-up was killed with the previous page. */
  private async recoverBook(t: DownloadTask, onStartup: boolean) {
    if (t.status === 'ready') {
      if (!(await this.books.has(t.book!))) this.cache.remove(t.id);
    } else if (t.status !== 'failed' && onStartup && !this.bookRuns.has(t.id)) {
      // Auto items are re-fetched by the reconciler, manual ones flagged for a retry.
      if (t.auto) {
        await this.deleteDownload(t);
      } else {
        await this.dropBookFiles(t);
        this.updateTaskStatus(t.id, 'failed', 0);
      }
    }
  }

  /** Recovers download state from the localStorage cache.
   *  `onStartup` condemns an in-flight task only on web and desktop; on native the OS daemon outlives the process, so it is reconciled instead. */
  private async recover(onStartup = false) {
    const tasks = this.cache.load();

    for (const t of tasks) {
      if (t.media?.title) {
        this.titles.set(t.id, { title: t.media.title, episode: t.episodeLabel });
      }
    }

    const nativeById = new Map<string, { id: string; progress: number; state: string }>();
    if (this.isNative) {
      for (const d of await this.notif.getDownloads().catch(() => [])) {
        nativeById.set(String(d.id), d);
      }
    }

    for (const t of tasks) {
      if (t.book) {
        await this.recoverBook(t, onStartup);
        continue;
      }
      if (this.isDesktop) {
        // Reconcile against the on-disk manifest: a file that survived is ready;
        // an interrupted download (no file) is failed so the user can retry.
        const hasLocal = await this.storage.has(`download-${t.mediaFileId}`);
        if (hasLocal) {
          if (t.status !== 'ready') this.updateTaskStatus(t.id, 'ready', 100);
        } else if (onStartup && t.status !== 'ready') {
          this.updateTaskStatus(t.id, 'failed', 0);
        }
        continue;
      }
      if (t.status === 'ready') {
        // Native: trust localStorage (DownloadIndex queries have timing issues); web: verify the Shaka URI exists.
        if (!this.isNative) {
          const hasLocal = await this.storage.has(`download-${t.mediaFileId}`);
          if (!hasLocal) {
            this.cache.remove(t.id);
          }
        }
      } else if (isActive(t.status)) {
        // In-flight at last stop: ask the native daemon first, since only web's Shaka store died with the JS context.
        if (this.isNative && (await this.reconcileNative(t, nativeById))) continue;

        // Cancel the dead download so it can't race the fresh one; auto items are re-fetched, manual ones flagged failed.
        if (onStartup && t.auto) {
          await this.deleteDownload(t);
        } else {
          await this.notif.removeDownload(String(t.id));
          this.updateTaskStatus(t.id, 'failed', 0);
        }
      }
    }

    // Native entries no task of any scope references (a row lost to a cleared cache, a crash between the two writes).
    if (this.isNative && nativeById.size) {
      const known = this.cache.allIds();
      for (const id of nativeById.keys()) {
        if (!known.has(Number(id))) await this.notif.removeDownload(id);
      }
    }

    // Downloads that finished before sizes were recorded, and any the
    // reconciliation above just promoted to ready.
    for (const t of this.cache.load()) {
      if (t.status === 'ready' && t.sizeBytes == null) void this.persistSize(t.id);
    }

    // Recovery has just decided what is really still going; a card describing
    // anything else — a queue a force-quit killed — goes now.
    this.syncActivityCopy();

    this.recoveredAt.update((n) => n + 1);
  }
}
