import { Directive, effect, ElementRef, inject, input, output } from '@angular/core';

/** Emits when the element is within the margin of the viewport; turning the input off then on again re-checks, so it fires after each load while the element stays in view. */
@Directive({ selector: '[appInView]' })
export class InViewDirective {
  readonly appInView = input(true);
  readonly inView = output<void>();
  private readonly el = inject<ElementRef<HTMLElement>>(ElementRef);

  constructor() {
    effect((onCleanup) => {
      if (!this.appInView() || typeof IntersectionObserver === 'undefined') return;
      const io = new IntersectionObserver((entries) => entries.some((e) => e.isIntersecting) && this.inView.emit(), { rootMargin: '600px' });
      io.observe(this.el.nativeElement);
      onCleanup(() => io.disconnect());
    });
  }
}
