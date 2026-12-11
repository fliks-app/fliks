import { DestroyRef, Directive, ElementRef, afterNextRender, inject } from '@angular/core';

/** Slides the underline of a `.media-tabs` row to its selected tab. */
@Directive({ selector: '.media-tabs' })
export class MediaTabsDirective {
  constructor() {
    const nav = inject<ElementRef<HTMLElement>>(ElementRef).nativeElement;
    const destroy = inject(DestroyRef);
    const place = () => {
      const tab = nav.querySelector<HTMLElement>('[aria-selected="true"]');
      nav.style.setProperty('--tab-x', `${tab?.offsetLeft ?? 0}px`);
      nav.style.setProperty('--tab-w', `${tab?.offsetWidth ?? 0}px`);
      nav.toggleAttribute('data-fade-start', nav.scrollLeft > 1);
      nav.toggleAttribute('data-fade-end', nav.scrollLeft + nav.clientWidth < nav.scrollWidth - 1);
    };
    afterNextRender(() => {
      place();
      // The first placement jumps; only later changes slide.
      requestAnimationFrame(() => nav.classList.add('media-tabs-ready'));
      const mutations = new MutationObserver(place);
      mutations.observe(nav, { subtree: true, childList: true, attributes: true, attributeFilter: ['aria-selected'] });
      const resize = new ResizeObserver(place);
      resize.observe(nav);
      nav.addEventListener('scroll', place, { passive: true });
      destroy.onDestroy(() => {
        mutations.disconnect();
        resize.disconnect();
      });
    });
  }
}
