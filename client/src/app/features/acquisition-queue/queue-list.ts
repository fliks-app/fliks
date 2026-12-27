import { NgTemplateOutlet } from '@angular/common';
import { Component, computed, effect, inject, input, signal, untracked } from '@angular/core';
import { HttpClient, HttpErrorResponse } from '@angular/common/http';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { Router } from '@angular/router';
import { LucideDynamicIcon } from '@lucide/angular';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { firstValueFrom, merge } from 'rxjs';
import { AcquisitionActionsService, type AcquisitionActionContext } from '../../core/acquisition/acquisition-actions.service';
import { AcquisitionFormatService } from '../../core/acquisition/acquisition-format';
import { AcquisitionModalsService } from '../../core/acquisition/acquisition-modals.service';
import { isMediaKind, mediaDetailLink } from '../../core/media-kinds';
import { ResolveUrlPipe } from '../../core/pipes/resolve-url.pipe';
import { AppResumeService } from '../../core/services/app-resume.service';
import { AcquisitionApiService, type AcquisitionQueueRow } from '../../core/services/api/acquisition-api.service';
import { ConfirmationService } from '../../core/services/confirmation.service';
import { SseService } from '../../core/services/sse.service';
import { AcquisitionModalsComponent } from '../../shared/components/acquisition-modals/acquisition-modals';
import { PopoverMenuComponent } from '../../shared/components/popover-menu';
import { TransferFactsComponent } from '../../shared/components/transfer-facts/transfer-facts';
import { icons } from '../../shared/icons';
import { QUEUE_URL, STATE_LABELS } from './acquisition-queue.config';

export interface QueueRow extends AcquisitionQueueRow {
  mediaId: number;
  mediaType: string;
  title: string;
  posterUrl?: string | null;
  progress: number;
  bytesPerSecond: number | null;
  eta: number | null;
}

const ATTENTION = ['stalled', 'import_failed'];
const ACTIVE = ['active', 'importing'];
const TONE: Record<string, { text: string; bar: string }> = {
  active: { text: 'text-info', bar: 'progress-info' },
  importing: { text: 'text-primary', bar: 'progress-primary' },
  stalled: { text: 'text-warning', bar: 'progress-warning' },
  import_failed: { text: 'text-error', bar: 'progress-error' },
};
const IDLE_TONE = { text: 'text-base-content/60', bar: '' };
const BLOCKLIST_KEY = 'confirmToggle.acquisition_queue.remove_blocklist';

/** The open transfers of every provider, what needs a hand first, then what moves, then what waits. */
@Component({
  selector: 'app-queue-list',
  imports: [NgTemplateOutlet, TranslatePipe, LucideDynamicIcon, ResolveUrlPipe, PopoverMenuComponent, AcquisitionModalsComponent, TransferFactsComponent],
  templateUrl: './queue-list.html',
})
export class QueueListComponent {
  protected readonly icons = icons;
  protected readonly stateLabels = STATE_LABELS;

  private readonly http = inject(HttpClient);
  private readonly sse = inject(SseService);
  private readonly router = inject(Router);
  private readonly api = inject(AcquisitionApiService);
  private readonly actions = inject(AcquisitionActionsService);
  private readonly modals = inject(AcquisitionModalsService);
  private readonly confirmation = inject(ConfirmationService);
  private readonly translate = inject(TranslateService);
  private readonly fmt = inject(AcquisitionFormatService);

  /** Narrows the list to one title. */
  readonly mediaId = input<string | null>(null);

  protected readonly rows = signal<QueueRow[]>([]);
  protected readonly loading = signal(true);
  protected readonly failed = signal(false);
  protected readonly busy = signal<ReadonlySet<number>>(new Set());

  protected readonly attention = computed(() => this.rows().filter((r) => ATTENTION.includes(r.state)));
  protected readonly moving = computed(() => this.rows().filter((r) => ACTIVE.includes(r.state)));
  protected readonly waiting = computed(() => this.rows().filter((r) => !ATTENTION.includes(r.state) && !ACTIVE.includes(r.state)));
  protected readonly totalSpeed = computed(() => this.moving().reduce((n, r) => n + (r.bytesPerSecond ?? 0), 0));

  private readonly menuId = signal<number | null>(null);
  /** The open menu's row as the list has it: the menu closes with its row. */
  protected readonly menuRow = computed(() => this.rows().find((r) => r.id === this.menuId()) ?? null);
  private loadSeq = 0;
  protected readonly menuAnchor = signal<HTMLElement | null>(null);

  constructor() {
    effect(() => {
      this.mediaId();
      untracked(() => void this.load());
    });
    // Events missed while away or offline are not replayed: `resume$` stands for them.
    merge(this.sse.on('queue.updated'), inject(AppResumeService).resume$)
      .pipe(takeUntilDestroyed())
      .subscribe(() => void this.load());
    // A provider's report patches rows in place; one without rows (many changes) reloads.
    this.sse.queueEvents.pipe(takeUntilDestroyed()).subscribe((e) => {
      const patch = (e['payload'] as { rows?: unknown } | undefined)?.rows;
      if (!Array.isArray(patch)) return void this.load();
      const byId = new Map((patch as QueueRow[]).map((r) => [r.id, r]));
      this.rows.update((rows) => rows.map((r) => byId.get(r.id) ?? r));
    });
  }

