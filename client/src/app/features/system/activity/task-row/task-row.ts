import { Component, computed, inject, input, output } from '@angular/core';
import { RouterLink } from '@angular/router';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { TranslatePluralPipe } from '../../../../core/pipes/translate-plural.pipe';
import { hwLabel } from '../../../../core/utils/hw-accel';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../../../shared/icons';
import { LocaleDatePipe } from '../../../../core/pipes/locale-date.pipe';
import { subjectEpisodeLine, subjectEpisodeLink, subjectMediaLink } from '../../../../shared/utils/media-subject';
import { ENDED_STATES, type TaskAction, type TaskRow } from '../../../../core/models/task';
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
  /** Only a plugin import is replayed by the server itself; a manual retry creates its own row. */
  protected readonly replayedAutomatically = computed(() => {
    const t = this.task();
    return t.retriedBy !== undefined && t.origin?.kind === 'download';
  });

  protected readonly originKey = computed(() => {
    const o = this.task().origin;
    const kind = o?.kind ?? 'system';
    return `activity_page.origin.${kind === 'manual' && !o?.userName ? 'manual_anonymous' : kind}`;
  });

  protected readonly device = computed(() => {
    const d = this.task().executor?.device;
    if (!d) return '';
    const kind = this.translate.instant(`activity_page.device.${d.kind}`);
    return d.accel ? `${kind} · ${hwLabel(d.accel)}` : kind;
  });

  protected readonly ended = computed(() => ENDED_STATES.includes(this.task().state));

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
