import { describe, expect, it, vi } from 'vitest';
import type { CdkVirtualScrollViewport } from '@angular/cdk/scrolling';
import { InfiniteScrollList, VirtualGrid } from './infinite-scroll-list';

interface Item {
  id: number;
  name: string;
}

function list(): InfiniteScrollList<Item> {
  const l = new InfiniteScrollList<Item>();
  l.setItems(['Alpha', 'Avocado', 'Bravo', 'Charlie', 'Delta'].map((name, i) => ({ id: i + 1, name })), (p) => p.name);
  l.grid.cols.set(2);
  l.grid.rowHeight.set(100);
  return l;
}

describe('InfiniteScrollList', () => {
  it('chunks the items into rows of the measured column count', () => {
    expect(list().grid.rows().map((r) => r.items.map((p) => p.id))).toEqual([[1, 2], [3, 4], [5]]);
  });

  it('patches one item in place by id', () => {
    const l = list();
    l.patch(2, { name: 'Zed' });
    expect(l.all().map((p) => p.name)).toEqual(['Alpha', 'Zed', 'Bravo', 'Charlie', 'Delta']);
    expect(l.grid.rows()[0].items[1].name).toBe('Zed');
    l.patch(99, { name: 'none' });
    expect(l.all()).toHaveLength(5);
  });

  it('jumps to the row of a letter, measured from the document', () => {
    const l = list();
    const host = document.createElement('div');
    host.getBoundingClientRect = () => ({ top: 50 }) as DOMRect;
    const scrollToOffset = vi.fn();
    l.bindViewport({ elementRef: { nativeElement: host }, scrollToOffset, measureScrollOffset: () => 0 } as unknown as CdkVirtualScrollViewport);

    l.scrollToLetter('C', (p) => p.name);

    // Charlie is the third item: the second row, 50 px down the document.
    expect(scrollToOffset).toHaveBeenCalledWith(100 + 50 + window.scrollY, 'instant');
    expect(l.activeLetter()).toBe('C');
  });
});

describe('VirtualGrid', () => {
  /** A row of `cols` cards `card` px tall, the width it reports, and the observer callback that fires on a resize. */
  function setup() {
    let fire: (width: number) => void = () => undefined;
    const disconnect = vi.fn();
    vi.stubGlobal('ResizeObserver', class {
      constructor(cb: ResizeObserverCallback) {
        fire = (width) => cb([{ contentRect: { width } } as ResizeObserverEntry], this as unknown as ResizeObserver);
      }
      observe() {}
      disconnect = disconnect;
    });
    const row = document.createElement('div');
    row.style.gridTemplateColumns = '1fr 1fr 1fr';
    row.style.rowGap = '10px';
    const card = document.createElement('div');
    row.append(card);
    document.body.append(row);
    let height = 300;
    card.getBoundingClientRect = () => ({ height }) as DOMRect;
    return { row, fire: (width: number, h: number) => { height = h; fire(width); }, disconnect };
  }

  it('re-measures when the row gets wider, not when only its height changes', () => {
    const { row, fire } = setup();
    const grid = new VirtualGrid<number>(() => []);
    grid.bindRow(row);
    fire(900, 300);
    expect(grid.rowHeight()).toBe(310);
    fire(900, 280);
    expect(grid.rowHeight()).toBe(310);
    fire(930, 306);
    expect(grid.rowHeight()).toBe(316);
    vi.unstubAllGlobals();
  });

  it('retries a width whose row was not laid out yet, and disconnects on unbind', () => {
    const { row, fire, disconnect } = setup();
    const grid = new VirtualGrid<number>(() => []);
    grid.bindRow(row);
    fire(900, 0);
    expect(grid.rowHeight()).toBe(320);
    fire(900, 300);
    expect(grid.rowHeight()).toBe(310);
    grid.bindRow(undefined);
    expect(disconnect).toHaveBeenCalled();
    vi.unstubAllGlobals();
  });

  it('keeps watching a row bound after the first one once it is measured', () => {
    let fire: (target: Element) => void = () => undefined;
    const observe = vi.fn();
    vi.stubGlobal('ResizeObserver', class {
      constructor(cb: ResizeObserverCallback) {
        fire = (target) => cb([{ target, contentRect: { width: 900 } } as unknown as ResizeObserverEntry], this as unknown as ResizeObserver);
      }
      observe = observe;
      disconnect() {}
    });
    vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => (cb(0), 0));
    const grid = new VirtualGrid<number>(() => []);
    vi.spyOn(grid, 'measure').mockReturnValue(true);
    grid.flush = () => undefined;
    grid.bindRow(document.createElement('div'));
    grid.bindRow(undefined);
    const second = document.createElement('div');
    grid.bindRow(second);
    observe.mockClear();
    fire(second);
    expect(observe).toHaveBeenCalledWith(second);
    vi.unstubAllGlobals();
  });
});
