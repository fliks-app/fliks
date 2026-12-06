import { Component, inject, input } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import { AcquisitionFormatService } from '../../../core/acquisition/acquisition-format';
import type { AcquisitionQueueRow } from '../../../core/services/api/acquisition-api.service';

export const METHOD_LABELS: Record<string, string> = {
  auto: 'acquisition_queue.method_auto',
  manual: 'acquisition_queue.method_manual',
  rss: 'acquisition_queue.method_rss',
};

/** What a transfer is: its release, quality, size, source, how and when it was grabbed, and why it is stuck. */
@Component({
  selector: 'app-transfer-facts',
  imports: [TranslatePipe],
  templateUrl: './transfer-facts.html',
  host: { class: 'block' },
})
export class TransferFactsComponent {
  readonly row = input.required<AcquisitionQueueRow>();

  protected readonly methodLabels = METHOD_LABELS;
  protected readonly fmt = inject(AcquisitionFormatService);
}
