import { Component, computed, inject, input, output } from '@angular/core';
import { RouterLink } from '@angular/router';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { TranslatePluralPipe } from '../../../../core/pipes/translate-plural.pipe';
import { hwLabel } from '../../../../core/utils/hw-accel';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../../../shared/icons';
import { LocaleDatePipe } from '../../../../core/pipes/locale-date.pipe';
import { subjectEpisodeLine, subjectEpisodeLink, subjectMediaLink } from '../../../../shared/utils/media-subject';
import type { TaskAction, TaskRow } from '../../../../core/models/task';
import { TaskTextPipe } from '../task-text.pipe';

export interface TaskActionEvent {
  task: TaskRow;
  action: TaskAction;
}

/** One task line: name, origin (roots), media, progress or wait reason, actions. Children render the same line, indented. */
@Component({
  selector: 'app-task-row',
  imports: [TranslatePipe, TranslatePluralPipe, TaskTextPipe, LocaleDatePipe, RouterLink, LucideDynamicIcon],
  templateUrl: './task-row.html',
})
export class TaskRowComponent {
  protected readonly icons = icons;
  protected readonly episodeLine = subjectEpisodeLine;
  protected readonly mediaLink = subjectMediaLink;
  protected readonly episodeLink = subjectEpisodeLink;

  private readonly translate = inject(TranslateService);

  readonly task = input.required<TaskRow>();
  /** A child on its parent's title shows only what differs. */
  readonly parent = input<TaskRow | null>(null);
  readonly busy = input(false);
  readonly highlighted = input(false);

  readonly act = output<TaskActionEvent>();
  readonly showFailures = output<TaskRow>();

  protected readonly isRoot = computed(() => this.task().parentId === undefined);

  protected readonly percent = computed(() => {
    const p = this.task().progress;
    return p?.total ? Math.min(100, Math.round((p.current / p.total) * 100)) : null;
  });

  /** The media title is hidden when the parent already shows the same one. */
  protected readonly sameTitle = computed(() => {
    const s = this.task().subject;
    const p = this.parent()?.subject;
    return !!s && !!p && s.title === p.title && s.mediaId === p.mediaId;
  });

  protected readonly originFolder = computed(() => String(this.task().origin?.ref?.['path'] ?? ''));
  protected readonly originKey = computed(() => `activity_page.origin.${this.task().origin?.kind ?? 'system'}`);

  /** A root whose own work is done and whose remaining children all wait for the pause to end. */
  protected readonly finalisingHeld = computed(() => {
    const t = this.task();
    const kids = t.children ?? [];
    return this.isRoot() && t.state === 'running' && t.activeDescendants > 0 && (this.percent() ?? 100) === 100
      && kids.length > 0 && kids.every((c) => c.held || c.state === 'failed') && kids.some((c) => c.held);
  });

  protected readonly device = computed(() => {
    const d = this.task().executor?.device;
    if (!d) return '';
    const kind = this.translate.instant(`activity_page.device.${d.kind}`);
    return d.accel ? `${kind} · ${hwLabel(d.accel)}` : kind;
  });

  protected readonly ended = computed(() => ['done', 'failed', 'cancelled', 'skipped'].includes(this.task().state));

  protected readonly failedBadge = computed(() => this.task().state === 'failed');

  /** The time the line shows: when it started, or when it was created while it waits. */
  protected readonly since = computed(() => {
    const t = this.task();
    return t.startedAt && !this.ended() ? { at: t.startedAt, created: false } : { at: t.createdAt, created: true };
  });

  protected isToday(iso: string): boolean {
    return new Date(iso).toDateString() === new Date().toDateString();
  }

  protected unitLabel(unit: string): string {
    const key = `activity_page.unit.${unit}`;
    const label = this.translate.instant(key);
    return label === key ? unit : label;
  }

  protected emit(action: TaskAction) {
    this.act.emit({ task: this.task(), action });
  }
}
