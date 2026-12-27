import { NgTemplateOutlet } from '@angular/common';
import { Component, input, output } from '@angular/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { acquisitionIcon, type AcquisitionFacts } from '../../../core/acquisition/acquisition-view';
import { TONE_PROGRESS, TONE_TEXT, type AcquisitionAction, type AcquisitionActionId, type AcquisitionView } from '../../utils/acquisition-status';
import { AcquisitionActionsComponent } from '../acquisition-actions/acquisition-actions';

/** One line of an acquisition card: a title, a season or an episode, or a season's failing episodes together. */
export interface AcquisitionRow {
  key: string;
  label: string;
  text: string;
  /** Tone and icon of the line. */
  view: AcquisitionView;
  /** Fill of the bar: the transfer's progress, or the share of the season on disk; null draws none. */
  bar: number | null;
  /** Beside the bar, when the text does not already say it. */
  value: string;
  /** The unit the buttons act on. */
  target: AcquisitionFacts;
  actions: readonly AcquisitionAction[];
}

/** The line of one unit: its transfer's progress fills the bar. */
export function unitRow(key: string, label: string, text: string, view: AcquisitionView, target: AcquisitionFacts): AcquisitionRow {
  const bar = view.percent === null ? null : Math.round(view.percent);
  return { key, label, text, view, bar, value: '', target, actions: view.actions };
}

@Component({
  selector: 'app-acquisition-row',
  imports: [AcquisitionActionsComponent, LucideDynamicIcon, NgTemplateOutlet],
  templateUrl: './acquisition-row.html',
  host: { class: 'block' },
})
export class AcquisitionRowComponent {
  protected readonly toneText = TONE_TEXT;
  protected readonly toneProgress = TONE_PROGRESS;
  protected readonly icon = acquisitionIcon;

  readonly row = input.required<AcquisitionRow>();
  /** The label leads to the unit (a series' season or episode). */
  readonly selectable = input(false);
  readonly selected = output<void>();
  /** A button the page runs itself. */
  readonly act = output<{ id: AcquisitionActionId }>();


}
