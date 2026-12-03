import { Component, ElementRef, computed, effect, inject, input, output, signal, untracked } from '@angular/core';
import { RouterLink } from '@angular/router';
import { TranslatePipe } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../../../shared/icons';
import { TranslatePluralPipe } from '../../../../core/pipes/translate-plural.pipe';
import { PaginationComponent } from '../../../../shared/components/pagination/pagination';
import type { TaskRow, TaskState } from '../../../../core/models/task';
import { TaskActionsService } from '../task-actions.service';
import { TaskRowComponent } from '../task-row/task-row';

const PAGE_SIZE = 25;

interface Group {
  state: TaskState;
  rows: TaskRow[];
}

/** Keeps the previous order of rows still present, so a list the pointer or focus rests in does not jump. */
function stable<T extends { id: number }>(previous: T[], next: T[]): T[] {
  const rank = new Map(previous.map((r, i) => [r.id, i]));
  const kept = next.filter((r) => rank.has(r.id)).sort((a, b) => rank.get(a.id)! - rank.get(b.id)!);
  return [...kept, ...next.filter((r) => !rank.has(r.id))];
}

@Component({
  selector: 'app-activity-live',
  imports: [TranslatePipe, TranslatePluralPipe, PaginationComponent, TaskRowComponent, RouterLink, LucideDynamicIcon],
  templateUrl: './activity-live.html',
})
export class ActivityLiveComponent {
  protected readonly icons = icons;
  protected readonly actions = inject(TaskActionsService);
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);

  readonly rows = input.required<TaskRow[]>();
  readonly total = input(0);
  readonly counts = input<Record<string, number>>({});
  readonly category = input('');
  readonly flat = input(false);
  readonly page = input(1);
  readonly paused = input(false);
  readonly highlightId = input<number | null>(null);

  readonly categoryChange = output<string>();
  readonly flatChange = output<boolean>();
  readonly pageChange = output<number>();
  readonly openChildren = output<TaskRow>();

  /** True while the pointer or the focus is inside the list. */
  private readonly resting = signal(false);
  private readonly shown = signal<TaskRow[]>([]);
  private scrolled: number | null = null;

  protected readonly categories = computed(() => Object.entries(this.counts()).filter(([, n]) => n > 0).map(([key]) => key));
  protected readonly totalPages = computed(() => Math.max(1, Math.ceil(this.total() / PAGE_SIZE)));

  protected readonly groups = computed<Group[]>(() => {
    const out: Group[] = [];
    for (const row of this.shown()) {
      const last = out[out.length - 1];
      if (last && last.state === row.state) last.rows.push(row);
      else out.push({ state: row.state, rows: [row] });
    }
    return out;
  });

  constructor() {
    effect(() => {
      const next = this.rows();
      untracked(() => {
        const prev = this.shown();
        this.shown.set(this.resting() ? this.reorder(prev, next) : next);
      });
    });
    effect(() => {
      const id = this.highlightId();
      if (id === null) this.scrolled = null;
      if (id === null || id === this.scrolled || this.shown().length === 0) return;
      this.scrolled = id;
      setTimeout(() => this.host.nativeElement.querySelector(`[data-task-id="${id}"]`)?.scrollIntoView({ block: 'center', behavior: 'smooth' }));
    });
  }

  protected rest(on: boolean) {
    this.resting.set(on);
  }

  protected done(row: TaskRow): number {
    return Math.max(0, row.childCount - row.activeDescendants - row.failedDescendants);
  }

  protected hidden(row: TaskRow): number {
    return Math.max(0, row.activeDescendants + row.failedDescendants - (row.children?.length ?? 0));
  }

  private reorder(prev: TaskRow[], next: TaskRow[]): TaskRow[] {
    const prevById = new Map(prev.map((r) => [r.id, r]));
    return stable(prev, next).map((row) => {
      const before = prevById.get(row.id);
      return before?.children && row.children ? { ...row, children: stable(before.children, row.children) } : row;
    });
  }
}
