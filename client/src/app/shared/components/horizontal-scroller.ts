import {
  afterNextRender,
  afterRenderEffect,
  Component,
  computed,
  contentChild,
  DestroyRef,
  HostListener,
  inject,
  input,
  linkedSignal,
  signal,
  TemplateRef,
  untracked,
  viewChild,
  ElementRef,
  AfterViewInit,
  OnDestroy,
} from '@angular/core';
import { NgTemplateOutlet } from '@angular/common';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { NavigationEnd, NavigationStart, Router, RouterLink } from '@angular/router';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../icons';
import { TvRowDirective } from '../directives/tv-row.directive';
import { CachingReuseStrategy } from '../../core/services/route-reuse.strategy';
import { NavbarService } from '../../core/services/navbar.service';
import { ROW_TOP_OFFSET, snapRowOnFocus } from '../../core/utils/focus-snap.util';
import { RAIL_RESTORED_ATTR } from '../utils/center-rail';

/** Cards built before the rail is measured: a tablet-wide row of episode cards; the next ones come with its first layout. */
const FIRST_PASS = 5;
/** Cards built past the right edge, so a D-pad or Tab step always lands on a built card. */
const OVERSCAN = 3;

/** Cards `from` (included) to `to` (excluded). */
export interface CardRange {
  from: number;
  to: number;
}

/** The cards to build: a first pass from the start, or around a far anchor; what is visible widens it, and built cards stay. */
export function builtRange(total: number, built: CardRange | null, anchor: number | null, visible: CardRange | null): CardRange {
  const far = anchor != null && anchor >= FIRST_PASS;
  const base = built ?? { from: far ? anchor - OVERSCAN : 0, to: far ? 0 : FIRST_PASS };
  const past = anchor != null && anchor >= 0 ? anchor + 1 + OVERSCAN : 0;
  return {
    from: Math.max(0, Math.min(base.from, visible?.from ?? base.from, past ? anchor! - OVERSCAN : base.from)),
    to: Math.min(total, Math.max(base.to, past, visible?.to ?? 0)),
  };
}

