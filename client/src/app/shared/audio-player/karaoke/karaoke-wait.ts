import { Component, computed, inject, input } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import type { AudioOutput } from '../../../core/services/audio-player/audio-output';
import { AudioPlayerService } from '../../../core/services/audio-player/audio-player.service';
import { KaraokeService } from '../../../core/services/karaoke/karaoke.service';

/** The wait of a karaoke hold (rule 43): shown in the full player whenever the playing device holds its track, stems or not. */
@Component({
  selector: 'app-karaoke-wait',
  imports: [TranslatePipe],
  templateUrl: './karaoke-wait.html',
  // No box of its own: no gap or slot in the player's column while nothing is held.
  host: { class: 'contents' },
})
export class KaraokeWaitComponent {
  protected readonly karaoke = inject(KaraokeService);
  private readonly local = inject(AudioPlayerService);
  /** Another device's session; the local player when absent. */
  readonly output = input<AudioOutput | null>(null);

  private get audio(): AudioOutput {
    return this.output() ?? this.local;
  }
  protected readonly held = computed(() => this.audio.karaokeHold?.() ?? false);

  /** A play on the held output ends its hold; the stem mode stays for stems that arrive mid-song. */
  protected playOriginal(): void {
    if (this.held() && !this.audio.uiPlaying()) this.audio.toggle();
  }
}
