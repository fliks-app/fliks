import { Component, signal, computed, inject, effect } from '@angular/core';
import { NgTemplateOutlet } from '@angular/common';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { TranslatePluralPipe } from '../../core/pipes/translate-plural.pipe';
import type { DownloadTask } from '../../core/services/download-cache.service';
import { DownloadManagerService } from '../../core/services/download-manager.service';
import { isActive } from '../../core/services/download-status';
import { DownloadActionsService } from '../../core/services/download-actions.service';
import { OfflinePlaybackSyncService } from '../../core/services/offline-playback-sync.service';
import { StorageBarComponent } from './storage-bar/storage-bar';
import { FreeUpSpaceComponent } from './free-up-space/free-up-space';
import { PrepareTripModalComponent } from '../../shared/components/prepare-trip-modal/prepare-trip-modal';
import { CardActionsService, type CardAction } from '../../core/services/card-actions.service';
import { TvService } from '../../core/services/tv.service';
import { MediaStartService } from '../../core/services/media-start.service';
import { hoursMinutes, remainingLabel } from '../../core/utils/player.utils';
import { DownloadStatusComponent } from '../../shared/components/download-status/download-status';
import { MediaCardComponent } from '../../shared/components/media-card/media-card';
import { DownloadNotificationService } from '../../core/services/download-notification.service';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../shared/icons';
import { RouterLink } from '@angular/router';
import { CollapseComponent } from '../../shared/components/collapse/collapse';
import { formatBytes } from '../../shared/utils/download-format';
import { ResolveUrlPipe } from '../../core/pipes/resolve-url.pipe';
import { CachedSrcDirective } from '../../shared/directives/cached-src.directive';
import { SeasonLabelPipe } from '../../core/pipes/season-label.pipe';
import { AutoDownloadService } from '../../core/services/auto-download.service';
import { AutoDownloadRuleComponent } from '../../shared/components/auto-download-rule/auto-download-rule';
import { entryKey } from '../../core/services/downloads-grouping';
import { DeviceLibraryService } from '../../core/services/device-library.service';
import { DownloadAssetsService } from '../../core/services/download-assets.service';
import { isMediaKind, mediaDetailLink } from '../../core/media-kinds';

const openGroupKeys = signal<ReadonlySet<string>>(new Set());

/** Rows of transfers shown before "Show all". */
const TRANSFERS_SHOWN = 3;

/** Downloads page: transfers on top, then what is on the device to watch. */
@Component({
  selector: 'app-downloads',
  imports: [
    NgTemplateOutlet,
    RouterLink,
    CachedSrcDirective,
    TranslatePipe,
    TranslatePluralPipe,
    AutoDownloadRuleComponent,
    ResolveUrlPipe,
    SeasonLabelPipe,
    CollapseComponent, LucideDynamicIcon,
    DownloadStatusComponent, MediaCardComponent, StorageBarComponent, FreeUpSpaceComponent, PrepareTripModalComponent,
  ],
  templateUrl: './downloads.html',
})
export class DownloadsComponent {
  protected readonly icons = icons;
  protected readonly isTv = inject(TvService).isTv();
  private readonly cardActions = inject(CardActionsService);

  private readonly dlManager = inject(DownloadManagerService);
  private readonly library = inject(DeviceLibraryService);
  private readonly actions = inject(DownloadActionsService);
  private readonly sync = inject(OfflinePlaybackSyncService);
  private readonly translate = inject(TranslateService);
  private readonly notif = inject(DownloadNotificationService);
  private readonly mediaStart = inject(MediaStartService);

  protected readonly emptySelection: ReadonlySet<number> = new Set();
  readonly selectMode = signal(false);
  /** Groups toggled away from their default (shows closed, a lone season open); app-wide so a trip to the player keeps them. */
  protected readonly openKeys = openGroupKeys;

  /** Enter and Space on a header itself: a key on its delete button bubbles up here too. */
  protected headerKey(event: Event, key: string): void {
    if (event.target !== event.currentTarget) return;
    event.preventDefault();
    this.toggleOpen(key);
  }

  protected toggleOpen(key: string): void {
    this.openKeys.update((keys) => {
      const next = new Set(keys);
      if (!next.delete(key)) next.add(key);
      return next;
    });
  }
  readonly selectedIds = signal<ReadonlySet<number>>(new Set());
  readonly selectedTasks = computed(() => this.items().filter((t) => this.selectedIds().has(t.id)));
  readonly selectedFailed = computed(() => this.selectedTasks().filter((t) => t.status === 'failed'));

  protected readonly formatBytes = formatBytes;
  protected readonly entryKey = entryKey;

  readonly items = this.dlManager.tasks;
  private readonly artworkRefresh = void inject(DownloadAssetsService).refreshAllArtwork();

  protected readonly auto = inject(AutoDownloadService);
  protected readonly continueWatching = this.library.continueWatching;
  /** The device's ready downloads by section, oldest first inside each. */
  protected readonly sections = computed(() => {
    const entries = this.library.readyEntries();
    const singles = entries.filter((e) => e.kind === 'movie').map((e) => e.task);
    const started = new Set(this.continueWatching().map((v) => v.task.id));
    return {
      shows: entries.filter((e) => e.kind === 'show').map((e) => e.show),
      movies: singles.filter((t) => !t.book && (this.selectMode() || !started.has(t.id))),
      albums: entries.filter((e) => e.kind === 'album').map((e) => e.album),
      books: singles.filter((t) => t.book),
    };
  });

