import { moveInOrder, ranked } from './provider-order';

describe('moveInOrder', () => {
  it('moves a shown namespace and keeps the slots of the others', () => {
    expect(moveInOrder(['a', 'x', 'b', 'c'], ['a', 'b', 'c'], 0, 2)).toEqual(['b', 'x', 'c', 'a']);
  });

  it('appends the shown namespaces the stored order does not name', () => {
    expect(moveInOrder([], ['a', 'b'], 1, 0)).toEqual(['b', 'a']);
  });

  it('refuses a no-op or out-of-range move', () => {
    expect(moveInOrder([], ['a', 'b'], 0, 0)).toBeNull();
    expect(moveInOrder([], ['a', 'b'], 1, 2)).toBeNull();
  });
});

describe('ranked', () => {
  it('ranks by the stored order, the unnamed ones last', () => {
    expect(ranked(['a', 'b', 'c'], ['c', 'x', 'a'])).toEqual(['c', 'a', 'b']);
  });

  it('ranks objects by key', () => {
    expect(ranked([{ n: 'a' }, { n: 'b' }], ['b'], (r) => r.n)).toEqual([{ n: 'b' }, { n: 'a' }]);
  });
});
