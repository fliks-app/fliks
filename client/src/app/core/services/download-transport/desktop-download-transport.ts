import { Injectable, inject } from '@angular/core';
import { Subject } from 'rxjs';
import { StreamingApiService } from '../api/streaming-api.service';
import { AuthService } from '../auth.service';
import { BrowserDeviceProfileService } from '../browser-device-profile.service';
import { DownloadCacheService, type DownloadTask } from '../download-cache.service';
import { desktopDownloaderOrNull, type DesktopDownloadStatus } from '../../plugins/desktop-downloader.bridge';
import { openDownloadSession, scopedKey, sharesFile, type Held, type LocalCopy, type SidecarStore, type TransportEvent, type VideoTransport } from './download-transport';
import { heldFailure } from './failure';
import { URL_RENEW_MS, renewUrl } from './held-url';

/** Electron: files on disk, played back through mpv. The original is fetched as is, a rung mirrors its HLS bundle. */
@Injectable({ providedIn: 'root' })
export class DesktopDownloadTransport implements VideoTransport {
  private readonly api = inject(StreamingApiService);
  private readonly auth = inject(AuthService);
  private readonly profile = inject(BrowserDeviceProfileService);
  private readonly cache = inject(DownloadCacheService);
  private readonly shell = desktopDownloaderOrNull()!;

  readonly restartable = true;
  readonly keepsOriginal = true;
  readonly events = new Subject<TransportEvent>();
  readonly sidecars: SidecarStore = {
    save: (url, key) => this.shell.saveFile(this.scoped(key), url),
    playerUrl: async (key) => (await this.shell.filePlayerUrl(this.scoped(key))) ?? this.shell.filePlayerUrl(key),
    // The shell rejects when it cannot look: for a sidecar that is no file.
    pageUrl: async (key) => (await this.shell.fileUrl(this.scoped(key)).catch(() => null)) ?? this.shell.fileUrl(key).catch(() => null),
    remove: (key) => this.shell.deleteFile(this.scoped(key)),
  };

  /** The URL of each transfer the shell runs for this page. */
  private readonly running = new Map<number, string>();

  constructor() {
    this.shell.onStatus((s) => this.onStatus(s));
  }

  private onStatus(s: DesktopDownloadStatus): void {
    const id = Number(s.id);
    // Held transfers still report what was in flight.
    if (!this.running.has(id) || s.state === 'paused') return;
    if (s.state === 'progress') {
      this.events.next({
        id,
        type: 'progress',
        state: 'downloading',
        progress: s.total > 0 ? Math.round((s.received / s.total) * 100) : 0,
        bytesDone: s.received,
        bytesTotal: s.total > 0 ? s.total : undefined,
        playableUntilS: s.playableUntilS,
      });
      return;
    }
    const url = this.running.get(id);
    this.running.delete(id);
    this.events.next(s.state === 'done' ? { id, type: 'done' } : { id, type: 'failed', failure: heldFailure(url, s.failure ?? 'unknown') });
  }

  async prepare(task: DownloadTask): Promise<Partial<DownloadTask>> {
    await this.auth.ensureStreamToken(task.mediaFileId);
    if (task.quality === 'original') {
      // The mint is the route that meters a raw download.
      await this.auth.mintDownloadToken(task.mediaFileId);
      return {
        hlsUrl: this.api.getOriginalDownloadUrl(task.mediaFileId),
        offlineEdl: await this.api.getEdl(task.mediaFileId).catch(() => []),
      };
    }
    const { info, fields } = await openDownloadSession(this.api, this.profile.getProfile(), task);
    return { ...fields, hlsUrl: this.api.resolveDownloadUrl(task.mediaFileId, task.quality, info) };
  }

  /** The shell keeps no paused state: a fresh start skips what is already on disk. */
  async start(task: DownloadTask): Promise<void> {
    this.running.set(task.id, task.hlsUrl!);
    const title = task.media?.title ?? '';
    void this.shell.start({
      id: String(task.id),
      url: task.hlsUrl!,
      quality: task.quality === 'original' ? undefined : task.quality,
      filename: task.episodeLabel ? `${title} - ${task.episodeLabel}` : title,
    });
    this.events.next({ id: task.id, type: 'progress', state: 'downloading', progress: task.progress });
  }

  async pause(task: DownloadTask): Promise<void> {
    this.running.delete(task.id);
    await this.shell.pause(String(task.id));
  }

  async resume(task: DownloadTask): Promise<Partial<DownloadTask> | null> {
    if (!task.hlsUrl) return null;
    const fresh = await renewUrl(task, URL_RENEW_MS, this.api, () => this.prepare(task), () => this.auth.ensureStreamToken(task.mediaFileId));
    await this.start({ ...task, ...fresh });
    return fresh ?? {};
  }

  async remove(task: DownloadTask, others: readonly DownloadTask[]): Promise<void> {
    this.running.delete(task.id);
    if (!sharesFile(task, others)) await this.shell.remove(await this.shellId(task));
  }

  async reconcile(): Promise<(task: DownloadTask) => Promise<Held>> {
    return async (task) => {
      if (await this.shell.getLocalUrl(await this.shellId(task))) return { kind: 'done' };
      if (task.status === 'ready') return { kind: 'done' };
      return this.running.has(task.id) ? { kind: 'running', status: task.status, progress: task.progress } : { kind: 'lost' };
    };
  }

  async localSource(task: DownloadTask): Promise<LocalCopy | null> {
    const id = await this.shellId(task);
    const url = await this.shell.getLocalUrl(id);
    return url ? { url } : this.shell.getPartialCopy(id);
  }

  async size(task: DownloadTask): Promise<number | null> {
    const id = await this.shellId(task);
    return (await this.shell.list()).find((i) => i.id === id)?.size ?? null;
  }

  /** The shell's id of a copy: the task id, or the file id for copies saved before tasks were the key. */
  private async shellId(task: DownloadTask): Promise<string> {
    const legacy = String(task.mediaFileId);
    return (await this.shell.list()).some((i) => i.id === legacy) ? legacy : String(task.id);
  }

  private scoped(key: string): string {
    return scopedKey(this.cache.scopeSuffix(), key);
  }
}
