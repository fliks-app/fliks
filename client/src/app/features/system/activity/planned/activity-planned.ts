import { Component, inject, input, output, signal } from '@angular/core';
import { RouterLink } from '@angular/router';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../../../shared/icons';
import { EnabledSwitchComponent } from '../../../../shared/components/enabled-switch';
import { LocaleDatePipe } from '../../../../core/pipes/locale-date.pipe';
import { ConfirmationService } from '../../../../core/services/confirmation.service';
import { TasksApiService } from '../../../../core/services/api/tasks-api.service';
import type { TaskSchedule } from '../../../../core/models/task';
import { TaskTextPipe } from '../task-text.pipe';

@Component({
  selector: 'app-activity-planned',
  imports: [TranslatePipe, TaskTextPipe, LocaleDatePipe, RouterLink, LucideDynamicIcon, EnabledSwitchComponent],
  templateUrl: './activity-planned.html',
})
export class ActivityPlannedComponent {
  protected readonly icons = icons;
  private readonly api = inject(TasksApiService);
  private readonly confirmation = inject(ConfirmationService);
  private readonly translate = inject(TranslateService);

  readonly schedules = input.required<TaskSchedule[]>();
  readonly paused = input<boolean>(false);
  readonly changed = output<void>();

  protected readonly busy = signal<ReadonlySet<string>>(new Set());

  protected cron(s: TaskSchedule): string | null {
    return 'cron' in s.cadence ? s.cadence.cron : null;
  }

  protected interval(s: TaskSchedule): { key: string; count: number } | null {
    if (!('intervalMinutes' in s.cadence)) return null;
    const m = s.cadence.intervalMinutes;
    if (m === 1) return { key: 'activity_page.planned.every_minute', count: 1 };
    if (m === 60) return { key: 'activity_page.planned.every_hour', count: 1 };
    if (m > 60 && m % 60 === 0) return { key: 'activity_page.planned.every_hours', count: m / 60 };
    return { key: 'activity_page.planned.every_minutes', count: m };
  }

  protected duration(ms: number): { key: string; n: number } {
    const s = Math.max(1, Math.round(ms / 1000));
    return s < 90 ? { key: 'activity_page.planned.duration_s', n: s } : { key: 'activity_page.planned.duration_min', n: Math.round(s / 60) };
  }

  protected isToday(iso: string): boolean {
    return new Date(iso).toDateString() === new Date().toDateString();
  }

  protected backupOff(s: TaskSchedule): boolean {
    return s.name === 'Backup' && !s.enabled;
  }

  protected async toggle(s: TaskSchedule): Promise<void> {
    if (s.enabled && (s.name === 'Backup' || s.name === 'AcquisitionSweep')) {
      const ok = await this.confirmation.confirm({
        title: this.translate.instant('activity_page.planned.disable_title', { name: this.translate.instant(s.label.key, s.label.params) }),
        message: this.translate.instant(
          s.name === 'Backup' ? 'activity_page.planned.disable_backup_message' : 'activity_page.planned.disable_sweep_message',
        ),
        confirmLabel: this.translate.instant('activity_page.planned.disable_confirm'),
        variant: 'danger',
      });
      if (!ok) {
        this.changed.emit();
        return;
      }
    }
    await this.guard(s.name, () => this.api.setSchedule(s.name, !s.enabled));
  }

  protected run(s: TaskSchedule): Promise<void> {
    return this.guard(s.name, () => this.api.runSchedule(s.name));
  }

  private async guard(name: string, call: () => Promise<unknown>): Promise<void> {
    this.busy.update((b) => new Set(b).add(name));
    try {
      await call();
      this.changed.emit();
    } catch {
      // The global interceptor toasts the error (409 included).
    } finally {
      this.busy.update((b) => {
        const next = new Set(b);
        next.delete(name);
        return next;
      });
    }
  }
}