  private async load(): Promise<void> {
    // Only the newest answer may write: an older one can still list a row closed since.
    const seq = ++this.loadSeq;
    const id = this.mediaId();
    // ponytail: the first 100 open rows (the route's page cap); page it if a queue ever grows past that.
    const params: Record<string, string | number> = { pageSize: 100, ...(id ? { mediaId: id } : {}) };
    try {
      const res = await firstValueFrom(this.http.get<{ data: QueueRow[] }>(QUEUE_URL, { params }));
      if (seq !== this.loadSeq) return;
      this.rows.set(res.data);
      this.failed.set(false);
    } catch {
      if (seq === this.loadSeq) this.failed.set(true);
    } finally {
      this.loading.set(false);
    }
  }

  protected tone(r: QueueRow) {
    return TONE[r.state] ?? IDLE_TONE;
  }

  /** "1080p WEB · 1,4 GB · Provider". */
  protected meta(r: QueueRow): string {
    return [r.quality, r.size ? this.fmt.format.bytes(r.size) : '', r.source].filter(Boolean).join(' · ');
  }

  protected percent(r: QueueRow): string {
    return this.fmt.format.percent(r.progress);
  }

  /** "8,1 MB/s · 2 min" while it moves. */
  protected pace(r: QueueRow): string {
    if (r.state !== 'active') return '';
    const f = this.fmt.format;
    return [f.speed(r.bytesPerSecond ?? 0), r.eta ? f.duration(r.eta) : ''].filter(Boolean).join(' · ');
  }

  protected bytes(n: number): string {
    return this.fmt.format.bytes(n);
  }

  protected speed(n: number): string {
    return this.fmt.format.speed(n);
  }

  protected isBusy(r: QueueRow): boolean {
    return this.busy().has(r.id);
  }

  protected openMenu(r: QueueRow, anchor: HTMLElement): void {
    this.menuAnchor.set(anchor);
    this.menuId.set(r.id);
  }

  protected closeMenu(): void {
    this.menuId.set(null);
  }

  protected openMedia(r: QueueRow): void {
    this.closeMenu();
    if (isMediaKind(r.mediaType)) void this.router.navigate(mediaDetailLink(r.mediaType, String(r.mediaId)));
  }

  protected pause(r: QueueRow): Promise<void> {
    return this.run(r, () => (r.state === 'paused' ? this.api.resume(r.id) : this.api.pause(r.id)));
  }

  protected retryImport(r: QueueRow): Promise<void> {
    return this.run(r, () => this.actions.retryImport(r));
  }

  protected importDetail(r: QueueRow, manual: boolean): void {
    this.closeMenu();
    this.modals.openImportDetail(this.context(r), r.id, r, manual);
  }

  protected changeRelease(r: QueueRow): Promise<void> {
    return this.run(r, () => this.actions.changeRelease(r, this.context(r).base));
  }

  protected async remove(r: QueueRow): Promise<void> {
    let stored: string | null = null;
    try {
      stored = localStorage.getItem(BLOCKLIST_KEY);
    } catch {
      /* storage unavailable: the dialog's default */
    }
    const { ok, toggle } = await this.confirmation.confirmWithToggle({
      title: this.translate.instant('common.confirm'),
      message: this.translate.instant('acquisition_queue.remove_confirm'),
      confirmLabel: this.translate.instant('acquisition_queue.action_remove'),
      variant: 'danger',
      toggleLabel: this.translate.instant('acquisition_queue.remove_blocklist'),
      toggleHint: this.translate.instant('acquisition_queue.remove_blocklist_hint'),
      ...(stored !== null ? { toggleDefault: stored === 'true' } : {}),
    });
    if (!ok) return;
    try {
      localStorage.setItem(BLOCKLIST_KEY, String(toggle));
    } catch {
      /* storage unavailable */
    }
    await this.run(r, () => this.api.cancel(r.id, toggle));
  }

  /** The queue page has no unit ids: the modals and the change of release act on the title. */
  private context(r: QueueRow): AcquisitionActionContext {
    return { base: { mediaId: r.mediaId, kind: r.mediaType as AcquisitionActionContext['base']['kind'], level: 'work', groupId: null, itemId: null }, title: r.title };
  }

  private async run(r: QueueRow, call: () => Promise<unknown>): Promise<void> {
    this.closeMenu();
    if (this.isBusy(r)) return;
    this.busy.update((s) => new Set(s).add(r.id));
    try {
      await call();
    } catch (e) {
      // The error interceptor already toasted a failed request.
      if (!(e instanceof HttpErrorResponse)) throw e;
    } finally {
      // A refusal too: the row it names is no longer what the list shows.
      await this.load();
      this.busy.update((s) => {
        const next = new Set(s);
        next.delete(r.id);
        return next;
      });
    }
  }
}
