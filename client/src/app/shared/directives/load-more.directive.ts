import { DestroyRef, Directive, ElementRef, afterNextRender, inject, output } from '@angular/core';

/** Emits once when this element nears the viewport; render it only while a next page exists and none is loading,
 *  so a page too short to push it out loads the next one at once. */
@Directive({ selector: '[appLoadMore]' })
export class LoadMoreDirective {
  readonly appLoadMore = output<void>();

  constructor() {
    const el: HTMLElement = inject(ElementRef).nativeElement;
    const destroyRef = inject(DestroyRef);
    afterNextRender(() => {
      if (typeof IntersectionObserver === 'undefined') return;
      const io = new IntersectionObserver(
        ([entry], observer) => {
          if (!entry.isIntersecting) return;
          observer.disconnect();
          this.appLoadMore.emit();
        },
        { rootMargin: '0px 0px 100% 0px' },
      );
      io.observe(el);
      destroyRef.onDestroy(() => io.disconnect());
    });
  }
}
