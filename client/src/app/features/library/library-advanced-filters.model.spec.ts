import { describe, expect, it } from 'vitest';
import { EMPTY_ADVANCED_FILTERS, advancedCount, advancedFromParams, advancedToParams, advancedToSearch } from './library-advanced-filters.model';

describe('library advanced filters model', () => {
  const filters = {
    ...EMPTY_ADVANCED_FILTERS,
    countries: ['JP'],
    studios: ['Studio A, Inc.'],
    resolutions: [1080, 2160],
    hdrFormats: ['dv' as const],
    person: { id: 7, name: 'Person One' },
    yearMin: 1990,
    runtimeMax: 120,
    ageRatingMax: 12,
  };

  it('round-trips through URL params', () => {
    const params = advancedToParams(filters);
    expect(params).toMatchObject({ countries: 'JP', studios: 'Studio A%2C Inc.', resolutions: '1080,2160', personId: '7', yearMin: '1990' });
    expect(advancedFromParams((k) => params[k])).toEqual(filters);
  });

  it('sends the API keys, lists as arrays', () => {
    expect(advancedToSearch(filters)).toEqual({
      countries: ['JP'], studios: ['Studio A, Inc.'], resolutions: [1080, 2160], hdrFormats: ['dv'],
      personId: 7, yearMin: 1990, runtimeMax: 120, ageRatingMax: 12,
    });
  });

  it('keeps integer filters integral and drops malformed tokens', () => {
    const q: Record<string, string> = { yearMin: '1990.7', runtimeMax: '99999999999', ageRatingMax: '12', voteMin: '7.5', hdrFormats: 'dv,bogus', resolutions: '1080,999', countries: 'jp,USA', originalLanguages: 'EN,e' };
    expect(advancedFromParams((k) => q[k])).toMatchObject({
      yearMin: 1990, runtimeMax: null, ageRatingMax: 12, voteMin: 7.5, hdrFormats: ['dv'], resolutions: [1080], countries: ['JP'], originalLanguages: ['en'],
    });
  });

  it('counts a list or a range once', () => {
    expect(advancedCount(EMPTY_ADVANCED_FILTERS)).toBe(0);
    expect(advancedCount({ ...EMPTY_ADVANCED_FILTERS, yearMin: 1, yearMax: 2, countries: ['JP', 'FR'] })).toBe(2);
    expect(advancedCount(filters)).toBe(8);
  });
});
