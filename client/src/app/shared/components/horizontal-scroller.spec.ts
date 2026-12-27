import { Component, provideZonelessChangeDetection, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import {
  ActivatedRouteSnapshot,
  DetachedRouteHandle,
  Event as RouterEvent,
  NavigationEnd,
  Route,
  Router,
} from '@angular/router';
import { Subject } from 'rxjs';
import { vi } from 'vitest';
import { builtRange, HorizontalScrollerComponent } from './horizontal-scroller';
import { CachingReuseStrategy } from '../../core/services/route-reuse.strategy';
import { NavbarService } from '../../core/services/navbar.service';
import { TvService } from '../../core/services/tv.service';

@Component({
  imports: [HorizontalScrollerComponent],
  template: '<app-horizontal-scroller title="Row"><div>card</div></app-horizontal-scroller>',
})
class HostStub {}

/** A detached subtree loses its scroll offset and the reattach runs no lifecycle
 *  hook, so the row came back at zero on every return. */
describe('HorizontalScrollerComponent', () => {
  /** Returns the rail's stubbed scrollTo after parking an offset on it and
   *  driving one detach / reattach cycle through the reuse cache. */
  async function reattachWith(navigatedBack: boolean) {
    const back = signal(navigatedBack);
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        { provide: TvService, useValue: { isTv: () => false } as unknown as TvService },
        { provide: NavbarService, useValue: { navigatedBack: back } as unknown as NavbarService },
      ],
    });
    const fixture = TestBed.createComponent(HostStub);
    fixture.detectChanges();
    // The scroll listener is attached after the first render.
    await fixture.whenStable();

    const rail = fixture.nativeElement.querySelector('[data-scroller]') as HTMLElement;
    const scrollTo = vi.fn();
    rail.scrollTo = scrollTo as unknown as HTMLElement['scrollTo'];
    // jsdom has no layout, so the offset the user left behind is faked onto the
    // element and picked up by the (scroll) handler.
    Object.defineProperty(rail, 'scrollLeft', { value: 640, configurable: true });
    rail.dispatchEvent(new Event('scroll'));

    const reuse = TestBed.inject(CachingReuseStrategy);
    const route: Route = { path: '', data: { reuse: true } };
    const snapshot = { routeConfig: route, params: {} } as unknown as ActivatedRouteSnapshot;
    reuse.store(snapshot, { componentRef: { destroy: () => {} } } as unknown as DetachedRouteHandle);
    reuse.retrieve(snapshot);
    // The reattach is announced off the navigation that lands it, so nothing
    // reaches the row until one ends.
    (TestBed.inject(Router).events as Subject<RouterEvent>).next(new NavigationEnd(1, '/', '/'));

    // attached$ is emitted from a microtask inside retrieve().
    await Promise.resolve();
    return scrollTo;
  }

  it('VERDICT: restores the parked offset on a return, without smooth scroll', async () => {
    expect(await reattachWith(true)).toHaveBeenCalledWith({ left: 640, behavior: 'instant' });
  });

  /** Opening the page is a fresh screen, so the rail stays where the reattach
   *  left it rather than replaying wherever the user was last time. */
  it('VERDICT: leaves the rail alone when the page is navigated to, not returned to', async () => {
    expect(await reattachWith(false)).not.toHaveBeenCalled();
  });
});

/** A long rail built every card at once: on a tablet, 28 episode cards held the main thread ~350 ms. */
describe('builtRange', () => {
  it('builds a first pass, capped by the list', () => {
    expect(builtRange(28, null, null, null)).toEqual({ from: 0, to: 5 });
    expect(builtRange(3, null, null, null)).toEqual({ from: 0, to: 3 });
  });

  it('builds past a near anchor, and only around a far one', () => {
    expect(builtRange(28, null, 3, null)).toEqual({ from: 0, to: 7 });
    expect(builtRange(28, null, 20, null)).toEqual({ from: 17, to: 24 });
    expect(builtRange(28, null, 27, null)).toEqual({ from: 24, to: 28 });
    expect(builtRange(28, null, -1, null)).toEqual({ from: 0, to: 5 });
  });

  it('reaches back to a near anchor after a far one', () => {
    expect(builtRange(60, { from: 37, to: 44 }, 1, null).from).toBe(0);
  });

  it('widens to what is visible, on both sides', () => {
    expect(builtRange(28, { from: 0, to: 5 }, null, { from: -3, to: 13 })).toEqual({ from: 0, to: 13 });
    expect(builtRange(28, { from: 17, to: 24 }, 20, { from: 12, to: 20 })).toEqual({ from: 12, to: 24 });
  });

  it('never drops built cards, which could hold the focus', () => {
    expect(builtRange(28, { from: 0, to: 20 }, 2, { from: 0, to: 5 })).toEqual({ from: 0, to: 20 });
  });
});

@Component({
  imports: [HorizontalScrollerComponent],
  template: `<app-horizontal-scroller [items]="items()" [anchorIndex]="anchor">
    <ng-template let-n><span class="card">{{ n }}</span></ng-template>
  </app-horizontal-scroller>`,
})
class ItemsHost {
  items = signal(Array.from({ length: 30 }, (_, i) => i));
  anchor: number | null = null;
}

describe('HorizontalScrollerComponent items mode', () => {
  function render(anchor: number | null) {
    TestBed.configureTestingModule({ providers: [provideZonelessChangeDetection()] });
    const fixture = TestBed.createComponent(ItemsHost);
    fixture.componentInstance.anchor = anchor;
    fixture.detectChanges();
    return [...fixture.nativeElement.querySelectorAll('.card')].map((e: Element) => e.textContent);
  }

  it('builds the first cards only', () => {
    expect(render(null)).toEqual(['0', '1', '2', '3', '4']);
  });

  it('builds the cards around the anchor', () => {
    expect(render(15)).toEqual(['12', '13', '14', '15', '16', '17', '18']);
  });

  it('keeps its cards when a refetch hands the same list in a new array', () => {
    TestBed.configureTestingModule({ providers: [provideZonelessChangeDetection()] });
    const fixture = TestBed.createComponent(ItemsHost);
    fixture.detectChanges();
    const first = fixture.nativeElement.querySelector('.card');
    fixture.componentInstance.items.update((l) => [...l]);
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelector('.card')).toBe(first);
  });

  it('builds the cards under the kept offset when the list is swapped', async () => {
    vi.spyOn(HTMLElement.prototype, 'offsetLeft', 'get').mockImplementation(function (this: HTMLElement) {
      return [...(this.parentElement?.children ?? [])].indexOf(this) * 100;
    });
    vi.spyOn(Element.prototype, 'clientWidth', 'get').mockReturnValue(300);
    vi.spyOn(Element.prototype, 'scrollLeft', 'get').mockReturnValue(2000);
    TestBed.configureTestingModule({ providers: [provideZonelessChangeDetection()] });
    const fixture = TestBed.createComponent(ItemsHost);
    await fixture.whenStable();
    fixture.componentInstance.items.set(Array.from({ length: 30 }, (_, i) => i + 100));
    await fixture.whenStable();
    // The cards past the edge come a frame later.
    await new Promise((r) => requestAnimationFrame(r));
    await fixture.whenStable();
    const cards = [...fixture.nativeElement.querySelectorAll('.card')].map((e: Element) => e.textContent);
    expect(cards.at(-1)).toBe('126');
  });
});
