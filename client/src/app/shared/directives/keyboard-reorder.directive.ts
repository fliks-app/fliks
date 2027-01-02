import { Directive, ElementRef, Injector, afterNextRender, booleanAttribute, inject, input, output, signal } from '@angular/core';
import { CdkDragDrop, CdkDropList } from '@angular/cdk/drag-drop';
import { DismissableStackService } from '../../core/services/dismissable-stack.service';
import { TvService } from '../../core/services/tv.service';
import { arrowDir } from '../../core/services/tv-spatial-nav.service';

const ITEM = '[cdkDrag]';
const HANDLE = '[cdkDragHandle], [data-reorder-handle]';
const SLIDE_MS = 220;
const REPEAT_MIN_INTERVAL_MS = 100;

/** What a keyboard move shares with a pointer drop, so one handler takes both. */
export type ReorderEvent = Pick<CdkDragDrop<unknown>, 'previousIndex' | 'currentIndex'>;

/** Remote and keyboard reordering of a `cdkDropList`: Enter on a handle picks its item up, arrows move it, Enter drops it,
 *  Back puts it back. Nothing is emitted before the drop. An item without a handle stays put and is never crossed. */
@Directive({
  selector: '[cdkDropList][appKeyboardReorder]',
  exportAs: 'reorder',
  host: { '(keydown)': 'onKey($event)', '(focusout)': 'onFocusOut($event)' },
})
export class KeyboardReorderDirective {
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef).nativeElement;
  private readonly injector = inject(Injector);
  private readonly list = inject(CdkDropList);
  private readonly tv = inject(TvService);
  private readonly dismissStack = inject(DismissableStackService);

  /** Moving past the last item arms a trash that Enter empties. */
  readonly removable = input(false, { transform: booleanAttribute });
  readonly moved = output<ReorderEvent>();
  readonly removed = output<number>();

  readonly held = signal<HTMLElement | null>(null);
  readonly overTrash = signal(false);
  /** The item whose place the held one takes: an index would go stale when the list changes meanwhile. */
  private over: HTMLElement | null = null;
  private slides: Animation[] = [];
  private lastStepAt = 0;

  constructor() {
    // A TV pointer has no drag, its click picks up and drops. Captured: a row's own click must not run too.
    this.host.addEventListener('click', (e) => this.onClick(e), { capture: true });
  }

  protected onKey(e: KeyboardEvent): void {
    if (this.held()?.isConnected === false) this.cancel();
    const enter = e.key === 'Enter' || e.keyCode === 13;
    const dir = arrowDir(e);
    if (!this.held()) {
      const handle = enter ? this.handleAt(e.target, HANDLE) : null;
      if (!handle) return;
      if (!e.repeat) this.pickUp(handle);
    } else if (enter) {
      if (!e.repeat) this.drop();
    } else if (e.key === 'Escape') {
      this.cancel();
    } else if (dir) {
      const [back, forward] = this.vertical() ? ['up', 'down'] : ['left', 'right'];
      const tooSoon = e.repeat && Date.now() - this.lastStepAt < REPEAT_MIN_INTERVAL_MS;
      if (!tooSoon && (dir === back || dir === forward)) this.step(dir === back ? -1 : 1);
    } else {
      return;
    }
    // Held, every arrow belongs here: the spatial nav and the page must not move focus or seek.
    e.preventDefault();
    e.stopPropagation();
  }

  private onClick(e: MouseEvent): void {
    const handle = this.tv.isTv() ? this.handleAt(e.target, '[cdkDragHandle]') : null;
    if (!handle) return;
    e.stopPropagation();
    if (this.held()) this.drop();
    else this.pickUp(handle);
  }

  /** Focus leaving the held item without a drop puts it back. */
  protected onFocusOut(e: FocusEvent): void {
    const held = this.held();
    if (held && !held.contains(e.relatedTarget as Node | null)) this.cancel();
  }

  private pickUp(handle: HTMLElement): void {
    const item = handle.closest<HTMLElement>(ITEM)!;
    this.held.set(item);
    this.over = item;
    item.classList.add(this.vertical() ? 'reorder-held-y' : 'reorder-held');
    this.host.classList.toggle('reorder-holding', this.vertical());
    // The spatial nav leaves arrows alone on these, so they reach this directive.
    handle.setAttribute('data-tv-skip-spatial', '');
    handle.setAttribute('data-tv-own-vertical', '');
    handle.focus({ preventScroll: true });
    this.dismissStack.push(this.cancel, () => item.isConnected && this.held() === item);
  }

  private step(by: 1 | -1): void {
    this.lastStepAt = Date.now();
    if (this.overTrash()) {
      if (by < 0) this.overTrash.set(false);
      return;
    }
    const { items, from, to } = this.position();
    const next = items[to + by];
    if (next?.querySelector(HANDLE)) {
      this.over = next;
      this.place(items, from, to + by);
    } else if (!next && by > 0 && this.removable()) {
      this.overTrash.set(true);
    }
  }

  private drop(): void {
    const { items, from, to } = this.position();
    const removing = this.overTrash();
    this.release();
    if (removing) this.removed.emit(from);
    else if (from !== to) this.moved.emit({ previousIndex: from, currentIndex: to });
    // The list re-renders in its new order, which blurs the moved node: only then do the slides go and the focus return.
    afterNextRender(
      () => {
        this.stopSlides();
        for (const el of items) el.style.transform = '';
        const now = this.items();
        now[Math.min(removing ? from : to, now.length - 1)]?.querySelector<HTMLElement>(HANDLE)?.focus({ preventScroll: true });
      },
      { injector: this.injector },
    );
  }

  private readonly cancel = (): void => {
    const { items, from } = this.position();
    this.place(items, from, from);
    this.release();
  };

  private release(): void {
    const item = this.held();
    this.dismissStack.remove(this.cancel);
    this.held.set(null);
    this.overTrash.set(false);
    this.over = null;
    item?.classList.remove('reorder-held', 'reorder-held-y');
    this.host.classList.remove('reorder-holding');
    for (const el of item?.querySelectorAll(HANDLE) ?? []) {
      el.removeAttribute('data-tv-skip-spatial');
      el.removeAttribute('data-tv-own-vertical');
    }
  }

  /** Shows the item `from` at `to` with transforms alone, its neighbours closing the gap it leaves. */
  private place(items: HTMLElement[], from: number, to: number): void {
    const start = (el: HTMLElement) => (this.vertical() ? el.offsetTop : el.offsetLeft);
    const end = (el: HTMLElement) => start(el) + (this.vertical() ? el.offsetHeight : el.offsetWidth);
    const held = items[from];
    if (!held) {
      this.stopSlides();
      for (const el of items) el.style.transform = '';
      return;
    }
    const down = to > from;
    const travel = down ? end(items[to]) - end(held) : start(items[to]) - start(held);
    const gap = to === from ? 0 : down ? start(held) - start(items[from + 1]) : end(held) - end(items[from - 1]);
    // The scroll jumps and every slide starts from where its element was on screen: two animations would pull the row both ways.
    const all = [...items, ...this.around(items)];
    const rects = () => all.map((el) => el.getBoundingClientRect());
    const before = rects();
    this.stopSlides();
    items.forEach((el, i) => {
      const by = i === from ? travel : i >= Math.min(from, to) && i <= Math.max(from, to) ? gap : 0;
      el.style.transform = by ? `translate${this.vertical() ? 'Y' : 'X'}(${by}px)` : '';
    });
    held.scrollIntoView({ block: 'nearest', inline: 'nearest', behavior: 'instant' });
    if (matchMedia('(prefers-reduced-motion: reduce)').matches) return;
    const after = rects();
    const onScreen = (r: DOMRect) => r.bottom > 0 && r.top < innerHeight;
    all.forEach((el, i) => {
      const x = before[i].left - after[i].left;
      const y = before[i].top - after[i].top;
      if ((Math.abs(x) < 1 && Math.abs(y) < 1) || !(onScreen(before[i]) || onScreen(after[i]))) return;
      const end = el.style.transform;
      const frames = [{ transform: `translate(${x}px, ${y}px) ${end}` }, { transform: `translate(0px, 0px) ${end}` }];
      this.slides.push(el.animate(frames, { duration: SLIDE_MS, easing: 'ease-out' }));
    });
  }

  /** What a scroll moves along with the items: the elements beside the list and beside each of its ancestors. */
  private around(items: HTMLElement[]): HTMLElement[] {
    const out = Array.from(this.host.children).filter((el) => !items.some((item) => el.contains(item)));
    for (let el = this.host; el.parentElement && el !== document.body; el = el.parentElement) {
      for (const sibling of Array.from(el.parentElement.children)) if (sibling !== el) out.push(sibling);
    }
    return out.filter((el) => el instanceof HTMLElement);
  }

  private stopSlides(): void {
    for (const s of this.slides) s.cancel();
    this.slides = [];
  }

  private position(): { items: HTMLElement[]; from: number; to: number } {
    const items = this.items();
    const from = items.indexOf(this.held()!);
    const to = items.indexOf(this.over!);
    return { items, from, to: to < 0 ? from : to };
  }

  private items(): HTMLElement[] {
    return Array.from(this.host.querySelectorAll<HTMLElement>(ITEM));
  }

  /** The usable handle under an event, if any. */
  private handleAt(target: EventTarget | null, selector: string): HTMLElement | null {
    return (target as Element).closest<HTMLElement>(`:is(${selector}):not([aria-disabled="true"])`);
  }

  private vertical(): boolean {
    return this.list.orientation !== 'horizontal';
  }
}
