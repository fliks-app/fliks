import { describe, expect, it } from 'vitest';
import type { Media } from '../../../core/services/api/media.service';
import {
  EditSection,
  editionSection,
  episodeSection,
  issueSection,
  mediaSection,
  seasonSection,
  type CreditEntry,
} from './metadata-edit-section';

const movie = {
  id: 4,
  type: 'movie',
  title: 'Alpha',
  originalTitle: 'Alpha',
  year: 2020,
  runtime: 100,
  rating: 7,
  overview: 'Text',
  status: '',
  genres: ['Drama'],
  alternativeTitles: [],
  releaseDate: '2020-01-02T00:00:00Z',
  inCinemas: null,
} as unknown as Media;

const sourced = (over = {}) => ({ title: { provider: 'tmdb', locked: false }, overview: { provider: null, locked: true }, ...over });

function movieSection() {
  return new EditSection(mediaSection(movie), movie as unknown as Record<string, unknown>, sourced());
}

describe('EditSection', () => {
  it('has nothing to send until a field changes', () => {
    const s = movieSection();
    expect(s.changed()).toBe(false);
    expect(s.body()).toBeNull();
    expect(s.lockedCount()).toBe(1);
  });

  it('locks an edited field and sends only that one, trimmed', () => {
    const s = movieSection();
    s.edit('title', '  Beta ');
    expect(s.isLocked('title')).toBe(true);
    expect(s.body()).toEqual({ set: { title: 'Beta' } });
  });

  it('sends a cleared optional text as null and a cleared date as null', () => {
    const s = movieSection();
    s.edit('originalTitle', '');
    s.edit('releaseDates', { releaseDate: '', inCinemas: '2020-05-06', digitalRelease: '', physicalRelease: '' });
    expect(s.body()?.set).toEqual({
      originalTitle: null,
      releaseDates: { releaseDate: null, inCinemas: '2020-05-06', digitalRelease: null, physicalRelease: null },
    });
  });

  it('pins a free field with the button and frees a locked one with it', () => {
    const s = movieSection();
    s.toggle('title');
    expect(s.body()).toEqual({ set: { title: 'Alpha' } });
    s.toggle('title');
    expect(s.isLocked('title')).toBe(false);
    s.toggle('overview');
    expect(s.isLocked('overview')).toBe(false);
    expect(s.body()).toEqual({ unlock: ['overview'] });
  });

  it('takes the stored value back when a locked field is freed after an edit', () => {
    const s = movieSection();
    s.edit('overview', 'Changed');
    s.toggle('overview');
    expect(s.values()['overview']).toBe('Text');
    expect(s.body()).toEqual({ unlock: ['overview'] });
  });

  it('resets every locked field', () => {
    const s = movieSection();
    s.edit('title', 'Beta');
    s.resetAll();
    expect(s.values()['title']).toBe('Alpha');
    expect(s.body()).toEqual({ unlock: ['overview'] });

    const season = new EditSection(seasonSection({ id: 2 }), { overview: 'x', airDate: '2020-01-01' }, { airDate: { provider: null, locked: true }, overview: { provider: null, locked: true } });
    season.resetAll();
    expect(season.body()).toEqual({ unlock: ['airDate', 'overview'] });
  });

  it('applies the answer: edits become the stored state', () => {
    const s = movieSection();
    s.edit('title', 'Beta');
    s.apply({ ...movie, title: 'Beta' } as unknown as Record<string, unknown>, sourced({ title: { provider: null, locked: true } }));
    expect(s.changed()).toBe(false);
    expect(s.lockedCount()).toBe(2);
  });

  it('wraps the comic volume in details and renames the issue fields', () => {
    const comic = { id: 1, type: 'comic', title: 'V', comic: { publisher: null, startYear: 2001, volume: 3, issues: [] } } as unknown as Media;
    const v = new EditSection(mediaSection(comic), comic as unknown as Record<string, unknown>, {});
    v.edit('details', 5);
    v.edit('year', 2002);
    expect(v.body()?.set).toEqual({ details: { volume: 5 }, year: 2002 });

    const i = new EditSection(issueSection({ itemId: 9 }), { number: '4', sort: 4, kind: 'issue', releaseDate: '2020-03-04', title: null, overview: null }, {});
    expect(i.values()).toMatchObject({ label: '4', airDate: '2020-03-04' });
    i.edit('label', '4b');
    expect(i.body()).toEqual({ set: { label: '4b' } });
  });

  it('sends the credits in order, cast with a character and crew with a job', () => {
    const s = movieSection();
    const cast: CreditEntry = { personId: 1, name: 'A', avatarUrl: null, role: 'cast', character: ' Mara ', job: '', department: '' };
    const crew: CreditEntry = { personId: 2, name: 'B', avatarUrl: null, role: 'crew', character: '', job: 'Director', department: 'Directing' };
    s.seed('credits', [cast, crew]);
    expect(s.changed()).toBe(false);
    s.edit('credits', [crew, cast]);
    expect(s.body()?.set?.['credits']).toEqual([
      { personId: 2, role: 'crew', job: 'Director', department: 'Directing' },
      { personId: 1, role: 'cast', character: 'Mara' },
    ]);
  });

  it('keeps the credits across an answer that does not carry them', () => {
    const s = movieSection();
    s.seed('credits', []);
    s.apply(movie as unknown as Record<string, unknown>, sourced());
    expect(s.values()['credits']).toEqual([]);
  });

  it('episode rows read their own fields', () => {
    const e = new EditSection(episodeSection({ id: 3 }), { title: 'Pilot', airDate: '2020-01-01', runtime: 40, overview: null });
    e.edit('runtime', 41);
    expect(e.body()).toEqual({ set: { runtime: 41 } });
  });

  it('edition translators are read and sent by name', () => {
    const ed = { id: 9, family: 'text' } as Parameters<typeof editionSection>[0];
    const e = new EditSection(editionSection(ed), { translators: [{ id: 1, name: 'A' }] }, { translators: { provider: null, locked: true } });
    expect(e.values()['translators']).toEqual(['A']);
    expect(e.isLocked('translators')).toBe(true);
    e.edit('translators', ['A', 'B']);
    expect(e.body()).toEqual({ set: { translators: ['A', 'B'] } });
  });
});
