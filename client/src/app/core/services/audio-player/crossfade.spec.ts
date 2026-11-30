import { describe, expect, it } from 'vitest';
import { CROSSFADE_MAX_S, fadeDue, fadeFactors, fadeLength } from './crossfade';

describe('crossfade', () => {
  it('is off at 0 and clamps to half the track', () => {
    expect(fadeLength(0, 200)).toBe(0);
    expect(fadeLength(6, 200)).toBe(6);
    expect(fadeLength(12, 10)).toBe(5);
    expect(fadeLength(30, 600)).toBe(CROSSFADE_MAX_S);
    expect(fadeLength(6, 0)).toBe(0);
    expect(fadeLength(12, 200, 8)).toBe(4);
    expect(fadeLength(6, 200, 0)).toBe(6);
  });

  it('is due only in the first moments of the last N seconds', () => {
    expect(fadeDue(6, 200, 193)).toBe(false);
    expect(fadeDue(6, 200, 194)).toBe(true);
    expect(fadeDue(6, 200, 195.4)).toBe(true);
    expect(fadeDue(6, 200, 196)).toBe(false);
    expect(fadeDue(0, 200, 199)).toBe(false);
  });

  it('ramps both gains linearly, summing to 1', () => {
    for (const p of [0, 0.25, 0.5, 1]) {
      const { out, incoming } = fadeFactors(p);
      expect(out + incoming).toBeCloseTo(1);
    }
    expect(fadeFactors(0)).toEqual({ out: 1, incoming: 0 });
    expect(fadeFactors(0.5)).toEqual({ out: 0.5, incoming: 0.5 });
    expect(fadeFactors(2)).toEqual({ out: 0, incoming: 1 });
  });
});
