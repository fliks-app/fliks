import { Component, OnInit, computed, inject, input, signal } from '@angular/core';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import type { AcquisitionActionContext } from '../../../core/acquisition/acquisition-actions.service';
import { AcquisitionFormatService } from '../../../core/acquisition/acquisition-format';
import { AcquisitionModalsService } from '../../../core/acquisition/acquisition-modals.service';
import { AcquisitionApiService } from '../../../core/services/api/acquisition-api.service';
import type { JournalEntry, JournalKind } from '../../../core/services/api/acquisition.model';
import { icons } from '../../icons';
import { ModalComponent } from '../modal';
import { ModalHeaderComponent } from '../modal-header';

const PAGE_SIZE = 20;

const TONE_TEXT = { neutral: 'text-base-content/70', info: 'text-info', warning: 'text-warning', error: 'text-error', success: 'text-success' } as const;
type Tone = keyof typeof TONE_TEXT;

const KIND_STYLE: Record<Exclude<JournalKind, 'search'>, { icon: keyof typeof icons; tone: Tone }> = {
  requested: { icon: 'UserRound', tone: 'info' },
  approved: { icon: 'CircleCheck', tone: 'success' },
  declined: { icon: 'CircleX', tone: 'error' },
  added: { icon: 'Plus', tone: 'neutral' },
  grabbed: { icon: 'Download', tone: 'info' },
  started: { icon: 'Download', tone: 'info' },
  stalled: { icon: 'Pause', tone: 'warning' },
  downloaded: { icon: 'Download', tone: 'success' },
  import_failed: { icon: 'FileX', tone: 'error' },
  failed: { icon: 'CircleX', tone: 'error' },
  imported: { icon: 'CircleCheck', tone: 'success' },
  removed: { icon: 'Trash2', tone: 'neutral' },
  retry_import: { icon: 'RefreshCw', tone: 'info' },
  manual_import: { icon: 'FolderOpen', tone: 'info' },
  blocklisted: { icon: 'Ban', tone: 'warning' },
};

interface JournalRow {
  key: string;
  icon: (typeof icons)[keyof typeof icons];
  toneClass: string;
  title: string;
  date: string;
  detail: string | null;
}

const pad = (n: number) => String(n).padStart(2, '0');

/** The acquisition journal of a title, a season, an episode or an item, newest first. */
@Component({
  selector: 'app-acquisition-history-modal',
  imports: [ModalComponent, ModalHeaderComponent, TranslatePipe, LucideDynamicIcon],
  templateUrl: './acquisition-history-modal.html',
})
export class AcquisitionHistoryModalComponent implements OnInit {
  readonly ctx = input.required<AcquisitionActionContext>();

  protected readonly modals = inject(AcquisitionModalsService);
  protected readonly icons = icons;
  private readonly api = inject(AcquisitionApiService);
  private readonly translate = inject(TranslateService);
  private readonly formatter = inject(AcquisitionFormatService);

  private readonly entries = signal<JournalEntry[]>([]);
  protected readonly total = signal(0);
  protected readonly loading = signal(true);
  protected readonly failed = signal(false);
  private page = 0;

  protected readonly rows = computed<JournalRow[]>(() => this.entries().map((e, i) => this.row(e, i)));
  protected readonly canMore = computed(() => this.entries().length < this.total());

  ngOnInit(): void {
    void this.load();
  }

  protected async load(): Promise<void> {
    const { base } = this.ctx();
    this.loading.set(true);
    this.failed.set(false);
    try {
      const res = await this.api.journal(base.mediaId, { groupId: base.groupId, itemId: base.itemId, page: this.page + 1, pageSize: PAGE_SIZE });
      this.page += 1;
      this.entries.update((l) => [...l, ...res.items]);
      this.total.set(res.total);
    } catch {
      // The interceptor already toasted it; the modal keeps what it has.
      this.failed.set(true);
    } finally {
      this.loading.set(false);
    }
  }

  private lang(): string {
    return this.translate.currentLang() || 'en';
  }

  private t(key: string, params?: object): string {
    return this.translate.instant(`acquisition.journal.${key}`, params);
  }

  private row(e: JournalEntry, i: number): JournalRow {
    const style = e.kind === 'search' ? this.searchStyle(e) : KIND_STYLE[e.kind];
    const kindKey = e.kind === 'removed' && e.data['after'] === 'stalled' ? 'removed_stalled' : e.kind;
    const unit = e.unit?.seasonNumber != null ? `S${pad(e.unit.seasonNumber)}${e.unit.episodeNumber != null ? `E${pad(e.unit.episodeNumber)}` : ''}` : null;
    const title = [unit, this.t(kindKey) + (e.repeat > 1 ? ` x ${e.repeat}` : '')].filter(Boolean).join(' · ');
    return {
      key: `${i}-${e.at}-${e.kind}`,
      icon: icons[style.icon],
      toneClass: TONE_TEXT[style.tone],
      title,
      date: new Date(e.lastAt).toLocaleString(this.lang(), { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' }),
      detail: this.detail(e),
    };
  }

  private searchStyle(e: JournalEntry): { icon: keyof typeof icons; tone: Tone } {
    const d = e.data;
    if (d['outcome'] === 'grabbed') return { icon: 'Search', tone: 'success' };
    if (d['outcome'] === 'partial') return { icon: 'TriangleAlert', tone: 'warning' };
    return Number(d['found']) > 0 ? { icon: 'Filter', tone: 'warning' } : { icon: 'SearchX', tone: 'warning' };
  }

  private detail(e: JournalEntry): string | null {
    const d = e.data;
    switch (e.kind) {
      case 'requested':
        return e.request?.by ? this.t('requested_by', { by: e.request.by }) : null;
      case 'approved':
        if (e.request?.auto) return this.t('approved_auto');
        return e.request?.by ? this.t('approved_by', { by: e.request.by }) : null;
      case 'declined': {
        const r = e.request;
        if (!r) return null;
        if (!r.by) return r.reason;
        return this.t(r.reason ? 'declined_reason' : 'declined_by', { by: r.by, reason: r.reason });
      }
      case 'search': {
        const found = Number(d['found'] ?? 0);
        if (d['outcome'] === 'grabbed') return this.t('search_grabbed', { found, eligible: Number(d['eligible'] ?? 0) });
        if (d['outcome'] === 'partial') return this.translate.instant('acquisition.partial.line');
        if (found === 0) return this.t('search_none');
        const rejections = (d['rejections'] as { code: string; count: number }[] | undefined) ?? [];
        return rejections.length
          ? this.t('search_none_matched', { found, reasons: this.formatter.format.reasons(rejections) })
          : this.t('search_none_matched_noreasons', { found });
      }
      case 'imported': {
        const q = e.queue;
        return q ? [q.quality, q.size ? this.formatter.format.bytes(q.size) : null].filter(Boolean).join(' · ') || null : null;
      }
      default: {
        const error = typeof d['error'] === 'string' ? d['error'] : null;
        return [error, e.queue?.sourceTitle].filter(Boolean).join(' · ') || null;
      }
    }
  }
}
