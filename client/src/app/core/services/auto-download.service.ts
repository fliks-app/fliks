import { Injectable, Injector, effect, inject, signal, untracked } from '@angular/core';
import { Capacitor } from '@capacitor/core';
import { Router } from '@angular/router';
import { AudioPlayerService } from './audio-player/audio-player.service';
import { AuthService } from './auth.service';
import { TranslateService } from '@ngx-translate/core';
import { ToastService } from './toast.service';
import { OfflinePlaybackSyncService } from './offline-playback-sync.service';
import { TvService } from './tv.service';
import { desktopDownloaderOrNull } from '../plugins/desktop-downloader.bridge';
import { AppResumeService } from './app-resume.service';
import { DownloadManagerService, episodeLabel } from './download-manager.service';
import { DownloadCacheService, DownloadTask } from './download-cache.service';
import { DownloadSettingsService } from './download-settings.service';
import { PlaybackSession } from './playback/playback-session';
import { autoCapReached } from './auto-download-cap';
import { StorageScopeService } from './storage-scope.service';
import { MediaService } from './api/media.service';
import { pickNextEpisodes } from './auto-download-series';
import { StreamingApiService } from './api/streaming-api.service';
import { asBookMedia, bookDownloadTarget, offlinable } from './api/book-media';
import {
  PlaylistsApiService,
  PlaylistItem,
} from './api/playlists-api.service';

const UNDO_MS = 8000;

/** One thing an autoDownload playlist wants on-device. */
interface AutoTarget {
  mediaId: number;
  episodeId?: number;
  mediaFileId?: number;
  title: string;
  episodeLabel?: string;
  seasonNumber?: number;
  episodeNumber?: number;
  posterUrl: string | null;
  type: string;
  watched: boolean;
}

/** Syncs offline downloads with the user's autoDownload playlists (native mobile and Electron, never TV or web): downloads unwatched items
 *  and removes auto-managed ones once watched; manual downloads are untouched. */
@Injectable({ providedIn: 'root' })
export class AutoDownloadService {
  /** True on native mobile (iOS/Android) and the Electron desktop, where an
   *  offline backend exists. Also gates the settings toggle. */
  readonly enabled =
    (Capacitor.isNativePlatform() || !!desktopDownloaderOrNull()) &&
    !inject(TvService).isTv();
  private readonly auth = inject(AuthService);
  private readonly appResume = inject(AppResumeService);
  private readonly downloads = inject(DownloadManagerService);
  private readonly cache = inject(DownloadCacheService);
  private readonly streamingApi = inject(StreamingApiService);
  private readonly settings = inject(DownloadSettingsService);
  private readonly playlistsApi = inject(PlaylistsApiService);
  private readonly scope = inject(StorageScopeService);
  private readonly mediaService = inject(MediaService);
  private readonly audio = inject(AudioPlayerService);
  private readonly router = inject(Router);
  private readonly injector = inject(Injector);

  private running = false;

  constructor() {
    // Manual downloads exist on the web too, so this runs before the gate.
    effect(() => this.removeFinished());
    if (!this.enabled) return;
    // Runs after the download manager recovers (auth-ready + reconnect); resume
    // and explicit changes (settings save / add) call reconcile() directly.
    effect(() => {
      if (this.downloads.recoveredAt() > 0) void this.reconcile('recovered');
    });
    effect(() => this.rules.set(this.loadRules(this.scope.scope())));
    this.appResume.resume$.subscribe(() => void this.reconcile('resume'));
  }

  private log(msg: string): void {
    console.info(`[auto-dl] ${msg}`);
  }

  // Auto-download is a per-device choice, so the flag lives in the app
  // (localStorage), keyed by playlist id — never on the server.
  private static readonly PREF_KEY = 'fliks.playlists.autoDownload';

  private prefs(): Record<string, boolean> {
    try {
      return JSON.parse(localStorage.getItem(AutoDownloadService.PREF_KEY) ?? '{}');
    } catch {
      return {};
    }
  }

  isAutoDownload(playlistId: number): boolean {
    return this.prefs()[playlistId] === true;
  }

  setAutoDownload(playlistId: number, enabled: boolean): void {
    const prefs = this.prefs();
    if (enabled) prefs[playlistId] = true;
    else delete prefs[playlistId];
    try {
      localStorage.setItem(AutoDownloadService.PREF_KEY, JSON.stringify(prefs));
    } catch {
      /* localStorage may be unavailable */
    }
  }

  /** Per-device "keep the next N episodes" rules, scoped to the server and user. */
  readonly KEEP_OPTIONS = [3, 5, 10] as const;
  private readonly rules = signal<Record<number, number>>({});

  private rulesKey(): string {
    return `fliks.series.autoDownload.${this.scope.suffix()}`;
  }

  private loadRules(scope: string): Record<number, number> {
    try {
      return JSON.parse(localStorage.getItem(`fliks.series.autoDownload.${scope}`) ?? '{}');
    } catch {
      return {};
    }
  }

  seriesKeep(seriesId: number): number | null {
    return this.rules()[seriesId] ?? null;
  }

