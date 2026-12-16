import { Component, input, model } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../icons';
import { ACCENT_PRESETS } from '../../core/services/branding.service';

/** Radio row of the accent presets, led by a "default" swatch. */
@Component({
  selector: 'app-color-swatches',
  imports: [TranslatePipe, LucideDynamicIcon],
  templateUrl: './color-swatches.html',
})
export class ColorSwatchesComponent {
  readonly value = model<string | null>(null);
  /** Value the leading swatch stands for. */
  readonly defaultValue = input<string | null>(null);
  /** Paint of the leading swatch; none shows a cross. */
  readonly defaultColor = input<string | null>(null);
  readonly defaultLabel = input.required<string>();
  readonly label = input.required<string>();

  protected readonly presets = ACCENT_PRESETS;
  protected readonly icons = icons;
}
