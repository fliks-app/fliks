import { Component, computed, inject, input, output } from '@angular/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import {
  AcquisitionViewService,
  acquisitionIcon,
  renderAcquisitionText,
  type AcquisitionFacts,
} from '../../../core/acquisition/acquisition-view';
import { TONE_TEXT, type AcquisitionActionId, type AcquisitionText, type AcquisitionTone } from '../../utils/acquisition-status';
import { AcquisitionStepperComponent } from '../acquisition-stepper/acquisition-stepper';
import { AcquisitionRowComponent, unitRow, type AcquisitionRow } from '../acquisition-row/acquisition-row';
import { AcquisitionActionsComponent } from '../acquisition-actions/acquisition-actions';

const BANNER: Record<AcquisitionTone, string> = {
  neutral: 'bg-base-content/5 border-base-content/15',
  info: 'bg-info/10 border-info/30',
  warning: 'bg-warning/10 border-warning/30',
  error: 'bg-error/10 border-error/30',
  success: 'bg-success/10 border-success/30',
};

/** The block of a title or unit without its file: stepper, the one sentence that says where it stands, and the buttons.
 *  `banner` is the boxed form of a season's pack, above its episodes. Renders nothing once the file exists or while an upgrade only shows the chip. */
@Component({
  selector: 'app-acquisition-status',
  imports: [AcquisitionActionsComponent, LucideDynamicIcon, AcquisitionStepperComponent, AcquisitionRowComponent, TranslatePipe],
  templateUrl: './acquisition-status.html',
  host: { class: 'block' },
})
export class AcquisitionStatusComponent {
  protected readonly toneText = TONE_TEXT;
  protected readonly bannerTone = BANNER;
  protected readonly icon = acquisitionIcon;

  private readonly translate = inject(TranslateService);
  private readonly views = inject(AcquisitionViewService);

  readonly facts = input.required<AcquisitionFacts>();
  /** The hero's desktop tree: left aligned; the mobile one is centered. */
  readonly desktop = input(true);
  readonly variant = input<'hero' | 'banner'>('hero');
  /** A button the page runs itself (`monitor`, `request`, `notify`, `view_season`, `edit_profile`). */
  readonly act = output<{ id: AcquisitionActionId }>();

  protected readonly view = computed(() => this.views.describe(this.facts()));
  protected readonly shown = computed(() => {
    const v = this.view();
    return v.state !== 'available' && !v.compact;
  });
  /** The banner shows the stepper to admins only; the hero shows it to everyone. */
  protected readonly stepper = computed(() => this.view().showStepper && (this.variant() === 'hero' || this.views.canGrab()));

  protected readonly row = computed<AcquisitionRow>(() => unitRow('unit', this.title(), this.detail(), this.view(), this.facts()));

  protected title(): string {
    return this.render(this.view().title);
  }

  protected detail(): string {
    return this.render(this.view().detail);
  }

  protected short(): string {
    return this.render(this.view().short);
  }

  private render(text: AcquisitionText | null): string {
    this.translate.currentLang();
    return text ? renderAcquisitionText(this.translate, text) : '';
  }
}
