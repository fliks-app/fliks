import { Injectable, signal, untracked, inject, effect } from '@angular/core';
import { AuthService } from './auth.service';
import { ServerConfigService } from './server-config.service';
import { StorageScopeService } from './storage-scope.service';
import { durableKeys, readDurable, writeDurable } from '../utils/preference-storage';
import type { OfflineCrop } from '../utils/player.utils';
import type { EdlRange } from '../utils/edl-policy';
import { normalizeStatus, type DownloadFailure, type DownloadStatus } from './download-status';
import type { MusicTrackRequest } from './audio-player/music-queue';
import type { PlaybackInfoResponse } from './api/streaming-api.service';

export interface OfflineSubtitle {
  key: string;
  language: string;
  label: string;
  forced?: boolean;
  hearingImpaired?: boolean;
  codec?: string | null;
  relativePath?: string | null;
  providerType?: string | null;
  /** Embedded stream title; absent on downloads saved before it was kept. */
  title?: string | null;
  /** Embedded stream BCP-47 tag; absent on downloads saved before it was kept. */
  languageTag?: string | null;
  trackKey?: string;
}

/** What a book download holds: the stored files in playing order, with what the audio player needs to open them offline. */
export interface OfflineBook {
  itemId: number;
  family: 'text' | 'audio';
  format: string | null;
  files: { key: string; offsetS: number; durationS: number }[];
  chapters?: { startSeconds: number; endSeconds: number; title?: string }[];
  durationSeconds?: number;
  artist?: string;
  coverUrl?: string | null;
  /** Set on a music track: the queue entry the player opens offline. */
  track?: MusicTrackRequest;
}

export interface DownloadTask {
  id: number;
  mediaId: number;
  episodeId?: number;
  mediaFileId: number;
  quality: string;
  status: DownloadStatus;
  progress: number;
  episodeLabel?: string;
  /** Absent on tasks saved before they were kept; the grouping parses `episodeLabel` then. */
  seasonNumber?: number;
  episodeNumber?: number;
  failure?: DownloadFailure;
  bytesDone?: number;
  bytesTotal?: number;
  durationS?: number;
  /** Seconds playable from the start of an unfinished copy; absent when the platform cannot tell. */
  playableUntilS?: number;
  chapters?: PlaybackInfoResponse['chapters'];
  /** Sidecar key of the seek previews: the sheet at this key, its metadata at `<key>-meta`. */
  spriteKey?: string;
  /** Created by the auto-download reconciler, from a playlist or a series rule. */
  auto?: boolean;
  /** The user undid its removal once watched: left alone from then on. */
  kept?: boolean;
  createdAt: string;
  /** HLS URL used for the download — needed for native offline playback via CacheDataSource. */
  hlsUrl?: string;
  /** Native transfer credential minted for this file: a transfer cannot change its URL, so it is renewed by restarting. */
  downloadToken?: { token: string; expiresAt: number };
  /** The pinned server session the transfer runs on, released once the task settles. */
  sessionId?: string;
  /** Bytes the finished download occupies on device, measured once it lands (mid-transfer figures are the part received). */
  sizeBytes?: number;
  /** Pre-downloaded subtitle metadata for offline playback. `trackKey` is the online id (`emb-<streamIndex>` / `ext-<id>`);
   *  older tasks lack it, and before the descriptors only `label` describes the track. */
  offlineSubtitles?: OfflineSubtitle[];
  /** Every subtitle the file had is stored. */
  subtitlesComplete?: boolean;
  /** Letterbox rectangle the player removes at playback; absent when the copy was cropped server-side. */
  offlineCrop?: OfflineCrop;
  /** `.edl` ranges captured at download time, on the playback clock of the stored copy. */
  offlineEdl?: EdlRange[];
  /** Intro and credits markers captured at download time. */
  offlineMarkers?: PlaybackInfoResponse['markers'];
  /** Audio stream info for offline audio track picker. */
  audioStreams?: { language?: string; languageTag?: string; title?: string; codec?: string; channels?: number }[];
  /** Set on a book download: the files sit in the book store, not in an HLS bundle. */
  book?: OfflineBook;
  media?: {
    id: number;
    title: string;
    posterUrl: string | null;
    type: string;
    /** Title logo, kept so the offline player header has it. */
    logoUrl?: string | null;
  };
}

