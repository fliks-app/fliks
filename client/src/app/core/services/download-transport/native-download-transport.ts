import { Injectable, inject } from '@angular/core';
import { Capacitor } from '@capacitor/core';
import { TranslateService } from '@ngx-translate/core';
import { Observable, filter, map } from 'rxjs';
import { StreamingApiService } from '../api/streaming-api.service';
import { AuthService } from '../auth.service';
import { BrowserDeviceProfileService } from '../browser-device-profile.service';
import { DownloadCacheService, type DownloadTask } from '../download-cache.service';
import { DownloadNotificationService, type NativeDownloadEvent } from '../download-notification.service';
import { heldStatus } from '../download-status';
import { PushService } from '../push.service';
import { downloadToFile } from '../../utils/native-download';
import { openDownloadSession, scopedKey, type Held, type LocalCopy, type SidecarStore, type TransportEvent, type VideoTransport } from './download-transport';
import { heldFailure } from './failure';
import { URL_RENEW_MS, renewUrl } from './held-url';

const DOWNLOAD_TOKEN_RENEW_MS = 24 * 3600 * 1000;
const SIDECAR_DIR = 'fliks-downloads';

/** ExoPlayer's DownloadManager (Android) or AVAssetDownloadURLSession (iOS): the OS keeps the queue. */
@Injectable({ providedIn: 'root' })
export class NativeDownloadTransport implements VideoTransport {
  private readonly ios = Capacitor.getPlatform() === 'ios';
  private readonly api = inject(StreamingApiService);
  private readonly auth = inject(AuthService);
  private readonly profile = inject(BrowserDeviceProfileService);
  private readonly notif = inject(DownloadNotificationService);
  private readonly cache = inject(DownloadCacheService);
  private readonly translate = inject(TranslateService);
  private readonly push = inject(PushService);

  readonly restartable = false;
  readonly keepsOriginal = false;
  readonly sidecars: SidecarStore = {
    save: (url, key) => this.saveFile(url, key),
    playerUrl: (key) => this.fileUri(key),
    pageUrl: async (key) => {
      const uri = await this.fileUri(key);
      return uri && Capacitor.convertFileSrc(uri);
    },
    remove: (key) => this.removeFile(key),
  };

  readonly events: Observable<TransportEvent> = this.notif.nativeEvents.pipe(
    map((e) => this.toEvent(e)),
    filter((e) => e.id > 0),
  );

  private toEvent(e: NativeDownloadEvent): TransportEvent {
    const id = Number(e.id) || 0;
    if (e.type === 'progress') {
      const { progress, bytesDone, bytesTotal, playableUntilS } = e;
      return { id, type: 'progress', progress, state: heldStatus(e.state) ?? 'downloading', bytesDone, bytesTotal, playableUntilS };
    }
    if (e.type === 'complete') return { id, type: 'done' };
    if (e.type === 'failed') {
      const url = this.cache.load().find((t) => t.id === id)?.hlsUrl;
      return { id, type: 'failed', failure: heldFailure(url, e.failure ?? 'unknown') };
    }
    return { id, type: 'removed' };
  }

  async prepare(task: DownloadTask): Promise<Partial<DownloadTask>> {
    const { info, fields } = await openDownloadSession(this.api, this.profile.getProfile(), task);
    const downloadToken = (await this.auth.mintDownloadToken(task.mediaFileId)) ?? undefined;
    return {
      ...fields,
      downloadToken,
      hlsUrl: this.api.resolveDownloadUrl(task.mediaFileId, task.quality, info, downloadToken?.token),
    };
  }

