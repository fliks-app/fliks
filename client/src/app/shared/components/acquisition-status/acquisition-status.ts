import { Component, computed, inject, input, output } from '@angular/core';
import { TranslateService } from '@ngx-translate/core';
import { AcquisitionViewService, acquisitionLabel, renderAcquisitionText, type AcquisitionFacts } from '../../../core/acquisition/acquisition-view';
import type { AcquisitionActionId } from '../../utils/acquisition-status';
import { AcquisitionRowComponent, openingClass, unitRow, type AcquisitionRow } from '../acquisition-row/acquisition-row';

/** The block of a title or unit without its file: what it is, where it stands, and the buttons.
 *  Renders nothing once the file exists or while an upgrade only shows the chip. */
@Component({
  selector: 'app-acquisition-status',
  imports: [AcquisitionRowComponent],
  templateUrl: './acquisition-status.html',
  host: { class: 'block' },
})
export class AcquisitionStatusComponent {
  private readonly translate = inject(TranslateService);
  private readonly views = inject(AcquisitionViewService);
  protected readonly opening = openingClass();

  readonly facts = input.required<AcquisitionFacts>();
  /** A button the page runs itself (`monitor`, `request`, `notify`, `view_season`, `edit_profile`). */
  readonly act = output<{ id: AcquisitionActionId }>();

  private readonly view = computed(() => this.views.describe(this.facts()));
  protected readonly shown = computed(() => {
    const v = this.view();
    return v.state !== 'available' && !v.compact;
  });

  protected readonly row = computed<AcquisitionRow>(() => {
    this.translate.currentLang();
    const [v, facts] = [this.view(), this.facts()];
    return unitRow('unit', acquisitionLabel(this.translate, facts), v.line ? renderAcquisitionText(this.translate, v.line) : '', v, facts);
  });
}