  setSeriesKeep(seriesId: number, keep: number | null): void {
    const rules = { ...this.rules() };
    if (keep) rules[seriesId] = keep;
    else delete rules[seriesId];
    this.rules.set(rules);
    if (this.scope.canPersist()) {
      try {
        localStorage.setItem(this.rulesKey(), JSON.stringify(rules));
      } catch {
        /* localStorage may be unavailable */
      }
    }
    if (keep) void this.reconcile('series-rule');
  }

  /** Delete the matching auto-managed download as soon as an item is reported
   *  completed (player heartbeat), ahead of the next reconcile. */
  async onItemCompleted(mediaFileId: number): Promise<void> {
    if (!this.enabled || !mediaFileId) return;
    const task = this.cache
      .load()
      .find((t) => t.auto && t.mediaFileId === mediaFileId);
    if (task) {
      this.log(`item completed → deleting auto download for file ${mediaFileId}`);
      await this.deleteUnlessPlaying(task);
    }
  }

  private readonly awaitingLeave = new Set<number>();

  /** The player reads these files: a watched item goes once playback has left it. */
  private deleteUnlessPlaying(task: DownloadTask): Promise<void> {
    return this.onceLeft(task.mediaFileId, () => this.downloads.deleteDownload(task));
  }

  private async onceLeft(fileId: number, run: () => unknown): Promise<void> {
    const session = this.injector.get(PlaybackSession);
    if (session.playingHereFileId() !== fileId) return void (await run());
    if (this.awaitingLeave.has(fileId)) return;
    this.awaitingLeave.add(fileId);
    const watch = effect(
      () => {
        if (session.playingHereFileId() === fileId) return;
        watch.destroy();
        this.awaitingLeave.delete(fileId);
        untracked(() => void run());
      },
      { injector: this.injector },
    );
  }

  private readonly removing = new Set<number>();

  /** "Remove once watched" for the downloads the user asked for; the automatic ones go through {@link deleteWatched}. */
  private removeFinished(): void {
    if (!this.settings.removeWatched()) return;
    const sync = this.injector.get(OfflinePlaybackSyncService);
    for (const t of this.downloads.tasks()) {
      if (t.status !== 'ready' || t.book || t.auto || t.kept || this.removing.has(t.id)) continue;
      const since = sync.progressFor(t).watchedSince;
      // A film downloaded to watch again is not "watched" until it is finished anew.
      if (!since || since < (Date.parse(t.createdAt) || t.id)) continue;
      this.removing.add(t.id);
      untracked(() => void this.onceLeft(t.mediaFileId, () => this.removeWithUndo(t)));
    }
  }

  private removeWithUndo(task: DownloadTask): void {
    const translate = this.injector.get(TranslateService);
    const timer = setTimeout(() => {
      this.removing.delete(task.id);
      void this.downloads.deleteDownload(task);
    }, UNDO_MS);
    const title = [task.media?.title, task.episodeLabel].filter(Boolean).join(' · ');
    this.injector.get(ToastService).info(translate.instant('downloads.removing_watched', { title }), UNDO_MS, {
      label: translate.instant('common.undo'),
      run: () => {
        clearTimeout(timer);
        this.cache.save(this.cache.load().map((t) => (t.id === task.id ? { ...t, kept: true } : t)));
        this.removing.delete(task.id);
      },
    });
  }

  /** Enumerate autoDownload playlists, download what's missing, delete what's watched. */
  async reconcile(trigger = 'manual'): Promise<void> {
    if (!this.enabled) return;
    if (this.running) {
      this.log(`reconcile (${trigger}) skipped — already running`);
      return;
    }
    if (!this.auth.isAuthenticated()) return;
    this.running = true;
    this.log(`reconcile start (${trigger})`);
    try {
      const all = await this.playlistsApi.list({ force: true });
      // viewers can't act on the list, so skip those
      const playlists = all.filter(
        (p) => p.role !== 'viewer' && this.isAutoDownload(p.id),
      );
      this.log(
        `${all.length} playlist(s), ${playlists.length} with autoDownload`,
      );

      const targets = new Map<string, AutoTarget>();
      for (const p of playlists) {
        let items: PlaylistItem[];
        try {
          items = await this.playlistsApi.items(p.id, { force: true });
        } catch (err) {
          this.log(`items(${p.id}) failed: ${(err as Error).message}`);
          continue;
        }
        for (const item of items) {
          const key = `${item.media.id}:${item.episode?.id ?? 'movie'}`;
          if (targets.has(key)) continue;
          targets.set(key, this.toTarget(item));
        }
      }
      for (const [id, keep] of Object.entries(this.rules())) {
        for (const t of await this.seriesTargets(Number(id), keep)) {
          const key = `${t.mediaId}:${t.episodeId}`;
          if (!targets.has(key)) targets.set(key, t);
        }
      }
      this.log(`${targets.size} distinct target(s)`);

      await this.nextVolumes();
      await this.deleteFinishedBooks();
      await this.deleteWatched();
      await this.downloadMissing([...targets.values()]);
      this.log(`reconcile done (${trigger})`);
    } catch (err) {
      // Best-effort background sync — log but never surface to the user.
      this.log(`reconcile (${trigger}) error: ${(err as Error).message}`);
    } finally {
      this.running = false;
    }
  }

