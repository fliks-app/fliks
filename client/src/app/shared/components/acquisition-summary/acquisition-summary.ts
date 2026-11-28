import { Component, computed, inject, input, output } from '@angular/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { TranslateService } from '@ngx-translate/core';
import { translatePlural } from '../../../core/pipes/translate-plural.pipe';
import { AcquisitionViewService, acquisitionIcon, renderAcquisitionText, type AcquisitionFacts } from '../../../core/acquisition/acquisition-view';
import { TvRowDirective } from '../../directives/tv-row.directive';
import { TONE_TEXT, packWorth, worthSummary, type AcquisitionView } from '../../utils/acquisition-status';

/** Lines shown before the rest folds into a count: a long series can fail on dozens of episodes. */
const MAX_ROWS = 5;

/** The unit a summary line stands for: its season, and its episode when it is one. */
export interface AcquisitionSummarySelection {
  seasonId: number;
  episodeId: number | null;
}

/** One line per season pack or episode in flight or failing, under the actions of a series. */
@Component({
  selector: 'app-acquisition-summary',
  imports: [LucideDynamicIcon, TvRowDirective],
  templateUrl: './acquisition-summary.html',
  host: { class: 'block' },
})
export class AcquisitionSummaryComponent {
  protected readonly toneText = TONE_TEXT;
  protected readonly icon = acquisitionIcon;

  private readonly translate = inject(TranslateService);
  private readonly views = inject(AcquisitionViewService);

  /** Season facts (scope `season`) and episode facts (scope `episode`) in display order. */
  readonly facts = input.required<readonly AcquisitionFacts[]>();
  /** The hero's desktop tree: left aligned; the mobile one is centered. */
  readonly desktop = input(true);
  readonly selected = output<AcquisitionSummarySelection>();

  private readonly rows = computed(() => {
    const out: { key: string; facts: AcquisitionFacts; view: AcquisitionView }[] = [];
    for (const f of this.facts()) {
      const view = this.views.describe(f);
      // An episode inside a season pack is the pack's line.
      const worth = f.scope === 'season' ? packWorth(view) : worthSummary(view) && !view.viaPack;
      if (worth) out.push({ key: `${f.groupId}:${f.itemId ?? ''}`, facts: f, view });
    }
    return out;
  });

  protected readonly shown = computed(() => this.rows().slice(0, MAX_ROWS));
  protected readonly hidden = computed(() => Math.max(0, this.rows().length - MAX_ROWS));

  protected label(f: AcquisitionFacts): string {
    this.translate.currentLang();
    return f.scope === 'season'
      ? this.translate.instant('media_detail.season_number', { number: f.seasonNumber })
      : this.translate.instant('acquisition.summary.episode', { season: f.seasonNumber, episode: f.episodeNumber });
  }

  protected text(v: AcquisitionView): string {
    this.translate.currentLang();
    return v.line ? renderAcquisitionText(this.translate, v.line) : '';
  }

  protected more(): string {
    this.translate.currentLang();
    return translatePlural(this.translate, 'acquisition.summary.more', this.hidden());
  }

  protected select(f: AcquisitionFacts): void {
    this.selected.emit({ seasonId: f.groupId!, episodeId: f.itemId ?? null });
  }
}
