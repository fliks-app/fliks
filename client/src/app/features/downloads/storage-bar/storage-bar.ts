import { Component, computed, input } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import { formatBytes } from '../../../shared/utils/download-format';

/** What the downloads take, what else does, and what is free. */
@Component({
  selector: 'app-storage-bar',
  imports: [TranslatePipe],
  templateUrl: './storage-bar.html',
  host: { class: 'block' },
})
export class StorageBarComponent {
  protected readonly formatBytes = formatBytes;
  readonly used = input.required<number>();
  /** Null where the platform cannot tell. */
  readonly space = input<{ freeBytes: number; totalBytes: number } | null>(null);

  protected readonly shares = computed(() => {
    const space = this.space();
    if (!space?.totalBytes) return null;
    const share = (bytes: number) => Math.max(0, Math.min(100, (bytes / space.totalBytes) * 100));
    return { used: share(this.used()), other: share(space.totalBytes - space.freeBytes - this.used()) };
  });
}
