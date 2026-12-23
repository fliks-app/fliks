import { Injectable, inject, signal } from '@angular/core';
import { TranslateService } from '@ngx-translate/core';
import type { DownloadTask } from './download-cache.service';
import { DownloadManagerService } from './download-manager.service';
import { describeStatus, isActive, type DownloadAction } from './download-status';
import { ConfirmationService } from './confirmation.service';
import { MediaStartService } from './media-start.service';
import { NetworkService } from './network.service';
import { ToastService } from './toast.service';

/** What the user does to a download, the same from every place that offers it. */
@Injectable({ providedIn: 'root' })
export class DownloadActionsService {
  private readonly manager = inject(DownloadManagerService);
  private readonly confirmation = inject(ConfirmationService);
  private readonly mediaStart = inject(MediaStartService);
  private readonly network = inject(NetworkService);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);

  /** Ids being queued again, so a double tap cannot start two downloads of one file. */
  readonly retrying = signal<ReadonlySet<number>>(new Set());

  /** Runs `action` on every task that offers it. */
  async run(action: DownloadAction, tasks: readonly DownloadTask[]): Promise<void> {
    const online = this.network.isOnline();
    const targets = tasks.filter((t) => describeStatus(t, online).actions.includes(action));
    if (action === 'remove') return this.remove(targets);
    for (const task of targets) {
      if (action === 'play') this.mediaStart.startDownload(task);
      else if (action === 'pause') await this.manager.pauseDownload(task);
      else if (action === 'resume') await this.manager.resumeDownload(task);
      else if (action === 'mobile_data') await this.manager.allowMobileDataOnce(task.id);
      else await this.retry(task);
    }
  }

  /** One confirmation, then each task in turn. An unfinished one is stopped, a finished one deleted. */
  async remove(tasks: readonly DownloadTask[], message?: string): Promise<void> {
    if (!tasks.length) return;
    const active = tasks.every((t) => isActive(t.status));
    const [one, many] = active
      ? ['downloads.confirm_cancel', 'downloads.confirm_cancel_many']
      : ['downloads.confirm_delete', 'downloads.confirm_delete_many'];
    const confirmed = await this.confirmation.confirm({
      title: this.translate.instant('common.confirm'),
      message: message ?? this.translate.instant(tasks.length > 1 ? many : one, { count: tasks.length }),
      confirmLabel: this.translate.instant(active ? 'downloads.cancel_download' : 'common.delete'),
      variant: 'danger',
    });
    if (!confirmed) return;
    let failed = 0;
    for (const task of tasks) await this.manager.deleteDownload(task).catch(() => failed++);
    if (failed) this.toast.warning(this.translate.instant('bulk.partial', { done: tasks.length - failed, failed }));
  }

  private async retry(task: DownloadTask): Promise<void> {
    if (this.retrying().has(task.id)) return;
    this.retrying.update((s) => new Set(s).add(task.id));
    try {
      await this.manager.retryDownload(task);
    } catch {
      this.toast.error(this.translate.instant('downloads.error'));
    } finally {
      this.retrying.update((s) => {
        const next = new Set(s);
        next.delete(task.id);
        return next;
      });
    }
  }
}
