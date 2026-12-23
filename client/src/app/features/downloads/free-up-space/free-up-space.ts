import { Component, ElementRef, computed, inject, input, viewChild } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../../shared/icons';
import { ModalComponent } from '../../../shared/components/modal';
import { DownloadRulesComponent } from '../../../shared/components/download-rules/download-rules';
import { StorageBarComponent } from '../storage-bar/storage-bar';
import { DeviceLibraryService, STALE_DAYS } from '../../../core/services/device-library.service';
import { DownloadActionsService } from '../../../core/services/download-actions.service';
import type { DownloadTask } from '../../../core/services/download-cache.service';
import { formatBytes } from '../../../shared/utils/download-format';

/** What could leave the device, and the rules that do it unasked. */
@Component({
  selector: 'app-free-up-space',
  imports: [ModalComponent, TranslatePipe, LucideDynamicIcon, DownloadRulesComponent, StorageBarComponent],
  templateUrl: './free-up-space.html',
})
export class FreeUpSpaceComponent {
  protected readonly icons = icons;
  protected readonly formatBytes = formatBytes;
  protected readonly days = STALE_DAYS;
  private readonly library = inject(DeviceLibraryService);
  private readonly actions = inject(DownloadActionsService);
  private readonly dialog = viewChild.required<unknown, ElementRef<HTMLDialogElement>>('dialog', { read: ElementRef });

  readonly used = input.required<number>();
  readonly space = input<{ freeBytes: number; totalBytes: number } | null>(null);

  protected readonly suggestions = computed(() =>
    [
      { labelKey: 'downloads.watched_count', icon: 'Check' as const, tasks: this.library.watched() },
      { labelKey: 'downloads.stale_count', icon: 'Clock' as const, tasks: this.library.stale() },
    ]
      .filter((s) => s.tasks.length)
      .map((s) => ({ ...s, bytes: s.tasks.reduce((n, t) => n + (t.sizeBytes ?? 0), 0) })),
  );

  open(): void {
    this.dialog().nativeElement.showModal();
  }

  close(): void {
    this.dialog().nativeElement.close();
  }

  protected remove(tasks: readonly DownloadTask[]): void {
    void this.actions.remove(tasks);
  }
}
