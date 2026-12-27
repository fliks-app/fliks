import {
  Component,
  ElementRef,
  inject,
  input,
  output,
  viewChild,
} from '@angular/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { TranslatePipe } from '@ngx-translate/core';
import { CardAction, CardActionsService } from '../../../core/services/card-actions.service';
import { DeviceService } from '../../../core/services/device.service';
import { CardActionsDirective } from '../../directives/card-actions.directive';
import { icons } from '../../icons';
import { clearPosterStamps, stampPosterNamed } from '../../utils/view-transition';
import { PosterMosaicComponent } from '../poster-mosaic/poster-mosaic';

@Component({
  selector: 'app-mosaic-card',
  imports: [PosterMosaicComponent, LucideDynamicIcon, CardActionsDirective, TranslatePipe],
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
  /** Menu rows: TV menu key, long-press, and the ⋮ button on hover. */
  readonly actions = input<CardAction[]>([]);
  readonly clicked = output<void>();
  private readonly cardActions = inject(CardActionsService);
  protected readonly device = inject(DeviceService);
  protected readonly menu = () => this.actions();
  private readonly art = viewChild.required<ElementRef<HTMLElement>>('art');

  protected openActions(anchor: HTMLElement): void {
    this.cardActions.register({ actions: this.actions(), anchor, placement: 'button', title: this.label(), imageUrl: this.posters()[0] ?? null, imageAspect: 'square' });
    this.cardActions.show();
  }

  protected stamp(): void {
    const name = this.posterName();
    if (!name) return;
    if ('startViewTransition' in document) stampPosterNamed(this.art().nativeElement, name);
    else clearPosterStamps();
  }
}
