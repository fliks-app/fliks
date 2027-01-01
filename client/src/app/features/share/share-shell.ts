import { Component, computed, effect, inject, untracked } from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { NavigationStart, Router, RouterOutlet } from '@angular/router';
import { TranslatePipe } from '@ngx-translate/core';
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
    const router = inject(Router);
    this.source.clearRefusal();
    // Back changes the address: the refusal goes with the page it was about.
    router.events.pipe(takeUntilDestroyed()).subscribe((e) => {
      if (e instanceof NavigationStart && e.navigationTrigger === 'popstate') this.source.clearRefusal();
    });
    // Either way what the share plays stops; a dropped session also returns to the page, which opens it again.
    effect(() => {
      const lost = this.source.lost();
      if (!lost && !this.refused()) return;
      untracked(() => {
        if (this.playing()) void this.access.stopAll();
        if (lost) void router.navigate(['/share'], { queryParamsHandling: 'preserve', preserveFragment: true });
      });
    });
  }

  protected retry(): void {
    this.source.clearRefusal();
  }
}
