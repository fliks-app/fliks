import {
  Component,
  ElementRef,
  input,
  output,
  viewChild,
} from '@angular/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../icons';
import { clearPosterStamps, stampPosterNamed } from '../../utils/view-transition';
import { PosterMosaicComponent } from '../poster-mosaic/poster-mosaic';

@Component({
  selector: 'app-mosaic-card',
  imports: [PosterMosaicComponent, LucideDynamicIcon],
  templateUrl: './mosaic-card.html',
})
export class MosaicCardComponent {
  protected readonly icons = icons;

  readonly posters = input.required<string[]>();
  readonly label = input.required<string>();
  /** Pre-formatted subtitle line under the label (e.g. "5 éléments"). */
  readonly subtitle = input.required<string>();
  /** The page's poster name: the card's art morphs into it. */
  readonly posterName = input<string | null>(null);
  readonly clicked = output<void>();
  private readonly art = viewChild.required<ElementRef<HTMLElement>>('art');

  protected stamp(): void {
    const name = this.posterName();
    if (!name) return;
    if ('startViewTransition' in document) stampPosterNamed(this.art().nativeElement, name);
    else clearPosterStamps();
  }
}
