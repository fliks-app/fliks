import { HttpErrorResponse } from '@angular/common/http';
import { Injectable, inject, signal } from '@angular/core';
import { TranslateService } from '@ngx-translate/core';
import { MusicApiService, type ResolvedHit } from '../../core/services/api/music-api.service';
import { ToastService } from '../../core/services/toast.service';

type ResolveBody = Parameters<MusicApiService['resolve']>[0];

/** Resolves a search-only provider hit to the item served by a page; one call per key at a time. */
@Injectable({ providedIn: 'root' })
export class MusicResolveService {
  private readonly api = inject(MusicApiService);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);

  /** Keys being resolved, for the rows' pending state. */
  readonly pending = signal<ReadonlySet<string>>(new Set());

  /** Null when already in flight or not found (a toast says why). */
  async resolve(key: string, body: ResolveBody): Promise<ResolvedHit | null> {
    if (this.pending().has(key)) return null;
    this.pending.update((s) => new Set(s).add(key));
    try {
      return await this.api.resolve(body);
    } catch (e) {
      const missing = e instanceof HttpErrorResponse && e.status === 404;
      this.toast.error(this.translate.instant(missing ? 'search.not_in_catalog' : 'errors.unknown', { code: (e as HttpErrorResponse).status }));
      return null;
    } finally {
      this.pending.update((s) => new Set([...s].filter((k) => k !== key)));
    }
  }
}
