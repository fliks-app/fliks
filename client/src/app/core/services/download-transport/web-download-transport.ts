import { Injectable, inject } from '@angular/core';
import { Subject } from 'rxjs';
import { AccountStreamingApi } from '../api/streaming-api.service';
import { AuthService } from '../auth.service';
import { BrowserDeviceProfileService } from '../browser-device-profile.service';
import { DownloadCacheService, type DownloadTask } from '../download-cache.service';
import { DOWNLOAD_CAPACITY_TRIES, DOWNLOAD_CAPACITY_WAIT_MS, DOWNLOAD_RESTART_TRIES, retryAfterMs } from '../../utils/retry-after';
import { SHAKA_SERVER_TIMEOUTS } from '../playback-engine/server-wait';
import { openDownloadSession, scopedKey, sharesFile, type Held, type LocalCopy, type SidecarStore, type TransportEvent, type VideoTransport } from './download-transport';
import { failureOfError, failureOfStatus, heldFailure } from './failure';
import { URL_RENEW_MS, renewUrl } from './held-url';
import { PageQueue } from './page-queue';

const CACHE_NAME = 'offline-media';
/** mediaFileId → Shaka `offline:` URI, per (server, user). */
const SHAKA_OFFLINE_KEY = 'fliks.shakaOfflineUris';
/** Shaka's codes for a request nothing answered: HTTP_ERROR and TIMEOUT. */
const SHAKA_UNANSWERED = [1002, 1003];

/** Lazy-loaded Shaka: eager import adds ~750 KB to the initial bundle. */
let _shaka: typeof import('shaka-player').default | null = null;
async function getShaka() {
  if (!_shaka) _shaka = (await import('shaka-player')).default;
  return _shaka;
}

const bodyText = (body: unknown): string =>
  typeof body === 'string' ? body : body ? new TextDecoder().decode(body as BufferSource) : '';

interface Gate {
  promise: Promise<void>;
  open: () => void;
}

/** The browser: Shaka's offline store (IndexedDB). A transfer dies with the page. */
@Injectable({ providedIn: 'root' })
export class WebDownloadTransport implements VideoTransport {
  private readonly api = inject(AccountStreamingApi);
  private readonly auth = inject(AuthService);
  private readonly profile = inject(BrowserDeviceProfileService);
  private readonly cache = inject(DownloadCacheService);
  private readonly queue = inject(PageQueue);

  readonly restartable = true;
  readonly keepsOriginal = false;
  readonly events = new Subject<TransportEvent>();
  readonly sidecars: SidecarStore = {
    save: (url, key) => this.saveFile(url, key),
    playerUrl: (key) => this.fileUrl(key),
    pageUrl: (key) => this.fileUrl(key),
    remove: async (key) => {
      this.releaseUrl(this.scoped(key));
      await (await caches.open(CACHE_NAME)).delete(this.scoped(key));
    },
  };

  /** One blob URL per stored file, released with it. */
  private readonly fileUrls = new Map<string, string>();

  /** Ids queued or storing in this page. */
  private readonly running = new Set<number>();
  /** Held transfers: Shaka's request filter awaits the gate, so stored segments survive while the tab lives. */
  private readonly gates = new Map<number, Gate>();

  async prepare(task: DownloadTask): Promise<Partial<DownloadTask>> {
    await this.auth.ensureStreamToken(task.mediaFileId);
    const { info, fields } = await openDownloadSession(this.api, this.profile.getProfile(), task);
    return { ...fields, hlsUrl: this.api.resolveDownloadUrl(task.mediaFileId, task.quality, info) };
  }

  async start(task: DownloadTask): Promise<void> {
    this.running.add(task.id);
    // The account that asked: a store can end after another signed in.
    const uris = this.urisKey();
    this.queue.add(() => this.store(task, uris));
  }

  async pause(task: DownloadTask): Promise<void> {
    if (this.gates.has(task.id)) return;
    let open!: () => void;
    const promise = new Promise<void>((r) => (open = r));
    this.gates.set(task.id, { promise, open });
  }

  async resume(task: DownloadTask): Promise<Partial<DownloadTask>> {
    this.openGate(task.id);
    // A store still in this page keeps its URL; an expired one fails as such and comes back here.
    if (this.running.has(task.id)) return {};
    const fresh = await renewUrl(task, URL_RENEW_MS, this.api, () => this.prepare(task), () => this.auth.ensureStreamToken(task.mediaFileId));
    await this.start({ ...task, ...fresh });
    return fresh ?? {};
  }

