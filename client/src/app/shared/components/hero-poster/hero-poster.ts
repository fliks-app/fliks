import { Component, computed, inject, input, linkedSignal, output, viewChild } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../icons';
import type { MediaType } from '../../../core/enums/media-type.enum';
import { kindOf } from '../../../core/media-kinds';
import { ResolveUrlPipe } from '../../../core/pipes/resolve-url.pipe';
import { CachedSrcDirective } from '../../directives/cached-src.directive';
import { ImgFadeInDirective } from '../../directives/img-fade-in.directive';
import { SpoilerDirective } from '../../directives/spoiler.directive';
import { PosterMosaicComponent } from '../poster-mosaic/poster-mosaic';
import { DeviceService } from '../../../core/services/device.service';

/** Desktop hero cover (poster or episode still) carrying the view-transition name of its card. */
@Component({
  selector: 'app-hero-poster',
  imports: [CachedSrcDirective, ResolveUrlPipe, ImgFadeInDirective, SpoilerDirective, TranslatePipe, PosterMosaicComponent, LucideDynamicIcon],
  templateUrl: './hero-poster.html',
})
export class HeroPosterComponent {
  protected readonly icons = icons;

  /** Picks the placeholder glyph (a book for books and comics, a note for albums) and the frame: an album cover is square. */
  readonly kind = input<MediaType | null>(null);
  readonly url = input<string | null>(null);
  /** A playlist cover: the mosaic of its posters replaces the single image. */
  readonly posters = input<string[] | null>(null);
  readonly alt = input('');
  readonly mode = input<'poster' | 'still'>('poster');
  readonly spoiler = input(false);
  /** Set when the title can start: hovering the picture offers play, labelled with this. */
  readonly playLabel = input<string | null>(null);
  readonly play = output<void>();
  private readonly spoilerMask = viewChild(SpoilerDirective);
  protected readonly masked = computed(() => this.spoilerMask()?.masked() ?? false);
  private readonly device = inject(DeviceService);
  /** Mouse only, like the cards: touch and the D-pad use the play button. */
  protected readonly offerPlay = computed(() => !!this.playLabel() && !this.masked() && this.device.input() === 'mouse');
  protected readonly square = computed(() => kindOf(this.kind()).squareCover);
  protected readonly bookLike = computed(() => this.kind() === 'book' || this.kind() === 'comic');
  readonly viewTransitionName = input<string | null>(null);
  /** Cleared by a new url, so another image gets its own try. */
  protected readonly failed = linkedSignal({ source: this.url, computation: () => false });
}
