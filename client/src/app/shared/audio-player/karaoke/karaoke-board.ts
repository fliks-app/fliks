import { Component, ElementRef, effect, inject, viewChild } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import { KaraokeService } from '../../../core/services/karaoke/karaoke.service';
import { TvSectionDirective } from '../../directives/tv-section.directive';

/** The scoreboard of the song just sung: mounted with the full player, so it outlives the stage that ends with the queue. */
@Component({
  selector: 'app-karaoke-board',
  imports: [TranslatePipe, TvSectionDirective],
  templateUrl: './karaoke-board.html',
  host: { class: 'contents' },
})
export class KaraokeBoardComponent {
  protected readonly karaoke = inject(KaraokeService);
  private readonly dialog = viewChild.required<ElementRef<HTMLDialogElement>>('board');

  constructor() {
    effect(() => {
      const board = this.karaoke.board();
      const el = this.dialog().nativeElement;
      if (board && !el.open) el.showModal();
      if (!board && el.open) el.close();
    });
  }

  protected close(): void {
    this.dialog().nativeElement.close();
  }
}
