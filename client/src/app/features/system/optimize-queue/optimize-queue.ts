import { DatePipe } from '@angular/common';
import {
  Component,
  DestroyRef,
  OnInit,
  computed,
  effect,
  inject,
  signal,
  untracked,
} from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { ErrorBadgeComponent } from '../../../shared/components/error-badge';
import { RouterLink } from '@angular/router';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { TranslatePluralPipe, translatePlural } from '../../../core/pipes/translate-plural.pipe';
import { LibrariesApiService, Library } from '../../../core/services/api/libraries-api.service';
import { OptimizeService } from '../../../core/services/api/optimize.service';
import { ConfirmationService } from '../../../core/services/confirmation.service';
import { ServerVersionService, SERVER_SINCE } from '../../../core/services/server-version.service';
import { SseService } from '../../../core/services/sse.service';
import { ToastService } from '../../../core/services/toast.service';
import {
  LEVELS,
  type EncodeRow,
  type JobState,
  type OptimizeJob,
  type OptimizeWorker,
  type PauseReason,
  type WorkerToken,
  type QueueStatus,
  errorClassKey,
  errorMessage,
  jobDevice,
  jobTitle,
  savedBytes,
} from '../../../core/models/optimize';
import { mediaDetailLink } from '../../../core/media-kinds';
import { TvSelectDirective } from '../../../shared/directives/tv-select.directive';
import { formatBytes } from '../../../core/utils/format-bytes';
import { formatRelativeTime } from '../../../core/utils/relative-time';
import { TaskTextPipe } from '../activity/task-text.pipe';
import { formatEta } from '../../../shared/utils/download-format';
import { ModalComponent } from '../../../shared/components/modal';
import { OptimizeJobInfoComponent } from './job-info/job-info';

export type QueueTab = 'active' | 'failures' | 'finished' | 'encodes';

/** Job states each tab lists; the API filters one state per call. */
const TAB_STATES: Record<QueueTab, JobState[]> = {
  active: ['leased', 'staged', 'committing', 'queued'],
  failures: ['failed', 'skipped'],
  finished: ['done'],
  encodes: [],
};
const ENCODES_PAGE = 50;
const RUNNING: JobState[] = ['leased', 'staged', 'committing'];
const RELOAD_DEBOUNCE_MS = 400;
/** Worker liveness only changes by silence: nothing else tells the page. */
const WORKERS_REFRESH_MS = 30_000;

export interface DeviceRow {
  key: string;
  title: string;
  /** Worker name; null for the server's own engine. */
  worker: string | null;
  /** Instance id, for a tooltip. */
  instance: string | null;
  /** A token whose worker has not said hello since the server started. */
  token: boolean;
  maxJobs: number;
  running: number;
  /** Leased on the device but run elsewhere: waiting for a CPU place. */
  waiting: number;
  /** No job of the device progresses: each yields its slot or waits for one. */
  paused: boolean;
  offline: boolean;
  /** The worker could not open a file and takes no job until it restarts. */
  blocked: boolean;
  needsUpdate: boolean;
  /** Relative last contact, for an offline worker. */
  seen: string;
  status: 'offline' | 'blocked' | 'needs_update' | 'paused' | 'busy' | 'free';
  /** Why the device takes no new job now, when the server says. */
  reason: PauseReason | null;
}

