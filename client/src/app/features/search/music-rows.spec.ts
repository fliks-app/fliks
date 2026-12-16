import { describe, expect, it } from 'vitest';
import type { ArtistHit, RecordingHit, SearchHit } from '../../core/services/api/metadata.service';
import { catalogItems, hitItemKey, hitResolves, isHeld, libraryItems, mergeItems, needsResolve, normalizeTitle, partialOf, pickBest, rowState, statusText, toAddItems, withoutKey } from './music-rows';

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

describe('mergeItems', () => {
  const lib = libraryItems({
    tracks: [{ itemId: 4, mediaId: 9, title: 'One', artists: [], albumTitle: 'A', hasFile: true, durationSeconds: 1, posterUrl: null } as never],
    albums: [
      { id: 9, title: 'Alpha', year: 2000, posterUrl: null, episodeStats: { totalEpisodes: 10, downloadedEpisodes: 2 } } as never,
      { id: 8, title: 'Beta', year: 2001, posterUrl: null, episodeStats: { totalEpisodes: 3, downloadedEpisodes: 3 } } as never,
      { id: 7, title: 'Gamma', year: 2002, posterUrl: null, monitored: true } as never,
    ],
    artists: [{ id: 3, name: 'Ana', avatarUrl: null } as never],
  });

  it('shows a catalog hit the library holds once, library rows first', () => {
    const cat = catalogItems({
      recordings: [rec('r1', { trackId: 4, existingMediaId: 9, state: 'owned' }), rec('r2')],
      albums: [album('g1', { existingMediaId: 9, state: 'owned' }), album('g2')],
      artists: [{ provider: 'mb', externalId: 'x', name: 'Ana', personId: 3 } as ArtistHit, { provider: 'mb', externalId: 'y', name: 'Bob', personId: null } as ArtistHit],
    });
    const m = mergeItems(lib, cat);
    expect(m.tracks.map((t) => t.title)).toEqual(['One', 'r2']);
    expect(m.albums.map((a) => a.title)).toEqual(['Alpha', 'Beta', 'Gamma', 'g2']);
    expect(m.artists.map((a) => a.title)).toEqual(['Ana', 'Bob']);
  });

  it('keeps a partial album addable and reads its counts', () => {
    const cat = catalogItems({ recordings: [], albums: [album('g1', { existingMediaId: 9, state: 'owned' })], artists: [] });
    const [alpha, beta] = mergeItems(lib, cat).albums;
    expect(partialOf(alpha!)).toEqual({ owned: 2, total: 10 });
    expect(alpha!.state).toBe('add');
    expect(alpha!.album?.externalId).toBe('g1');
    expect(partialOf(beta!)).toBeNull();
    expect(statusText(alpha!)).toEqual({ key: 'search.state_partial', params: { owned: 2, total: 10 } });
    expect(statusText(beta!)).toEqual({ key: 'search.state_owned' });
  });

  it('hides what the library holds in the to-add view, partial albums stay', () => {
    const cat = catalogItems({ recordings: [rec('r2')], albums: [album('g2')], artists: [{ provider: 'mb', externalId: 'y', name: 'Bob', personId: null } as ArtistHit] });
    const add = toAddItems(mergeItems(lib, cat));
    expect(add.albums.map((a) => a.title)).toEqual(['Alpha', 'Gamma', 'g2']);
    expect(add.tracks.map((t) => t.title)).toEqual(['r2']);
    expect(add.artists.map((a) => a.title)).toEqual(['Bob']);
    expect(isHeld(lib.artists[0]!)).toBe(true);
  });
});

describe('album and track states', () => {
  it('derives a library album from its tracks and monitoring, and a catalog partial from its counts', () => {
    const [alpha, beta, gamma] = lib0().albums;
    expect([alpha!.state, beta!.state, gamma!.state]).toEqual(['add', 'owned', 'pending']);
    const [c] = catalogItems({ recordings: [], artists: [], albums: [album('g', { existingMediaId: 5, state: 'owned', trackCount: 12, ownedTrackCount: 5 })] }).albums;
    expect(c!.state).toBe('add');
    const joined = mergeItems(lib0(), catalogItems({ recordings: [], artists: [], albums: [album('g', { existingMediaId: 7, state: null, requestStatus: 'pending' })] })).albums[2]!;
    expect(joined.state).toBe('pending');
  });

  it('shows a track the library holds without a file and its catalog recording once', () => {
    const l = libraryItems({ tracks: [{ itemId: 5, mediaId: 9, title: 'Ø Song', artists: [], albumTitle: 'A', hasFile: false, durationSeconds: 1, posterUrl: null } as never], albums: [], artists: [] });
    const c = catalogItems({ recordings: [rec('r', { title: 'o song', existingMediaId: 9, trackId: null })], albums: [], artists: [] });
    expect(mergeItems(l, c).tracks).toHaveLength(1);
  });
});

const lib0 = () =>
  libraryItems({
    tracks: [],
    albums: [
      { id: 9, title: 'Alpha', posterUrl: null, episodeStats: { totalEpisodes: 10, downloadedEpisodes: 2 } } as never,
      { id: 8, title: 'Beta', posterUrl: null, episodeStats: { totalEpisodes: 3, downloadedEpisodes: 3 } } as never,
      { id: 7, title: 'Gamma', posterUrl: null, monitored: true } as never,
    ],
    artists: [],
  });

describe('pickBest', () => {
  const m = mergeItems(
    libraryItems({ tracks: [], albums: [{ id: 1, title: 'Été', year: 2000, posterUrl: null } as never], artists: [{ id: 3, name: 'Ete', avatarUrl: null } as never] }),
    catalogItems({ recordings: [rec('Ete Song')], albums: [], artists: [] }),
  );

  it('compares titles without case, accents and punctuation', () => {
    expect(normalizeTitle('  Été, (Live)! ')).toBe('ete live');
    expect(pickBest('ÉTÉ', m)?.key).toBe('p:3');
  });

  it('prefers an artist, then an album, then a track, and none for a partial match', () => {
    expect(pickBest('ete', withoutKey(m, 'p:3'))?.key).toBe('m:1');
    expect(pickBest('ete song', m)?.title).toBe('Ete Song');
    expect(pickBest('et', m)).toBeNull();
    expect(pickBest('  ', m)).toBeNull();
  });

  it('removes the picked item from the lists', () => {
    expect(withoutKey(m, 'p:3').artists).toEqual([]);
    expect(withoutKey(m, null)).toBe(m);
  });
});
