import { Component, computed, inject, input, signal } from '@angular/core';
import { NgTemplateOutlet } from '@angular/common';
import { FormsModule } from '@angular/forms';
import { TranslatePipe } from '@ngx-translate/core';
import type { DownloadTask } from '../../../core/services/download-cache.service';
import { DeviceLibraryService } from '../../../core/services/device-library.service';
import { MediaStartService } from '../../../core/services/media-start.service';
import { OfflinePlaybackSyncService } from '../../../core/services/offline-playback-sync.service';
import { OfflineViewService } from '../../../core/services/offline-view.service';
import { entryKey, type DownloadEntry } from '../../../core/services/downloads-grouping';
import { videoKindOf } from '../../../core/media-kinds';
import { EmptyStateComponent } from '../empty-state/empty-state';
import { HorizontalScrollerComponent } from '../horizontal-scroller';
import { MediaCardComponent } from '../media-card/media-card';

/** One card: what it shows and the file a tap plays. */
export interface DeviceTile {
  key: string;
  entry: DownloadEntry['kind'];
  kind: string;
  title: string;
  subtitle?: string;
  posterUrl: string | null;
  task: DownloadTask;
  percent: number;
  watched: boolean;
}

const kindOfTask = (t: DownloadTask) => t.media?.type || (t.book ? 'book' : videoKindOf(!!t.episodeLabel));

/** What plays on this device, as Home rails or as one searchable grid. */
@Component({
  selector: 'app-device-library',
  imports: [NgTemplateOutlet, FormsModule, TranslatePipe, EmptyStateComponent, HorizontalScrollerComponent, MediaCardComponent],
  templateUrl: './device-library.html',
})
export class DeviceLibraryComponent {
  readonly layout = input.required<'rails' | 'grid'>();
  /** A library's kinds; null lists everything on the device. */
  readonly kinds = input<readonly string[] | null>(null);

  private readonly library = inject(DeviceLibraryService);
  private readonly sync = inject(OfflinePlaybackSyncService);
  private readonly mediaStart = inject(MediaStartService);
  protected readonly offline = inject(OfflineViewService);

  readonly query = signal('');

  /** Latest download first. */
  private readonly entries = computed(() => [...this.library.entries()].reverse());

  readonly tiles = computed(() => {
    const kinds = this.kinds();
    return this.entries()
      .map((e) => this.tile(e))
      .filter((t): t is DeviceTile => !!t && (!kinds || kinds.includes(t.kind)));
  });
  readonly matches = computed(() => {
    const query = this.query().trim().toLocaleLowerCase();
    return this.tiles().filter((t) => `${t.title} ${t.subtitle ?? ''}`.toLocaleLowerCase().includes(query));
  });

  readonly rails = computed(() => {
    const tiles = this.tiles();
    const started = tiles.filter((t) => t.percent > 0 && !t.watched);
    const fresh = tiles.filter((t) => !started.includes(t));
    const singles = fresh.filter((t) => t.entry === 'movie');
    const shows = fresh.filter((t) => t.entry === 'show');
    return [
      { titleKey: 'home.continue_watching', tiles: started },
      { titleKey: 'home.next_episodes', tiles: shows.filter((t) => !t.watched) },
      { titleKey: 'search.filter_movies', tiles: singles.filter((t) => !t.task.book) },
      { titleKey: 'search.filter_series', tiles: shows.filter((t) => t.watched) },
      { titleKey: 'search.filter_music', tiles: fresh.filter((t) => t.entry === 'album') },
      { titleKey: 'books_search.filter_books', tiles: singles.filter((t) => t.task.book) },
    ].filter((r) => r.tiles.length);
  });

  protected play(tile: DeviceTile): void {
    this.mediaStart.startDownload(tile.task);
  }

  private tile(e: DownloadEntry): DeviceTile | null {
    let task: DownloadTask | undefined;
    let title = '';
    let subtitle: string | undefined;
    // eslint-disable-next-line no-restricted-syntax -- DownloadEntry.kind is a grouping tag, not a MediaType
    if (e.kind === 'movie') {
      task = e.task.status === 'ready' ? e.task : undefined;
      title = e.task.media?.title ?? '';
      subtitle = e.task.book?.artist;
      // eslint-disable-next-line no-restricted-syntax -- DownloadEntry.kind is a grouping tag, not a MediaType
    } else if (e.kind === 'show') {
      // A show watched to its end still plays, from its first episode.
      task = this.library.nextUp(e.show) ?? e.show.tasks.find((t) => t.status === 'ready');
      title = e.show.title;
      subtitle = task?.episodeLabel;
    } else {
      task = e.album.tasks.find((t) => t.status === 'ready');
      title = e.album.title;
    }
    if (!task) return null;
    const { percent, watched } = this.sync.progressFor(task);
    return {
      key: entryKey(e),
      entry: e.kind,
      kind: kindOfTask(task),
      title,
      subtitle,
      posterUrl: task.media?.posterUrl ?? null,
      task,
      percent: watched ? 0 : percent,
      watched,
    };
  }
}
