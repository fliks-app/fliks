import { describe, expect, it } from 'vitest';
import { episodeRanges } from './acquisition-summary';

describe('episodeRanges', () => {
  it('joins runs of consecutive episodes', () => {
    expect(episodeRanges([10, 5, 6, 7, 12, 13])).toBe('5–7, 10, 12–13');
    expect(episodeRanges([4])).toBe('4');
  });
});
