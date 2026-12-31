import { Component, DestroyRef, computed, effect, inject, signal, untracked, viewChild } from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';
import { TranslatePipe } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../../shared/icons';
import { SERVER_SINCE, ServerVersionService } from '../../../core/services/server-version.service';
import { SseService } from '../../../core/services/sse.service';
import { TasksApiService } from '../../../core/services/api/tasks-api.service';
import { readStored, writeStored } from '../../../core/utils/local-flag';
import { armPageSlide } from '../../../shared/utils/page-slide';
import { DropdownMenuComponent } from '../../../shared/components/dropdown-menu';
import { LocaleDatePipe } from '../../../core/pipes/locale-date.pipe';
import {
  ACTIVE_STATES, type TaskOnDemand, type TaskPause, type TaskRow, type TaskSchedule, type TaskSummary,
} from '../../../core/models/task';
import { TaskActionsService } from './task-actions.service';
import { TaskRowComponent } from './task-row/task-row';
import { TranslatePluralPipe } from '../../../core/pipes/translate-plural.pipe';
import { TaskTextPipe } from './task-text.pipe';
import { TaskChildrenDialogComponent } from './children-dialog/task-children-dialog';
import { ActivityLiveComponent } from './live/activity-live';
import { ActivityPlannedComponent } from './planned/activity-planned';
import { ActivityHistoryComponent } from './history/activity-history';

type Tab = 'live' | 'planned' | 'history';
const TABS: readonly Tab[] = ['live', 'planned', 'history'];
const VISIT_KEY = 'fliks.activity.lastVisit';
/** `task.changed` pings arrive every 250 ms while work runs: one refresh a second is enough. */
const REFRESH_MS = 1000;

interface PauseChoice {
  key: string;
  until: () => string | undefined;
}

const PAUSE_CHOICES: readonly PauseChoice[] = [
  { key: 'activity_page.pause_choice.manual', until: () => undefined },
  { key: 'activity_page.pause_choice.hour', until: () => new Date(Date.now() + 3_600_000).toISOString() },
  { key: 'activity_page.pause_choice.four_hours', until: () => new Date(Date.now() + 4 * 3_600_000).toISOString() },
  {
    key: 'activity_page.pause_choice.tomorrow',
    until: () => {
      const d = new Date();
      d.setDate(d.getDate() + 1);
      d.setHours(8, 0, 0, 0);
      return d.toISOString();
    },
  },
];

@Component({
  selector: 'app-activity-page',
  imports: [
    TranslatePipe, TranslatePluralPipe, TaskTextPipe, LocaleDatePipe, RouterLink, LucideDynamicIcon, DropdownMenuComponent,
    TaskRowComponent, ActivityLiveComponent, ActivityPlannedComponent, ActivityHistoryComponent, TaskChildrenDialogComponent,
  ],
  templateUrl: './activity-page.html',
})
export class ActivityPageComponent {
  protected readonly icons = icons;
  protected readonly armPageSlide = armPageSlide;
  protected readonly pauseChoices = PAUSE_CHOICES;
  protected readonly actions = inject(TaskActionsService);

  private readonly versions = inject(ServerVersionService);
  protected readonly optimizes = computed(() => this.versions.supports(SERVER_SINCE.optimize));

  private readonly api = inject(TasksApiService);
  private readonly sse = inject(SseService);
  private readonly route = inject(ActivatedRoute);
  private readonly router = inject(Router);
  private readonly destroyRef = inject(DestroyRef);

  private readonly dialog = viewChild(TaskChildrenDialogComponent);

  protected readonly tab = signal<Tab>('live');
  protected readonly highlightId = signal<number | null>(null);
  protected readonly loading = signal(true);
  protected readonly rows = signal<TaskRow[]>([]);
  protected readonly total = signal(0);
  protected readonly counts = signal<Record<string, number>>({});
  protected readonly pause = signal<TaskPause | null>(null);
  protected readonly schedules = signal<TaskSchedule[]>([]);
  protected readonly onDemand = signal<TaskOnDemand[]>([]);
  protected readonly summary = signal<TaskSummary | null>(null);
  protected readonly category = signal('');
  protected readonly flat = signal(false);
  protected readonly page = signal(1);
  protected readonly historyTick = signal(0);
  protected readonly pausing = signal(false);
  protected readonly running = signal<string | null>(null);

  protected readonly paused = computed(() => this.pause()?.active ?? false);
  protected readonly plannedFailing = computed(() => this.schedules().some((s) => s.lastRun?.state === 'failed'));
  protected readonly failuresSince = computed(() => this.summary()?.failuresSince ?? 0);
  protected readonly tabs = TABS;

  private lastVisit = readStored(VISIT_KEY);
  private timer: ReturnType<typeof setTimeout> | null = null;
  private refreshing = false;
  private queued = false;
  private destroyed = false;

