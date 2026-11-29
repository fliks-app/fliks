import { Component, computed, inject, input } from '@angular/core';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { TranslatePluralPipe } from '../../../core/pipes/translate-plural.pipe';
import type { FliksRequestRow } from '../../../core/services/api/requests.service';

/** A series request's progress, with its volumes folded under it. */
@Component({
  selector: 'app-request-volumes',
  imports: [TranslatePipe, TranslatePluralPipe],
  templateUrl: './request-volumes.html',
})
export class RequestVolumesComponent {
  private readonly translate = inject(TranslateService);

  readonly request = input.required<FliksRequestRow>();
  /** The volume list is folded under the progress line. */
  readonly folded = input(true);

  protected readonly progress = computed(() => this.request().progress ?? null);

  /** A server decline reason is an `errors.*` id; anything else is shown as it is. */
  protected reason(r: string | null): string | null {
    const t = r?.trim();
    return t ? (t.startsWith('errors.') ? this.translate.instant(t) : t) : null;
  }
}
