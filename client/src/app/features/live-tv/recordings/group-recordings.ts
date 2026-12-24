import { Recording } from '../../../core/services/api/livetv-api.service';

export interface RecordingGroup {
  id: 'in_progress' | 'upcoming' | 'finished' | 'failed';
  items: Recording[];
}

/** The tab's sections in order: conflicts lead the upcoming ones, the latest lead the finished and failed. */
export function groupRecordings(items: Recording[]): RecordingGroup[] {
  const at = (r: Recording) => Date.parse(r.startsAt);
  const of = (...states: Recording['state'][]) => items.filter((r) => states.includes(r.state));
  const conflict = (r: Recording) => (r.plan?.status === 'conflict' ? 0 : 1);
  const groups: RecordingGroup[] = [
    { id: 'in_progress', items: of('recording', 'importing').sort((a, b) => at(a) - at(b)) },
    { id: 'upcoming', items: of('scheduled').sort((a, b) => conflict(a) - conflict(b) || at(a) - at(b)) },
    { id: 'finished', items: of('done').sort((a, b) => at(b) - at(a)) },
    { id: 'failed', items: of('failed').sort((a, b) => at(b) - at(a)) },
  ];
  return groups.filter((g) => g.items.length > 0);
}
