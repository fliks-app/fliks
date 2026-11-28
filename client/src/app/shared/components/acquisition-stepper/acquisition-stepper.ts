import { Component, computed, input } from '@angular/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { TranslatePipe } from '@ngx-translate/core';
import { acquisitionIcon } from '../../../core/acquisition/acquisition-view';
import type { AcquisitionView, StepState } from '../../utils/acquisition-status';

const STEPS = ['search', 'download', 'import'] as const;

const RING: Record<StepState, string> = {
  done: 'bg-success text-success-content',
  active: 'bg-info text-info-content acq-pulse',
  warn: 'bg-warning text-warning-content',
  fail: 'bg-error text-error-content',
  idle: 'bg-base-100 border-2 border-base-content/40 text-base-content/60',
  todo: 'bg-base-100 border-2 border-base-content/15',
};

const GLYPH: Partial<Record<StepState, string>> = { done: 'Check', active: 'LoaderCircle', warn: 'TriangleAlert', fail: 'X' };

/** The Search, Download, Import steps of an acquisition view, each with its state. */
@Component({
  selector: 'app-acquisition-stepper',
  imports: [LucideDynamicIcon, TranslatePipe],
  templateUrl: './acquisition-stepper.html',
  styleUrl: './acquisition-stepper.css',
  host: { class: 'block' },
})
export class AcquisitionStepperComponent {
  protected readonly icon = acquisitionIcon;

  readonly view = input.required<AcquisitionView>();
  /** Left aligned; the mobile trees are centered. */
  readonly desktop = input(true);

  protected readonly steps = computed(() => {
    const v = this.view();
    return STEPS.map((name, i) => {
      const state: StepState = i < v.step ? 'done' : i === v.step ? v.stepState : 'todo';
      return {
        key: `acquisition.step.${name}`,
        ring: RING[state],
        glyph: GLYPH[state],
        spin: state === 'active',
        done: i < v.step,
        todo: state === 'todo',
        last: i === STEPS.length - 1,
      };
    });
  });
}
