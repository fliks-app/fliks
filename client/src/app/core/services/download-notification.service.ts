import { Injectable, inject } from '@angular/core';
import { Router } from '@angular/router';
import { Subject } from 'rxjs';
import { Capacitor, registerPlugin } from '@capacitor/core';
import { desktopDownloaderOrNull } from '../plugins/desktop-downloader.bridge';
import type { NativeDownloadState, TransferFailure } from './download-status';

/** One download as the native side describes it, in events and in the list. */
export interface NativeDownload {
  id: string;
  progress: number;
  state: string;
  bytesDone?: number;
  bytesTotal?: number;
  playableUntilS?: number;
  failure?: TransferFailure;
}

/** `removed` also means cancelled from the notification. */
export type NativeDownloadEvent =
  | (NativeDownload & { type: 'progress'; state: NativeDownloadState })
  | (Omit<NativeDownload, 'state'> & { type: 'complete' | 'failed' | 'removed'; state?: string });

/** Pre-translated notification copy shown by the native download daemon (iOS),
 *  on the completion banner and on the download's Live Activity. */
export interface DownloadNotifStrings {
  notifTitle: string;
  notifProgress: string;
  notifStale: string;
  notifComplete: string;
  notifFailed: string;
}

/** Pre-translated copy for the iOS Live Activity covering the download queue.
 *  The native side owns the numbers; only the wording comes from here. */
export interface DownloadActivityCopy {
  /** Media title for a lone download, a count for a batch. */
  headline: string;
  detail: string;
  /** Replaces `detail` once the system flags the content as out of date. */
  stale: string;
  complete: string;
  failed: string;
  paused: string;
  /** `%s` is filled natively with the countdown. */
  timeLeft: string;
  pauseAll: string;
  resumeAll: string;
}

/** Pre-translated wording of the Android download notifications; `%d` and `%s` are filled natively. */
export interface DownloadNotificationCopy {
  channelName: string;
  channelDescription: string;
  progress: string;
  paused: string;
  complete: string;
  failed: string;
  /** Headline of a batch, `%d` the count. */
  activeCount: string;
  /** `%s` the remaining time. */
  timeLeft: string;
  pause: string;
  resume: string;
  cancel?: string;
  /** Ongoing notification text while Wi-Fi only holds the queue. */
  waitingWifi?: string;
  /** The same, while there is no network. */
  waitingNetwork?: string;
}

interface DownloadNotificationPlugin {
  startDownload(
    /** `token` is read by iOS only; Android authenticates through the URL. */
    opts: { id: string; hlsUrl: string; token: string } & Partial<DownloadNotifStrings>,
  ): Promise<void>;
  removeDownload(opts: { id: string }): Promise<void>;
  getDownloads(): Promise<{ downloads: string }>;
  isDownloaded(opts: { id: string }): Promise<{ downloaded: boolean }>;
  /** iOS: local `file://` URL of the downloaded .movpkg, or null. Unused on Android. */
  getOfflineUrl(opts: { id: string }): Promise<{ url: string | null }>;
  getPartialCopy(opts: { id: string }): Promise<{ url?: string; playableUntilS?: number }>;
  pauseDownload(opts: { id: string }): Promise<void>;
  resumeDownload(opts: { id: string }): Promise<void>;
  setActivityCopy(opts: DownloadActivityCopy): Promise<void>;
  setNotificationCopy(opts: DownloadNotificationCopy): Promise<void>;
  setMaxConcurrentDownloads(opts: { max: number }): Promise<void>;
  setWifiOnly(opts: { enabled: boolean }): Promise<void>;
  allowMobileData(opts: { id: string }): Promise<void>;
  dismissActivity(): Promise<void>;
  setServerDown(opts: { down: boolean }): Promise<void>;
  getDownloadSize(opts: { id: string }): Promise<{ bytes: number }>;
  getFreeSpace(): Promise<{ freeBytes: number; totalBytes: number }>;
  consumeOpenDownloads(): Promise<{ pending: boolean }>;
  addListener(event: string, cb: (data: any) => void): Promise<any>;
}

const DownloadNotification = Capacitor.isNativePlatform()
  ? registerPlugin<DownloadNotificationPlugin>('DownloadNotification')
  : null;

/** Bridge to the native ExoPlayer DownloadManager (Android) / AVAssetDownloadTask (iOS); no-op on web (Shaka offline). */
@Injectable({ providedIn: 'root' })
export class DownloadNotificationService {
  private readonly isNative = Capacitor.isNativePlatform();
  private readonly router = inject(Router);

  /** Every native event: Media3 fires one per download in the same tick on pause, which a last-value signal would collapse. */
  readonly nativeEvents = new Subject<NativeDownloadEvent>();

  constructor() {
    if (DownloadNotification) {
      const emit = (type: NativeDownloadEvent['type']) =>
        (data: NativeDownload) => {
          this.nativeEvents.next({ ...data, type } as NativeDownloadEvent);
        };
      DownloadNotification.addListener('downloadProgress', emit('progress'));
      DownloadNotification.addListener('downloadComplete', emit('complete'));
      DownloadNotification.addListener('downloadFailed', emit('failed'));
      DownloadNotification.addListener('downloadRemoved', emit('removed'));
      // Notification tap: a warm start fires the event, a cold start leaves a flag to read once.
      const open = () => void this.router.navigateByUrl('/downloads');
      DownloadNotification.addListener('openDownloads', open);
      DownloadNotification.consumeOpenDownloads()
        .then(({ pending }) => pending && open())
        .catch(() => {});
    }
  }

