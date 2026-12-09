import { Component, inject, input } from '@angular/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { TranslatePipe } from '@ngx-translate/core';
import { CastService } from '../../core/services/cast.service';
import { icons } from '../icons';

/** Cast discovery blocked by the local network permission: what is wrong and the actions that fix it. */
@Component({
  selector: 'app-cast-access',
  imports: [LucideDynamicIcon, TranslatePipe],
  templateUrl: './cast-access.html',
})
export class CastAccessComponent {
  protected readonly icons = icons;
  protected readonly cast = inject(CastService);
  /** Offers to dismiss the warning (the picker); the settings card always shows it. */
  readonly hideable = input(false);
}
