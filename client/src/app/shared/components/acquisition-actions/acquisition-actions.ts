import { Component, inject, input, output } from '@angular/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { TranslateService } from '@ngx-translate/core';
import { acquisitionRunner } from '../../../core/acquisition/acquisition-actions.service';
import { acquisitionIcon, renderAcquisitionAction, type AcquisitionFacts } from '../../../core/acquisition/acquisition-view';
import { TvRowDirective } from '../../directives/tv-row.directive';
import type { AcquisitionAction, AcquisitionActionId } from '../../utils/acquisition-status';

/** The buttons of an acquisition state, right-aligned; the state's own action leads. */
@Component({
  selector: 'app-acquisition-actions',
  imports: [LucideDynamicIcon, TvRowDirective],
  templateUrl: './acquisition-actions.html',
  host: { class: 'ms-auto' },
})
export class AcquisitionActionsComponent {
  protected readonly icon = acquisitionIcon;
  private readonly translate = inject(TranslateService);

  readonly actions = input.required<readonly AcquisitionAction[]>();
  readonly target = input.required<AcquisitionFacts>();
  /** A button the page runs itself. */
  readonly act = output<{ id: AcquisitionActionId }>();

  protected readonly runner = acquisitionRunner((id) => this.act.emit({ id }));

  protected label(a: AcquisitionAction): string {
    this.translate.currentLang();
    return renderAcquisitionAction(this.translate, a);
  }
}
