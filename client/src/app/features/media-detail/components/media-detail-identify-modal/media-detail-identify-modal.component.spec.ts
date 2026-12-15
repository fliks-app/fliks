import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { vi, describe, it, expect } from 'vitest';
import { provideTranslateService } from '@ngx-translate/core';
import { MediaDetailIdentifyModalComponent } from './media-detail-identify-modal.component';
import { MetadataService, MetadataSearchResult } from '../../../../core/services/api/metadata.service';
import { MediaService } from '../../../../core/services/api/media.service';
import { ToastService } from '../../../../core/services/toast.service';
import type { MediaType } from '../../../../core/enums/media-type.enum';

/**
 * A work TVDB knows but TheMovieDB does not is reported with `tmdbId: 0` — the
 * provider's "no cross-reference" sentinel. Forwarding it identifies the media
 * against nothing and the API rejects it, so the whole re-identification fails.
 */
describe('MediaDetailIdentifyModalComponent — a TVDB-only result', () => {
  const tvdbOnly: MetadataSearchResult = {
    tmdbId: 0,
    tvdbId: 4242,
    imdbId: 'tt0499308',
    provider: 'tvdb',
    externalId: '4242',
    title: 'A Series',
    originalTitle: 'A Series',
    overview: '',
    year: 2007,
    posterUrl: null,
    rating: 0,
    genres: [],
    mediaType: ('series' satisfies MediaType),
    existingMediaId: null,
    existingMediaType: null,
  };

  function setup() {
    const identify = vi.fn(() => Promise.resolve({} as never));
    const searchTv = vi.fn((..._a: unknown[]) => Promise.resolve({ hits: [] as MetadataSearchResult[], degraded: false }));
    TestBed.configureTestingModule({
      imports: [MediaDetailIdentifyModalComponent],
      providers: [
        provideZonelessChangeDetection(),
        provideTranslateService(),
        { provide: MetadataService, useValue: { searchAnswer: (kind: string, ...a: unknown[]) => (kind === 'series' ? searchTv : vi.fn())(...a) } },
        { provide: MediaService, useValue: { identify } },
        { provide: ToastService, useValue: { success: vi.fn(), error: vi.fn() } },
      ],
    });
    const fixture = TestBed.createComponent(MediaDetailIdentifyModalComponent);
    const cmp = fixture.componentInstance;
    cmp.config.set({
      mediaId: 795,
      mediaType: ('series' satisfies MediaType),
      title: 'Old',
      year: null,
      path: null,
      tmdbId: 10,
      tvdbId: null,
      imdbId: null,
    });
    return { cmp, identify, searchTv };
  }

  it('VERDICT: sends no tmdbId when the provider has none, so the API accepts it', async () => {
    const { cmp, identify } = setup();

    await cmp.apply(tvdbOnly);

    expect(identify).toHaveBeenCalledWith(795, {
      tvdbId: 4242,
      imdbId: 'tt0499308',
      provider: 'tvdb',
      externalId: '4242',
    });
  });

  it('still sends a real tmdbId', async () => {
    const { cmp, identify } = setup();

    await cmp.apply({ ...tvdbOnly, tmdbId: 77 });

    expect(identify).toHaveBeenCalledWith(795, {
      tmdbId: 77,
      tvdbId: 4242,
      imdbId: 'tt0499308',
      provider: 'tvdb',
      externalId: '4242',
    });
  });

  it('searches with the media id so the server picks its library provider', async () => {
    const { cmp, searchTv } = setup();
    cmp.formTitle.set('A Series');

    await cmp.search();

    expect(searchTv).toHaveBeenCalledWith('A Series', { year: undefined, provider: undefined, mediaId: 795, author: undefined });
  });

  it('identifies a TVDB result by its provider and external id', async () => {
    const { cmp, identify } = setup();

    await cmp.apply({ ...tvdbOnly, externalId: '4242' });

    expect(identify).toHaveBeenCalledWith(795, {
      tvdbId: 4242,
      imdbId: 'tt0499308',
      provider: 'tvdb',
      externalId: '4242',
    });
  });

  it('identifies a plugin result by its namespace and id', async () => {
    const { cmp, identify } = setup();

    await cmp.apply({ ...tvdbOnly, provider: 'org.x:aid', externalId: '9' });

    expect(identify).toHaveBeenCalledWith(795, {
      tvdbId: 4242,
      imdbId: 'tt0499308',
      provider: 'org.x:aid',
      externalId: '9',
    });
  });

  it('searches the provider picked in the form', async () => {
    const { cmp, searchTv } = setup();
    cmp.formTitle.set('A Series');
    cmp.formProvider.set('org.x:aid');

    await cmp.search();

    expect(searchTv).toHaveBeenCalledWith('A Series', { year: undefined, provider: 'org.x:aid', mediaId: 795, author: undefined });
  });

  it('keys the in-flight spinner by result, not by the shared 0 id', async () => {
    const { cmp } = setup();
    const other = { ...tvdbOnly, tvdbId: 5150 };
    const pending = cmp.apply(tvdbOnly);

    expect(cmp.applyingKey()).toBe(cmp.key(tvdbOnly));
    expect(cmp.applyingKey()).not.toBe(cmp.key(other));
    await pending;
  });

  it('lists the providers of a book and identifies a hit by provider and external id only', async () => {
    const { cmp, identify } = setup();
    HTMLDialogElement.prototype.showModal = vi.fn();
    const providersServing = vi.fn(() => Promise.resolve([{ provider: 'openlibrary', label: 'Open Library' }]));
    (cmp as unknown as { metadata: { providersServing: typeof providersServing } }).metadata.providersServing = providersServing;
    cmp.open({ mediaId: 5, mediaType: 'book', title: 'Alpha', year: null, path: null, tmdbId: null, tvdbId: null, imdbId: null });
    await Promise.resolve();

    expect(providersServing).toHaveBeenCalledWith('book');
    expect(cmp.takesIds()).toBe(false);
    await cmp.apply({ ...tvdbOnly, tmdbId: undefined, tvdbId: undefined, imdbId: undefined, provider: 'openlibrary', externalId: 'OL1W', mediaType: 'book' });
    expect(identify).toHaveBeenCalledWith(5, { provider: 'openlibrary', externalId: 'OL1W' });
  });

  it('searches an album with its artist and lists each hit artists', async () => {
    const { cmp, searchTv } = setup();
    HTMLDialogElement.prototype.showModal = vi.fn();
    const album = { ...tvdbOnly, mediaType: 'album' as MediaType, artists: ['Artist One', 'Artist Two'] };
    (cmp as unknown as { metadata: { providersServing: () => Promise<[]> } }).metadata.providersServing = () => Promise.resolve([]);
    const search = vi.fn((..._a: unknown[]) => Promise.resolve({ hits: [album], degraded: false }));
    (cmp as unknown as { metadata: { searchAnswer: typeof search } }).metadata.searchAnswer = search;
    cmp.open({ mediaId: 6, mediaType: 'album', title: 'Alpha', year: null, path: null, tmdbId: null, tvdbId: null, imdbId: null, artist: 'Artist One' });
    expect(cmp.formArtist()).toBe('Artist One');
    expect(cmp.takesArtist()).toBe(true);
    await cmp.search();
    expect(search).toHaveBeenCalledWith('album', 'Alpha', { year: undefined, provider: undefined, mediaId: 6, author: 'Artist One' });
    expect(cmp.credits(cmp.results()[0])).toBe('Artist One, Artist Two');
  });

  it('flags a degraded empty answer so the retry state shows', async () => {
    const { cmp, searchTv } = setup();
    searchTv.mockResolvedValueOnce({ hits: [], degraded: true });
    cmp.formTitle.set('A Series');
    await cmp.search();
    expect(cmp.degraded()).toBe(true);
    expect(cmp.results()).toEqual([]);
  });
});
