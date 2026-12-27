import { HitLinkPipe } from './hit-link.pipe';
import { provideZonelessChangeDetection, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { HttpErrorResponse, provideHttpClient } from '@angular/common/http';
import { provideHttpClientTesting } from '@angular/common/http/testing';
import { ActivatedRoute, Router } from '@angular/router';
import { provideTranslateService, TranslateLoader } from '@ngx-translate/core';
import { of } from 'rxjs';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { SearchComponent } from './search';
import { MusicApiService } from '../../core/services/api/music-api.service';
import { AudioPlayerService } from '../../core/services/audio-player/audio-player.service';
import type { ArtistHit, RecordingHit, SearchHit } from '../../core/services/api/metadata.service';
import { MusicDownloadsService } from '../../core/services/music-downloads.service';
import { holdsPermission } from '../../core/permissions';
import { AuthService } from '../../core/services/auth.service';
import { RequestsService } from '../../core/services/api/requests.service';
import { ScrollMemoryService } from '../../core/services/scroll-memory.service';
import { ToastService } from '../../core/services/toast.service';
import { SearchStateService } from '../../core/services/search-state.service';

const hit = (extra: Partial<SearchHit> = {}): SearchHit =>
  ({ provider: 'tmdb', externalId: '1', mediaType: 'movie', title: 'T', year: 2000, posterUrl: null, existingMediaId: null, tmdbId: 1, ...extra }) as SearchHit;

function setup(perms: string[] = ['media.create'], auto = perms.includes('media.create') ? ['movie', 'series', 'book', 'album'] : []) {
  const navigate = vi.fn();
  const resolve = vi.fn(async () => ({ provider: 'musicbrainz', externalId: 'g' }));
  const playTracks = vi.fn(async () => undefined);
  const albumTracks = vi.fn(async () => [{ itemId: 3 }, { itemId: 4 }]);
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideHttpClient(),
      provideHttpClientTesting(),
      provideTranslateService({ lang: 'en', loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } } }),
      { provide: Router, useValue: { navigate, events: of() } },
      { provide: ActivatedRoute, useValue: { snapshot: { data: {}, paramMap: { get: () => null } } } },
      { provide: AuthService, useValue: { sharingDisabled: () => false, hasPermission: (p: string) => holdsPermission(perms, p) } },
      { provide: ScrollMemoryService, useValue: { activate: vi.fn(), restore: vi.fn(), deactivateIf: vi.fn() } },
      { provide: RequestsService, useValue: { autoKinds: signal(new Set(auto)), canAdd: signal(holdsPermission(perms, 'requests.create')) } },
      { provide: MusicApiService, useValue: { resolve } },
      { provide: AudioPlayerService, useValue: { playTracks } },
      { provide: MusicDownloadsService, useValue: { albumTracks } },
    ],
  });
  TestBed.overrideComponent(SearchComponent, { set: { template: '', imports: [] } });
  const fixture = TestBed.createComponent(SearchComponent);
  return { c: fixture.componentInstance, state: TestBed.inject(SearchStateService), navigate, resolve, playTracks, albumTracks };
}