  private async seriesTargets(seriesId: number, keep: number): Promise<AutoTarget[]> {
    try {
      const [media, watched] = await Promise.all([
        this.mediaService.getOne(seriesId, { force: true }),
        this.streamingApi.getWatchedEpisodeIds(seriesId),
      ]);
      return pickNextEpisodes(media, new Set(watched), keep).map((t) => ({ ...t, watched: false }));
    } catch (err) {
      this.log(`series ${seriesId} failed: ${(err as Error).message}`);
      return [];
    }
  }

  private toTarget(item: PlaylistItem): AutoTarget {
    const ep = item.episode;
    const label = ep ? episodeLabel(ep.season?.seasonNumber ?? 0, ep.episodeNumber, ep.title) : undefined;
    return {
      mediaId: item.media.id,
      episodeId: ep?.id,
      title: item.media.title,
      episodeLabel: label,
      seasonNumber: ep?.season?.seasonNumber,
      episodeNumber: ep?.episodeNumber,
      posterUrl: item.media.posterUrl,
      type: item.media.type,
      watched: item.watched,
    };
  }

  /** Download every not-yet-watched target that isn't already on-device, until the auto storage cap is reached. */
  private async downloadMissing(targets: AutoTarget[]): Promise<void> {
    const { started, failed } = await this.downloads.createMany(
      targets.filter((t) => !t.watched),
      this.settings.defaultQuality() || undefined,
      { auto: true, stop: () => autoCapReached(this.cache.load(), this.settings.autoCapGb()) },
    );
    this.log(`downloaded ${started}, failed ${failed}`);
  }

  /** Opt-in: the next volume of a series whose volume on the device is started, in the same format. */
  private async nextVolumes(): Promise<void> {
    if (!this.settings.autoNextVolume()) return;
    for (const t of this.cache.load().filter((x) => x.book && x.status === 'ready')) {
      if (autoCapReached(this.cache.load(), this.settings.autoCapGb())) return;
      try {
        const work = asBookMedia(await this.mediaService.getOne(t.mediaId, { force: true }));
        const next = work?.book.series[0]?.next;
        const progress = work?.book.progress;
        if (!work || !next || progress?.itemId !== t.book!.itemId || progress.progression <= 0) continue;
        if (this.cache.load().some((x) => x.mediaId === next.id && x.book && x.status !== 'failed')) continue;
        const media = asBookMedia(await this.mediaService.getOne(next.id));
        const edition = media?.book.editions.find((e) => e.family === t.book!.family && offlinable(e));
        if (!media || !edition) continue;
        const artist = media.book.authors.map((a) => a.name).join(', ');
        await this.downloads.createBookDownload(bookDownloadTarget({ mediaId: next.id, title: media.title, artist, posterUrl: media.posterUrl ?? null }, edition), { auto: true });
        this.log(`next volume ${next.id} of ${t.mediaId} queued`);
      } catch (err) {
        this.log(`next volume of ${t.mediaId} failed: ${(err as Error).message}`);
      }
    }
  }

  /** Opt-in: removes the offline copy of each book item the user finished after saving it, never one that is open. */
  private async deleteFinishedBooks(): Promise<void> {
    if (!this.settings.autoDeleteBooks()) return;
    for (const t of this.cache.load().filter((x) => x.book && x.status === 'ready')) {
      try {
        const state = await this.streamingApi.getPlaybackState(t.mediaId, undefined, t.book!.itemId);
        const finishedSince = state?.completed && Date.parse(state.lastPlayedAt) >= Date.parse(t.createdAt);
        if (finishedSince && !this.openItemIds().has(t.book!.itemId)) await this.downloads.deleteDownload(t);
      } catch {
        /* offline / transient: retry next reconcile */
      }
    }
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

  /** Remove auto-managed downloads the user has finished watching. */
  private async deleteWatched(): Promise<void> {
    const auto = this.cache.load().filter((t) => t.auto && !t.book);
    if (!auto.length) return;

    const movies = auto.filter((t) => t.episodeId == null);
    const episodes = auto.filter((t) => t.episodeId != null);

    if (movies.length) {
      try {
        const watched = new Set(await this.streamingApi.getWatchedMediaIds());
        for (const t of movies) {
          if (watched.has(t.mediaId)) await this.deleteUnlessPlaying(t);
        }
      } catch {
        /* offline / transient — retry next reconcile */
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
        const watched = new Set(
          await this.streamingApi.getWatchedEpisodeIds(seriesId),
        );
        for (const t of tasks) {
          if (t.episodeId != null && watched.has(t.episodeId)) {
            await this.deleteUnlessPlaying(t);
          }
        }
      } catch {
        /* offline / transient — retry next reconcile */
      }
    }
  }
}
