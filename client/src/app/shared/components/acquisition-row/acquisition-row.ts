import { Component, afterNextRender, computed, input, output, signal, type Signal } from '@angular/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { acquisitionIcon, type AcquisitionFacts } from '../../../core/acquisition/acquisition-view';
import { TONE_PROGRESS, TONE_TEXT, type AcquisitionAction, type AcquisitionActionId, type AcquisitionView } from '../../utils/acquisition-status';
import { AcquisitionActionsComponent } from '../acquisition-actions/acquisition-actions';

/** One line of an acquisition card: a title, a season or an episode, or a season's failing episodes together. */
export interface AcquisitionRow {
  key: string;
  label: string;
  text: string;
  /** The unit its page is about: the state is the label, and a phone gives the button its own line. */
  own?: boolean;
  /** Tone and icon of the line. */
  view: AcquisitionView;
  /** Fill of the bar: the transfer's progress, or the share of the season on disk; `busy` moves with no fill, null draws none. */
  bar: number | 'busy' | null;
  /** Beside the bar, when the text does not already say it. */
  value: string;
  /** The unit the buttons act on. */
  target: AcquisitionFacts;
  actions: readonly AcquisitionAction[];
}

/** The line of one unit: its transfer's progress fills the bar. */
export function unitRow(key: string, label: string, text: string, view: AcquisitionView, target: AcquisitionFacts): AcquisitionRow {
  return { key, label, text, view, bar: view.bar, value: '', target, actions: view.actions };
}

/** The line of the unit its page is about: named already, so its state leads and the details follow. */
export function stateRow(key: string, text: string, view: AcquisitionView, target: AcquisitionFacts): AcquisitionRow {
  const [state, ...details] = text.split(' · ');
  return { ...unitRow(key, state, details.join(' · '), view, target), own: true };
}

/** The class that opens a block smoothly, empty until the first paint: what a page opens with does not move. */
export function openingClass(): Signal<string> {
  const name = signal('');
  afterNextRender(() => name.set('acquisition-enter'));
  return name;
}

@Component({
  selector: 'app-acquisition-row',
  imports: [AcquisitionActionsComponent, LucideDynamicIcon],
  templateUrl: './acquisition-row.html',
  host: { class: 'block' },
})
export class AcquisitionRowComponent {
  protected readonly toneText = TONE_TEXT;
  protected readonly toneProgress = TONE_PROGRESS;
  protected readonly icon = acquisitionIcon;

  readonly row = input.required<AcquisitionRow>();
  /** Work under way asks nothing of the viewer. */
  protected readonly quiet = computed(() => {
    const { bar, tone } = this.row().view;
    return bar !== null && tone !== 'warning';
  });
  /** Work in flight keeps one height: the details of its state sit beside it. */
  protected readonly aside = computed(() => !!this.row().own && this.row().bar !== null);
  /** The label leads to the unit (a series' season or episode). */
  readonly selectable = input(false);
  readonly selected = output<void>();
  /** A button the page runs itself. */
  readonly act = output<{ id: AcquisitionActionId }>();
}