describe('SearchComponent hits', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('says what the library holds: owned, wanted, missing, else the request of the caller', () => {
    const { c } = setup();
    expect(c.cardStatus(hit({ state: 'owned' }))).toBe('library');
    expect(c.cardStatus(hit({ state: 'wanted' }))).toBe('wanted');
    expect(c.cardStatus(hit({ state: 'missing' }))).toBe('missing');
    expect(c.cardStatus(hit({ requestStatus: 'pending' }))).toBe('pending');
    expect(c.cardStatus(hit({ requestStatus: 'declined' }))).toBe('declined');
    expect(c.cardStatus(hit({ requestStatus: 'available' }))).toBe('library');
    expect(c.cardStatus(hit())).toBeNull();
  });

  it('offers Add when the create is approved at once and Request otherwise, nothing for a held or asked title', () => {
    expect(setup(['requests.create'], ['movie']).c.hitActions(hit())[0]?.labelKey).toBe('discover.add_to_library');
    TestBed.resetTestingModule();
    const member = setup(['requests.create']).c;
    expect(member.hitActions(hit())[0]?.labelKey).toBe('discover.request');
    expect(member.hitActions(hit({ requestStatus: 'pending' }))).toEqual([]);
    TestBed.resetTestingModule();
    const { c } = setup();
    expect(c.hitActions(hit({ existingMediaId: 4 }))).toEqual([]);
    expect(c.hitActions(hit({ requestStatus: 'approved' }))).toEqual([]);
    expect(c.hitActions(hit({ requestStatus: 'pending' }))[0]?.labelKey).toBe('discover.add_to_library');
    expect(c.hitActions(hit({ othersRequestStatus: 'pending' }))[0]?.labelKey).toBe('discover.add_to_library');
    expect(c.hitActions(hit({ othersRequestStatus: 'processing' }))).toEqual([]);
    expect(member.hitActions(hit({ othersRequestStatus: 'pending' }))).toEqual([]);
    TestBed.resetTestingModule();
    expect(setup([]).c.hitActions(hit())).toEqual([]);
  });

  it('links a hit to its add preview, or to the library page of the title it holds', () => {
    expect(new HitLinkPipe().transform(hit({ provider: 'tvdb', externalId: '9' }))).toEqual(['/discover/movie', 'tvdb', '9']);
    expect(new HitLinkPipe().transform(hit({ mediaType: 'album', provider: 'musicbrainz', externalId: 'g' }))).toEqual(['/discover/album', 'musicbrainz', 'g']);
    expect(new HitLinkPipe().transform(hit({ existingMediaId: 4, mediaType: 'book' }))).toEqual(['/books', '4']);
  });

  const rec = (id: string, album: SearchHit, extra: Partial<RecordingHit> = {}) =>
    ({ provider: 'musicbrainz', externalId: id, title: id, artists: ['A'], durationMs: null, album, existingMediaId: null, state: null, trackId: null, ...extra }) as RecordingHit;
  type View = { musicCatalog(): { tracks: { state: string; key: string }[]; albums: object[]; artists: object[] }; addItem(i: object): void; onAdded(r: object): void; onCancelled(): void; openItem(i: object): Promise<void> };

  it('shows a track pending at once, then back to add when the add is cancelled', () => {
    const { c, state } = setup();
    state.query.set('x');
    state.recordingHits.set([rec('r', hit({ mediaType: 'album' }))]);
    const v = c as unknown as View;
    expect(v.musicCatalog().tracks[0]!.state).toBe('add');
    v.addItem(v.musicCatalog().tracks[0]!);
    expect(v.musicCatalog().tracks[0]!.state).toBe('pending');
    v.onCancelled();
    expect(v.musicCatalog().tracks[0]!.state).toBe('add');
  });

  it('flips a track to wanted once it is added', () => {
    const { c, state } = setup();
    state.query.set('x');
    state.recordingHits.set([rec('r', hit({ mediaType: 'album' }))]);
    const v = c as unknown as View;
    v.addItem(v.musicCatalog().tracks[0]!);
    v.onAdded({ status: 'approved', mediaId: 31, recordings: ['r'] });
    expect(state.recordingHits()[0]).toMatchObject({ existingMediaId: 31, state: 'wanted' });
    expect(v.musicCatalog().tracks[0]!.state).toBe('pending');
  });

  it('marks a track requested for a caller who cannot add', () => {
    const { c, state } = setup(['requests.create']);
    state.query.set('x');
    state.recordingHits.set([rec('r', hit({ mediaType: 'album' }))]);
    const v = c as unknown as View;
    v.addItem(v.musicCatalog().tracks[0]!);
    v.onAdded({ status: 'pending', mediaId: null, recordings: ['r'] });
    expect(state.recordingHits()[0]!.requestStatus).toBe('pending');
  });

  it('flips every track of an album added as a whole', () => {
    const { c, state } = setup();
    state.query.set('x');
    const album = hit({ mediaType: 'album', provider: 'musicbrainz', externalId: 'g' });
    state.albumHits.set([album]);
    state.recordingHits.set([rec('a', album), rec('b', album)]);
    const v = c as unknown as View;
    v.addItem(v.musicCatalog().tracks[0]!);
    v.onAdded({ status: 'approved', mediaId: 32 });
    expect(state.recordingHits().map((r) => r.existingMediaId)).toEqual([32, 32]);
    expect(state.albumHits()[0]).toMatchObject({ existingMediaId: 32, state: 'wanted' });
  });

  it('opens an owned track by playing its album from that track, else the album page or the add preview', async () => {
    const { c, state, navigate, playTracks, albumTracks } = setup();
    state.query.set('x');
    const album = hit({ mediaType: 'album', provider: 'musicbrainz', externalId: 'g' });
    state.recordingHits.set([
      rec('o', album, { existingMediaId: 9, trackId: 4, state: 'owned' }),
      rec('n', album, { release: { externalId: 'rel', title: 'T' } }),
    ]);
    const v = c as unknown as View;
    await v.openItem(v.musicCatalog().tracks[0]!);
    expect(albumTracks).toHaveBeenCalledWith(9);
    expect(playTracks).toHaveBeenCalledWith([{ itemId: 3 }, { itemId: 4 }], 1);
    await v.openItem(v.musicCatalog().tracks[1]!);
    expect(navigate).toHaveBeenCalledWith(['/discover/album', 'musicbrainz', 'rel'], { queryParams: { track: 'n' }, state: { preview: expect.objectContaining({ externalId: 'rel' }) } });
  });

  it('opens a provider artist on its catalog page, creating no person', async () => {
    const { c, state, navigate } = setup();
    state.query.set('x');
    const a = { provider: 'musicbrainz', externalId: 'x', name: 'N', sortName: null, personId: null } as ArtistHit;
    state.artistHits.set([a, { ...a, externalId: 'z', personId: 5 }]);
    const v = c as unknown as View;
    await v.openItem(v.musicCatalog().artists[0]!);
    expect(navigate).toHaveBeenCalledWith(['/discover/artist', 'musicbrainz', 'x'], { state: { preview: expect.objectContaining({ externalId: 'x' }) } });
    await v.openItem(v.musicCatalog().artists[1]!);
    expect(navigate).toHaveBeenLastCalledWith(['/discover/artist', 'musicbrainz', 'z'], { state: { preview: expect.objectContaining({ externalId: 'z' }) } });
  });

  it('resolves a search-only artist to its MusicBrainz page, even when the library holds it', async () => {
    const { c, state, navigate, resolve } = setup();
    state.query.set('x');
    state.artistHits.set([{ provider: 'deezer', externalId: '7', name: 'N', sortName: null, personId: 5, resolve: true } as ArtistHit]);
    const v = c as unknown as View;
    await v.openItem(v.musicCatalog().artists[0]!);
    expect(resolve).toHaveBeenCalledWith({ kind: 'artist', provider: 'deezer', externalId: '7', title: 'N', artist: undefined });
    expect(navigate).toHaveBeenCalledWith(['/discover/artist', 'musicbrainz', 'g'], { state: { preview: expect.objectContaining({ externalId: 'g' }) } });
  });

  it('opens a library artist on its library page', async () => {
    const { c, state, navigate } = setup();
    state.query.set('x');
    state.localArtists.set([{ id: 3, name: 'N', avatarUrl: null } as never]);
    const v = c as unknown as { musicLibrary(): { artists: object[] }; openItem(i: object): Promise<void> };
    await v.openItem(v.musicLibrary().artists[0]!);
    expect(navigate).toHaveBeenCalledWith(['/artists', 3], { state: { person: { id: 3, name: 'N', avatarUrl: null } } });
  });

  it('keeps a held podcast out of the catalog list and badges it', () => {
    const { c, state } = setup();
    const held = hit({ mediaType: 'podcast', existingMediaId: 4 });
    state.podcastHits.set([held, hit({ mediaType: 'podcast', externalId: '2' })]);
    expect(state.podcastsToAdd().map((h) => h.externalId)).toEqual(['2']);
    expect(state.podcastsHeld()).toEqual([held]);
    expect(c.cardStatus(held)).toBe('library');
  });

  it('resolves a search-only album before opening it, once, and swaps it into the results', async () => {
    const { c, state, navigate, resolve } = setup();
    state.query.set('x');
    state.albumHits.set([hit({ mediaType: 'album', provider: 'acme', externalId: 'd1', title: 'Sample Album', artists: ['Sample Artist'], resolve: true })]);
    const v = c as unknown as View;
    await v.openItem(v.musicCatalog().albums[0]!);
    expect(resolve).toHaveBeenCalledWith({ kind: 'album', provider: 'acme', externalId: 'd1', title: 'Sample Album', artist: 'Sample Artist' });
    expect(navigate).toHaveBeenCalledWith(['/discover/album', 'musicbrainz', 'g'], { queryParams: undefined, state: { preview: expect.objectContaining({ externalId: 'g' }) } });
    await v.openItem(v.musicCatalog().albums[0]!);
    expect(resolve).toHaveBeenCalledTimes(1);
  });

  it('stays put and says so when the catalog does not know the album', async () => {
    const { c, state, navigate, resolve } = setup();
    resolve.mockRejectedValueOnce(new HttpErrorResponse({ status: 404 }));
    const error = vi.spyOn(TestBed.inject(ToastService), 'error');
    state.query.set('x');
    state.albumHits.set([hit({ mediaType: 'album', provider: 'acme', externalId: 'd1', resolve: true })]);
    const v = c as unknown as View;
    await v.openItem(v.musicCatalog().albums[0]!);
    expect(navigate).not.toHaveBeenCalled();
    expect(error).toHaveBeenCalledOnce();
  });

  it('shows a first page of the books and albums of the providers, then all on Show more', () => {
    const { c } = setup();
    const view = c as unknown as { visible(r: number[], s: string): number[]; showMore(s: string): void };
    const rows = Array.from({ length: 30 }, (_, i) => i);
    expect(view.visible(rows, 'albums')).toHaveLength(12);
    view.showMore('albums');
    expect(view.visible(rows, 'albums')).toHaveLength(30);
    expect(view.visible(rows, 'books')).toHaveLength(12);
  });
});
