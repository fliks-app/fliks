import { Component, inject, input } from '@angular/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { TranslatePipe } from '@ngx-translate/core';
import { AcquisitionModalsService } from '../../../core/acquisition/acquisition-modals.service';
import type { AcquisitionQueueRow } from '../../../core/services/api/acquisition-api.service';
import { icons } from '../../icons';
import { ModalComponent } from '../modal';
import { ModalFooterComponent } from '../modal-footer';
import { ModalHeaderComponent } from '../modal-header';
import { TransferFactsComponent } from '../transfer-facts/transfer-facts';

/** The open transfer behind a unit: its release and where it came from. */
@Component({
  selector: 'app-acquisition-transfer-modal',
  imports: [ModalComponent, ModalHeaderComponent, ModalFooterComponent, TranslatePipe, LucideDynamicIcon, TransferFactsComponent],
  templateUrl: './acquisition-transfer-modal.html',
})
export class AcquisitionTransferModalComponent {
  readonly row = input.required<AcquisitionQueueRow>();

  protected readonly modals = inject(AcquisitionModalsService);
  protected readonly icons = icons;
}
