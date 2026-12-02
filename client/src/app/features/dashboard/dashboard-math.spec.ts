import { describe, expect, it } from 'vitest';
import { daysToFull, egressBars, mbps, pointSeconds, reasonKey, usedPercent } from './dashboard-math';

describe('dashboard-math', () => {
  it('reads an unknown reason group as other', () => {
    expect(reasonKey('audio')).toBe('audio');
    expect(reasonKey('future_group')).toBe('other');
  });

  it('folds the egress points into bars on a shared scale', () => {
    const MB = 125_000; // 1 Mbps for 1 s
    const points = Array.from({ length: 96 }, (_, i) => ({ t: i * 60_000, totalBytes: 10 * 60 * MB, wanBytes: i < 48 ? 2 * 60 * MB : 0 }));
    const { bars, scale, uploadPct } = egressBars({ intervalSeconds: 60, since: 0, uploadMbps: 20, points });
    expect(bars).toHaveLength(48);
    expect(bars[0]).toMatchObject({ wan: 2, rest: 8 });
    expect(bars[47]).toMatchObject({ wan: 0, rest: 10 });
    expect(scale).toBe(20);
    expect(uploadPct).toBe(100);
    expect(bars[0].wanPct + bars[0].restPct).toBe(50);
  });

  it('divides a point after a skipped sample by the time it covers', () => {
    const MB = 125_000;
    const r = { intervalSeconds: 60, since: 0, points: [{ t: 60_000, totalBytes: 60 * MB, wanBytes: 0 }, { t: 180_000, totalBytes: 120 * MB, wanBytes: 0 }] };
    expect(pointSeconds(r)).toEqual([60, 120]);
    expect(egressBars(r).bars.map((b) => b.rest)).toEqual([1, 1]);
  });

  it('draws no upload line when unset and converts bytes to Mbps', () => {
    expect(egressBars({ intervalSeconds: 60, since: 0, points: [{ t: 1, totalBytes: 0, wanBytes: 0 }] }).uploadPct).toBeNull();
    expect(mbps(7_500_000, 60)).toBe(1);
  });

  it('computes usage and days to full', () => {
    expect(usedPercent(25, 100)).toBe(75);
    expect(usedPercent(0, 0)).toBe(0);
    expect(daysToFull({ freeSpace: 600, totalSpace: 1000, addedBytes30d: 300 })).toBe(60);
    expect(daysToFull({ freeSpace: 600, totalSpace: 1000, addedBytes30d: 0 })).toBeNull();
  });
});
