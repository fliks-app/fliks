import { Component, computed, inject, viewChild } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import type { PlaylistItem } from '../../core/services/api/playlists-api.service';
import { MediaStartService } from '../../core/services/media-start.service';
import { WatchQueueService } from '../../core/services/watch-queue.service';
import { DropdownMenuComponent } from '../components/dropdown-menu';
import { icons } from '../icons';
import { TopBarButtonComponent } from '../top-bar/top-bar-button';
import { WatchQueueListComponent } from './watch-queue-list';

/** Top-bar entry to the account's video queue; hidden while nothing waits. */
@Component({
  selector: 'app-watch-queue-button',
  imports: [TranslatePipe, LucideDynamicIcon, DropdownMenuComponent, TopBarButtonComponent, WatchQueueListComponent],
  templateUrl: './watch-queue-button.html',
})
export class WatchQueueButtonComponent {
  protected readonly icons = icons;
  protected readonly queue = inject(WatchQueueService);
  private readonly mediaStart = inject(MediaStartService);
  private readonly menu = viewChild(DropdownMenuComponent);

  protected readonly count = computed(() => this.queue.rows().length);
  /** Stays mounted while open: removing the last row must not destroy the panel in use. */
  protected readonly shown = computed(() => this.count() > 0 || !!this.menu()?.shown());

  protected play(row: PlaylistItem): void {
    void this.mediaStart.playRow(row);
  }

  protected playAll(): void {
    void this.mediaStart.playFirst(this.queue.rows());
  }

  protected clear(): void {
    void this.queue.clear();
  }
}
