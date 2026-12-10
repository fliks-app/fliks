import { Component, computed, inject, input } from '@angular/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { TranslateService } from '@ngx-translate/core';
import {
  AcquisitionViewService,
  acquisitionIcon,
  renderAcquisitionText,
  type AcquisitionFacts,
} from '../../../core/acquisition/acquisition-view';
import { TONE_TEXT, type AcquisitionActionId } from '../../utils/acquisition-status';
import { AcquisitionActionsComponent } from '../acquisition-actions/acquisition-actions';

/** The row actions: a search that found nothing offers the two searches, nothing else. */
const ROW_ACTIONS: ReadonlySet<AcquisitionActionId> = new Set(['search', 'manual_search']);

/** One status line of a unit row (episode, track, issue, book want, request, wanted row) or, as `short`, the caption of a card. */
@Component({
  selector: 'app-acquisition-line',
  imports: [AcquisitionActionsComponent, LucideDynamicIcon],
  templateUrl: './acquisition-line.html',
  host: { '[class]': "variant() === 'icon' ? 'inline-flex' : 'block min-w-0'" },
})
export class AcquisitionLineComponent {
  protected readonly toneText = TONE_TEXT;
  protected readonly icon = acquisitionIcon;

  private readonly translate = inject(TranslateService);
  private readonly views = inject(AcquisitionViewService);

  readonly facts = input.required<AcquisitionFacts>();
  /** `short`: one truncated line, for a card; `icon`: the icon alone, for a poster corner. */
  readonly variant = input<'line' | 'short' | 'icon'>('line');
  /** Offer the row's search buttons. */
  readonly actions = input(false);
  /** A status chip beside the line already shows the transfer: say nothing while one is in flight. */
  readonly besideChip = input(false);

  protected readonly view = computed(() => this.views.describe(this.facts()));

  /** Nothing for a unit that has its file or reads as available. */
  protected readonly line = computed(() => {
    const v = this.view();
    return v.state === 'available' || v.compact || (this.besideChip() && v.chip) ? null : this.variant() === 'line' ? v.line : v.short;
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

}