  /** Hands the transfer to the OS with its pre-translated copy: the native side never hardcodes text. */
  async start(task: DownloadTask): Promise<void> {
    this.setNotificationCopy();
    const title = task.media?.title ?? '';
    this.notif.startDownload(String(task.id), task.hlsUrl!, task.downloadToken?.token ?? '', {
      notifTitle: task.episodeLabel ? `${title} · ${task.episodeLabel}` : title,
      notifProgress: this.translate.instant('downloads.notif_progress'),
      notifStale: this.translate.instant('downloads.notif_stale'),
      notifComplete: this.translate.instant('downloads.notif_complete'),
      notifFailed: this.translate.instant('downloads.notif_failed'),
    });
    if (!task.auto) void this.push.askInContext('download');
  }

  async pause(task: DownloadTask): Promise<void> {
    await this.notif.pauseDownload(String(task.id));
  }

  /** The OS keeps the URL and header a transfer started with: renewing them restarts it. */
  async resume(task: DownloadTask): Promise<Partial<DownloadTask>> {
    const margin = task.downloadToken ? DOWNLOAD_TOKEN_RENEW_MS : URL_RENEW_MS;
    const fresh = await renewUrl(task, margin, this.api, () => this.prepare(task));
    if (!fresh) {
      await this.notif.resumeDownload(String(task.id));
      return {};
    }
    await this.notif.removeDownload(String(task.id));
    await this.start({ ...task, ...fresh });
    return { ...fresh, progress: 0 };
  }

  async allowMobileData(task: DownloadTask): Promise<void> {
    await this.notif.allowMobileData(String(task.id));
  }

  serverDown(down: boolean): void {
    this.notif.setServerDown(down);
  }

  async remove(task: DownloadTask): Promise<void> {
    await this.notif.removeDownload(String(task.id));
  }

  async reconcile(): Promise<(task: DownloadTask) => Promise<Held>> {
    const native = new Map((await this.notif.getDownloads().catch(() => [])).map((d) => [String(d.id), d]));
    // Read after the snapshot, so a transfer started meanwhile is not taken for an orphan.
    const known = this.cache.allIds();
    // Entries no task of any account references: a row lost to a cleared cache, a crash between the two writes.
    for (const id of native.keys()) {
      if (known && !known.has(Number(id))) await this.notif.removeDownload(id);
    }
    return async (task) => {
      // A finished task is trusted: the platform's index lags behind.
      if (task.status === 'ready') return { kind: 'done' };
      const d = native.get(String(task.id));
      const failure = d?.state === 'failed' ? heldFailure(task.hlsUrl, d.failure ?? 'unknown') : null;
      // A cut met with the app closed: held, and started again by the resume.
      if (d && failure === 'network') {
        return { kind: 'running', status: task.status === 'paused' ? 'paused' : 'waiting_network', progress: d.progress };
      }
      if (d && failure === 'session_lost') return { kind: 'session_lost', progress: d.progress };
      if (d && d.state !== 'failed' && d.state !== 'removing') {
        if (d.state === 'completed') return { kind: 'done' };
        // Held but not transferring reads as queued (ExoPlayer also parks `stopped` / `restarting`).
        return { kind: 'running', status: heldStatus(d.state) ?? (d.state === 'downloading' ? 'downloading' : 'queued'), progress: d.progress };
      }
      // ExoPlayer drops finished items from its list.
      return (await this.notif.isDownloaded(String(task.id))) ? { kind: 'done' } : { kind: 'lost' };
    };
  }

  /** iOS plays a local `.movpkg`, resolved fresh since the container path moves, an unfinished one only while its
   *  transfer is stopped; Android replays the HLS URL from ExoPlayer's cache. */
  async localSource(task: DownloadTask): Promise<LocalCopy | null> {
    if (task.status !== 'ready') return this.ios ? this.notif.getPartialCopy(String(task.id)) : this.runningCopy(task);
    const url = this.ios ? await this.notif.getOfflineUrl(String(task.id)) : task.hlsUrl;
    return url ? { url } : null;
  }

