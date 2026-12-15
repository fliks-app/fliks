import { describe, expect, it } from 'vitest';
import { catalogLink } from './catalog-link';

describe('catalogLink', () => {
  it('links an artist by its musicbrainz id', () => {
    expect(catalogLink('artist', [{ provider: 'musicbrainz', value: 'm1' }])).toEqual({ commands: ['/discover/artist', 'musicbrainz', 'm1'] });
  });

  it('prefers tmdb over tvdb for a person', () => {
    const ids = [{ provider: 'tvdb', value: '2' }, { provider: 'tmdb', value: '1' }];
    expect(catalogLink('person', ids)).toEqual({ commands: ['/discover/person', 'tmdb', '1'] });
    expect(catalogLink('person', [ids[0]])).toEqual({ commands: ['/discover/person', 'tvdb', '2'] });
  });

  it('carries the name of an openlibrary author', () => {
    expect(catalogLink('author', [{ provider: 'openlibrary', value: 'OL1A' }], 'Ann')).toEqual({
      commands: ['/discover/person', 'openlibrary', 'OL1A'],
      queryParams: { name: 'Ann' },
    });
  });

  it('gives nothing without a matching id', () => {
    expect(catalogLink('artist', [{ provider: 'tmdb', value: '1' }])).toBeNull();
    expect(catalogLink('author', [{ provider: 'openlibrary', value: 'OL1A' }])).toBeNull();
    expect(catalogLink('person', undefined)).toBeNull();
  });
});
