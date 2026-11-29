import { describe, expect, it } from 'vitest';
import { kbpsToMbps, mbpsToKbps } from './limits-fields';

describe('limits rate conversion', () => {
  it('converts Kbps to Mb/s and back', () => {
    expect(kbpsToMbps(20000)).toBe(20);
    expect(mbpsToKbps(2.5)).toBe(2500);
  });

  it('keeps an empty field unlimited', () => {
    expect(kbpsToMbps(null)).toBeNull();
    expect(mbpsToKbps('')).toBeNull();
    expect(mbpsToKbps(null)).toBeNull();
  });
});
