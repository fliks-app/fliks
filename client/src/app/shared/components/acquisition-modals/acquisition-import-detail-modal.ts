import { Component, OnInit, computed, inject, input, signal } from '@angular/core';
import { HttpErrorResponse } from '@angular/common/http';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { AcquisitionActionsService, type AcquisitionActionContext } from '../../../core/acquisition/acquisition-actions.service';
import { AcquisitionModalsService } from '../../../core/acquisition/acquisition-modals.service';
import { extractMessage } from '../../../core/interceptors/error.interceptor';
import { AcquisitionApiService, type AcquisitionQueueRow } from '../../../core/services/api/acquisition-api.service';
import type { ImportReasonCode, ImportReport } from '../../../core/services/api/acquisition.model';
import { ToastService } from '../../../core/services/toast.service';
import { formatBytes } from '../../../core/utils/format-bytes';
import { icons } from '../../icons';
import { ModalComponent } from '../modal';
import { ModalFooterComponent } from '../modal-footer';
import { ModalHeaderComponent } from '../modal-header';

const REASON_NOTES: Partial<Record<ImportReasonCode, string>> = {
  sample: 'sample',
  archive_not_extracted: 'archive',
  not_downloaded: 'pending',
  not_media: 'not_media',
  not_wished: 'not_wanted',
  host_placed_nothing: 'placed_nothing',
};

interface FileRow {
  path: string;
  name: string;
  size: string;
  note: string | null;
  imported: boolean;
  video: boolean;
}

/** The deepest folder every file sits in, or null when the report is empty. */
function commonFolder(paths: string[]): string | null {
  if (!paths.length) return null;
  const dirs = paths.map((p) => p.split('/').slice(0, -1));
  const first = dirs[0];
  let n = first.length;
  for (const d of dirs) while (n > 0 && d[n - 1] !== first[n - 1]) n -= 1;
  return n ? first.slice(0, n).join('/') : null;
}

/** Why an import failed: the error, the folder content with each file's verdict, the plugin's log, and the way out. */
@Component({
  selector: 'app-acquisition-import-detail-modal',
  imports: [ModalComponent, ModalHeaderComponent, ModalFooterComponent, TranslatePipe, LucideDynamicIcon],
  templateUrl: './acquisition-import-detail-modal.html',
})
export class AcquisitionImportDetailModalComponent implements OnInit {
  readonly ctx = input.required<AcquisitionActionContext>();
  readonly queueId = input.required<number>();
  readonly row = input<AcquisitionQueueRow | null>(null);
  readonly manual = input(false);

  protected readonly modals = inject(AcquisitionModalsService);
  protected readonly icons = icons;
  private readonly api = inject(AcquisitionApiService);
  private readonly actions = inject(AcquisitionActionsService);
  private readonly translate = inject(TranslateService);
  private readonly toast = inject(ToastService);

  protected readonly report = signal<ImportReport | null>(null);
  protected readonly attempt = signal<string | null>(null);
  protected readonly picking = signal(false);
  protected readonly selected = signal<ReadonlySet<string>>(new Set());
  protected readonly busy = signal(false);
  protected readonly error = signal<string | null>(null);
  private readonly failure = signal<{ error: string | null; release: string | null } | null>(null);

  /** The open `import_failed` row: the only state the server lets the user retry or import by hand. */
  protected readonly retryable = computed(() => this.row()?.state === 'import_failed');
  protected readonly release = computed(() => this.row()?.sourceTitle ?? this.failure()?.release ?? null);
  protected readonly message = computed(() => this.row()?.statusMessage ?? this.failure()?.error ?? null);

  protected readonly folder = computed(() => commonFolder((this.report()?.files ?? []).map((f) => f.path)));

  protected readonly files = computed<FileRow[]>(() => {
    const folder = this.folder();
    return (this.report()?.files ?? []).map((f) => ({
      path: f.path,
      name: folder ? f.path.slice(folder.length + 1) : f.path,
      size: f.size == null ? '' : formatBytes(f.size),
      note: this.note(f),
      imported: f.verdict === 'imported',
      video: /\.(mkv|mp4|avi|m4v|mov|ts|webm)$/i.test(f.path),
    }));
  });

  protected readonly hintKey = computed(() =>
    this.report()?.files.some((f) => f.code === 'archive_not_extracted') ? 'acquisition.import_detail.hint_archive' : 'acquisition.import_detail.hint_default',
  );

  protected readonly attemptDate = computed(() => {
    const at = this.attempt();
    return at ? new Date(at).toLocaleString(this.translate.currentLang() || 'en', { dateStyle: 'medium', timeStyle: 'short' }) : null;
  });

  ngOnInit(): void {
    this.picking.set(this.manual());
    void this.load();
  }

  private async load(): Promise<void> {
    const { base } = this.ctx();
    const [report, journal] = await Promise.allSettled([
      this.api.importReport(this.queueId()),
      this.api.journal(base.mediaId, { groupId: base.groupId, itemId: base.itemId, page: 1, pageSize: 20 }),
    ]);
    this.report.set(report.status === 'fulfilled' ? report.value : { files: [], log: [] });
    if (journal.status === 'fulfilled') {
      const items = journal.value.items.filter((e) => e.queue?.id === this.queueId());
      this.attempt.set(items.find((e) => e.kind === 'import_failed' || e.kind === 'failed')?.at ?? null);
      const failed = items.find((e) => e.kind === 'failed');
      if (failed) this.failure.set({ error: typeof failed.data['error'] === 'string' ? failed.data['error'] : null, release: failed.queue?.sourceTitle ?? null });
    }
  }

  private note(f: ImportReport['files'][number]): string | null {
    if (f.code === 'imported') return this.translate.instant('acquisition.import_detail.verdict_imported');
    const key = f.code ? REASON_NOTES[f.code] : null;
    return key ? this.translate.instant(`acquisition.import_detail.reason.${key}`) : f.reason;
  }

  protected toggle(path: string, on: boolean): void {
    this.selected.update((s) => {
      const next = new Set(s);
      if (on) next.add(path);
      else next.delete(path);
      return next;
    });
  }

  protected async retry(): Promise<void> {
    this.busy.set(true);
    await this.actions.retryImport(this.row()!);
    this.modals.close();
  }

  protected async blocklist(): Promise<void> {
    this.busy.set(true);
    if (await this.actions.changeRelease(this.row()!, this.ctx().base)) this.modals.close();
    else this.busy.set(false);
  }

  protected async importSelected(): Promise<void> {
    this.busy.set(true);
    this.error.set(null);
    try {
      await this.api.manualImport(this.queueId(), [...this.selected()]);
      this.toast.success(this.translate.instant('acquisition.toast.manual_import'));
      this.modals.close();
    } catch (e) {
      if (!(e instanceof HttpErrorResponse)) throw e;
      this.error.set(extractMessage(e, this.translate));
      this.busy.set(false);
    }
  }
}