/** A download's season, episode and title; tasks saved before the numbers were stored only have the `S01E02 Title` label. */
export function downloadEpisode(t: Pick<DownloadTask, 'seasonNumber' | 'episodeNumber' | 'episodeLabel'>): {
  season: number | null;
  episode: number | null;
  title: string;
} {
  const m = /^S(\d+)E(\d+)\s*(.*)$/i.exec(t.episodeLabel ?? '');
  return {
    season: t.seasonNumber ?? (m ? Number(m[1]) : null),
    episode: t.episodeNumber ?? (m ? Number(m[2]) : null),
    title: m ? m[3] : (t.episodeLabel ?? ''),
  };
}

const STORAGE_KEY = 'fliks.downloads.cache';
/** Progress ticks reach the signal at once; the write, which crosses the native bridge, trails by this much. */
const PERSIST_DELAY_MS = 5000;

/** The device's download list: one `tasks` signal, persisted and isolated per (server, user)
 *  so shared devices and colliding mediaFileIds never cross-surface. */
@Injectable({ providedIn: 'root' })
export class DownloadCacheService {
  private readonly auth = inject(AuthService);
  private readonly serverConfig = inject(ServerConfigService);
  private readonly scope = inject(StorageScopeService);

  private readonly _tasks = signal<DownloadTask[]>(this.read());
  readonly tasks = this._tasks.asReadonly();

  private hydratedKey = this.storageKey();
  private pending: { key: string; tasks: DownloadTask[] } | null = null;
  private timer: ReturnType<typeof setTimeout> | null = null;

  constructor() {
    // Re-hydrate on scope change (login / logout / server switch).
    effect(() => {
      this.auth.user();
      this.serverConfig.serverUrl();
      untracked(() => {
        const key = this.storageKey();
        if (key === this.hydratedKey) return;
        this.flush();
        this.hydratedKey = key;
        this._tasks.set(this.read());
      });
    });
  }

  /** Storage-key suffix isolating downloads to the current (server, user). */
  scopeSuffix(): string {
    return this.scope.suffix();
  }

  private storageKey(): string {
    return `${STORAGE_KEY}.${this.scopeSuffix()}`;
  }

  private read(key = this.storageKey()): DownloadTask[] {
    try {
      const raw = readDurable(key);
      const list: DownloadTask[] = raw ? JSON.parse(raw) : [];
      return list.map((t) => ({ ...t, status: normalizeStatus(t.status) }));
    } catch {
      return [];
    }
  }

  private flush() {
    if (this.timer) clearTimeout(this.timer);
    this.timer = null;
    const p = this.pending;
    this.pending = null;
    if (!p || !this.scope.canPersist()) return;
    writeDurable(p.key, JSON.stringify(p.tasks));
  }

  /** Replaces the list. `lazy` (progress ticks) trails the write; the signal is never delayed. */
  save(tasks: DownloadTask[], lazy = false) {
    this._tasks.set(tasks);
    this.pending = { key: this.storageKey(), tasks };
    if (!lazy) this.flush();
    else this.timer ??= setTimeout(() => this.flush(), PERSIST_DELAY_MS);
  }

  /** Current list, untracked; read `tasks` in a computed or effect to react. */
  load(): DownloadTask[] {
    return untracked(this._tasks);
  }

  /** Ids of the tasks of every (server, user) scope; `null` when no list was really read, so that
   *  nothing is deleted for being absent from one. */
  allIds(): Set<number> | null {
    const keys = durableKeys(`${STORAGE_KEY}.`);
    if (!keys?.length) return null;
    const ids = new Set(this.load().map((t) => t.id));
    try {
      for (const key of keys) {
        for (const t of JSON.parse(readDurable(key)!) as DownloadTask[]) ids.add(t.id);
      }
    } catch {
      return null;
    }
    return ids;
  }

  remove(taskId: number) {
    this.save(this.load().filter((t) => t.id !== taskId));
  }

  /** Puts a task back into the list it came from, current or not, unless one there holds its file. */
  restore(suffix: string, task: DownloadTask) {
    const key = `${STORAGE_KEY}.${suffix}`;
    const current = key === this.storageKey();
    const list = current ? this.load() : this.read(key);
    if (list.some((t) => t.mediaFileId === task.mediaFileId)) return;
    if (current) this.save([...list, task]);
    else writeDurable(key, JSON.stringify([...list, task]));
  }
}
