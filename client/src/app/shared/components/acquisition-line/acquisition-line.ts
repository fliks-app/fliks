import { Component, computed, inject, input, signal } from '@angular/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { TranslateService } from '@ngx-translate/core';
import { AcquisitionActionsService } from '../../../core/acquisition/acquisition-actions.service';
import {
  AcquisitionViewService,
  acquisitionActionContext,
  acquisitionIcon,
  renderAcquisitionAction,
  renderAcquisitionText,
  type AcquisitionFacts,
} from '../../../core/acquisition/acquisition-view';
import { TvRowDirective } from '../../directives/tv-row.directive';
import { TONE_TEXT, type AcquisitionAction, type AcquisitionActionId } from '../../utils/acquisition-status';

/** The row actions: a search that found nothing offers the two searches, nothing else. */
const ROW_ACTIONS: ReadonlySet<AcquisitionActionId> = new Set(['search', 'manual_search']);

/** One status line of a unit row (episode, track, issue, book want, request, wanted row) or, as `short`, the caption of a card. */
@Component({
  selector: 'app-acquisition-line',
  imports: [LucideDynamicIcon, TvRowDirective],
  templateUrl: './acquisition-line.html',
  host: { class: 'block min-w-0' },
})
export class AcquisitionLineComponent {
  protected readonly toneText = TONE_TEXT;
  protected readonly icon = acquisitionIcon;

  private readonly translate = inject(TranslateService);
  private readonly actionsService = inject(AcquisitionActionsService);
  private readonly views = inject(AcquisitionViewService);

  readonly facts = input.required<AcquisitionFacts>();
  /** `short`: one truncated line, for a card. */
  readonly variant = input<'line' | 'short'>('line');
  /** Offer the row's search buttons. */
  readonly actions = input(false);

  protected readonly view = computed(() => this.views.describe(this.facts()));
  protected readonly busy = signal<ReadonlySet<AcquisitionActionId>>(new Set());

  /** Nothing for a unit that has its file or reads as available. */
  protected readonly line = computed(() => {
    const v = this.view();
    return v.state === 'available' || v.compact ? null : this.variant() === 'short' ? v.short : v.line;
  });

  protected readonly rowActions = computed(() => {
    const v = this.view();
    return this.actions() && v.state === 'found_none' ? v.actions.filter((a) => ROW_ACTIONS.has(a.id)) : [];
  });

  protected text(): string {
    this.translate.currentLang();
    const l = this.line();
    return l ? renderAcquisitionText(this.translate, l) : '';
  }

  /** The row button reads "Rechercher" whatever the page-level wording of the search. */
  protected label(a: AcquisitionAction): string {
    this.translate.currentLang();
    return a.id === 'search' ? this.translate.instant('acquisition.action.search') : renderAcquisitionAction(this.translate, a);
  }

  protected async run(a: AcquisitionAction): Promise<void> {
    if (this.busy().has(a.id)) return;
    this.busy.update((s) => new Set(s).add(a.id));
    try {
      await this.actionsService.run(a.id, acquisitionActionContext(this.facts()));
    } finally {
      this.busy.update((s) => {
        const next = new Set(s);
        next.delete(a.id);
        return next;
      });
    }
  }
}
