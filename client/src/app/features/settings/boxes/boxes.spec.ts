import { describe, expect, it } from 'vitest';
import { boxWarnings, reasonKey } from './boxes';

describe('boxWarnings', () => {
  it('names only what is wrong', () => {
    expect(boxWarnings({ update: 'ok', power: false, card: 'ok', diskFull: false, remoteBattery: 90 })).toEqual([]);
    expect(
      boxWarnings({ update: 'returned', power: true, card: 'readonly', diskFull: true, remoteBattery: 5 }).map((w) => w.key),
    ).toEqual(['boxes.update_returned', 'boxes.weak_power', 'boxes.card_readonly', 'boxes.disk_full', 'boxes.remote_battery']);
  });
});

describe('reasonKey', () => {
  it('translates a known code and nothing else', () => {
    expect(reasonKey('network')).toBe('boxes.reason.network');
    expect(reasonKey('<b>why</b>')).toBe('boxes.reason.other');
  });
});
