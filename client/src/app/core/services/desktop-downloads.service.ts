import { Injectable, computed, effect, inject, untracked } from '@angular/core';
import { TranslateService } from '@ngx-translate/core';
import type { DesktopDownloads } from '@fliks/desktop-contract';
import { desktopBridgeOrNull } from '../plugins/desktop-player.bridge';
import { remainingLabel } from '../utils/player.utils';
import { DownloadManagerService } from './download-manager.service';
import { isActive } from './download-status';
import { PushService } from './push.service';

/** The desktop shell's view of the downloads: taskbar, tray, and one notification when the queue ends. */
@Injectable({ providedIn: 'root' })
export class DesktopDownloadsService {
  private readonly manager = inject(DownloadManagerService);
  private readonly push = inject(PushService);
  private readonly translate = inject(TranslateService);

  /** The downloads of the queue now running. */
  private queue = new Set<number>();

  private readonly summary = computed<DesktopDownloads>(() => {
    this.translate.currentLang();
    const left = this.manager.tasks().filter((t) => isActive(t.status));
    const paused = this.manager.paused();
    const idle = left.length > 0 && paused.length === left.length;
    const percent = idle ? Math.round(paused.reduce((n, t) => n + t.progress, 0) / paused.length) : this.manager.percent();
    const action = this.manager.pausable().length ? 'pause' : paused.length ? 'resume' : null;
    const total = this.manager.totals();
    const parts = left.length
      ? [
          this.translate.instant(left.length === 1 ? 'downloads.count_one' : 'downloads.count_other', { count: left.length }),
          percent !== null ? `${percent}%` : '',
          total ? remainingLabel(Math.max(60, total.secondsLeft), this.translate) : '',
        ]
      : [];
    return {
      progress: percent === null ? null : Math.min(Math.max(percent / 100, 0), 1),
      paused: idle,
      tooltip: parts.filter(Boolean).join(' · '),
      ...(action ? { toggle: { label: this.translate.instant(`downloads.${action}_all`), action } } : {}),
    };
  }, { equal: (a, b) => JSON.stringify(a) === JSON.stringify(b) });

  constructor() {
    const bridge = desktopBridgeOrNull();
    if (!bridge?.setDownloads) return;
    effect(() => void bridge.setDownloads(this.summary()).catch(() => undefined));
    bridge.onDownloadsToggle((action) => (action === 'pause' ? this.manager.pauseAll() : this.manager.resumeAll()));
    effect(() => {
      const tasks = this.manager.tasks();
      untracked(() => this.follow(tasks));
    });
  }

  private follow(tasks: ReturnType<DownloadManagerService['tasks']>): void {
    const left = tasks.filter((t) => isActive(t.status));
    for (const t of left) this.queue.add(t.id);
    if (left.length || !this.queue.size) return;
    const ended = tasks.filter((t) => this.queue.has(t.id));
    this.queue = new Set();
    const failed = ended.filter((t) => t.status === 'failed').length;
    const body = [
      ended.length > failed ? this.translate.instant('downloads.queue_ready', { count: ended.length - failed }) : '',
      failed ? this.translate.instant('downloads.queue_failed', { count: failed }) : '',
    ].filter(Boolean);
    if (!body.length) return;
    this.push.notifyDesktop({
      id: 'downloads-queue',
      tag: 'downloads-queue',
      title: this.translate.instant('downloads.title'),
      body: body.join(' · '),
      url: '/downloads',
    });
  }
}