  async remove(task: DownloadTask, others: readonly DownloadTask[]): Promise<void> {
    this.running.delete(task.id);
    this.openGate(task.id);
    if (!sharesFile(task, others)) await this.removeStored(task.mediaFileId);
  }

  async reconcile(): Promise<(task: DownloadTask) => Promise<Held>> {
    return async (task) => {
      if (this.running.has(task.id) && task.status !== 'ready') return { kind: 'running', status: task.status, progress: task.progress };
      return this.storedUri(task.mediaFileId) ? { kind: 'done' } : { kind: 'lost' };
    };
  }

  async localSource(task: DownloadTask): Promise<LocalCopy | null> {
    const url = this.storedUri(task.mediaFileId);
    return url ? { url } : null;
  }

  async size(task: DownloadTask): Promise<number | null> {
    const uri = this.storedUri(task.mediaFileId);
    if (!uri) return null;
    const shaka = await getShaka();
    const storage = new shaka.offline.Storage();
    try {
      const list = await storage.list();
      return list.find((c: { offlineUri: string | null }) => c.offlineUri === uri)?.size ?? null;
    } finally {
      await storage.destroy();
    }
  }

  private openGate(id: number): void {
    this.gates.get(id)?.open();
    this.gates.delete(id);
  }

  private async store(task: DownloadTask, uris: string): Promise<void> {
    const id = task.id;
    // Removed while queued.
    if (!this.running.has(id)) return;
    const progress = (fraction: number) =>
      this.events.next({ id, type: 'progress', progress: Math.round(fraction * 100), state: this.gates.has(id) ? 'paused' : 'downloading' });
    try {
      if (!this.storedUri(task.mediaFileId, uris)) {
        progress(0);
        if (!(await this.shakaStore(task, progress, uris))) throw new Error('Shaka offline store returned null');
      }
      this.events.next({ id, type: 'done' });
    } catch (err) {
      console.error('[DL] Shaka offline store failed:', err);
      const { code, data } = err as { code?: number; data?: unknown[] };
      const status = typeof data?.[1] === 'number' ? data[1] : null;
      // Shaka hands the body as a string (bytes on some plugins).
      const failure = status
        ? failureOfStatus(status, bodyText(data?.[2]))
        : SHAKA_UNANSWERED.includes(code ?? 0) ? 'network' : failureOfError(err);
      this.events.next({ id, type: 'failed', failure: heldFailure(task.hlsUrl, failure) });
    } finally {
      this.running.delete(id);
    }
  }

  /** Stores the HLS stream of a task; returns the `offline:` URI, or null. */
  async shakaStore(task: DownloadTask, onProgress: (fraction: number) => void, uris = this.urisKey()): Promise<string | null> {
    // A temporary player for the storage API.
    const shaka = await getShaka();
    const video = document.createElement('video');
    video.style.display = 'none';
    document.body.appendChild(video);
    const player = new shaka.Player();
    await player.attach(video);

    // A promise-returning filter delays the request: pausing holds the next segment instead of aborting the store.
    // A 429 (server at download capacity) is a retryable failure for Shaka, and the delay is a flat wait.
    const retryParameters = { ...SHAKA_SERVER_TIMEOUTS, maxAttempts: DOWNLOAD_CAPACITY_TRIES, baseDelay: DOWNLOAD_CAPACITY_WAIT_MS, backoffFactor: 1, fuzzFactor: 0 };
    player.configure({ manifest: { retryParameters }, streaming: { retryParameters } });
    // A relocating pinned session answers 503 + Retry-After (waited out) or 409 download_restart (restart the store on the same URL).
    const extraWaitMs = new Map<string, number>();
    let restart = false;
    const net = player.getNetworkingEngine();
    net?.addEventListener('retry', (e: any) => {
      const [uri, status, body, headers] = e.error?.data ?? [];
      if (status === 409 && bodyText(body).includes('download_restart')) {
        restart = true;
        e.preventDefault();
      } else if (status === 429 || status === 503) {
        extraWaitMs.set(uri, Math.max(0, retryAfterMs(headers?.['retry-after']) - DOWNLOAD_CAPACITY_WAIT_MS));
      }
    });
    net?.registerRequestFilter(async (_type: any, request: any) => {
      await this.gates.get(task.id)?.promise;
      const wait = extraWaitMs.get(request.uris?.[0]);
      if (wait) {
        extraWaitMs.delete(request.uris[0]);
        await new Promise((r) => setTimeout(r, wait));
      }
      // Read now: a transfer held for hours outlives the token it started with.
      const token = this.auth.accessToken;
      if (token && request.uris?.[0]?.includes('/api/')) {
        request.headers['Authorization'] = `Bearer ${token}`;
      }
    });

    const storage = new shaka.offline.Storage(player);
    storage.configure({
      offline: {
        numberOfParallelDownloads: 1,
        progressCallback: (_content: any, progress: number) => onProgress(progress),
        // Shaka defaults to one audio track; keep every audio rendition plus the chosen video variant for the track picker.
        trackSelectionCallback: (tracks: any[]) => {
          const variants = tracks.filter((t) => t.type === 'variant');
          if (!variants.length) return tracks;
          const best = variants.reduce((a, b) => ((a.bandwidth ?? 0) >= (b.bandwidth ?? 0) ? a : b));
          const seenAudioIds = new Set<number>();
          const selected = variants.filter((v) => {
            if (v.videoId !== best.videoId) return false;
            if (v.audioId == null) return true;
            if (seenAudioIds.has(v.audioId)) return false;
            seenAudioIds.add(v.audioId);
            return true;
          });
          return [...selected, ...tracks.filter((t) => t.type !== 'variant')];
        },
      },
    } as any);

    const title = task.media?.title ?? '';
    try {
      for (let restarts = 0; ; restarts++) {
        restart = false;
        try {
          const op: any = storage.store(task.hlsUrl!, { title, episode: task.episodeLabel ?? '' });
          // storage.store() returns an AbortableOperation: await its .promise
          const stored = await (op.promise ?? op);
          const offlineUri: string | undefined = stored?.offlineUri;
          if (offlineUri) this.writeUris((map) => (map[String(task.mediaFileId)] = offlineUri), uris);
          return offlineUri ?? null;
        } catch (e) {
          if (!restart || restarts >= DOWNLOAD_RESTART_TRIES) throw e;
        }
      }
    } finally {
      await storage.destroy();
      await player.destroy();
      video.remove();
    }
  }

