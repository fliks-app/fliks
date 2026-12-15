import { describe, expect, it } from 'vitest';
import type { ArtistHit, RecordingHit, SearchHit } from '../../core/services/api/metadata.service';
import { catalogItems, hitItemKey, hitResolves, libraryItems, needsResolve, rowState } from './music-rows';

const album = (id: string, extra: Partial<SearchHit> = {}) =>
  ({ provider: 'mb', externalId: id, mediaType: 'album', title: id, year: null, posterUrl: null, existingMediaId: null, ...extra }) as SearchHit;
const rec = (id: string, extra: Partial<RecordingHit> = {}) =>
  ({ provider: 'mb', externalId: id, title: id, artists: [], durationMs: null, album: album('g'), existingMediaId: null, state: null, trackId: null, ...extra }) as RecordingHit;

describe('rowState', () => {
  it('maps the library state, then the request of the caller', () => {
    expect(rowState({ state: 'owned' })).toBe('owned');
    expect(rowState({ requestStatus: 'available' })).toBe('owned');
    expect(rowState({ state: 'downloading' })).toBe('downloading');
    expect(rowState({ state: 'wanted' })).toBe('pending');
    expect(rowState({ requestStatus: 'approved' })).toBe('pending');
    expect(rowState({ requestStatus: 'declined' })).toBe('failed');
    expect(rowState({ state: 'missing' })).toBe('add');
    expect(rowState({})).toBe('add');
  });
});

describe('libraryItems', () => {
  it('lists what the library holds, a track without its file as wanted', () => {
    const items = libraryItems({
      tracks: [
        { itemId: 4, mediaId: 9, title: 'One', artists: [], albumTitle: 'A', hasFile: true, durationSeconds: 1, posterUrl: null } as never,
        { itemId: 5, mediaId: 9, title: 'Two', artists: [], albumTitle: 'A', hasFile: false, durationSeconds: 1, posterUrl: null } as never,
      ],
      albums: [{ id: 9, title: 'A', year: 2000, posterUrl: null } as never],
      artists: [{ id: 3, name: 'N', avatarUrl: null } as never],
    });
    expect(items.tracks.map((t) => t.state)).toEqual(['owned', 'pending']);
    expect(items.albums.map((a) => a.key)).toEqual(['m:9']);
    expect(items.artists.map((a) => a.personId)).toEqual([3]);
  });
});

describe('catalogItems', () => {
  it('marks the hits the library holds and keeps the others to add', () => {
    const items = catalogItems({
      recordings: [rec('a', { existingMediaId: 9, state: 'owned' }), rec('b')],
      albums: [album('x', { existingMediaId: 9, state: 'owned' }), album('y')],
      artists: [{ provider: 'mb', externalId: 'p', name: 'N', personId: 3 } as ArtistHit],
    });
    expect(items.tracks.map((t) => [t.title, t.state])).toEqual([['a', 'owned'], ['b', 'add']]);
    expect(items.albums.map((a) => [a.key, a.mediaId])).toEqual([['a:mb:x', 9], ['a:mb:y', null]]);
    expect(items.artists[0]!.personId).toBe(3);
  });

  it('uses the provider image as artist cover when there is one', () => {
    const a = { provider: 'mb', externalId: 'p', name: 'Sample Artist', personId: null } as ArtistHit;
    const items = catalogItems({ recordings: [], albums: [], artists: [{ ...a, imageUrl: 'img.jpg' }, { ...a, externalId: 'q' }] });
    expect(items.artists.map((i) => i.cover)).toEqual(['img.jpg', null]);
  });
});

describe('needsResolve', () => {
  const [artist] = catalogItems({ recordings: [], albums: [], artists: [{ provider: 'dz', externalId: '1', name: 'N', personId: 3, resolve: true } as ArtistHit] }).artists;
  const [held, open] = catalogItems({ recordings: [], albums: [album('h', { existingMediaId: 9, resolve: true }), album('o', { resolve: true })], artists: [] }).albums;
  it('asks an artist hit even when held, an album only when the library does not hold it', () => {
    expect(needsResolve(artist!)).toBe(true);
    expect(needsResolve(held!)).toBe(false);
    expect(needsResolve(open!)).toBe(true);
  });
  it('resolves for an add even when the library holds the album', () => {
    expect(hitResolves(held!)).toBe(true);
  });
  it('keeps the key of a resolved hit', () => {
    const next = { ...album('x'), provider: 'musicbrainz', externalId: 'g', origin: 'mb:x' };
    expect(hitItemKey('a', next)).toBe(hitItemKey('a', album('x')));
  });
});
