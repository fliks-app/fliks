import { Component, Injector, computed, inject, input } from '@angular/core';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../icons';
import type { DownloadTask } from '../../../core/services/download-cache.service';
import { DownloadManagerService } from '../../../core/services/download-manager.service';
import { DownloadActionsService } from '../../../core/services/download-actions.service';
import { NetworkService } from '../../../core/services/network.service';
import { describeGroup, describeStatus, isActive, isTransferring, type DownloadAction } from '../../../core/services/download-status';
import { formatBytes } from '../../utils/download-format';
import { hoursMinutes, remainingLabel } from '../../../core/utils/player.utils';

const TONE_TEXT = { info: 'text-info', warning: 'text-warning', error: 'text-error', muted: '' } as const;
const TONE_BAR = { info: 'progress-info', warning: 'progress-warning', error: 'progress-error', muted: '' } as const;

const BUTTONS: Record<Exclude<DownloadAction, 'remove' | 'mobile_data'>, [keyof typeof icons, string]> = {
  play: ['Play', 'player.play'],
  pause: ['Pause', 'downloads.pause'],
  // Not the play icon: a paused copy offers both.
  resume: ['Download', 'downloads.resume'],
  retry: ['RotateCcw', 'downloads.retry'],
};

/** A download's state, one task or a season's: `panel` with its actions, `glyph` on a card. */
@Component({
  selector: 'app-download-status',
  imports: [TranslatePipe, LucideDynamicIcon],
  templateUrl: './download-status.html',
  host: { '[class.block]': "variant() === 'panel'" },
})
export class DownloadStatusComponent {
  protected readonly icons = icons;
  /** Fetched on use: a card's glyph never builds the download services. */
  private readonly injector = inject(Injector);
  private get manager() {
    return this.injector.get(DownloadManagerService);
  }
  private get actions() {
    return this.injector.get(DownloadActionsService);
  }
  private readonly translate = inject(TranslateService);

  readonly tasks = input.required<readonly DownloadTask[]>();
  /** A season's downloads rather than one title's: counted, and stopped without what is already there. */
  readonly group = input(false);
  readonly variant = input<'panel' | 'glyph'>('panel');
  /** Off in a selection mode, where a tap picks the row. */
  readonly controls = input(true);
  /** Off where the host has its own play button. */
  readonly offerPlay = input(true);

  protected readonly look = computed(() => {
    // A glyph draws no action, the one thing that depends on the server.
    const online = this.variant() === 'panel' && this.injector.get(NetworkService).isOnline();
    return this.group() ? describeGroup(this.tasks(), online) : describeStatus(this.tasks()[0], online);
  });
  protected readonly toneText = computed(() => TONE_TEXT[this.look().tone]);
  protected readonly toneBar = computed(() => TONE_BAR[this.look().tone]);
  protected readonly ring = computed(() => this.tasks().some((t) => isTransferring(t.status)));
  protected readonly busy = computed(() => this.tasks().some((t) => this.actions.retrying().has(t.id)));
  private readonly stopping = computed(() => this.tasks().some((t) => isActive(t.status)));

  protected readonly buttons = computed(() =>
    this.look()
      .actions.filter((action) => this.offerPlay() || action !== 'play')
      .map((action) => {
        const [icon, labelKey] =
          action === 'remove'
            ? this.stopping()
              ? (['X', 'downloads.cancel_download'] as const)
              : (['Trash2', 'common.delete'] as const)
            : action === 'mobile_data'
              ? (['Download', 'downloads.use_mobile_data'] as const)
              : BUTTONS[action];
        return { action, icon, labelKey };
      }),
  );

  /** Reason, size and time left, or how much of a season is there. */
  protected readonly detail = computed(() => {
    const tasks = this.tasks();
    const { reasonKey } = this.look();
    if (reasonKey) return this.translate.instant(reasonKey);
    if (this.group()) {
      const done = tasks.filter((t) => t.status === 'ready').length;
      return this.translate.instant('downloads.group_done', { done, total: tasks.length });
    }
    const [t] = tasks;
    if (t.status === 'ready') return this.join(t.durationS && hoursMinutes(t.durationS), t.sizeBytes && formatBytes(t.sizeBytes));
    if (t.status === 'failed' || t.status === 'queued') return '';
    const amount =
      t.bytesDone != null && t.bytesTotal
        ? this.translate.instant('downloads.bytes_of', { done: formatBytes(t.bytesDone), total: formatBytes(t.bytesTotal) })
        : `${t.progress}%`;
    const rate = t.status === 'downloading' ? this.manager.rate(t.id) : null;
    return this.join(amount, rate && remainingLabel(Math.max(60, rate.secondsLeft), this.translate));
  });

  private join(...parts: (string | number | null | undefined)[]): string {
    return parts.filter(Boolean).join(' · ');
  }

  protected run(action: DownloadAction): void {
    const tasks = this.group() ? this.tasks().filter((t) => t.status !== 'ready') : this.tasks();
    void this.actions.run(action, tasks);
  }
}
