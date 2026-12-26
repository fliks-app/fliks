import { Injectable, Injector, effect, inject, untracked } from '@angular/core';
import { Router } from '@angular/router';
import { TranslateService } from '@ngx-translate/core';
import { AudioPlayerService } from './audio-player/audio-player.service';
import { DownloadCacheService, DownloadTask } from './download-cache.service';
import { DownloadManagerService } from './download-manager.service';
import { DownloadSettingsService } from './download-settings.service';
import { OfflinePlaybackSyncService } from './offline-playback-sync.service';
import { PlaybackSession } from './playback/playback-session';
import { StreamingApiService } from './api/streaming-api.service';
import { ToastService } from './toast.service';

const UNDO_MS = 8000;

/** Removes the offline copies that are finished with: automatic videos, books, and downloads removed once watched. */
@Injectable({ providedIn: 'root' })
export class FinishedDownloadsService {
  private readonly downloads = inject(DownloadManagerService);
  private readonly cache = inject(DownloadCacheService);
  private readonly settings = inject(DownloadSettingsService);
  private readonly streamingApi = inject(StreamingApiService);
  private readonly session = inject(PlaybackSession);
  private readonly sync = inject(OfflinePlaybackSyncService);
  private readonly audio = inject(AudioPlayerService);
  private readonly router = inject(Router);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);
  private readonly injector = inject(Injector);

  private readonly awaitingLeave = new Set<number>();
  private readonly removing = new Set<number>();

  constructor() {
    effect(() => this.removeOnceWatched());
  }

  /** The player reports an item completed: its automatic copy goes ahead of the next reconcile. */
  async onItemCompleted(mediaFileId: number): Promise<void> {
    const task = this.cache.load().find((t) => t.auto && t.mediaFileId === mediaFileId);
    if (task) await this.remove(task);
  }

  /** Opt-in: the copy of each book item finished after it was saved, never one that is open. */
  async removeFinishedBooks(): Promise<void> {
    if (!this.settings.autoDeleteBooks()) return;
    for (const t of this.cache.load().filter((x) => x.book && x.status === 'ready')) {
      try {
        const state = await this.streamingApi.getPlaybackState(t.mediaId, undefined, t.book!.itemId);
        const finishedSince = state?.completed && Date.parse(state.lastPlayedAt) >= Date.parse(t.createdAt);
        if (finishedSince && !this.openItemIds().has(t.book!.itemId)) await this.delete(t);
      } catch {
        /* offline / transient: retry next reconcile */
      }
    }
  }

  /** The automatic videos the server says are watched. */
  async removeWatchedAuto(): Promise<void> {
    const auto = this.cache.load().filter((t) => t.auto && !t.book);
    if (!auto.length) return;

    const movies = auto.filter((t) => t.episodeId == null);
    const episodes = auto.filter((t) => t.episodeId != null);

    if (movies.length) {
      try {
        const watched = new Set(await this.streamingApi.getWatchedMediaIds());
        for (const t of movies) {
          if (watched.has(t.mediaId)) await this.remove(t);
        }
      } catch {
        /* offline / transient: retry next reconcile */
      }
    }

    // Episodes: one watched-ids lookup per distinct series.
    const bySeries = new Map<number, DownloadTask[]>();
    for (const t of episodes) {
      const list = bySeries.get(t.mediaId) ?? [];
      list.push(t);
      bySeries.set(t.mediaId, list);
    }
    for (const [seriesId, tasks] of bySeries) {
      try {
        const watched = new Set(await this.streamingApi.getWatchedEpisodeIds(seriesId));
        for (const t of tasks) {
          if (t.episodeId != null && watched.has(t.episodeId)) await this.remove(t);
        }
      } catch {
        /* offline / transient: retry next reconcile */
      }
    }
  }

  /** "Remove once watched" for the downloads the user asked for, from the moment it is turned on. */
  private removeOnceWatched(): void {
    // Read on every run: leaving the player is what brings a title started again back here.
    const playing = this.session.playingHereFileId();
    for (const t of this.downloads.tasks()) {
      if (this.removing.has(t.id) || !this.finishedWith(t, playing)) continue;
      this.removing.add(t.id);
      untracked(() => this.removeWithUndo(t));
    }
  }

  private finishedWith(t: DownloadTask, playing: number | undefined): boolean {
    const from = this.settings.removeWatchedSince();
    if (!from || t.status !== 'ready' || t.book || t.auto || t.kept || t.mediaFileId === playing) return false;
    const watched = this.sync.progressFor(t).watchedSince;
    // A film downloaded to watch again is not "watched" until it is finished anew.
    return !!watched && watched >= Math.max(from, Date.parse(t.createdAt) || t.id);
  }

  private removeWithUndo(task: DownloadTask): void {
    const timer = setTimeout(() => {
      // Judged again: it may have been started over during the undo window.
      const now = this.cache.load().find((t) => t.id === task.id);
      if (now && this.finishedWith(now, this.session.playingHereFileId())) void this.downloads.deleteDownload(now);
      else this.removing.delete(task.id);
    }, UNDO_MS);
    const title = [task.media?.title, task.episodeLabel].filter(Boolean).join(' · ');
    this.toast.info(this.translate.instant('downloads.removing_watched', { title }), UNDO_MS, {
      label: this.translate.instant('common.undo'),
      run: () => {
        clearTimeout(timer);
        this.cache.save(this.cache.load().map((t) => (t.id === task.id ? { ...t, kept: true } : t)));
        this.removing.delete(task.id);
      },
    });
  }

  private remove(task: DownloadTask): Promise<void> {
    return this.onceLeft(task.mediaFileId, () => this.delete(task));
  }

  /** Only a task still listed: the account may have changed since it was read. */
  private async delete(task: DownloadTask): Promise<void> {
    if (this.cache.load().some((t) => t.id === task.id)) await this.downloads.deleteDownload(task);
  }

  /** The player reads these files: one goes once playback has left it. */
  private async onceLeft(fileId: number, run: () => unknown): Promise<void> {
    if (this.session.playingHereFileId() !== fileId) return void (await run());
    if (this.awaitingLeave.has(fileId)) return;
    this.awaitingLeave.add(fileId);
    const watch = effect(
      () => {
        if (this.session.playingHereFileId() === fileId) return;
        watch.destroy();
        this.awaitingLeave.delete(fileId);
        untracked(() => void run());
      },
      { injector: this.injector },
    );
  }

  /** Items being listened to or read, whose files must stay under the player. */
  private openItemIds(): Set<number> {
    const ids = new Set<number>();
    const playing = this.audio.track()?.itemId;
    if (playing != null) ids.add(playing);
    const reading = /^\/read\/\d+\/(\d+)/.exec(this.router.url);
    if (reading) ids.add(Number(reading[1]));
    return ids;
  }
}
