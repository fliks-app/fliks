import {
  Component,
  computed,
  effect,
  inject,
  signal,
} from '@angular/core';
import { NgTemplateOutlet } from '@angular/common';
import { RouterLink } from '@angular/router';
import { TranslatePipe } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { contributionIcon, icons } from '../../icons';
import { CardAction, CardActionsService } from '../../../core/services/card-actions.service';
import { TvService } from '../../../core/services/tv.service';
import { DeviceService } from '../../../core/services/device.service';
import { PopoverMenuComponent } from '../popover-menu';
import { ResolveUrlPipe } from '../../../core/pipes/resolve-url.pipe';
import { CachedSrcDirective } from '../../directives/cached-src.directive';

/** Singleton cards actions menu mounted at layout level; reads `CardActionsService` and delegates all chrome to `app-popover-menu`. */
@Component({
  selector: 'app-card-actions-panel',
  imports: [
    CachedSrcDirective,
    TranslatePipe,
    PopoverMenuComponent,
    ResolveUrlPipe,
    NgTemplateOutlet,
    RouterLink, LucideDynamicIcon,
  ],
  templateUrl: './card-actions-panel.html',
})
export class CardActionsPanelComponent {
  protected readonly icons = icons;

  protected readonly iconOf = contributionIcon;

  readonly service = inject(CardActionsService);
  private readonly tv = inject(TvService);
  private readonly device = inject(DeviceService);

  /** Same condition `app-popover-menu` uses for a sheet over a dropdown: no room for a flyout, so a submenu takes over with a back row. */
  protected readonly sheet = computed(() => this.tv.isTv() || this.device.isTouch());

  readonly actions = computed(() => this.service.actions() ?? []);
  readonly title = this.service.title;
  readonly imageUrl = this.service.imageUrl;
  readonly imageAspect = this.service.imageAspect;
  readonly subtitle = this.service.subtitle;

  /** `button` under the ⋯ trigger, right edges flush; `card-top` overlays from the card's top edge; `card` centres under the figure. */
  readonly placement = computed(() => {
    switch (this.service.placement()) {
      case 'button':
        return 'bottom-end';
      case 'card-top':
        return 'start-end';
      default:
        return 'bottom-center';
    }
  });
  /** Compact under the ⋯ button; about the card's width under a figure. */
  readonly width = computed(() => {
    const anchor = this.service.anchor();
    // Wider than a card menu used to need: the rows now include submenu parents
    // and longer labels, and a wrapped row reads badly.
    if (this.service.placement() !== 'card' || !anchor) return 280;
    return Math.min(340, Math.max(280, anchor.getBoundingClientRect().width));
  });

  constructor() {
    // Collapse on every open: a group left unfolded from last time would make
    // the menu a different height than the one the user reached for.
    effect(() => {
      if (this.service.open()) {
        this.closeSub();
        this.slide.set('');
      }
    });
  }

  onClose() {
    this.service.close();
  }

  /** The open submenus, outermost first, each with the row it hangs off. */
  private readonly path = signal<{ action: CardAction; anchor: HTMLElement }[]>([]);
  protected readonly depth = computed(() => this.path().length);

  /** Which way the sheet panel last moved, so the incoming list slides in
   *  from the matching side. */
  protected readonly slide = signal<'' | 'back'>('');

  /** Submenu shown in place of the root list (sheet only). */
  protected readonly sheetSub = computed(() => (this.sheet() ? (this.path().at(-1)?.action ?? null) : null));

  isOpen(a: CardAction): boolean {
    return this.path().some((p) => p.action === a);
  }

  protected anchorOf(a: CardAction): HTMLElement | null {
    return this.path().find((p) => p.action === a)?.anchor ?? null;
  }

  openSub(a: CardAction, anchor: HTMLElement, depth: number) {
    const outer = this.path().slice(0, depth);
    this.path.set(this.isOpen(a) ? outer : [...outer, { action: a, anchor }]);
  }

  /** Sheet back row: one level up, the list sliding back in from the left. */
  back() {
    this.slide.set('back');
    this.closeFrom(this.path().length - 1);
  }

  /** Dropped with the anchors: this panel is a singleton, and an element from a destroyed page would still position the next flyout. */
  closeFrom(depth: number) {
    this.path.update((p) => p.slice(0, Math.max(0, depth)));
  }

  closeSub() {
    this.closeFrom(0);
  }

  /** A link row navigates on its own; the panel just gets out of the way. */
  closeForRoute() {
    this.service.close();
  }

  trigger(action: CardAction) {
    if (action.disabled) return;
    // The flyout is a second panel, so closing the main one does not take it.
    this.closeSub();
    this.service.close();
    // Defer so the close transition lands before the action navigates/mutates.
    queueMicrotask(() => action.run());
  }
}
