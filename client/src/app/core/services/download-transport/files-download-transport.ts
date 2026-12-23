import { Injectable, inject } from '@angular/core';
import { TranslateService } from '@ngx-translate/core';
import { Subject } from 'rxjs';
import { StreamingApiService, type PlaybackInfoResponse } from '../api/streaming-api.service';
import { audioExtension } from '../audio-direct-play';
import { AuthService } from '../auth.service';
import { BrowserDeviceProfileService } from '../browser-device-profile.service';
import { DownloadCacheService, type DownloadTask, type OfflineBook } from '../download-cache.service';
import type { MusicTrackRequest } from '../audio-player/music-queue';
import { DownloadSettingsService } from '../download-settings.service';
import { NetworkService } from '../network.service';
import { OfflineBookStoreService } from '../offline-book-store.service';
import { type DownloadTransport, type Held, type LocalCopy, type TransportEvent } from './download-transport';
import { failureOfError } from './failure';
import { PageQueue } from './page-queue';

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

type FileUrls = (index: number) => Promise<string>;

/** The edition a task holds, as it was asked for. */
export const bookTargetOf = (task: DownloadTask): BookDownloadTarget => ({
  mediaId: task.mediaId,
  itemId: task.book!.itemId,
  family: task.book!.family,
  format: task.book!.format,
  fileIds: [task.mediaFileId],
  title: task.media?.title ?? '',
  posterUrl: task.media?.posterUrl ?? null,
  artist: task.book!.artist,
  coverUrl: task.book!.coverUrl,
  track: task.book!.track,
});

const isEpub = (book: OfflineBook) => book.family === 'text' && book.format === 'epub';

/** Books and music: the server's files kept as they are, fetched by the page into the book store. */
@Injectable({ providedIn: 'root' })
export class FilesDownloadTransport implements DownloadTransport {
  private readonly api = inject(StreamingApiService);
  private readonly auth = inject(AuthService);
  private readonly profile = inject(BrowserDeviceProfileService);
  private readonly store = inject(OfflineBookStoreService);
  private readonly settings = inject(DownloadSettingsService);
  private readonly network = inject(NetworkService);
  private readonly translate = inject(TranslateService);
  private readonly queue = inject(PageQueue);
  private readonly cache = inject(DownloadCacheService);

  readonly restartable = true;
  readonly keepsOriginal = true;
  readonly events = new Subject<TransportEvent>();

  /** Runs of this page, so a recovery pass does not mistake them for ones a restart killed. */
  private readonly runs = new Map<number, { abort: AbortController; done: Promise<void> }>();
  private readonly urls = new Map<number, FileUrls>();
  private readonly bytes = new Map<number, number>();

  /** What a new task of this edition holds. Files are keyed by task, so a run that outlives its deletion never touches a newer one's. */
  async describe(target: BookDownloadTarget, taskId: number): Promise<{ book: OfflineBook; mediaFileId: number }> {
    if (this.settings.wifiOnly() && this.network.connectionType() === 'cellular') {
      throw new BookDownloadRefused(this.translate.instant('books_work.offline_wifi_only'));
    }
    const { book, mediaFileId, urls } = await this.plan(target);
    this.urls.set(taskId, urls);
    return { mediaFileId, book: { ...book, files: book.files.map((f) => ({ ...f, key: `${taskId}-${f.key}` })) } };
  }

  /** Raw downloads open no session: the token mint is the host route that meters them, so a refusal arrives as its coded error. */
  async meterRaw(fileId: number): Promise<void> {
    await this.auth.mintDownloadToken(fileId);
    await this.auth.ensureStreamToken(fileId);
  }

  async start(task: DownloadTask): Promise<void> {
    const abort = new AbortController();
    // One run per task: an aborted one may still be writing the same keys.
    const previous = this.runs.get(task.id)?.done;
    const done = new Promise<void>((resolve) =>
      this.queue.add(async () => {
        await previous;
        await this.run(task, abort.signal).finally(resolve);
      }),
    );
    const run = { abort, done };
    this.runs.set(task.id, run);
    void done.then(() => {
      if (this.runs.get(task.id) === run) this.runs.delete(task.id);
    });
  }

  async pause(task: DownloadTask): Promise<void> {
    this.runs.get(task.id)?.abort.abort();
  }

  private isRunning(id: number): boolean {
    const run = this.runs.get(id);
    return !!run && !run.abort.signal.aborted;
  }

