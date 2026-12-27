import { describe, expect, it } from 'vitest';
import { nextRows, RowRange } from './card-grid.directive';

const settle = (built: RowRange, visible: RowRange, total: number, down = true): RowRange => {
  for (let i = 0; i < 20; i++) built = nextRows(built, visible, total, down);
  return built;
};

describe('nextRows', () => {
  const visible = { start: 20, end: 25 };

  it('builds the visible rows alone after a jump, then one row per step up to the buffer', () => {
    expect(nextRows({ start: 0, end: 8 }, visible, 100, true)).toEqual(visible);
    expect(nextRows(visible, visible, 100, true)).toEqual({ start: 20, end: 26 });
    expect(settle(visible, visible, 100)).toEqual({ start: 17, end: 28 });
  });

  it('grows first on the side the scroll goes to', () => {
    expect(nextRows(visible, visible, 100, false)).toEqual({ start: 19, end: 25 });
    expect(settle(visible, visible, 100, false)).toEqual({ start: 17, end: 28 });
  });

  it('shows every visible row at once and drops the ones left behind', () => {
    expect(nextRows({ start: 13, end: 23 }, visible, 100, true)).toEqual({ start: 17, end: 26 });
  });

  it('stays inside the list', () => {
    expect(settle({ start: 0, end: 0 }, { start: 0, end: 5 }, 6)).toEqual({ start: 0, end: 6 });
    expect(settle({ start: 90, end: 99 }, { start: 0, end: 2 }, 2)).toEqual({ start: 0, end: 2 });
    expect(settle({ start: 0, end: 5 }, { start: 0, end: 0 }, 0)).toEqual({ start: 0, end: 0 });
  });
});
