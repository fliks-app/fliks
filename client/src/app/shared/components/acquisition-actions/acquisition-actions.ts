import { NgTemplateOutlet } from '@angular/common';
import { Component, computed, inject, input, output, signal } from '@angular/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { acquisitionRunner } from '../../../core/acquisition/acquisition-actions.service';
import { acquisitionIcon, renderAcquisitionAction, type AcquisitionFacts } from '../../../core/acquisition/acquisition-view';
import { MD_BREAKPOINT_QUERY, mediaQuerySignal } from '../../../core/utils/viewport';
import { TvRowDirective } from '../../directives/tv-row.directive';
import { PopoverMenuComponent } from '../popover-menu';
import type { AcquisitionAction, AcquisitionActionId } from '../../utils/acquisition-status';

/** The buttons of an acquisition state, right-aligned; the state's own action leads.
 *  A small screen shows the first one and keeps the others in a menu. */
@Component({
  selector: 'app-acquisition-actions',
  imports: [LucideDynamicIcon, NgTemplateOutlet, PopoverMenuComponent, TranslatePipe, TvRowDirective],
  templateUrl: './acquisition-actions.html',
  host: { class: 'ms-auto' },
})
export class AcquisitionActionsComponent {
  protected readonly icon = acquisitionIcon;
  protected readonly moreIcon = acquisitionIcon('EllipsisVertical');
  private readonly wide = mediaQuerySignal(MD_BREAKPOINT_QUERY);
  private readonly translate = inject(TranslateService);

  readonly actions = input.required<readonly AcquisitionAction[]>();
  readonly target = input.required<AcquisitionFacts>();
  /** Nothing waits on the viewer: a small screen keeps every action in the menu. */
  readonly quiet = input(false);
  /** A button the page runs itself. */
  readonly act = output<{ id: AcquisitionActionId }>();

  protected readonly runner = acquisitionRunner((id) => this.act.emit({ id }));

  protected readonly menuOpen = signal(false);
  protected readonly shown = computed(() => {
    const all = this.actions();
    return this.wide() || all.length < 2 ? all : all.slice(0, this.quiet() ? 0 : 1);
  });
  protected readonly menu = computed(() => this.actions().slice(this.shown().length));

  protected label(a: AcquisitionAction): string {
    this.translate.currentLang();
    return renderAcquisitionAction(this.translate, a);
  }
}
