import { Component, inject } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslatePipe } from '@ngx-translate/core';
import { AutoDownloadService } from '../../../core/services/auto-download.service';
import { DownloadSettingsService } from '../../../core/services/download-settings.service';

/** What leaves the device by itself, and how much the automatic downloads may take. */
@Component({
  selector: 'app-download-rules',
  imports: [FormsModule, TranslatePipe],
  templateUrl: './download-rules.html',
  host: { class: 'flex flex-col gap-4' },
})
export class DownloadRulesComponent {
  protected readonly settings = inject(DownloadSettingsService);
  protected readonly auto = inject(AutoDownloadService);

  protected setAutoCap(value: number | string): void {
    this.settings.setAutoCapGb(value);
    void this.auto.reconcile('settings');
  }
}
