import { Component, computed, inject, input, output, resource } from '@angular/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { TranslateService } from '@ngx-translate/core';
import { AcquisitionActionsService, acquisitionRunner } from '../../../core/acquisition/acquisition-actions.service';
import {
  AcquisitionViewService,
  acquisitionIcon,
  renderAcquisitionAction,
  renderAcquisitionText,
  type AcquisitionFacts,
} from '../../../core/acquisition/acquisition-view';
import { TvRowDirective } from '../../directives/tv-row.directive';
import { TONE_TEXT, type AcquisitionAction, type AcquisitionActionId, type AcquisitionTone } from '../../utils/acquisition-status';
import { AcquisitionFormatService } from '../../../core/acquisition/acquisition-format';
import { AcquisitionStepperComponent } from '../acquisition-stepper/acquisition-stepper';
import { AcquisitionRowComponent, unitRow, type AcquisitionRow } from '../acquisition-row/acquisition-row';

const BANNER: Record<AcquisitionTone, string> = {
  neutral: 'bg-base-content/5 border-base-content/15',
  info: 'bg-info/10 border-info/30',
  warning: 'bg-warning/10 border-warning/30',
  error: 'bg-error/10 border-error/30',
  success: 'bg-success/10 border-success/30',
};

/** The block of a title or unit without its file: stepper, the one sentence that says where it stands, and the buttons.
 *  `banner` is the boxed form above a season's episodes. Renders nothing once the file exists or while an upgrade only shows the chip. */
@Component({
  selector: 'app-acquisition-status',
  imports: [LucideDynamicIcon, TvRowDirective, AcquisitionStepperComponent, AcquisitionRowComponent],
  templateUrl: './acquisition-status.html',
  host: { class: 'block' },
})
export class AcquisitionStatusComponent {
  protected readonly toneText = TONE_TEXT;
  protected readonly bannerTone = BANNER;
  protected readonly icon = acquisitionIcon;

  private readonly translate = inject(TranslateService);
  private readonly actions = inject(AcquisitionActionsService);
  private readonly views = inject(AcquisitionViewService);
  private readonly format = inject(AcquisitionFormatService);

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
  /** The release of the season's pack, for those who may see queue rows; loaded once per queue row. */
  private readonly queueId = computed(() => (this.variant() === 'banner' && this.views.canGrab() ? (this.facts().unit?.transfer?.queueId ?? null) : null));
  protected readonly releaseName = resource({
    params: () => this.queueId() ?? undefined,
    loader: async () => (await this.actions.rowOf(this.facts().mediaId, this.facts().unit?.transfer))?.sourceTitle ?? null,
  }).value;
  protected readonly runner = acquisitionRunner((id) => this.act.emit({ id }));

  /** The banner shows the stepper to admins only; the hero shows it to everyone. */
  protected readonly stepper = computed(() => this.view().showStepper && (this.variant() === 'hero' || this.views.canGrab()));

  protected readonly row = computed<AcquisitionRow>(() => unitRow('unit', this.title(), this.detail(), this.view(), this.facts(), this.format.format));

  protected title(): string {
    this.translate.currentLang();
    return renderAcquisitionText(this.translate, this.view().title);
  }

  protected detail(): string {
    this.translate.currentLang();
    const d = this.view().detail;
    return d ? renderAcquisitionText(this.translate, d) : '';
  }

  protected label(a: AcquisitionAction): string {
    this.translate.currentLang();
    return renderAcquisitionAction(this.translate, a);
  }

}
