/** Flex `gap` for Chromium below 84 (webOS 6, Tizen 6.0), spread as margins on the items. Newer TVs never start it. */

type Side = 'marginTop' | 'marginRight' | 'marginBottom' | 'marginLeft';
type Margins = Partial<Record<Side, number>>;
const SIDES: Side[] = ['marginTop', 'marginRight', 'marginBottom', 'marginLeft'];

interface Flow {
  direction: string;
  wrap: boolean;
  rtl: boolean;
  columnGap: number;
  rowGap: number;
}

/** Margins per item (`null` for a run of text, which can't carry one) and for the container of a wrapping flow. */
export function gapMargins<T extends object>(items: (T | null)[], flow: Flow): { items: Map<T, Margins>; self: Margins } {
  const column = flow.direction.startsWith('column');
  const reverse = flow.direction.endsWith('reverse') !== (!column && flow.rtl);
  const [start, end]: Side[] = column ? ['marginTop', 'marginBottom'] : ['marginLeft', 'marginRight'];
  const [before, after] = reverse ? [end, start] : [start, end];
  const gap = column ? flow.rowGap : flow.columnGap;
  const out = new Map<T, Margins>();
  const add = (item: T, side: Side, value: number) => {
    const m = out.get(item) ?? {};
    m[side] = (m[side] ?? 0) + value;
    out.set(item, m);
  };
  if (flow.wrap) {
    const cross: Side = column ? 'marginRight' : 'marginBottom';
    const crossGap = column ? flow.columnGap : flow.rowGap;
    for (const item of items) {
      if (!item) continue;
      if (gap) add(item, after, gap);
      if (crossGap) add(item, cross, crossGap);
    }
    return { items: out, self: items.length ? { [after]: -gap, [cross]: -crossGap } : {} };
  }
  if (gap) {
    items.forEach((item, i) => {
      if (i === 0) return;
      const previous = items[i - 1];
      if (item) add(item, before, gap);
      else if (previous) add(previous, after, gap);
    });
  }
  return { items: out, self: {} };
}

function supportsFlexGap(): boolean {
  const flex = document.createElement('div');
  flex.style.cssText = 'display:flex;flex-direction:column;row-gap:1px;position:absolute';
  flex.append(document.createElement('div'), document.createElement('div'));
  document.body.append(flex);
  const ok = flex.scrollHeight === 1;
  flex.remove();
  return ok;
}

function start(): void {
  /** The stylesheet's own margin, read before ours goes on; `null` is `auto` or a percentage, left alone. */
  const own = new WeakMap<HTMLElement, Partial<Record<Side, number | null>>>();
  const asItem = new WeakMap<HTMLElement, Margins>();
  const asContainer = new WeakMap<HTMLElement, Margins>();
  const spaced = new WeakMap<HTMLElement, HTMLElement[]>();

  // Typed OM, not `getComputedStyle`: reading a margin there forces a layout of the whole page.
  const ownMargin = (el: HTMLElement, side: Side) => {
    let margins = own.get(el);
    if (!margins) own.set(el, (margins = {}));
    let value = margins[side];
    if (value === undefined) {
      const css = el.computedStyleMap().get(`margin-${side.slice(6).toLowerCase()}`);
      value = css instanceof CSSUnitValue && css.unit === 'px' ? css.value : null;
      margins[side] = value;
    }
    return value;
  };

  const flowParent = (el: Element | null): HTMLElement | null => {
    while (el instanceof HTMLElement && getComputedStyle(el).display === 'contents') el = el.parentElement;
    return el instanceof HTMLElement ? el : null;
  };

  const itemsOf = (parent: Element, out: (HTMLElement | null)[] = []) => {
    for (const node of Array.from(parent.childNodes)) {
      if (node instanceof Text) {
        if (node.data.trim() && (out.length === 0 || out[out.length - 1])) out.push(null);
      } else if (node instanceof Element) {
        const css = getComputedStyle(node);
        if (css.display === 'contents') itemsOf(node, out);
        else if (css.display !== 'none' && css.position !== 'absolute' && css.position !== 'fixed') out.push(node as HTMLElement);
      }
    }
    return out;
  };

  const flush = (containers: Set<HTMLElement>, restyled: Set<HTMLElement>) => {
    for (const el of restyled) {
      if (!own.delete(el)) continue;
      for (const side of SIDES) el.style[side] = '';
    }
    const touched = new Set<HTMLElement>(restyled);
    for (const el of containers) {
      const css = getComputedStyle(el);
      const previous = spaced.get(el);
      const flex = css.display === 'flex' || css.display === 'inline-flex';
      const columnGap = flex ? parseFloat(css.columnGap) || 0 : 0;
      const rowGap = flex ? parseFloat(css.rowGap) || 0 : 0;
      if (!previous && !columnGap && !rowGap) continue;
      const next = gapMargins(columnGap || rowGap ? itemsOf(el) : [], {
        direction: css.flexDirection,
        wrap: css.flexWrap !== 'nowrap',
        rtl: css.direction === 'rtl',
        columnGap,
        rowGap,
      });
      for (const item of previous ?? []) {
        asItem.delete(item);
        touched.add(item);
      }
      for (const [item, margins] of next.items) {
        asItem.set(item, margins);
        touched.add(item);
      }
      spaced.set(el, [...next.items.keys()]);
      asContainer.set(el, next.self);
      touched.add(el);
    }
    const writes: [HTMLElement, Side, string][] = [];
    for (const el of touched) {
      const item = asItem.get(el);
      const self = asContainer.get(el);
      if (!item && !self && !own.has(el)) continue;
      for (const side of SIDES) {
        const extra = (item?.[side] ?? 0) + (self?.[side] ?? 0);
        const base = extra ? ownMargin(el, side) : null;
        writes.push([el, side, base === null ? '' : `${base + extra}px`]);
      }
    }
    for (const [el, side, value] of writes) if (el.style[side] !== value) el.style[side] = value;
  };

  const collect = (records: MutationRecord[]) => {
    const containers = new Set<HTMLElement>();
    const restyled = new Set<HTMLElement>();
    const addParent = (el: Element | null) => {
      const parent = flowParent(el);
      if (parent) containers.add(parent);
    };
    for (const { type, target, addedNodes } of records) {
      if (!target.isConnected) continue;
      if (type === 'attributes') {
        if (!(target instanceof HTMLElement)) continue;
        restyled.add(target);
        containers.add(target);
        addParent(target.parentElement);
      } else if (type === 'characterData') {
        addParent(target.parentElement);
      } else {
        addParent(target as Element);
        for (const node of Array.from(addedNodes)) {
          if (!(node instanceof HTMLElement)) continue;
          containers.add(node);
          for (const el of Array.from(node.querySelectorAll('*'))) if (el instanceof HTMLElement) containers.add(el);
        }
      }
    }
    flush(containers, restyled);
  };

  // One pass per frame, before it paints: each pass forces a style recalculation, and a page opens in many bursts.
  let pending: MutationRecord[] = [];
  const queue = (records: MutationRecord[]) => {
    if (!pending.length) {
      requestAnimationFrame(() => {
        const batch = pending;
        pending = [];
        collect(batch);
      });
    }
    pending = pending.concat(records);
  };

  new MutationObserver(queue).observe(document.documentElement, {
    subtree: true,
    childList: true,
    characterData: true,
    attributes: true,
    attributeFilter: ['class', 'hidden'],
  });
}

if (document.body && !supportsFlexGap()) start();
