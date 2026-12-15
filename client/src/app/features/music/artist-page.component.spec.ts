import { TestBed } from '@angular/core/testing';
import { HttpTestingController } from '@angular/common/http/testing';
import { ActivatedRoute, convertToParamMap } from '@angular/router';
import { of } from 'rxjs';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { holdsPermission } from '../../core/permissions';
import { AuthService } from '../../core/services/auth.service';
import { AudioPlayerService } from '../../core/services/audio-player/audio-player.service';
import { LibrariesApiService } from '../../core/services/api/libraries-api.service';
import { bookSpecProviders } from '../media-detail/book/book-test-setup';
import { ArtistPageComponent } from './artist-page.component';

describe('ArtistPageComponent', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
    vi.unstubAllGlobals();
  });

  function setup(perms: string[] = []) {
    const playTracks = vi.fn();
    TestBed.configureTestingModule({
      providers: bookSpecProviders(
        { provide: ActivatedRoute, useValue: { paramMap: of(convertToParamMap({ id: '4' })) } },
        { provide: AuthService, useValue: { hasPermission: (p: string) => holdsPermission(perms, p), user: () => null, sessionEpoch: () => 0, sharingDisabled: () => false, isAuthenticated: () => false } },
        { provide: LibrariesApiService, useValue: { listMine: async () => [] } },
        { provide: AudioPlayerService, useValue: { playTracks, shuffle: () => false, setShuffle: vi.fn() } },
      ),
    });
    const fixture = TestBed.createComponent(ArtistPageComponent);
    fixture.detectChanges();
    return { fixture, playTracks, http: TestBed.inject(HttpTestingController) };
  }

  const artist = { id: 4, name: 'Band', sortName: null, disambiguation: null, artistType: 'Group', biography: 'Bio', imageUrl: null, following: false, externalIds: [{ provider: 'musicbrainz', value: 'mbid-1' }] };
  const album = { mediaId: 1, externalId: null, title: 'A', year: 2000, primaryType: 'Album', secondaryTypes: [], posterUrl: null, owned: true, monitored: false, monitoring: null, releaseDate: null, trackCount: 1, ownedTrackCount: 1, missingMonitored: null };
  const track = { itemId: 7, mediaId: 1, hasFile: true, title: 'Hit', albumTitle: 'A', posterUrl: null, durationSeconds: 60, artists: [], gain: null, peak: null };

  const tabs = (el: HTMLElement) => Array.from(el.querySelectorAll<HTMLButtonElement>('[data-testid="artist-tabs"] button'));

  it('filters the discography by chip', async () => {
    const { fixture, http } = setup();
    http.expectOne('/api/persons/4/discography').flush({
      artist,
      albums: [album, { ...album, mediaId: 2, title: 'S', primaryType: 'Single' }],
      popular: [],
    });
    await fixture.whenStable();
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('[data-testid="person-name"]')?.textContent).toBe('Band');
    tabs(el)[1]!.click();
    fixture.detectChanges();
    expect(el.querySelectorAll('[data-testid="discography"] app-media-card').length).toBe(1);
    const chips = el.querySelectorAll<HTMLButtonElement>('[data-testid="discography-tabs"] button');
    expect(chips.length).toBe(2);
    chips[1]!.click();
    fixture.detectChanges();
    expect(el.querySelectorAll('[data-testid="discography"] app-media-card').length).toBe(1);
  });

  it('drops the albums an older server lists without holding them', async () => {
    const { fixture, http } = setup();
    http.expectOne('/api/persons/4/discography').flush({
      artist,
      albums: [album, { ...album, mediaId: null, externalId: 'x', title: 'M', owned: false }],
      partial: false,
      popular: [],
    });
    await fixture.whenStable();
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelectorAll('[data-testid="albums-row"] app-media-card').length).toBe(1);
  });

  it('shows the translated type but not Person, and hides empty tabs', async () => {
    const { fixture, http } = setup();
    http.expectOne('/api/persons/4/discography').flush({ artist: { ...artist, artistType: 'Person' }, albums: [album], popular: [] });
    await fixture.whenStable();
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('[data-testid="artist-type"]')).toBeNull();
    expect(tabs(el).map((b) => b.textContent!.trim())).toEqual(['music.tab_overview', 'music.tab_albums']);
  });

  it('lists the albums the artist appears on in their own tab', async () => {
    const { fixture, http } = setup();
    http.expectOne('/api/persons/4/discography').flush({
      artist,
      albums: [],
      appearsOn: [{ ...album, mediaId: 9, title: 'Mix' }],
      stats: { trackCount: 3, durationSeconds: 5000 },
      popular: [],
    });
    await fixture.whenStable();
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('[data-testid="artist-type"]')?.getAttribute('class')).toContain('badge');
    expect(tabs(el).map((b) => b.textContent!.trim())).toEqual(['music.tab_overview', 'music.tab_tracks', 'music.tab_appears_on']);
    tabs(el)[2]!.click();
    fixture.detectChanges();
    expect(el.querySelectorAll('[data-testid="appears-on"] app-media-card').length).toBe(1);
  });

  it('links the full discography of the catalog once, with no add button', async () => {
    const { fixture, http } = setup(['media.create']);
    http.expectOne('/api/persons/4/discography').flush({
      artist,
      albums: [{ ...album, monitored: true, monitoring: 'all', trackCount: 10, ownedTrackCount: 4, missingMonitored: 6 }],
      popular: [],
    });
    await fixture.whenStable();
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('figure app-acquisition-line svg')).not.toBeNull();
    expect(el.querySelector('[data-testid="add-album"]')).toBeNull();
    expect(el.querySelector('[data-testid="see-in-catalog"]')!.getAttribute('href')).toBe('/discover/artist/musicbrainz/mbid-1');
  });

  it('plays an owned popular track and greys the one the library lacks', async () => {
    const { fixture, http, playTracks } = setup(['media.create']);
    http.expectOne('/api/persons/4/discography').flush({
      artist,
      albums: [],
      popular: [
        { recordingId: 'r1', title: 'Hit', durationMs: 1000, listenCount: 9, albumExternalId: null, albumTitle: 'A', coverUrl: null, track },
        { recordingId: 'r2', title: 'Other', durationMs: 1000, listenCount: null, albumExternalId: null, albumTitle: 'B', coverUrl: null, track: null },
      ],
    });
    await fixture.whenStable();
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    const rows = el.querySelectorAll('[data-testid="popular-track"]');
    expect(rows.length).toBe(2);
    rows[0]!.querySelector<HTMLButtonElement>('button')!.click();
    expect(playTracks).toHaveBeenCalledOnce();
    expect(el.querySelector('[data-testid="add-track"]')).toBeNull();
  });

  it('says the discography failed instead of no albums, and retries', async () => {
    TestBed.configureTestingModule({
      providers: bookSpecProviders(
        { provide: ActivatedRoute, useValue: { paramMap: of(convertToParamMap({ id: '4' })) } },
        { provide: AuthService, useValue: { hasPermission: () => false, user: () => null, sessionEpoch: () => 0, sharingDisabled: () => false, isAuthenticated: () => false } },
        { provide: LibrariesApiService, useValue: { listMine: async () => [] } },
      ),
    });
    history.replaceState({ person: { id: 4, name: 'Handed', avatarUrl: null } }, '');
    const fixture = TestBed.createComponent(ArtistPageComponent);
    fixture.detectChanges();
    history.replaceState(null, '');
    const http = TestBed.inject(HttpTestingController);
    const early = fixture.nativeElement as HTMLElement;
    expect(early.querySelector('[data-testid="discography-skeleton"]')).not.toBeNull();
    expect(early.querySelector('[data-testid="person-name"]')?.textContent).toBe('Handed');
    http.expectOne('/api/persons/4/discography').flush('down', { status: 503, statusText: 'Unavailable' });
    await fixture.whenStable();
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('[data-testid="discography-failed"]')).not.toBeNull();
    expect(el.textContent).not.toContain('music.no_albums');
    el.querySelector<HTMLButtonElement>('[data-testid="discography-failed"] button')!.click();
    http.expectOne('/api/persons/4/discography').flush({ artist, albums: [], popular: [] });
    await fixture.whenStable();
    fixture.detectChanges();
    expect(el.querySelector('[data-testid="discography-failed"]')).toBeNull();
  });
});