  /** A held book starts over: its files are fetched whole. */
  async resume(task: DownloadTask): Promise<Partial<DownloadTask>> {
    if (!this.isRunning(task.id)) await this.start(task);
    return {};
  }

  async remove(task: DownloadTask, others: readonly DownloadTask[]): Promise<void> {
    await this.pause(task);
    this.urls.delete(task.id);
    await this.drop(task, others);
  }

  async reconcile(): Promise<(task: DownloadTask) => Promise<Held>> {
    return async (task) => {
      if (task.status === 'ready') return (await this.store.has(task.book!)) ? { kind: 'done' } : { kind: 'lost' };
      return this.isRunning(task.id) ? { kind: 'running', status: task.status, progress: task.progress } : { kind: 'lost' };
    };
  }

  /** Readers open the book store themselves. */
  async localSource(): Promise<LocalCopy | null> {
    return null;
  }

  async size(task: DownloadTask): Promise<number | null> {
    return this.bytes.get(task.id) ?? null;
  }

  /** An EPUB's resources are keyed by item, so a live task of the same item keeps them. */
  private async drop(task: DownloadTask, others: readonly DownloadTask[]): Promise<void> {
    const book = task.book!;
    const heir = isEpub(book) && others.some((t) => t.id !== task.id && t.book?.itemId === book.itemId && t.status !== 'failed');
    if (!heir) await this.store.remove(book);
  }

  private async run(task: DownloadTask, signal: AbortSignal): Promise<void> {
    if (signal.aborted) return;
    const { id } = task;
    const book = task.book!;
    const progress = (fraction: number) => {
      if (!signal.aborted) this.events.next({ id, type: 'progress', state: 'downloading', progress: Math.round(fraction * 100) });
    };
    progress(0);
    try {
      let bytes = 0;
      if (isEpub(book)) {
        bytes = await this.store.storeEpub(book.itemId, progress, signal);
      } else {
        const urls = this.urls.get(id) ?? (await this.plan(bookTargetOf(task))).urls;
        for (const [i, f] of book.files.entries()) {
          signal.throwIfAborted();
          bytes += await this.store.storeFile(book, f.key, await urls(i), (p) => progress((i + p) / book.files.length), signal);
        }
      }
      signal.throwIfAborted();
      this.bytes.set(id, bytes);
      this.events.next({ id, type: 'done' });
    } catch (err) {
      // A removed run leaves an EPUB's files to a newer task of the same item.
      await this.drop(task, signal.aborted ? this.cache.load() : []);
      if (signal.aborted) return;
      console.error('[DL] book download failed:', err);
      this.events.next({ id, type: 'failed', failure: failureOfError(err) });
    }
  }

  /** The files of an edition with their span on the item timeline, and how to fetch each. */
  private async plan(t: BookDownloadTarget): Promise<{ book: OfflineBook; mediaFileId: number; urls: FileUrls }> {
    const base = { itemId: t.itemId, family: t.family, format: t.format, artist: t.artist, coverUrl: t.coverUrl, track: t.track };
    /** Stored audio keeps its extension, which a native player reads the format from. */
    const named = (key: string, info: PlaybackInfoResponse) => {
      const ext = audioExtension(info.contentType);
      return ext ? `${key}.${ext}` : key;
    };
    if (t.track) {
      const info = await this.api.getItemPlaybackInfo(t.itemId, this.profile.getProfile());
      if (info.sessionId) this.api.stopSession(info.sessionId).catch(() => undefined);
      const durationS = info.durationSeconds || t.track.durationSeconds || 0;
      return {
        mediaFileId: info.mediaFileId,
        book: { ...base, files: [{ key: named(String(t.itemId), info), offsetS: 0, durationS }], durationSeconds: durationS },
        urls: async () => {
          await this.meterRaw(info.mediaFileId);
          return this.api.getOriginalDownloadUrl(info.mediaFileId);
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
          return this.api.getOriginalDownloadUrl(fileId);
        },
      };
    }
    const info = await this.api.getItemPlaybackInfo(t.itemId, this.profile.getProfile());
    if (info.sessionId) this.api.stopSession(info.sessionId).catch(() => undefined);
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
        return this.api.buildPlayUrl({ playMethod: 'DirectPlay', playUrl: parts[i].playUrl });
      },
    };
  }
}
