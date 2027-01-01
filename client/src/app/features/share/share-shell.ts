import { Component, DestroyRef, computed, effect, inject, untracked } from '@angular/core';
import { RouterOutlet } from '@angular/router';
import { TranslatePipe } from '@ngx-translate/core';
import { AccountSource } from '../../core/services/playback/account-source';
import { PlaybackAccess } from '../../core/services/playback/playback-access';
import { ShareSource } from '../../core/services/playback/share-source';
import { AudioPlayerComponent } from '../../shared/audio-player/audio-player';
import { CastOverlayComponent } from '../../shared/cast-overlay/cast-overlay';
import { NO_RAIL } from '../../shared/player-bar/player-bar';

/** Every share page: outside the app layout, with its own audio bar and Cast overlay. */
@Component({
  selector: 'app-share-shell',
  imports: [RouterOutlet, TranslatePipe, AudioPlayerComponent, CastOverlayComponent],
  templateUrl: './share-shell.html',
  providers: [{ provide: NO_RAIL, useValue: true }],
})
export class ShareShellComponent {
  private readonly source = inject(ShareSource);
  private readonly access = inject(PlaybackAccess);
  protected readonly refused = this.source.refused;
  /** The players are the share's: until then they are the account's, which a visitor never sees here. */
  protected readonly playing = computed(() => this.access.current() === this.source);

  constructor() {
    effect(() => {
      if (this.refused()) untracked(() => void (this.playing() && this.access.stopAll()));
    });
    const account = inject(AccountSource);
    inject(DestroyRef).onDestroy(() => void this.access.use(account));
  }

  protected retry(): void {
    this.source.clearRefusal();
  }
}
