import { Directive, ElementRef, inject, input, OnDestroy } from '@angular/core';
import { Capacitor } from '@capacitor/core';
import { CardAction, CardActionsService } from '../../core/services/card-actions.service';
import { TvService } from '../../core/services/tv.service';

// A touch landing within this window of a scroll is stopping a fling, not pressing a card.
const SCROLL_SETTLE_MS = 150;
let lastScrollAt = -Infinity;
let scrollTracked = false;
function trackScroll() {
  if (scrollTracked || typeof document === 'undefined') return;
  scrollTracked = true;
  document.addEventListener('scroll', () => (lastScrollAt = performance.now()), { capture: true, passive: true });
}

/** Put on a card's focusable host to open the contextual actions panel: TV registers actions on focus,
 * Android on the WebView's own long-press (`contextmenu`), iOS on a 500 ms timer; web desktop is a no-op. */
@Directive({
  selector: '[appCardActions]',
})
export class CardActionsDirective implements OnDestroy {
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);
  private readonly service = inject(CardActionsService);
  private readonly tv = inject(TvService);
  private readonly isNativePlatform = Capacitor.isNativePlatform();
  private readonly isMobileNative = this.isNativePlatform && !this.tv.isTv();
  // Android's gesture detector honours the system hold delay, touch slop and scroll, and vibrates.
  private readonly nativeLongPress = this.isMobileNative && Capacitor.getPlatform() === 'android';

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

  private longPressTimer: number | null = null;
  private longPressFired = false;
  private touchStartX = 0;
  private touchStartY = 0;
  private boundHandlers: { type: string; fn: (e: Event) => void }[] = [];

  constructor() {
    if (this.tv.isTv()) {
      this.attach('focus', this.onFocus);
      this.attach('blur', this.onBlur);
    } else if (this.isMobileNative) {
      this.attach('touchend', this.onTouchEnd);
      this.attach('touchcancel', this.onTouchEnd);
      this.attach('contextmenu', this.onContextMenu);
      if (!this.nativeLongPress) {
        trackScroll();
        this.attach('touchstart', this.onTouchStart, { passive: true });
        this.attach('touchmove', this.onTouchMove, { passive: true });
      }
    }
  }

  ngOnDestroy() {
    this.cancelLongPress();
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
  private onTouchStart(e: TouchEvent) {
    const actions = this.currentActions();
    if (!actions.length) return;
    this.longPressFired = false;
    const pressedAt = performance.now();
    if (pressedAt - lastScrollAt < SCROLL_SETTLE_MS) return;
    const t = e.touches[0];
    this.touchStartX = t?.clientX ?? 0;
    this.touchStartY = t?.clientY ?? 0;
    this.longPressTimer = window.setTimeout(() => {
      this.longPressTimer = null;
      if (lastScrollAt > pressedAt) return;
      this.openPanel(actions);
    }, 500);
  }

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
    this.longPressFired = true;
  }

  private onTouchMove(e: TouchEvent) {
    if (this.longPressTimer === null) return;
    const t = e.touches[0];
    if (!t) return;
    if (Math.abs(t.clientX - this.touchStartX) > 10 || Math.abs(t.clientY - this.touchStartY) > 10) {
      this.cancelLongPress();
    }
  }

  private onTouchEnd(e: TouchEvent) {
    this.cancelLongPress();
    if (!this.longPressFired) return;
    this.longPressFired = false;
    // WebKit hit-tests the compat click at the release point (the new sheet backdrop) and would dismiss the panel; swallow it.
    if (e.cancelable) e.preventDefault();
    this.swallowNextClick();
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

  private onContextMenu(e: Event) {
    e.preventDefault();
    if (!this.nativeLongPress) return;
    const actions = this.currentActions();
    if (actions.length) this.openPanel(actions);
  }

  private cancelLongPress() {
    if (this.longPressTimer !== null) {
      clearTimeout(this.longPressTimer);
      this.longPressTimer = null;
    }
  }
}
