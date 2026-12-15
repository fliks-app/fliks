import { Component, DestroyRef, ElementRef, afterNextRender, inject, viewChild } from '@angular/core';
import { DeviceService } from '../../../core/services/device.service';
import { PageScrollerService } from '../../../core/services/page-scroller.service';

const MIN_THUMB_PX = 32;

/** Where scrollbars take layout room, the page's own one floats over it instead, so a page that gains one never shifts. */
@Component({
  selector: 'app-page-scrollbar',
  templateUrl: './page-scrollbar.html',
  styleUrl: './page-scrollbar.css',
})
export class PageScrollbarComponent {
  private readonly thumbRef = viewChild.required<ElementRef<HTMLElement>>('thumb');
  private readonly device = inject(DeviceService);
  private readonly scroller = inject(PageScrollerService);
  private readonly destroyRef = inject(DestroyRef);

  constructor() {
    afterNextRender(() => {
      if (!this.device.isTv() && hasClassicScrollbars()) this.start(this.thumbRef().nativeElement);
    });
  }

  private start(thumb: HTMLElement): void {
    const html = document.documentElement;
    html.classList.add('custom-scrollbar');
    let frame = 0;
    let range = 0;
    let travel = 0;

    const place = () => {
      frame = 0;
      const view = window.innerHeight;
      range = html.scrollHeight - view;
      thumb.hidden = range <= 0;
      if (range <= 0) return;
      const size = Math.max(MIN_THUMB_PX, (view * view) / html.scrollHeight);
      travel = view - size;
      thumb.style.height = `${size}px`;
      thumb.style.transform = `translateY(${(this.scroller.offset() / range) * travel}px)`;
    };
    const schedule = () => (frame ||= requestAnimationFrame(place));

    const onPointerDown = (down: PointerEvent) => {
      if (down.button !== 0) return;
      down.preventDefault();
      thumb.setPointerCapture(down.pointerId);
      thumb.classList.add('dragging');
      const startY = down.clientY;
      const startTop = this.scroller.offset();
      const move = (e: PointerEvent) => this.scroller.scrollTo(startTop + ((e.clientY - startY) * range) / travel);
      thumb.addEventListener('pointermove', move);
      thumb.addEventListener('lostpointercapture', () => {
        thumb.removeEventListener('pointermove', move);
        thumb.classList.remove('dragging');
      }, { once: true });
    };

    const scroll = this.scroller.changes().subscribe(schedule);
    const resize = new ResizeObserver(schedule);
    resize.observe(document.body);
    window.addEventListener('resize', schedule);
    thumb.addEventListener('pointerdown', onPointerDown);
    schedule();

    this.destroyRef.onDestroy(() => {
      scroll.unsubscribe();
      resize.disconnect();
      window.removeEventListener('resize', schedule);
      cancelAnimationFrame(frame);
      html.classList.remove('custom-scrollbar');
    });
  }
}

/** True where the platform's scrollbars take layout room (Windows, Linux), not where they overlay (macOS, mobile). */
function hasClassicScrollbars(): boolean {
  const probe = document.createElement('div');
  probe.style.cssText = 'position:absolute;top:-999px;width:100px;height:100px;overflow:scroll';
  document.body.append(probe);
  const classic = probe.offsetWidth > probe.clientWidth;
  probe.remove();
  return classic;
}
