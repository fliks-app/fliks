import { Component, ElementRef, Injector, afterNextRender, computed, inject, input, linkedSignal, output, viewChildren } from '@angular/core';
import { CdkDrag, CdkDragDrop, CdkDragHandle, CdkDropList, moveItemInArray } from '@angular/cdk/drag-drop';
import { TranslatePipe } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import type { PlaylistItem } from '../../core/services/api/playlists-api.service';
import { TvService } from '../../core/services/tv.service';
import { WatchQueueService } from '../../core/services/watch-queue.service';
import { ResolveUrlPipe } from '../../core/pipes/resolve-url.pipe';
import { CachedSrcDirective } from '../directives/cached-src.directive';
import { DropListSettleDirective } from '../directives/drop-list-settle.directive';
import { icons } from '../icons';
import { seriesEpisodeLabel } from '../utils/media-play.util';

/** The account queue's rows, to play, reorder or remove, without a surface: the top bar and the player each wrap it. */
@Component({
  selector: 'app-watch-queue-list',
  imports: [CdkDrag, CdkDragHandle, CdkDropList, DropListSettleDirective, TranslatePipe, LucideDynamicIcon, ResolveUrlPipe, CachedSrcDirective],
  templateUrl: './watch-queue-list.html',
  host: { class: 'block' },
})
export class WatchQueueListComponent {
  protected readonly icons = icons;
  protected readonly isTv = inject(TvService).isTv;
  private readonly queue = inject(WatchQueueService);
  private readonly injector = inject(Injector);

  /** Entry ids to show; every row when absent. */
  readonly only = input<readonly number[] | null>(null);
  readonly picked = output<PlaylistItem>();

  /** Edited ahead of the server; the store's next read, a refusal included, replaces it. */
  private readonly all = linkedSignal(() => this.queue.rows());
  protected readonly rows = computed(() => {
    const only = this.only();
    return only ? this.all().filter((r) => only.includes(r.itemId)) : this.all();
  });
  private readonly removeButtons = viewChildren<ElementRef<HTMLElement>>('removeButton');

  protected subtitle({ episode: ep }: PlaylistItem): string | null {
    return ep ? seriesEpisodeLabel(ep.season?.seasonNumber ?? 0, ep.episodeNumber, ep.title) : null;
  }

  protected drop(e: CdkDragDrop<unknown>): void {
    this.move(e.previousIndex, e.currentIndex);
  }

  protected move(from: number, to: number): void {
    if (from === to || to < 0 || to >= this.rows().length) return;
    const shown = [...this.rows()];
    const slots = new Set(shown.map((r) => r.itemId));
    moveItemInArray(shown, from, to);
    // The server wants the whole order: a row not shown here keeps its place.
    const order = this.all().map((r) => (slots.has(r.itemId) ? shown.shift()! : r));
    this.all.set(order);
    void this.queue.reorder(order.map((r) => r.itemId));
  }

  protected remove(row: PlaylistItem, index: number): void {
    const hadFocus = this.removeButtons()[index]?.nativeElement === document.activeElement;
    this.all.update((rows) => rows.filter((r) => r !== row));
    void this.queue.remove(row);
    // The focused button leaves with its row: a remote or a keyboard goes on from the next one.
    if (hadFocus) {
      afterNextRender(() => this.removeButtons()[Math.min(index, this.rows().length - 1)]?.nativeElement.focus(), { injector: this.injector });
    }
  }
}