  /** Starts an HLS download via the native manager; `notif` is pre-translated banner copy (iOS) and the notification title (Android). */
  startDownload(id: string, hlsUrl: string, token: string, notif?: DownloadNotifStrings): void {
    if (!this.isNative || !DownloadNotification) return;
    DownloadNotification.startDownload({ id, hlsUrl, token, ...(notif ?? {}) }).catch(() => {});
  }

  /** iOS: local `file://` URL of a completed download; null on Android (replays the remote HLS URL via ExoPlayer cache) or when not found. */
  async getOfflineUrl(id: string): Promise<string | null> {
    if (!DownloadNotification || !DownloadNotification.getOfflineUrl) return null;
    try {
      const result = await DownloadNotification.getOfflineUrl({ id });
      return result.url ?? null;
    } catch {
      return null;
    }
  }

  /** iOS: the copy of a stopped transfer, or null when it must stream. */
  async getPartialCopy(id: string): Promise<{ url: string; playableUntilS: number } | null> {
    try {
      // Resolves empty when the download must stream.
      const copy = await DownloadNotification!.getPartialCopy({ id });
      return copy?.url && copy.playableUntilS ? { url: copy.url, playableUntilS: copy.playableUntilS } : null;
    } catch {
      return null;
    }
  }

  /** Updates the iOS Live Activity copy; gated on platform since registerPlugin's proxy fabricates any method and Android would reject it. */
  setActivityCopy(copy: DownloadActivityCopy): void {
    if (!DownloadNotification || Capacitor.getPlatform() !== 'ios') return;
    DownloadNotification.setActivityCopy(copy).catch(() => {});
  }

  /** Android: wording of the download notifications; gated like {@link setActivityCopy}. */
  setNotificationCopy(copy: DownloadNotificationCopy): void {
    if (!DownloadNotification || Capacitor.getPlatform() !== 'android') return;
    DownloadNotification.setNotificationCopy(copy).catch(() => {});
  }

  /** Retire the iOS Live Activity for the download queue. */
  dismissActivity(): void {
    if (!DownloadNotification || Capacitor.getPlatform() !== 'ios') return;
    DownloadNotification.dismissActivity().catch(() => {});
  }

  /** iOS only: its running transfers do not notice a stopped server on their own. */
  setServerDown(down: boolean): void {
    if (!DownloadNotification || Capacitor.getPlatform() !== 'ios') return;
    DownloadNotification.setServerDown({ down }).catch(() => {});
  }

  /** Cap how many transfers the native daemon runs at once. */
  setMaxConcurrentDownloads(max: number): void {
    if (!this.isNative || !DownloadNotification) return;
    DownloadNotification.setMaxConcurrentDownloads({ max }).catch(() => {});
  }

  /** Both daemons apply it at once; iOS carries the running transfers over to new tasks. */
  setWifiOnly(enabled: boolean): void {
    if (!this.isNative || !DownloadNotification) return;
    DownloadNotification.setWifiOnly({ enabled }).catch(() => {});
  }

  /** Lets one transfer use mobile data despite Wi-Fi only. */
  async allowMobileData(id: string): Promise<void> {
    if (!this.isNative || !DownloadNotification) return;
    await DownloadNotification.allowMobileData({ id }).catch(() => {});
  }

  /** Hold one transfer; the daemon keeps what it has and reports it `paused`. */
  async pauseDownload(id: string): Promise<void> {
    if (!this.isNative || !DownloadNotification) return;
    await DownloadNotification.pauseDownload({ id }).catch(() => {});
  }

  async resumeDownload(id: string): Promise<void> {
    if (!this.isNative || !DownloadNotification) return;
    await DownloadNotification.resumeDownload({ id }).catch(() => {});
  }

  /** Remove a download (cancel + delete cached data). */
  async removeDownload(id: string): Promise<void> {
    if (!this.isNative || !DownloadNotification) return;
    await DownloadNotification.removeDownload({ id }).catch(() => {});
  }

  /** Get all downloads with their current state + progress. Rejects when unreadable: that is not an empty device. */
  async getDownloads(): Promise<NativeDownload[]> {
    if (!DownloadNotification) return [];
    const result = await DownloadNotification.getDownloads();
    return JSON.parse(result.downloads);
  }

  /** Bytes a completed download occupies on device, or 0 when it isn't there. */
  async getDownloadSize(id: string): Promise<number> {
    if (!this.isNative || !DownloadNotification) return 0;
    try {
      return (await DownloadNotification.getDownloadSize({ id })).bytes ?? 0;
    } catch {
      return 0;
    }
  }

  /** Check if a specific download is completed. */
  async isDownloaded(id: string): Promise<boolean> {
    if (!DownloadNotification) return false;
    try {
      const result = await DownloadNotification.isDownloaded({ id });
      return result.downloaded;
    } catch {
      return false;
    }
  }

  /** Free and total bytes where downloads are stored; null when the platform can't tell. */
  async getFreeSpace(): Promise<{ freeBytes: number; totalBytes: number } | null> {
    try {
      if (DownloadNotification) return await DownloadNotification.getFreeSpace();
      const desktop = desktopDownloaderOrNull();
      if (desktop) return await desktop.freeSpace();
      const { quota, usage } = await navigator.storage.estimate();
      return quota === undefined ? null : { freeBytes: Math.max(0, quota - (usage ?? 0)), totalBytes: quota };
    } catch {
      return null;
    }
  }
}