@Component({
  selector: 'app-horizontal-scroller',
  imports: [RouterLink, TvRowDirective, LucideDynamicIcon, NgTemplateOutlet],
  templateUrl: './horizontal-scroller.html',
  styleUrl: './horizontal-scroller.css',
})
export class HorizontalScrollerComponent<T = unknown> implements AfterViewInit, OnDestroy {
  protected readonly icons = icons;

  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);
  private readonly reuse = inject(CachingReuseStrategy);
  private readonly navbar = inject(NavbarService);
  private readonly router = inject(Router);
  private readonly destroyRef = inject(DestroyRef);
  readonly title = input('');
  /** Makes the title open a page. */
  readonly titleLink = input<string | null>(null);
  /** With items, cards are built from the projected `<ng-template let-item>` as the rail nears them; built ones stay. */
  readonly items = input<readonly T[] | null>(null);
  readonly trackBy = input<(item: T) => unknown>((item) => item);
  /** Index built from the first pass, for a rail centred on it; one past the first screen opens the rail there. */
  readonly anchorIndex = input<number | null>(null);
  protected readonly itemTemplate = contentChild<TemplateRef<{ $implicit: T; index: number }>>(TemplateRef);
  protected readonly built = linkedSignal<{ items: readonly T[] | null; anchor: number | null }, CardRange>({
    source: () => ({ items: this.items(), anchor: this.anchorIndex() }),
    computation: (src, prev) => {
      const keep = prev && this.sameList(prev.source.items, src.items) && (this.held || prev.source.anchor === src.anchor);
      return builtRange(src.items?.length ?? 0, keep ? prev.value : null, src.anchor, null);
    },
  });
  protected readonly builtItems = computed(() => this.items()?.slice(this.built().from, this.built().to) ?? []);
  /** The viewer scrolled or focused the rail: its built cards stay and it is no longer moved to the anchor. */
  private held = false;
  private shown: readonly T[] | null = null;
  /** Card pitch and gap, read once laid out; the spacers keep the rail as wide as if every card were built. */
  private readonly stride = signal(0);
  private gapPx = 0;
  private firstLeft = 0;
  protected readonly leadPx = computed(() => this.spacer(this.built().from));
  protected readonly tailPx = computed(() => this.spacer((this.items()?.length ?? 0) - this.built().to));
  readonly atStart = signal(true);
  readonly atEnd = signal(false);

  private readonly scrollerEl = viewChild<ElementRef<HTMLElement>>('scroller');
  private resizeObserver?: ResizeObserver;
  /** Offset per page: a detached subtree loses its scroll, and one instance can span pages (an episode page across its param). */
  private readonly parked = new Map<string, number>();

  constructor() {
    // A new list restarts at FIRST_PASS under the kept scroll offset, and no scroll or resize follows to build the visible cards.
    afterRenderEffect({
      read: () => {
        const items = this.items();
        this.leadPx();
        const el = this.scrollerEl()?.nativeElement;
        if (!this.sameList(this.shown, items)) this.held = false;
        this.shown = items;
        if (!el) return;
        // Off-screen cards wait for the next frame: this pass delays the paint.
        untracked(() => this.grow(el, 0));
        requestAnimationFrame(() => this.grow(el));
      },
    });
    // Plain passive listener: a template binding would run change detection on every scroll.
    afterNextRender(() => {
      const scroller = this.scrollerEl()?.nativeElement;
      if (!scroller) return;
      const onScroll = () => {
        this.held = true;
        this.updateArrows();
        this.grow(scroller);
      };
      scroller.addEventListener('scroll', onScroll, { passive: true });
      this.destroyRef.onDestroy(() => scroller.removeEventListener('scroll', onScroll));
    });
  }

  @HostListener('focusin', ['$event'])
  protected onFocusIn(event: FocusEvent): void {
    this.held = true;
    snapRowOnFocus(event, this.host.nativeElement, ROW_TOP_OFFSET);
  }

  ngAfterViewInit() {
    // The observer's first callback lands after layout; a read here would force one.
    const el = this.scrollerEl()?.nativeElement;
    if (el) {
      this.resizeObserver = new ResizeObserver(() => {
        this.updateArrows();
        // Card width follows the breakpoint.
        if (this.stride()) this.measure(el);
        this.grow(el);
      });
      this.resizeObserver.observe(el);
    }
    // Reuse routes reattach this row without re-running ngAfterViewInit, resetting scrollLeft and leaving atStart/atEnd stale; recompute next frame.
    this.reuse.attached$
      .pipe(takeUntilDestroyed(this.destroyRef))
      .subscribe(() => {
        // Synchronously, before the frame that would dispatch the reset's own
        // scroll event and overwrite the parked offset.
        this.restoreScroll();
        requestAnimationFrame(() => {
          // Again once laid out: a rail whose extents weren't known yet clamped
          // the first attempt.
          this.restoreScroll();
          this.updateArrows();
        });
      });
    // A page keeping its instance across a param change is never detached, so `attached$` is silent; the navigation is the only signal.
    this.router.events.pipe(takeUntilDestroyed(this.destroyRef)).subscribe((e) => {
      if (e instanceof NavigationStart) {
        this.scrollerEl()?.nativeElement.removeAttribute(RAIL_RESTORED_ATTR);
      }
      if (e instanceof NavigationEnd) this.restoreScroll();
    });
  }

  ngOnDestroy() {
    this.resizeObserver?.disconnect();
  }

  private spacer(cards: number): number {
    return cards > 0 && this.stride() > 0 ? cards * this.stride() - this.gapPx : 0;
  }

  /** A refetch hands the same cards in a new array, maybe with new ones: not a new list. */
  private sameList(a: readonly T[] | null, b: readonly T[] | null): boolean {
    if (a === b) return true;
    if (!a?.length || !b || b.length < a.length) return false;
    const key = this.trackBy();
    return key(a[0]) === key(b[0]);
  }

  private measure(el: HTMLElement): void {
    // The observer also fires as the page is parked, where everything measures 0.
    if (!el.clientWidth) return;
    const cards = el.querySelectorAll<HTMLElement>(':scope > :not([data-spacer])');
    if (cards.length < 2) return;
    this.firstLeft = (el.querySelector<HTMLElement>(':scope > [data-spacer="lead"]') ?? cards[0]).offsetLeft;
    this.gapPx = parseFloat(getComputedStyle(cards[0]).marginInlineEnd) || 0;
    // Averaged: `offsetLeft` rounds to the pixel, and a spacer multiplies the error.
    this.stride.set((cards[cards.length - 1].offsetLeft - cards[0].offsetLeft) / (cards.length - 1));
  }

  /** Builds the cards the viewport is about to show, and `overscan` more past each edge. */
  private grow(el: HTMLElement, overscan = OVERSCAN) {
    const total = this.items()?.length ?? 0;
    if (!total || !el.isConnected) return;
    if (!this.stride()) this.measure(el);
    const stride = this.stride();
    if (!stride) return;
    const built = this.built();
    const anchor = this.anchorIndex();
    if (built.from > 0 && anchor != null && !this.held && !el.hasAttribute(RAIL_RESTORED_ATTR)) {
      // The leading spacer is only rendered by the next pass, which comes back here.
      if (!el.querySelector(':scope > [data-spacer="lead"]')) return;
      el.scrollTo({ left: this.firstLeft + anchor * stride - (el.clientWidth - stride + this.gapPx) / 2, behavior: 'instant' });
    }
    const next = builtRange(total, built, anchor, {
      from: Math.floor((el.scrollLeft - this.firstLeft) / stride) - overscan,
      to: Math.floor((el.scrollLeft + el.clientWidth - this.firstLeft) / stride) + 1 + overscan,
    });
    if (next.from < built.from || next.to > built.to) this.built.set(next);
  }

  updateArrows() {
    const el = this.scrollerEl()?.nativeElement;
    // attached$ is not route-scoped, so rails of pages still held by the reuse
    // cache get here too — reading their extents is a forced layout for nothing.
    if (!el || !el.isConnected) return;
    this.parked.set(this.pageKey(), el.scrollLeft);
    this.atStart.set(el.scrollLeft <= 0);
    this.atEnd.set(el.scrollLeft + el.clientWidth >= el.scrollWidth - 1);
  }

  /** Read off the document, not the router, whose url is rewritten first on navigation; query strings are in-page state, so the path names the page. */
  private pageKey(): string {
    return location.pathname;
  }

  /** `scrollTo` since the rail's `scroll-behavior: smooth` would glide the property write. Only on a return: opening a page is a fresh screen at zero. */
  private restoreScroll() {
    const el = this.scrollerEl()?.nativeElement;
    if (!el || !el.isConnected || !this.navbar.navigatedBack()) return;
    const parked = this.parked.get(this.pageKey());
    if (!parked) return;
    el.scrollTo({ left: parked, behavior: 'instant' });
    el.setAttribute(RAIL_RESTORED_ATTR, '');
  }

  scrollLeft() {
    const el = this.scrollerEl()?.nativeElement;
    if (el) el.scrollBy({ left: -el.clientWidth * 0.8, behavior: 'smooth' });
  }

  scrollRight() {
    const el = this.scrollerEl()?.nativeElement;
    if (el) el.scrollBy({ left: el.clientWidth * 0.8, behavior: 'smooth' });
  }
}
