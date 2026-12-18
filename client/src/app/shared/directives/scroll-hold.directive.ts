import { DestroyRef, Directive, ElementRef, afterNextRender, inject } from '@angular/core';

/** Keeps the host tall enough for the current scroll, so content that shrinks under it never drags the page up.
 *  The hold follows the scroll: scrolling up releases it, and nothing below the content can be scrolled to. */
@Directive({ selector: '[appScrollHold]' })
export class ScrollHoldDirective {
  constructor() {
    const host = inject<ElementRef<HTMLElement>>(ElementRef).nativeElement;
    const destroy = inject(DestroyRef);
    let frame = 0;
    const hold = () => {
      frame = 0;
      const r = host.getBoundingClientRect();
      const doc = document.documentElement.scrollHeight;
      const below = doc - window.scrollY - r.bottom;
      // Safari's rubber band reports a scrollY past the end: holding that would grow the page on every bounce.
      const top = r.top + window.scrollY - Math.min(window.scrollY, doc - window.innerHeight);
      host.style.minHeight = `${Math.max(0, Math.floor(window.innerHeight - top - below))}px`;
    };
    const schedule = () => (frame ||= requestAnimationFrame(hold));
    afterNextRender(() => {
      hold();
      window.addEventListener('scroll', schedule, { passive: true });
      window.addEventListener('resize', schedule, { passive: true });
      destroy.onDestroy(() => {
        cancelAnimationFrame(frame);
        window.removeEventListener('scroll', schedule);
        window.removeEventListener('resize', schedule);
      });
    });
  }
}
