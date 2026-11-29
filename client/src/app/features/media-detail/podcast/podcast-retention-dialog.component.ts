import { Component, computed, inject, input, linkedSignal, output, signal } from '@angular/core';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { PodcastApiService } from '../../../core/services/api/podcast-api.service';
import { ToastService } from '../../../core/services/toast.service';
import { ModalComponent } from '../../../shared/components/modal';
import { ModalFooterComponent } from '../../../shared/components/modal-footer';
import { ModalHeaderComponent } from '../../../shared/components/modal-header';

const KEEP_MAX = 10_000;

/** How many episodes of a show are kept, and whether the ones played go. */
@Component({
  selector: 'app-podcast-retention-dialog',
  imports: [TranslatePipe, ModalComponent, ModalHeaderComponent, ModalFooterComponent],
  templateUrl: './podcast-retention-dialog.component.html',
})
export class PodcastRetentionDialogComponent {
  readonly mediaId = input.required<number>();
  readonly keepLast = input.required<number | null>();
  readonly deletePlayed = input.required<boolean>();
  readonly closed = output<void>();
  readonly saved = output<void>();

  private readonly api = inject(PodcastApiService);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);

  protected readonly keep = linkedSignal(() => this.keepLast()?.toString() ?? '');
  protected readonly purge = linkedSignal(() => this.deletePlayed());
  protected readonly saving = signal(false);
  protected readonly keepNumber = computed(() => (this.keep().trim() === '' ? null : Number(this.keep())));
  protected readonly valid = computed(() => {
    const n = this.keepNumber();
    return n === null || (Number.isInteger(n) && n >= 1 && n <= KEEP_MAX);
  });
  protected readonly keepMax = KEEP_MAX;

  protected async save(): Promise<void> {
    if (!this.valid()) return;
    this.saving.set(true);
    try {
      await this.api.setRetention(this.mediaId(), { keepLast: this.keepNumber(), deletePlayed: this.purge() });
      this.toast.success(this.translate.instant('podcast.retention_saved'));
      this.saved.emit();
      this.closed.emit();
    } catch {
      // The global interceptor toasts the failure.
    } finally {
      this.saving.set(false);
    }
  }
}
