import { Injectable, effect, inject, signal, untracked } from '@angular/core';
import { Capacitor } from '@capacitor/core';
import { AuthService } from './auth.service';
import { TvService } from './tv.service';
import { desktopDownloaderOrNull } from '../plugins/desktop-downloader.bridge';
import { AppResumeService } from './app-resume.service';
import { DownloadManagerService, episodeLabel } from './download-manager.service';
import { DownloadCacheService, DownloadTask } from './download-cache.service';
import { DownloadSettingsService } from './download-settings.service';
import { FinishedDownloadsService } from './finished-downloads.service';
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
import { readDurable, writeDurable } from '../utils/preference-storage';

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
  private readonly finished = inject(FinishedDownloadsService);

  private running = false;

  constructor() {
    if (!this.enabled) return;
    // Runs after the download manager recovers (auth-ready + reconnect); resume
    // and explicit changes (settings save / add) call reconcile() directly.
    effect(() => {
      if (this.downloads.recoveredAt() > 0) void this.reconcile('recovered');
    });
    effect(() => {
      const scope = this.scope.scope();
      untracked(() => this.adoptUnscopedPrefs(scope));
      this.rules.set(this.loadRules(scope));
    });
    this.appResume.resume$.subscribe(() => void this.reconcile('resume'));
  }

  private log(msg: string): void {
    console.info(`[auto-dl] ${msg}`);
  }

  // Auto-download is a per-device choice, kept here by server, user and playlist id, never on the server.
  private static readonly PREF_KEY = 'fliks.playlists.autoDownload';

  private prefsKey(scope = this.scope.suffix()): string {
    return `${AutoDownloadService.PREF_KEY}.${scope}`;
  }

  /** The switches older versions kept unscoped go to the first account that reads them. */
  private adoptUnscopedPrefs(scope: string): void {
    const unscoped = readDurable(AutoDownloadService.PREF_KEY);
    if (!unscoped || !this.scope.canPersist()) return;
    writeDurable(this.prefsKey(scope), unscoped);
    writeDurable(AutoDownloadService.PREF_KEY, '');
  }

  private prefs(): Record<string, boolean> {
    try {
      return JSON.parse(readDurable(this.prefsKey()) ?? '{}');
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
    if (this.scope.canPersist()) writeDurable(this.prefsKey(), JSON.stringify(prefs));
  }

  /** Per-device "keep the next N episodes" rules, scoped to the server and user. */
  readonly KEEP_OPTIONS = [3, 5, 10] as const;
  private readonly rules = signal<Record<number, number>>({});

  private rulesKey(): string {
    return `fliks.series.autoDownload.${this.scope.suffix()}`;
  }

  private loadRules(scope: string): Record<number, number> {
    try {
      return JSON.parse(readDurable(`fliks.series.autoDownload.${scope}`) ?? '{}');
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
    if (this.scope.canPersist()) writeDurable(this.rulesKey(), JSON.stringify(rules));
    if (keep) void this.reconcile('series-rule');
  }

  /** Player heartbeat: an item was completed. */
  async onItemCompleted(mediaFileId: number): Promise<void> {
    if (this.enabled && mediaFileId) await this.finished.onItemCompleted(mediaFileId);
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
    const owner = this.scope.suffix();
    const left = () => this.scope.suffix() !== owner;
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
      await this.finished.removeFinishedBooks();
      await this.finished.removeWatchedAuto();
      // The targets were read for the account that started the pass.
      if (left()) return;
      await this.downloadMissing([...targets.values()]);
      this.log(`reconcile done (${trigger})`);
    } catch (err) {
      // Best-effort background sync — log but never surface to the user.
      this.log(`reconcile (${trigger}) error: ${(err as Error).message}`);
    } finally {
      this.running = false;
      // The next account's own triggers were skipped while this pass ran.
      if (left()) void this.reconcile('switched');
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
        // The account, and so the device list, may have changed while reading.
        if (!this.cache.load().some((x) => x.id === t.id)) return;
        const artist = media.book.authors.map((a) => a.name).join(', ');
        await this.downloads.createBookDownload(bookDownloadTarget({ mediaId: next.id, title: media.title, artist, posterUrl: media.posterUrl ?? null }, edition), { auto: true });
        this.log(`next volume ${next.id} of ${t.mediaId} queued`);
      } catch (err) {
        this.log(`next volume of ${t.mediaId} failed: ${(err as Error).message}`);
      }
    }
  }
}
