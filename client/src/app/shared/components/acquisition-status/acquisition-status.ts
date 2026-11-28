import { Component, computed, inject, input, output, resource, signal } from '@angular/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { TranslateService } from '@ngx-translate/core';
import { AcquisitionActionsService } from '../../../core/acquisition/acquisition-actions.service';
import {
  PAGE_ACQUISITION_ACTIONS,
  AcquisitionViewService,
  acquisitionActionContext,
  acquisitionIcon,
  renderAcquisitionAction,
  renderAcquisitionText,
  type AcquisitionFacts,
} from '../../../core/acquisition/acquisition-view';
import { TvRowDirective } from '../../directives/tv-row.directive';
import { TONE_TEXT, type AcquisitionAction, type AcquisitionActionId, type AcquisitionTone } from '../../utils/acquisition-status';
import { AcquisitionStepperComponent } from '../acquisition-stepper/acquisition-stepper';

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
  imports: [LucideDynamicIcon, TvRowDirective, AcquisitionStepperComponent],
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
  protected readonly busy = signal<ReadonlySet<AcquisitionActionId>>(new Set());

  /** The banner shows the stepper to admins only; the hero shows it to everyone. */
  protected readonly stepper = computed(() => this.view().showStepper && (this.variant() === 'hero' || this.views.canGrab()));

  protected title(): string {
    this.translate.currentLang();
    const t = renderAcquisitionText(this.translate, this.view().title);
    return this.variant() === 'banner' || /[.…!?]$/.test(t) ? t : `${t}.`;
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

  protected async run(a: AcquisitionAction): Promise<void> {
    if (PAGE_ACQUISITION_ACTIONS.has(a.id)) {
      this.act.emit({ id: a.id });
      return;
    }
    if (this.busy().has(a.id)) return;
    this.busy.update((s) => new Set(s).add(a.id));
    try {
      await this.actions.run(a.id, acquisitionActionContext(this.facts()));
    } finally {
      this.busy.update((s) => {
        const next = new Set(s);
        next.delete(a.id);
        return next;
      });
    }
  }
}