  /** Everything not on the device yet, failures included. */
  readonly transfers = computed(() => this.items().filter((t) => t.status !== 'ready'));
  readonly allTransfers = signal(false);
  protected readonly shownTransfers = computed(() =>
    this.allTransfers() || this.selectMode() ? this.transfers() : this.transfers().slice(0, TRANSFERS_SHOWN),
  );
  protected readonly ring = this.dlManager.percent;
  /** Total speed and time left, where the platform counts bytes. */
  protected readonly speed = computed(() => {
    const total = this.dlManager.totals();
    if (!total) return '';
    const left = remainingLabel(Math.max(60, total.secondsLeft), this.translate);
    return [`${formatBytes(total.bytesPerSecond)}/s`, left].filter(Boolean).join(' · ');
  });

  protected play(task: DownloadTask): void {
    if (this.selectMode()) this.toggleSelected(task.id);
    else this.mediaStart.startDownload(task);
  }

  protected remove(tasks: DownloadTask[]): void {
    void this.actions.remove(tasks);
  }

  /** "1h52 · 3.4 GB", or what is left of a started one. */
  protected subtitle(task: DownloadTask, positionS = 0): string {
    const left = positionS && task.durationS ? remainingLabel(task.durationS - positionS, this.translate) : null;
    const parts = left
      ? [task.episodeLabel, left]
      : [task.book?.artist, task.durationS && hoursMinutes(task.durationS), task.sizeBytes && formatBytes(task.sizeBytes)];
    return parts.filter(Boolean).join(' · ');
  }
  readonly pausable = this.dlManager.pausable;
  readonly paused = this.dlManager.paused;

  protected readonly space = signal<{ freeBytes: number; totalBytes: number } | null>(null);
  private readonly settled = computed(() => `${this.items().filter((t) => !isActive(t.status)).length}:${this.items().length}`);
  private readonly freeSpaceEffect = effect(() => {
    this.settled();
    void this.notif.getFreeSpace().then((s) => this.space.set(s));
  });

  protected readonly progressFor = (task: DownloadTask) => this.sync.progressFor(task);

  pauseAll() {
    this.dlManager.pauseAll();
  }

  resumeAll() {
    this.dlManager.resumeAll();
  }

  /** Detail page of the episode (or the movie) a download belongs to. */
  detailRoute(task: DownloadTask): string[] | null {
    if (!task.mediaId) return null;
    if (task.episodeId != null) return ['/series', String(task.mediaId), 'episode', String(task.episodeId)];
    const type = task.media?.type;
    const kind = isMediaKind(type) ? type : undefined;
    return mediaDetailLink(kind ?? 'movie', task.mediaId);
  }
  readonly totalBytes = computed(() => this.items().reduce((n, t) => n + (t.sizeBytes ?? 0), 0));

  async deleteMany(tasks: DownloadTask[], message?: string) {
    await this.actions.remove(tasks, message);
    const left = new Set(this.items().map((t) => t.id));
    this.selectedIds.update((s) => new Set([...s].filter((id) => left.has(id))));
  }

  deleteGroup(tasks: DownloadTask[], name: string) {
    return this.deleteMany(tasks, this.translate.instant('downloads.confirm_delete_group', { count: tasks.length, name }));
  }

  seasonName(show: string, seasonNumber: number | null): string {
    if (seasonNumber === null) return show;
    const season = this.translate.instant(
      seasonNumber === 0 ? 'media_detail.specials' : 'media_detail.season_number',
      { number: seasonNumber },
    );
    return `${show} · ${season}`;
  }

  protected openMenu(anchor: HTMLElement, trip: PrepareTripModalComponent): void {
    const actions: CardAction[] = [{ labelKey: 'app_settings.nav.storage', icon: 'settings', route: '/app-settings/storage', run: () => {} }];
    if (this.items().length && !this.selectMode()) {
      actions.unshift({ labelKey: 'downloads.select', icon: 'list-checks', run: () => this.toggleSelectMode() });
    }
    if (this.items().length && !this.isTv) {
      actions.unshift({ labelKey: 'downloads.trip.title', icon: 'plane', run: () => void trip.open() });
    }
    if (!this.selectMode()) {
      if (this.pausable().length) actions.unshift({ labelKey: 'downloads.pause_all', icon: 'pause', run: () => this.pauseAll() });
      else if (this.paused().length) actions.unshift({ labelKey: 'downloads.resume_all', icon: 'play', run: () => this.resumeAll() });
    }
    this.cardActions.register({ actions, anchor, placement: 'button', title: this.translate.instant('downloads.title') });
    this.cardActions.show();
  }

  toggleSelectMode() {
    this.selectMode.update((v) => !v);
    this.selectedIds.set(new Set());
  }

  toggleSelected(id: number) {
    this.selectedIds.update((s) => {
      const next = new Set(s);
      if (!next.delete(id)) next.add(id);
      return next;
    });
  }

  selectAll() {
    this.selectedIds.set(new Set(this.items().map((t) => t.id)));
  }

  deleteSelected() {
    return this.deleteMany(this.selectedTasks());
  }

  async retrySelected() {
    await this.actions.run('retry', this.selectedFailed());
    this.selectedIds.set(new Set());
  }
}