  constructor() {
    this.route.queryParamMap.pipe(takeUntilDestroyed()).subscribe((q) => {
      const tab = q.get('tab');
      if (tab && (TABS as readonly string[]).includes(tab)) this.tab.set(tab as Tab);
      const id = Number(q.get('task'));
      if (id) void this.follow(id);
      else this.highlightId.set(null);
    });
    this.sse.on('task.changed').pipe(takeUntilDestroyed()).subscribe(() => this.schedule());
    this.actions.done.pipe(takeUntilDestroyed()).subscribe(() => void this.reload());
    void this.reload();
    // A new connection id says the stream we were on is gone: what we show may be stale.
    let seen = this.sse.connectionId();
    effect(() => {
      const id = this.sse.connectionId();
      if (!id || id === seen) return;
      seen = id;
      untracked(() => void this.reload());
    });
    this.destroyRef.onDestroy(() => {
      this.destroyed = true;
      if (this.timer) clearTimeout(this.timer);
    });
  }

  protected selectTab(tab: Tab) {
    void this.router.navigate([], { queryParams: { tab, task: null }, queryParamsHandling: 'merge', replaceUrl: true });
    this.tab.set(tab);
  }

  protected setCategory(category: string) {
    this.category.set(category);
    this.page.set(1);
    void this.loadLive();
  }

  protected setFlat(flat: boolean) {
    this.flat.set(flat);
    this.page.set(1);
    void this.loadLive();
  }

  protected setPage(page: number) {
    this.page.set(page);
    void this.loadLive();
  }

  protected onHistoryLoaded() {
    if (this.tab() !== 'history') return;
    const now = new Date().toISOString();
    this.lastVisit = now;
    writeStored(VISIT_KEY, now);
    void this.loadSummary();
  }

  protected openChildren(task: TaskRow) {
    this.dialog()?.open(task);
  }

  protected async startPause(choice: PauseChoice) {
    this.pausing.set(true);
    try {
      await this.api.pauseAll(choice.until());
      await this.reload();
    } finally {
      this.pausing.set(false);
    }
  }

  protected async resumeAll() {
    this.pausing.set(true);
    try {
      await this.api.resumeAll();
      await this.reload();
    } finally {
      this.pausing.set(false);
    }
  }

  protected async runOnDemand(job: TaskOnDemand) {
    this.running.set(job.name);
    try {
      await this.api.runOnDemand(job.name);
      await this.reload();
    } finally {
      this.running.set(null);
    }
  }

  protected seeTask(id: number) {
    void this.router.navigate([], { queryParams: { tab: 'live', task: id }, queryParamsHandling: 'merge' });
  }

  protected reload(): Promise<void> {
    this.historyTick.update((n) => n + 1);
    return Promise.all([this.loadLive(), this.loadSide()]).then(() => undefined);
  }

  /** At most one refresh at a time and one a second; pings that arrive meanwhile collapse into one more. */
  private schedule() {
    if (this.refreshing) {
      this.queued = true;
      return;
    }
    this.refreshing = true;
    void this.reload().finally(() => {
      if (this.destroyed) return;
      this.timer = setTimeout(() => {
        this.timer = null;
        this.refreshing = false;
        if (this.queued) {
          this.queued = false;
          this.schedule();
        }
      }, REFRESH_MS);
    });
  }

  private async loadLive(): Promise<void> {
    try {
      const res = await this.api.list({
        view: this.flat() ? 'flat' : 'live',
        category: this.category(),
        // Optimization has its own queue page, linked from the category chips.
        exclude: 'optimize',
        page: this.page(),
        limit: 25,
      });
      if (res.data.length === 0 && this.page() > 1) {
        this.page.set(1);
        return this.loadLive();
      }
      this.rows.set(res.data);
      this.total.set(res.total);
      this.counts.set(res.counts);
      this.pause.set(res.paused);
      this.actions.refreshed();
    } catch {
      // the global interceptor shows the error
    } finally {
      this.loading.set(false);
    }
  }

  private async loadSide() {
    await Promise.all([this.loadSummary(), this.loadSchedules()]);
  }

  private async loadSummary() {
    try {
      this.summary.set(await this.api.summary(this.lastVisit));
    } catch {
      // the global interceptor shows the error
    }
  }

  private async loadSchedules() {
    try {
      const [schedules, onDemand] = await Promise.all([this.api.schedules(), this.api.onDemand()]);
      this.schedules.set(schedules);
      this.onDemand.set(onDemand);
    } catch {
      // the global interceptor shows the error
    }
  }

  /** Deep link: the tab follows the root, live while it is active, history once it ended. */
  private async follow(id: number) {
    try {
      const task = await this.api.get(id);
      const root = task.rootId === task.id ? task : await this.api.get(task.rootId);
      this.highlightId.set(root.id);
      const active = ACTIVE_STATES.includes(root.state);
      this.tab.set(active ? 'live' : 'history');
    } catch {
      this.highlightId.set(null);
    }
  }
}
