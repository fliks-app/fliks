import { CdkVirtualScrollViewport, VIRTUAL_SCROLL_STRATEGY, VirtualScrollStrategy } from '@angular/cdk/scrolling';
import { afterNextRender, ApplicationRef, Directive, effect, forwardRef, inject, Injector, input, untracked } from '@angular/core';
import { Subject } from 'rxjs';
import { NavbarService } from '../../core/services/navbar.service';
import { VirtualGrid } from '../utils/infinite-scroll-list';
import { PageScrollWindowDirective } from './page-scroll-window.directive';

export interface RowRange {
  start: number;
  end: number;
}

/** Rows kept built past each edge of the screen. */
const BUFFER_ROWS = 3;

/** The next rows to hold: the visible ones at once, then one more per call up to the buffer, `down` side first.
 *  A fling that leaves the built rows behind gets the visible ones alone, so the grid catches up instead of trailing. */
export function nextRows(built: RowRange, visible: RowRange, total: number, down: boolean): RowRange {
  const min = Math.max(0, visible.start - BUFFER_ROWS);
  const max = Math.min(total, visible.end + BUFFER_ROWS);
  if (built.end <= visible.start || built.start >= visible.end) return visible;
  const start = Math.max(min, Math.min(built.start, visible.start));
  const end = Math.min(max, Math.max(built.end, visible.end));
  if (end < max && (down || start === min)) return { start, end: end + 1 };
  return { start: Math.max(min, start - 1), end };
}

/** The offset that keeps `title` in the top row once the columns change, that row showing as much of itself. */
export function sameTitleOffset(from: { offset: number; pitch: number; title: number }, to: { pitch: number; cols: number }): number {
  return (Math.floor(from.title / to.cols) + ((from.offset / from.pitch) % 1)) * to.pitch;
}

/** Drives a window-scrolling viewport off a {@link VirtualGrid}, and draws its empty cards where rows are still to come. */
@Directive({
  selector: 'cdk-virtual-scroll-viewport[cardGrid]',
  providers: [{ provide: VIRTUAL_SCROLL_STRATEGY, useExisting: forwardRef(() => CardGridDirective) }],
  host: {
    '[style.--card-tile]': 'cardGrid().tile()?.image',
    '[style.--card-tile-size]': 'cardGrid().tile()?.size',
    '[style.--card-tile-width]': 'cardGrid().tile()?.width',
    '[style.--card-tile-height.px]': 'cardGrid().fullRowsHeight()',
  },
})
export class CardGridDirective implements VirtualScrollStrategy {
  readonly cardGrid = input.required<VirtualGrid<unknown>>();
  private readonly page = inject(PageScrollWindowDirective);
  private readonly injector = inject(Injector);
  private viewport: CdkVirtualScrollViewport | null = null;
  private frame = 0;
  private lastOffset = 0;
  private down = true;
  /** Where the viewer is, and the grid it was read on. `title` outlives a move: read again off its row, every rotation would climb one. */
  private place = { offset: 0, pitch: 1, cols: 0, title: 0 };
  /** Offset the window moves to with the next render. */
  private moving: number | null = null;
  /** Part of the CDK contract; the pages derive their letter from the offset instead. */
  readonly scrolledIndexChange = new Subject<number>();

  constructor() {
    const app = inject(ApplicationRef);
    effect(() => {
      this.cardGrid().flush = () => {
        app.tick();
        // The viewport takes its new range in a microtask.
        queueMicrotask(() => app.tick());
      };
    });
    effect(() => {
      this.cardGrid().rowHeight();
      this.cardGrid().cols();
      // The CDK reads a new screen height 20 ms after the resize, too late for the rows of this frame.
      untracked(() => this.viewport?.checkViewportSize());
    });
    const navbar = inject(NavbarService);
    effect(() => {
      // A forward entry starts at the top, with no scroll to say so when the window already was; a return gets its restored one.
      if (this.page.pageScrollWindow()() || untracked(navbar.navigatedBack)) return;
      this.place.offset = 0;
      cancelAnimationFrame(this.frame);
      this.frame = requestAnimationFrame(() => this.grow());
    });
  }

  attach(viewport: CdkVirtualScrollViewport): void {
    this.viewport = viewport;
    this.onDataLengthChanged();
  }

  detach(): void {
    cancelAnimationFrame(this.frame);
    this.viewport = null;
    this.scrolledIndexChange.complete();
  }

  onDataLengthChanged(): void {
    const vp = this.viewport;
    if (!vp) return;
    vp.setTotalContentSize(vp.getDataLength() * this.cardGrid().rowHeight());
    this.onContentScrolled();
  }

  onContentScrolled(): void {
    const vp = this.viewport;
    if (!vp) return;
    const pitch = this.cardGrid().rowHeight();
    const total = vp.getDataLength();
    const cols = this.cardGrid().cols();
    const turned = cols !== this.place.cols;
    const moves = (turned || pitch !== this.place.pitch) && this.place.offset > 0 && !this.page.pageScrollWindow()();
    if (moves) this.moveTo(sameTitleOffset(this.place, { pitch, cols }));
    const offset = this.moving ?? vp.measureScrollOffset();
    // Before the first measure and between a resize and its own, the offset is read on a layout the rows were not cut for.
    if (this.cardGrid().fits()) {
      const title = moves || Math.abs(offset - this.place.offset) < 1 ? this.place.title : Math.floor(offset / pitch) * cols;
      this.place = { offset, pitch, cols, title };
    }
    if (offset !== this.lastOffset) this.down = offset > this.lastOffset;
    this.lastOffset = offset;
    // At least one: the first row is what the pitch is measured on.
    const onScreen = Math.max(1, Math.ceil(vp.getViewportSize() / pitch));
    const first = Math.max(0, Math.min(Math.floor(offset / pitch), total - onScreen));
    const visible = { start: first, end: Math.min(total, Math.max(first + onScreen, Math.ceil((offset + vp.getViewportSize()) / pitch))) };
    const built = vp.getRenderedRange();
    const next = turned ? visible : nextRows(built, visible, total, this.down);
    vp.setRenderedRange(next);
    vp.setRenderedContentOffset(Math.round(pitch * next.start));
    cancelAnimationFrame(this.frame);
    if (next.start !== built.start || next.end !== built.end) this.frame = requestAnimationFrame(() => this.grow());
  }

  /** With the render, which gives the document the height the offset needs. */
  private moveTo(offset: number): void {
    this.moving = offset;
    afterNextRender(
      () => {
        this.moving = null;
        const vp = this.viewport;
        // Not `measureScrollOffset`, which reads 0 above the grid.
        if (vp) window.scrollBy({ top: offset + vp.elementRef.nativeElement.getBoundingClientRect().top, behavior: 'instant' });
      },
      { injector: this.injector },
    );
  }

  /** Not on a parked page: the offset read there is another page's. */
  private grow(): void {
    if (!this.page.pageScrollWindow()()) this.onContentScrolled();
  }

  scrollToIndex(index: number, behavior: ScrollBehavior): void {
    this.viewport?.scrollToOffset(index * this.cardGrid().rowHeight(), behavior);
  }

  onContentRendered(): void {}
  onRenderedOffsetChanged(): void {}
}
