import { Component, computed, inject, signal } from '@angular/core';
import { RouterLink } from '@angular/router';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { TranslatePluralPipe } from '../../core/pipes/translate-plural.pipe';
import { MEDIA_KINDS, KIND_REGISTRY, mediaDetailLink } from '../../core/media-kinds';
import type { MediaType } from '../../core/enums/media-type.enum';
import { LocaleDatePipe } from '../../core/pipes/locale-date.pipe';
import { ResolveUrlPipe } from '../../core/pipes/resolve-url.pipe';
import { WantsApiService, type WantedRow } from '../../core/services/api/wants-api.service';
import { localizeLanguage } from '../../core/utils/language.utils';
import type { AcquisitionFacts } from '../../core/acquisition/acquisition-view';
import { AcquisitionLineComponent } from '../../shared/components/acquisition-line/acquisition-line';
import { LoadFailedComponent } from '../../shared/components/load-failed/load-failed';
import { CachedSrcDirective } from '../../shared/directives/cached-src.directive';
import { TvSelectDirective } from '../../shared/directives/tv-select.directive';

const PAGE = 25;

/** What the library still wants: each unsatisfied want of a monitored title, of any kind. */
@Component({
  selector: 'app-wanted',
  imports: [TvSelectDirective, RouterLink, AcquisitionLineComponent, LoadFailedComponent, TranslatePipe, TranslatePluralPipe, LocaleDatePipe, ResolveUrlPipe, CachedSrcDirective],
  templateUrl: './wanted.html',
})
export class WantedComponent {
  private readonly api = inject(WantsApiService);
  private readonly translate = inject(TranslateService);

  protected readonly kinds = MEDIA_KINDS;
  protected readonly registry = KIND_REGISTRY;
  protected readonly kind = signal<MediaType | null>(null);
  protected readonly released = signal<boolean | null>(null);
  protected readonly rows = signal<WantedRow[]>([]);
  protected readonly total = signal(0);
  protected readonly loading = signal(true);
  protected readonly failed = signal(false);
  protected readonly moreFailed = signal(false);
  protected readonly more = computed(() => this.rows().length < this.total());

  /** A response for an older filter must not land over a newer one. */
  private generation = 0;
  private page = 1;

  constructor() {
    void this.load(false);
  }

  protected link(r: WantedRow) {
    return mediaDetailLink(r.type, r.mediaId);
  }

  protected language(code: string | null) {
    return code ? localizeLanguage(code, this.translate) : null;
  }

  protected facts(r: WantedRow): AcquisitionFacts {
    return {
      scope: r.type === 'book' ? 'want' : 'title',
      mediaId: r.mediaId,
      mediaType: r.type,
      hasFile: false,
      monitored: true,
      unit: { lastSearch: r.lastSearch, transfer: null },
      profiled: r.qualityProfileId === undefined ? undefined : r.qualityProfileId !== null,
    };
  }

  protected setKind(k: MediaType | null) {
    this.kind.set(k);
    void this.load(false);
  }

  protected setReleased(v: boolean | null) {
    this.released.set(v);
    void this.load(false);
  }

  protected loadMore() {
    void this.load(true);
  }

  protected retry() {
    void this.load(false);
  }

  private async load(append: boolean) {
    const gen = ++this.generation;
    this.loading.set(true);
    this.failed.set(false);
    this.moreFailed.set(false);
    const page = append ? this.page + 1 : 1;
    const params: Record<string, string | number> = { page, limit: PAGE };
    const kind = this.kind();
    const released = this.released();
    if (kind) params['type'] = kind;
    if (released !== null) params['released'] = String(released);
    try {
      const answer = await this.api.wanted(params, !append);
      if (gen !== this.generation) return;
      this.page = page;
      this.rows.update((r) => (append ? [...r, ...answer.data] : answer.data));
      this.total.set(answer.total);
    } catch {
      if (gen === this.generation) {
        if (append) {
          this.moreFailed.set(true);
        } else {
          this.rows.set([]);
          this.total.set(0);
          this.failed.set(true);
        }
      }
    } finally {
      if (gen === this.generation) this.loading.set(false);
    }
  }
}
