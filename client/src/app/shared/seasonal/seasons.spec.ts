import { SEASON_IDS, SeasonId, activeSeason, nextDates } from './seasons';

const all = [...SEASON_IDS];
const on = (iso: string) => activeSeason(all, new Date(`${iso}T12:00:00`));

describe('activeSeason', () => {
  it('follows the fixed dates', () => {
    expect(on('2026-12-20')).toBeNull();
    expect(on('2026-12-21')).toBe('winter');
    expect(on('2026-12-23')).toBe('winter');
    expect(on('2026-12-24')).toBe('christmas');
    expect(on('2026-12-26')).toBeNull();
    expect(on('2027-01-06')).toBe('epiphany');
    expect(on('2026-10-31')).toBe('halloween');
    expect(on('2026-11-26')).toBe('thanksgiving');
  });

  it('follows the lunar calendars', () => {
    expect(on('2026-02-17')).toBe('lunar_new_year');
    expect(on('2026-03-20')).toBe('eid');
    expect(on('2026-05-27')).toBe('eid');
    expect(on('2026-09-12')).toBe('rosh_hashanah');
    expect(on('2026-12-05')).toBe('hanukkah');
    expect(on('2026-12-12')).toBe('hanukkah');
  });

  it('finds Easter, Holi and Diwali', () => {
    expect(on('2026-04-05')).toBe('easter');
    expect(on('2026-04-12')).toBe('easter');
    expect(on('2026-03-04')).toBe('holi');
    expect(on('2028-03-11')).toBe('holi');
    expect(on('2025-10-21')).toBe('diwali');
    expect(on('2026-11-08')).toBe('diwali');
    expect(on('2027-10-29')).toBe('diwali');
    expect(on('2026-11-20')).toBeNull();
  });

  it('shows only the enabled ones', () => {
    expect(activeSeason([], new Date('2026-12-24T12:00:00'))).toBeNull();
    expect(activeSeason(['pride'], new Date('2026-06-21T12:00:00'))).toBe('pride');
  });

  it('gives the running or next stretch', () => {
    const days = (id: SeasonId) => {
      const r = nextDates(id, new Date('2026-12-16T12:00:00'))!;
      return [r.start.toDateString(), r.end.toDateString()];
    };
    expect(days('christmas')).toEqual(['Thu Dec 24 2026', 'Fri Dec 25 2026']);
    expect(days('epiphany')).toEqual(['Wed Jan 06 2027', 'Wed Jan 06 2027']);
    expect(days('hanukkah')).toEqual(['Sat Dec 25 2027', 'Sat Jan 01 2028']);
  });
});
