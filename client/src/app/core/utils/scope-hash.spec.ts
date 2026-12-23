import { describe, expect, it } from 'vitest';
import { scopeHash } from './scope-hash';

describe('scopeHash', () => {
  it('is stable and differs per scope', () => {
    expect(scopeHash('a::1')).toBe(scopeHash('a::1'));
    expect(scopeHash('a::1')).not.toBe(scopeHash('b::1'));
  });
});
