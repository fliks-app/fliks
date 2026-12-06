import { Component, effect, inject, viewChild } from '@angular/core';
import { AcquisitionModalsService } from '../../../core/acquisition/acquisition-modals.service';
import { DownloadProgressService } from '../../../core/services/download-progress.service';
import { DownloadDetailModalComponent } from '../download-detail-modal/download-detail-modal';
import { AcquisitionHistoryModalComponent } from './acquisition-history-modal';
import { AcquisitionImportDetailModalComponent } from './acquisition-import-detail-modal';
import { AcquisitionTransferModalComponent } from './acquisition-transfer-modal';

/** Hosts the acquisition modals once per detail page; `AcquisitionModalsService` says which one is open. */
@Component({
  selector: 'app-acquisition-modals',
  imports: [AcquisitionHistoryModalComponent, AcquisitionImportDetailModalComponent, AcquisitionTransferModalComponent, DownloadDetailModalComponent],
  templateUrl: './acquisition-modals.html',
})
export class AcquisitionModalsComponent {
  protected readonly modals = inject(AcquisitionModalsService);
  private readonly downloads = inject(DownloadProgressService);
  private readonly downloadModal = viewChild(DownloadDetailModalComponent);

  protected progress(mediaId: number) {
    return this.downloads.progress().get(mediaId) ?? null;
  }

  constructor() {
    effect(() => {
      const m = this.modals.current();
      const modal = this.downloadModal();
      if (m?.kind === 'download') modal?.open();
    });
  }
}
