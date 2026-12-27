import { Component, computed, input } from '@angular/core';
import { DecimalPipe } from '@angular/common';
import { TranslatePipe } from '@ngx-translate/core';

/** The facts line under a hero title: rating and plain-text parts. */
@Component({
  selector: 'app-hero-meta-row',
  imports: [DecimalPipe, TranslatePipe],
  templateUrl: './hero-meta-row.html',
})
export class HeroMetaRowComponent {
  readonly rating = input<number | null>(null);
  readonly parts = input<string[]>([]);
  /** Desktop spacing; the mobile row sits tighter. */
  readonly desktop = input(true);
  readonly centered = input(false);
  /** Over a picture: full-contrast text with the hero text shadow. */
  readonly onPicture = input(false);
  readonly visible = computed(() => !!(this.rating() || this.parts().length));
}