@Component({
  selector: 'app-optimize-queue',
  imports: [
    DatePipe,
    RouterLink,
    TranslatePipe,
    TranslatePluralPipe,
    TaskTextPipe,
    ErrorBadgeComponent,
    ModalComponent,
    OptimizeJobInfoComponent,
    TvSelectDirective,
  ],
  templateUrl: './optimize-queue.html',
})
export class OptimizeQueueComponent implements OnInit {
  private readonly api = inject(OptimizeService);
  private readonly libraries = inject(LibrariesApiService);
  private readonly sse = inject(SseService);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);
  private readonly confirmation = inject(ConfirmationService);
  private readonly destroyRef = inject(DestroyRef);

  /** An older server has no encodes routes: its finished and failures tabs read the jobs. */
  readonly tabs: QueueTab[] = inject(ServerVersionService).supports(SERVER_SINCE.optimizeEncodes)
    ? ['active', 'encodes']
    : ['active', 'failures', 'finished'];
  readonly levels = LEVELS;
  readonly formatBytes = formatBytes;
  readonly jobDevice = jobDevice;
  readonly jobTitle = jobTitle;
  readonly savedBytes = savedBytes;
  readonly eta = (s: number | null) => (s == null ? '-' : formatEta(Math.round(s)));

  readonly tab = signal<QueueTab>('active');
  readonly libraryId = signal<number | null>(null);
  readonly libraryList = signal<Library[]>([]);
  readonly status = signal<QueueStatus | null>(null);
  readonly workers = signal<OptimizeWorker[]>([]);
  readonly tokens = signal<WorkerToken[]>([]);
  readonly jobs = signal<OptimizeJob[]>([]);
  readonly loading = signal(true);
  readonly busy = signal(false);
  /** The job whose details are open. */
  readonly info = signal<OptimizeJob | EncodeRow | null>(null);
  readonly encodes = signal<EncodeRow[]>([]);
  readonly encodesTotal = signal(0);
  /** Waiting jobs ticked for a batch action, in the order they were ticked. */
  readonly selected = signal<number[]>([]);

  readonly running = computed(() => this.jobs().filter((j) => RUNNING.includes(j.state)));
  readonly waiting = computed(() => this.jobs().filter((j) => j.state === 'queued'));
  readonly counts = computed(() => this.status()?.counts ?? {});
  readonly runningCount = computed(() => RUNNING.reduce((n, s) => n + (this.counts()[s] ?? 0), 0));
  readonly state = computed<'suspended_global' | 'paused' | 'closed' | 'no_worker' | 'running'>(() => {
    const s = this.status();
    if (!s) return 'running';
    if (s.globalPause) return 'suspended_global';
    if (s.paused) return 'paused';
    if (!s.open) return 'closed';
    return s.noWorker ? 'no_worker' : 'running';
  });

  readonly devices = computed<DeviceRow[]>(() =>
    [...this.workerRows(), ...this.tokenRows()],
  );

  private readonly workerRows = computed<DeviceRow[]>(() =>
    this.workers().flatMap((w) => {
      const lang = this.translate.currentLang() || 'en';
      const offline = w.online === false;
      const row = (id: string, name: string | undefined, maxJobs: number): DeviceRow => {
        const l = w.load?.[id];
        const running = l?.running ?? 0;
        const paused = running > 0 && (l?.paused ?? 0) >= running;
        const busy = running > 0 || (l?.leased ?? 0) > 0;
        const reason =
          w.notReady?.[id]?.reason ??
          (paused
            ? (this.jobs().find((j) => j.workerId === w.instance && jobDevice(j) === id && j.pauseReason)?.pauseReason ?? null)
            : null);
        const status = offline
          ? 'offline'
          : w.blocked
            ? 'blocked'
            : w.needsUpdate
              ? 'needs_update'
              : paused
                ? 'paused'
                : busy
                  ? 'busy'
                  : 'free';
        return {
          key: `${w.instance}/${id}`,
          title: name ?? id,
          worker: w.name ?? null,
          instance: w.instance,
          token: false,
          maxJobs,
          running,
          waiting: Math.max(0, (l?.leased ?? 0) - running),
          paused,
          offline,
          blocked: w.blocked,
          needsUpdate: !!w.needsUpdate,
          seen: formatRelativeTime(w.lastSeenAt, lang),
          status,
          reason: offline || w.blocked || w.needsUpdate ? null : reason,
        };
      };
      return w.devices.map((d) => row(d.id, d.name, w.maxJobs[d.id] ?? d.maxJobs));
    }),
  );

  /** Enabled job tokens with no worker row: known but not connected. */
  private readonly tokenRows = computed<DeviceRow[]>(() => {
    const lang = this.translate.currentLang() || 'en';
    const seen = new Set(this.workers().map((w) => w.tokenId));
    return this.tokens()
      .filter((t) => t.enabled && t.role !== 'playback' && !seen.has(t.id))
      .map((t) => ({
        key: `t${t.id}`,
        title: t.name,
        worker: t.name,
        instance: null,
        token: true,
        maxJobs: 0,
        running: 0,
        waiting: 0,
        paused: false,
        offline: true,
        blocked: false,
        needsUpdate: false,
        seen: formatRelativeTime(t.lastSeenAt, lang),
        status: 'offline' as const,
        reason: null,
      }));
  });

  readonly errorText = (e: NonNullable<OptimizeJob['error']>) => errorMessage(e, this.translate);

  /** Class label of a job's error, else the raw class. */
  errorLabel(j: Pick<OptimizeJob, 'error'>): string {
    const c = j.error?.class ?? '';
    const key = this.errorClass(c);
    return key ? this.translate.instant(key) : c;
  }

  readonly errorClass = errorClassKey;

  /** Class label, message and stderr tail, one per line, for the error badge. */
  errorDetails(j: Pick<OptimizeJob, 'error'>): string | null {
    const e = j.error;
    if (!e) return null;
    const c = e.class ? this.errorClass(e.class) : null;
    const lines = [c ? this.translate.instant(c) : e.class, errorMessage(e, this.translate), e.stderr];
    return lines.filter((l) => !!l).join('\n') || null;
  }

  private reloadTimer: ReturnType<typeof setTimeout> | null = null;
  private workersTimer: ReturnType<typeof setTimeout> | null = null;
  /** Bumped per fetch: a late answer of a previous tab or filter is dropped. */
  private seq = 0;

  constructor() {
    effect(() => {
      this.tab();
      this.libraryId();
      untracked(() => {
        this.selected.set([]);
        this.jobs.set([]);
        this.encodes.set([]);
        this.loading.set(true);
        void this.loadJobs();
      });
    });
    this.sse.optimizeEvents.pipe(takeUntilDestroyed()).subscribe((e) => {
      if (e.type === 'optimize.job_progress') {
        const id = Number(e['jobId']);
        const paused = e['paused'] === true;
        const pauseReason = e['pauseReason'] as PauseReason | undefined;
        const stage = e['stage'] as 'upload' | undefined;
        const uploaded = e['uploaded'] as number | undefined;
        if (this.jobs().some((j) => j.id === id && (j.paused !== paused || j.pauseReason !== pauseReason))) this.scheduleWorkers();
        this.jobs.update((l) =>
          l.map((j) =>
            j.id === id
              ? {
                  ...j,
                  progress: Number(e['progress']),
                  paused,
                  pauseReason,
                  stage,
                  uploaded,
                  runsOn: (e['runsOn'] as string | null | undefined) ?? null,
                }
              : j,
          ),
        );
      } else {
        this.scheduleReload();
      }
    });
    const poll = setInterval(() => void this.loadStatus(), WORKERS_REFRESH_MS);
    this.destroyRef.onDestroy(() => {
      clearInterval(poll);
      if (this.reloadTimer) clearTimeout(this.reloadTimer);
      if (this.workersTimer) clearTimeout(this.workersTimer);
    });
  }

  ngOnInit() {
    void this.libraries
      .list()
      .then((l) => this.libraryList.set(l))
      .catch(() => undefined);
    void this.loadStatus();
  }

  private scheduleReload() {
    if (this.reloadTimer) return;
    this.reloadTimer = setTimeout(() => {
      this.reloadTimer = null;
      void this.loadStatus();
      void this.loadJobs();
    }, RELOAD_DEBOUNCE_MS);
  }

  private scheduleWorkers() {
    if (this.workersTimer) return;
    this.workersTimer = setTimeout(() => {
      this.workersTimer = null;
      void this.api.workers().then((w) => this.workers.set(w), () => undefined);
    }, RELOAD_DEBOUNCE_MS);
  }

  private async loadStatus() {
    try {
      const [status, workers, tokens] = await Promise.all([
        this.api.queueStatus(),
        this.api.workers(),
        this.api.workerTokens().catch(() => []),
      ]);
      this.status.set(status);
      this.workers.set(workers);
      this.tokens.set(tokens);
    } catch {
      // The global interceptor toasts the reason.
    }
  }

  private async loadJobs() {
    const seq = ++this.seq;
    const libraryId = this.libraryId();
    try {
      if (this.tab() === 'encodes') {
        const r = await this.api.encodes(1, Math.max(ENCODES_PAGE, this.encodes().length));
        if (seq !== this.seq) return;
        this.encodes.set(r.data);
        this.encodesTotal.set(r.total);
        return;
      }
      const lists = await Promise.all(
        TAB_STATES[this.tab()].map((state) => this.api.jobs({ state, libraryId, limit: 200 })),
      );
      if (seq !== this.seq) return;
      this.jobs.set(lists.flat());
      this.selected.update((ids) => ids.filter((id) => lists.flat().some((j) => j.id === id)));
    } catch {
      // Keeps the last list; the interceptor toasts.
    } finally {
      if (seq === this.seq) this.loading.set(false);
    }
  }

  async moreEncodes() {
    const seq = this.seq;
    this.busy.set(true);
    try {
      const page = Math.floor(this.encodes().length / ENCODES_PAGE) + 1;
      const r = await this.api.encodes(page, ENCODES_PAGE);
      if (seq === this.seq) {
        this.encodes.update((l) => [...l, ...r.data]);
        this.encodesTotal.set(r.total);
      }
    } catch {
      // The global interceptor toasts the reason.
    } finally {
      this.busy.set(false);
    }
  }

  async restoreEncode(e: EncodeRow) {
    const ok = await this.confirmation.confirm({
      title: this.translate.instant('common.confirm'),
      message: this.translate.instant('optimize.queue.confirm_restore', { title: jobTitle(e) }),
      confirmLabel: this.translate.instant('optimize.queue.restore'),
      cancelLabel: this.translate.instant('common.cancel'),
      variant: 'danger',
    });
    if (ok) await this.act(() => this.api.restoreEncode(e.id), 'optimize.queue.restored');
  }

  setLibrary(v: string) {
    this.libraryId.set(v === '' ? null : Number(v));
  }

  async togglePause() {
    this.busy.set(true);
    try {
      await (this.status()?.paused ? this.api.resume() : this.api.pause());
      await this.loadStatus();
    } catch {
      // The global interceptor toasts the reason.
    } finally {
      this.busy.set(false);
    }
  }

  toggle(id: number) {
    this.selected.update((ids) => (ids.includes(id) ? ids.filter((i) => i !== id) : [...ids, id]));
  }

  toggleAll() {
    this.selected.set(
      this.selected().length === this.waiting().length ? [] : this.waiting().map((j) => j.id),
    );
  }

  /** Runs a queue action, then refreshes; a refused one is toasted by the interceptor. */
  private async act(fn: () => Promise<unknown>, done?: string) {
    this.busy.set(true);
    try {
      await fn();
      if (done) this.toast.success(this.translate.instant(done));
    } catch {
      // The global interceptor toasts the reason.
    } finally {
      this.busy.set(false);
      await Promise.all([this.loadStatus(), this.loadJobs()]);
    }
  }

  moveToFront() {
    const ids = this.waiting()
      .map((j) => j.id)
      .filter((id) => this.selected().includes(id));
    return this.act(async () => {
      await this.api.prioritize(ids);
      this.selected.set([]);
    });
  }

  async cancelSelected() {
    const ids = this.selected();
    if (!(await this.confirmCancel(ids.length))) return;
    await this.act(async () => {
      await this.api.cancelMany(ids);
      this.selected.set([]);
    });
  }

  async cancelOne(j: OptimizeJob) {
    if (!(await this.confirmCancel(1))) return;
    await this.act(() => this.api.cancel(j.id));
  }

  private confirmCancel(count: number) {
    return this.confirmation.confirm({
      title: this.translate.instant('optimize.queue.cancel_title'),
      message: translatePlural(this.translate, 'optimize.queue.confirm_cancel', count),
      confirmLabel: this.translate.instant('optimize.queue.cancel_confirm'),
      cancelLabel: this.translate.instant('optimize.queue.cancel_keep'),
      variant: 'danger',
    });
  }

  retry(j: OptimizeJob | EncodeRow) {
    const id = 'outcome' in j ? j.jobId : j.id;
    return id == null ? undefined : this.act(() => this.api.retry(id), 'optimize.queue.retried');
  }

  async restore(j: OptimizeJob) {
    const ok = await this.confirmation.confirm({
      title: this.translate.instant('common.confirm'),
      message: this.translate.instant('optimize.queue.confirm_restore', { title: jobTitle(j) }),
      confirmLabel: this.translate.instant('optimize.queue.restore'),
      cancelLabel: this.translate.instant('common.cancel'),
      variant: 'danger',
    });
    if (ok) await this.act(() => this.api.restore(j.id), 'optimize.queue.restored');
  }

  mediaLink(j: Pick<OptimizeJob, 'mediaId' | 'mediaType'>): string[] | null {
    return j.mediaId != null && j.mediaType ? mediaDetailLink(j.mediaType, j.mediaId) : null;
  }

  /** Badge of a running job; none while it simply progresses. */
  /** Text key of why a running job is paused, null when it is not or the server gave no reason. */
  pauseKey(j: Pick<OptimizeJob, 'paused' | 'pauseReason'>): string | null {
    return j.paused && j.pauseReason ? `tasks.pause_reason.${j.pauseReason}` : null;
  }

  stateKey(j: OptimizeJob): string | null {
    if (j.state !== 'leased') return j.state;
    return j.paused ? 'paused' : null;
  }
}
