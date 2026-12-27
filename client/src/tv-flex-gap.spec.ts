import { describe, expect, it } from 'vitest';
import { gapMargins } from './tv-flex-gap';

const flow = { direction: 'row', wrap: false, rtl: false, columnGap: 8, rowGap: 4 };
const [a, b] = [{ id: 'a' }, { id: 'b' }];

describe('gapMargins', () => {
  it('spaces the items but not the edges, on the main axis only', () => {
    expect([...gapMargins([a, b], flow).items]).toEqual([[b, { marginLeft: 8 }]]);
    expect([...gapMargins([a, b], { ...flow, direction: 'column' }).items]).toEqual([[b, { marginTop: 4 }]]);
  });

  it('puts the gap before a text run on the element ahead of it', () => {
    expect([...gapMargins([a, null, b], flow).items]).toEqual([
      [a, { marginRight: 8 }],
      [b, { marginLeft: 8 }],
    ]);
  });

  it('mirrors the side for a reversed or right-to-left row, not for both', () => {
    expect(gapMargins([a, b], { ...flow, direction: 'row-reverse' }).items.get(b)).toEqual({ marginRight: 8 });
    expect(gapMargins([a, b], { ...flow, rtl: true }).items.get(b)).toEqual({ marginRight: 8 });
    expect(gapMargins([a, b], { ...flow, direction: 'row-reverse', rtl: true }).items.get(b)).toEqual({ marginLeft: 8 });
  });

  it('absorbs the trailing gaps of a wrapping row in the container', () => {
    const { items, self } = gapMargins([a, b], { ...flow, wrap: true });
    expect(items.get(a)).toEqual({ marginRight: 8, marginBottom: 4 });
    expect(self).toEqual({ marginRight: -8, marginBottom: -4 });
  });
});
