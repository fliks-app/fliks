import { Component, DestroyRef, computed, effect, inject, input, output, signal, untracked } from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../../../shared/icons';
import { PaginationComponent } from '../../../../shared/components/pagination/pagination';
import { LocaleDatePipe } from '../../../../core/pipes/locale-date.pipe';
import { ConfirmationService } from '../../../../core/services/confirmation.service';
import { TasksApiService } from '../../../../core/services/api/tasks-api.service';
import { ENDED_STATES, type TaskRow } from '../../../../core/models/task';
import { TaskActionsService } from '../task-actions.service';
import { TaskRowComponent } from '../task-row/task-row';
import { TvSelectDirective } from '../../../../shared/directives/tv-select.directive';

const PAGE_SIZE = 20;
const SEARCH_DEBOUNCE_MS = 300;
const CHILDREN_LIMIT = 50;

interface DayGroup {
  day: string;
  kind: 'today' | 'yesterday' | 'date';
  at: string;
  rows: TaskRow[];
}

@Component({
  selector: 'app-activity-history',
  imports: [TvSelectDirective, TranslatePipe, LocaleDatePipe, LucideDynamicIcon, PaginationComponent, TaskRowComponent],
  templateUrl: './activity-history.html',
})
export class ActivityHistoryComponent {
  protected readonly icons = icons;
  protected readonly actions = inject(TaskActionsService);
  private readonly api = inject(TasksApiService);
  private readonly confirmation = inject(ConfirmationService);
  private readonly translate = inject(TranslateService);

  readonly reloadKey = input(0);
  readonly highlightId = input<number | null>(null);
  readonly loaded = output<void>();

  protected readonly states = ENDED_STATES;
  protected readonly origins = ['scheduled', 'manual', 'download', 'library', 'playback', 'boot', 'system', 'watch'] as const;

  protected readonly rows = signal<TaskRow[]>([]);
  protected readonly total = signal(0);
  protected readonly counts = signal<Record<string, number>>({});
  protected readonly page = signal(1);
  protected readonly loading = signal(true);
  protected readonly q = signal('');
  protected readonly category = signal('');
  protected readonly state = signal('');
  protected readonly origin = signal('');
  protected readonly scheduled = signal(false);
  protected readonly expanded = signal<ReadonlySet<number>>(new Set());
  protected readonly children = signal<ReadonlyMap<number, TaskRow[]>>(new Map());

  protected readonly totalPages = computed(() => Math.max(1, Math.ceil(this.total() / PAGE_SIZE)));
  protected readonly categories = computed(() => {
    const keys = new Set(Object.keys(this.counts()));
    if (this.category()) keys.add(this.category());
    return [...keys].sort();
  });

  protected readonly groups = computed<DayGroup[]>(() => {
    const out: DayGroup[] = [];
    const today = new Date().toDateString();
    const yesterday = new Date(Date.now() - 86_400_000).toDateString();
    for (const row of this.rows()) {
      const at = row.endedAt ?? row.createdAt;
      const day = new Date(at).toDateString();
      let group = out[out.length - 1];
      if (group?.day !== day) {
        group = { day, kind: day === today ? 'today' : day === yesterday ? 'yesterday' : 'date', at, rows: [] };
        out.push(group);
      }
      group.rows.push(row);
    }
    return out;
  });

  private seq = 0;
  private timer: ReturnType<typeof setTimeout> | undefined;

  constructor() {
    effect(() => {
      this.reloadKey();
      untracked(() => void this.load());
    });
    this.actions.done.pipe(takeUntilDestroyed()).subscribe(() => void this.load());
    inject(DestroyRef).onDestroy(() => clearTimeout(this.timer));
  }

  protected onSearch(value: string) {
    this.q.set(value);
    clearTimeout(this.timer);
    this.timer = setTimeout(() => this.reset(), SEARCH_DEBOUNCE_MS);
  }

  protected setFilter(field: 'category' | 'state' | 'origin', value: string) {
    this[field].set(value);
    this.reset();
  }

  protected setScheduled(value: boolean) {
    this.scheduled.set(value);
    this.reset();
  }

  protected goTo(page: number) {
    this.page.set(page);
    void this.load();
  }

  protected toggleChildren(row: TaskRow) {
    const open = new Set(this.expanded());
    if (open.delete(row.id)) {
      this.expanded.set(open);
      return;
    }
    open.add(row.id);
    this.expanded.set(open);
    if (!this.children().has(row.id)) void this.loadChildren(row.id);
  }

  protected async clear(): Promise<void> {
    const ok = await this.confirmation.confirm({
      title: this.translate.instant('activity_page.history.clear_title'),
      message: this.translate.instant('activity_page.history.clear_message'),
      confirmLabel: this.translate.instant('activity_page.history.clear_confirm'),
      variant: 'danger',
    });
    if (!ok) return;
    await this.api.clearHistory();
    this.reset();
  }

  private reset() {
    this.page.set(1);
    void this.load();
  }

  private async load(): Promise<void> {
    const seq = ++this.seq;
    try {
      const res = await this.api.list({
        view: 'history',
        q: this.q().trim(),
        category: this.category(),
        state: this.state(),
        origin: this.origin(),
        scheduled: this.scheduled(),
        page: this.page(),
        limit: PAGE_SIZE,
      });
      if (seq !== this.seq) return;
      this.rows.set(res.data);
      this.total.set(res.total);
      this.counts.set(res.counts);
      const ids = new Set(res.data.map((r) => r.id));
      this.expanded.update((s) => new Set([...s].filter((id) => ids.has(id))));
      // The open groups keep their rows until the new ones arrive: refreshes come every second.
      const open = [...this.expanded()];
      const lists = await Promise.all(open.map((id) => this.api.children(id, 1, CHILDREN_LIMIT)));
      if (seq !== this.seq) return;
      this.children.set(new Map(open.map((id, i) => [id, lists[i].data])));
    } finally {
      if (seq === this.seq) {
        this.loading.set(false);
        this.actions.refreshed();
        this.loaded.emit();
      }
    }
  }

  private async loadChildren(id: number): Promise<void> {
    const res = await this.api.children(id, 1, CHILDREN_LIMIT);
    this.children.update((m) => new Map(m).set(id, res.data));
  }
}