  private async runningCopy(task: DownloadTask): Promise<LocalCopy | null> {
    const d = (await this.notif.getDownloads()).find((i) => String(i.id) === String(task.id));
    return d?.playableUntilS && task.hlsUrl ? { url: task.hlsUrl, playableUntilS: d.playableUntilS, grows: true } : null;
  }

  async size(task: DownloadTask): Promise<number | null> {
    const bytes = await this.notif.getDownloadSize(String(task.id));
    return bytes > 0 ? bytes : null;
  }

  /** Android gets the wording of its notifications, iOS that of the queue's Live Activity; both live in ngx-translate. */
  sync(active: readonly DownloadTask[]): void {
    this.setNotificationCopy();
    if (!this.ios) return;
    if (!active.length) {
      this.notif.dismissActivity();
      return;
    }
    const [only] = active;
    const title = only.media?.title ?? '';
    this.notif.setActivityCopy({
      headline:
        active.length === 1
          ? only.episodeLabel ? `${title} · ${only.episodeLabel}` : title
          : this.translate.instant('downloads.notif_active_count', { count: active.length }),
      detail: this.translate.instant('downloads.notif_progress'),
      stale: this.translate.instant('downloads.notif_stale'),
      complete: this.translate.instant('downloads.notif_complete'),
      failed: this.translate.instant('downloads.notif_failed'),
      paused: this.translate.instant('downloads.notif_paused'),
      timeLeft: this.translate.instant('downloads.notif_time_left', { time: '%s' }),
      pauseAll: this.translate.instant('downloads.pause_all'),
      resumeAll: this.translate.instant('downloads.resume_all'),
    });
  }

  /** Native persists it, so a restarted service keeps the language. */
  private setNotificationCopy(): void {
    const t = (key: string, params?: object) => this.translate.instant(key, params);
    this.notif.setNotificationCopy({
      channelName: t('downloads.notif_channel_name'),
      channelDescription: t('downloads.notif_channel_description'),
      progress: t('downloads.notif_progress'),
      paused: t('downloads.notif_paused'),
      complete: t('downloads.notif_complete'),
      failed: t('downloads.notif_failed'),
      activeCount: t('downloads.notif_active_count', { count: '%d' }),
      timeLeft: t('downloads.notif_time_left', { time: '%s' }),
      pause: t('downloads.notif_pause'),
      resume: t('downloads.notif_resume'),
      cancel: t('downloads.notif_cancel'),
      waitingWifi: t('downloads.notif_waiting_wifi'),
      waitingNetwork: t('downloads.waiting_connection'),
    });
  }

  private async saveFile(url: string, key: string): Promise<boolean> {
    try {
      const { Filesystem, Directory } = await import('@capacitor/filesystem');
      await Filesystem.mkdir({ path: SIDECAR_DIR, directory: Directory.Data, recursive: true }).catch(() => {});
      await downloadToFile(url, `${SIDECAR_DIR}/${scopedKey(this.cache.scopeSuffix(), key)}`, Directory.Data);
      return true;
    } catch {
      return false;
    }
  }

  private async fileUri(key: string): Promise<string | null> {
    const { Filesystem, Directory } = await import('@capacitor/filesystem');
    // Unscoped name: files written before names carried the scope.
    for (const name of [scopedKey(this.cache.scopeSuffix(), key), key]) {
      try {
        // getUri only builds a path: an absent file would give the player a dead track.
        const path = `${SIDECAR_DIR}/${name}`;
        await Filesystem.stat({ path, directory: Directory.Data });
        return (await Filesystem.getUri({ path, directory: Directory.Data })).uri;
      } catch {
        /* try the next name */
      }
    }
    return null;
  }

  private async removeFile(key: string): Promise<void> {
    try {
      const { Filesystem, Directory } = await import('@capacitor/filesystem');
      await Filesystem.deleteFile({ path: `${SIDECAR_DIR}/${scopedKey(this.cache.scopeSuffix(), key)}`, directory: Directory.Data });
    } catch {
      /* already gone */
    }
  }
}