  private async removeStored(mediaFileId: number): Promise<void> {
    const uri = this.storedUri(mediaFileId);
    if (!uri) return;
    const shaka = await getShaka();
    const video = document.createElement('video');
    const player = new shaka.Player();
    await player.attach(video);
    const storage = new shaka.offline.Storage(player);
    try {
      await storage.remove(uri);
    } catch {
      /* already removed */
    }
    await storage.destroy();
    await player.destroy();
    video.remove();
    this.writeUris((map) => delete map[String(mediaFileId)]);
  }

  private urisKey(): string {
    return `${SHAKA_OFFLINE_KEY}.${this.cache.scopeSuffix()}`;
  }

  private storedUri(mediaFileId: number, key = this.urisKey()): string | null {
    try {
      return JSON.parse(localStorage.getItem(key) ?? '{}')[String(mediaFileId)] ?? null;
    } catch {
      return null;
    }
  }

  private writeUris(change: (map: Record<string, string>) => void, key = this.urisKey()): void {
    try {
      const map = JSON.parse(localStorage.getItem(key) ?? '{}');
      change(map);
      localStorage.setItem(key, JSON.stringify(map));
    } catch {
      /* quota */
    }
  }

  private scoped(key: string): string {
    return scopedKey(this.cache.scopeSuffix(), key);
  }

  private async saveFile(url: string, key: string): Promise<boolean> {
    try {
      // Downloads can finish hours after the access token was minted: send the file-bound token the URL carries.
      const token = new URL(url, location.href).searchParams.get('token') ?? this.auth.accessToken ?? '';
      const response = await fetch(url, { headers: { Authorization: `Bearer ${token}` } });
      if (!response.ok) return false;
      const body = await response.blob();
      if (!body.size) return false;
      const type = key.startsWith('sub-') ? 'text/vtt' : body.type;
      await (await caches.open(CACHE_NAME)).put(this.scoped(key), new Response(body, { headers: { 'Content-Type': type } }));
      this.releaseUrl(this.scoped(key));
      return true;
    } catch {
      return false;
    }
  }

  private releaseUrl(name: string): void {
    const url = this.fileUrls.get(name);
    if (url) URL.revokeObjectURL(url);
    this.fileUrls.delete(name);
  }

  private async fileUrl(key: string): Promise<string | null> {
    const held = this.fileUrls.get(this.scoped(key));
    if (held) return held;
    try {
      const name = this.scoped(key);
      const cache = await caches.open(CACHE_NAME);
      // Unscoped name: files written before names carried the scope.
      const hit = (await cache.match(name)) ?? (await cache.match(key));
      if (!hit) return null;
      const url = URL.createObjectURL(await hit.blob());
      this.fileUrls.set(name, url);
      return url;
    } catch {
      return null;
    }
  }
}
