import { Component, inject, input, output } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../icons';
import { AudioPlayerService } from '../../../core/services/audio-player/audio-player.service';

/** The Play (or Pause) and Shuffle buttons of a music hero: an album's and an artist's. */
@Component({
  selector: 'app-play-shuffle-buttons',
  imports: [TranslatePipe, LucideDynamicIcon],
  templateUrl: './play-shuffle-buttons.html',
  host: { class: 'contents' },
})
export class PlayShuffleButtonsComponent {
  protected readonly icons = icons;
  protected readonly player = inject(AudioPlayerService);

  readonly playing = input(false);
  readonly toggle = output<void>();
  /** After the shuffle flag changed, for a page that starts playing on it. */
  readonly shuffled = output<void>();

  protected shuffle(): void {
    this.player.setShuffle(!this.player.shuffle());
    this.shuffled.emit();
  }
}
