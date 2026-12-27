import { CdkVirtualScrollViewport, VIRTUAL_SCROLL_STRATEGY, VirtualScrollStrategy } from '@angular/cdk/scrolling';
import { Directive, effect, forwardRef, inject, input, untracked } from '@angular/core';
import { Subject } from 'rxjs';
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
  private viewport: CdkVirtualScrollViewport | null = null;
  private frame = 0;
  private lastOffset = 0;
  private down = true;
  /** Part of the CDK contract; the pages derive their letter from the offset instead. */
  readonly scrolledIndexChange = new Subject<number>();

  constructor() {
    effect(() => {
      this.cardGrid().rowHeight();
      // Read so that a page coming back resumes growing its margins.
      if (this.page.pageScrollWindow()()) return;
      untracked(() => this.onDataLengthChanged());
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
    const offset = vp.measureScrollOffset();
    if (offset !== this.lastOffset) this.down = offset > this.lastOffset;
    this.lastOffset = offset;
    // At least one: the first row is what the pitch is measured on.
    const onScreen = Math.max(1, Math.ceil(vp.getViewportSize() / pitch));
    const first = Math.max(0, Math.min(Math.floor(offset / pitch), total - onScreen));
    const visible = { start: first, end: Math.min(total, Math.max(first + onScreen, Math.ceil((offset + vp.getViewportSize()) / pitch))) };
    const built = vp.getRenderedRange();
    const next = nextRows(built, visible, total, this.down);
    vp.setRenderedRange(next);
    vp.setRenderedContentOffset(Math.round(pitch * next.start));
    cancelAnimationFrame(this.frame);
    if (next.start !== built.start || next.end !== built.end) this.frame = requestAnimationFrame(() => this.grow());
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
