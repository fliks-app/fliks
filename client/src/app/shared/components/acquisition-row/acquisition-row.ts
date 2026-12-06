import { NgTemplateOutlet } from '@angular/common';
import { Component, computed, inject, input, output } from '@angular/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { TranslateService } from '@ngx-translate/core';
import { acquisitionRunner } from '../../../core/acquisition/acquisition-actions.service';
import { acquisitionIcon, renderAcquisitionAction, type AcquisitionFacts } from '../../../core/acquisition/acquisition-view';
import { TvRowDirective } from '../../directives/tv-row.directive';
import { DeviceService } from '../../../core/services/device.service';
import { TvService } from '../../../core/services/tv.service';
import { TONE_PROGRESS, TONE_TEXT, type AcquisitionAction, type AcquisitionActionId, type AcquisitionFormat, type AcquisitionView } from '../../utils/acquisition-status';

/** One line of an acquisition card: a title, a season or an episode, or a season's failing episodes together. */
export interface AcquisitionRow {
  key: string;
  label: string;
  text: string;
  /** Tone and icon of the line. */
  view: AcquisitionView;
  /** Fill of the bar: the transfer's progress, or the share of the season on disk; null draws none. */
  bar: number | null;
  value: string;
  /** The unit the buttons act on. */
  target: AcquisitionFacts;
  actions: readonly AcquisitionAction[];
}

/** The line of one unit: its transfer's progress fills the bar. */
export function unitRow(key: string, label: string, text: string, view: AcquisitionView, target: AcquisitionFacts, fmt: AcquisitionFormat): AcquisitionRow {
  const bar = view.percent === null ? null : Math.round(view.percent);
  return { key, label, text, view, bar, value: bar === null ? '' : fmt.percent(bar), target, actions: view.actions };
}

@Component({
  selector: 'app-acquisition-row',
  imports: [LucideDynamicIcon, NgTemplateOutlet, TvRowDirective],
  templateUrl: './acquisition-row.html',
  host: { class: 'block' },
})
export class AcquisitionRowComponent {
  protected readonly toneText = TONE_TEXT;
  protected readonly toneProgress = TONE_PROGRESS;
  protected readonly icon = acquisitionIcon;
  private readonly translate = inject(TranslateService);

  readonly row = input.required<AcquisitionRow>();
  /** The label leads to the unit (a series' season or episode). */
  readonly selectable = input(false);
  readonly selected = output<void>();
  /** A button the page runs itself. */
  readonly act = output<{ id: AcquisitionActionId }>();

  protected readonly runner = acquisitionRunner((id) => this.act.emit({ id }));
  /** No hover tooltip on touch or TV: the buttons carry their label. */
  private readonly device = inject(DeviceService);
  private readonly tv = inject(TvService);
  protected readonly labelled = computed(() => this.device.isTouch() || this.tv.isTv());

  protected label(a: AcquisitionAction): string {
    this.translate.currentLang();
    return renderAcquisitionAction(this.translate, a);
  }
}
