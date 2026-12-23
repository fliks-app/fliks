import { Injectable, inject } from '@angular/core';
import { DownloadSettingsService } from '../download-settings.service';

/** Transfers run by this page share the cap the native queue applies to its own. */
@Injectable({ providedIn: 'root' })
export class PageQueue {
  private readonly settings = inject(DownloadSettingsService);
  private active = 0;
  private readonly waiting: (() => void)[] = [];

  add(job: () => Promise<void>): void {
    const run = async () => {
      this.active++;
      try {
        await job();
      } finally {
        this.active--;
        this.waiting.shift()?.();
      }
    };
    if (this.active < this.settings.maxConcurrent()) void run();
    else this.waiting.push(() => void run());
  }
}
