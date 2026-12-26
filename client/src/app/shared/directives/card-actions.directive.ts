import { Directive, ElementRef, inject, input, OnDestroy } from '@angular/core';
import { Capacitor } from '@capacitor/core';
import { CardAction, CardActionsService } from '../../core/services/card-actions.service';
import { TvService } from '../../core/services/tv.service';

/** Put on a card's focusable host to open the contextual actions panel: TV registers actions on focus,
 * native mobile on the platform long-press (`contextmenu`, sent by the iOS shell); web desktop is a no-op. */
@Directive({
  selector: '[appCardActions]',
  exportAs: 'appCardActions',
})
export class CardActionsDirective implements OnDestroy {
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);
  private readonly service = inject(CardActionsService);
  private readonly tv = inject(TvService);
  private readonly isNativePlatform = Capacitor.isNativePlatform();
  private readonly isMobileNative = this.isNativePlatform && !this.tv.isTv();

  /** Resolves the actions when the card becomes active (focus, long-press), so idle cards build no menu. */
  readonly appCardActions = input<() => CardAction[] | null | undefined>(() => []);
  /** Optional title shown atop the panel (typically the card title). */
  readonly actionsTitle = input<string>('');
  /** Optional poster/thumbnail shown in the panel header. */
  readonly actionsImageUrl = input<string | null>(null);
  /** Aspect of the header thumbnail (portrait poster vs landscape still). */
  readonly actionsImageAspect = input<'portrait' | 'landscape'>('portrait');
  /** Optional secondary line under the title in the panel header (e.g. year). */
  readonly actionsSubtitle = input<string>('');

  private boundHandlers: { type: string; fn: (e: Event) => void }[] = [];

  constructor() {
    if (this.tv.isTv()) {
      this.attach('focus', this.onFocus);
      this.attach('blur', this.onBlur);
    } else if (this.isMobileNative) {
      this.attach('contextmenu', this.onContextMenu);
    }
  }

  ngOnDestroy() {
    for (const { type, fn } of this.boundHandlers) {
      this.host.nativeElement.removeEventListener(type, fn);
    }
  }

  private attach(type: string, fn: (e: any) => void, opts?: AddEventListenerOptions) {
    const bound = fn.bind(this) as (e: Event) => void;
    this.host.nativeElement.addEventListener(type, bound, opts);
    this.boundHandlers.push({ type, fn: bound });
  }

  private currentActions(): CardAction[] {
    return (this.appCardActions()() ?? []).filter((a) => !!a);
  }

  // ── TV: focus-driven registry ──────────────────────────────────────────
  private onFocus() {
    const actions = this.currentActions();
    if (!actions.length) return;
    this.service.register({
      actions,
      refresh: () => this.currentActions(),
      anchor: this.host.nativeElement,
      title: this.actionsTitle(),
      imageUrl: this.actionsImageUrl(),
      imageAspect: this.actionsImageAspect(),
      subtitle: this.actionsSubtitle(),
    });
  }

  private onBlur() {
    this.service.clear(this.host.nativeElement);
  }

  // ── Mobile: long-press ─────────────────────────────────────────────────
  private openPanel(actions: CardAction[]) {
    this.service.register({
      actions,
      anchor: this.host.nativeElement,
      title: this.actionsTitle(),
      imageUrl: this.actionsImageUrl(),
      imageAspect: this.actionsImageAspect(),
      subtitle: this.actionsSubtitle(),
    });
    this.service.show();
    this.swallowGestureEnd();
  }

  // On window: the lift may land outside the host (a forwarding caption). A press with no touch behind it
  // (mouse) disarms on the next touchstart instead of eating that tap.
  private swallowGestureEnd() {
    const types = ['touchstart', 'touchend', 'touchcancel'];
    const end = (e: Event) => {
      for (const t of types) window.removeEventListener(t, end, true);
      if (e.type === 'touchstart') return;
      // WebKit hit-tests the compat click at the release point (the new sheet backdrop) and would dismiss the panel.
      if (e.cancelable) e.preventDefault();
      this.swallowNextClick();
    };
    for (const t of types) window.addEventListener(t, end, true);
  }

  /** Eat the one click that closes out the long-press gesture. Self-disarms on
   *  the first click or after 300 ms, so a deliberate tap is never lost. */
  private swallowNextClick() {
    if (typeof window === 'undefined') return;
    let timer = 0;
    const swallow = (ev: Event) => {
      ev.stopPropagation();
      ev.preventDefault();
      disarm();
    };
    const disarm = () => {
      window.clearTimeout(timer);
      window.removeEventListener('click', swallow, true);
    };
    timer = window.setTimeout(disarm, 300);
    window.addEventListener('click', swallow, { capture: true });
  }

  /** Also bound by hosts whose long-press area reaches past this element (a card caption). */
  onContextMenu(e: Event) {
    if (!this.isMobileNative) return;
    const actions = this.currentActions();
    if (!actions.length) return;
    // Only a handled press is consumed, so the platform haptic means a menu opened.
    e.preventDefault();
    this.openPanel(actions);
  }
}
