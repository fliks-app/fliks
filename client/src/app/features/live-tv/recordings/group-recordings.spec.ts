import { Recording } from '../../../core/services/api/livetv-api.service';
import { groupRecordings } from './group-recordings';

const rec = (id: number, state: Recording['state'], startsAt: string, conflict = false) =>
  ({ id, state, startsAt, plan: { status: conflict ? 'conflict' : 'ok' } }) as Recording;

describe('groupRecordings', () => {
  it('puts conflicts first among the upcoming and the latest first among the finished', () => {
    const groups = groupRecordings([
      rec(1, 'scheduled', '2026-01-02T10:00:00Z'),
      rec(2, 'scheduled', '2026-01-03T10:00:00Z', true),
      rec(3, 'done', '2026-01-01T10:00:00Z'),
      rec(4, 'done', '2026-01-01T12:00:00Z'),
      rec(5, 'importing', '2026-01-01T09:00:00Z'),
      rec(6, 'cancelled', '2026-01-01T09:00:00Z'),
    ]);
    expect(groups.map((g) => [g.id, g.items.map((r) => r.id)])).toEqual([
      ['in_progress', [5]],
      ['upcoming', [2, 1]],
      ['finished', [4, 3]],
    ]);
  });
});
