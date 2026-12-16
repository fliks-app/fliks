import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { provideRouter } from '@angular/router';
import { provideTranslateService, TranslateLoader } from '@ngx-translate/core';
import { of } from 'rxjs';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ArtistPreviewComponent } from './artist-preview.component';
import { AudioPlayerService } from '../../../../core/services/audio-player/audio-player.service';
import { LibrariesApiService } from '../../../../core/services/api/libraries-api.service';
import { RequestsService } from '../../../../core/services/api/requests.service';
import { AuthService } from '../../../../core/services/auth.service';
import { ServerVersionService } from '../../../../core/services/server-version.service';
import { PREVIEW_HOST } from '../../preview-host';

const album = (o: object) => ({
  provider: 'musicbrainz', mediaId: null, externalId: null, title: 'T', year: 2000, primaryType: 'Album', secondaryTypes: [],
  posterUrl: null, owned: false, monitored: false, monitoring: null, releaseDate: null, trackCount: 1, ownedTrackCount: 0,
  missingMonitored: null, releaseGroupId: 'g', existingMediaId: null, state: 'missing', requestStatus: null, ...o,
});

const page = (personId: number | null) => ({
  artist: { provider: 'musicbrainz', externalId: 'a1', name: 'Ana', sortName: null, disambiguation: null, artistType: 'Group', biography: 'Bio', imageUrl: null, personId },
});

const discography = () => ({
  albums: [album({ title: 'Held', releaseGroupId: 'g1', existingMediaId: 7, mediaId: 7, owned: true, state: 'owned' }), album({ title: 'Other', releaseGroupId: 'g2' })],
  popular: [],
});

const CARD = '/api/metadata/musicbrainz/artist/a1';
const DISCO = `${CARD}/discography`;

function setup() {
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideHttpClient(),
      provideHttpClientTesting(),
      provideTranslateService({ lang: 'en', loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } } }),
      provideRouter([]),
      { provide: AuthService, useValue: { hasPermission: () => false, user: () => null, sessionEpoch: () => 0, sharingDisabled: () => false, isAuthenticated: () => false } },
      { provide: LibrariesApiService, useValue: { listMine: async () => [] } },
      { provide: RequestsService, useValue: { canAdd: () => true, autoKinds: () => new Set() } },
      { provide: AudioPlayerService, useValue: {} },
      { provide: ServerVersionService, useValue: { supports: () => true, supportsWhenKnown: async () => true } },
      { provide: PREVIEW_HOST, useValue: { setTitle: vi.fn(), setBackground: vi.fn() } },
    ],
  });
  const fixture = TestBed.createComponent(ArtistPreviewComponent);
  fixture.componentRef.setInput('provider', 'musicbrainz');
  fixture.componentRef.setInput('externalId', 'a1');
  fixture.detectChanges();
  return { fixture, http: TestBed.inject(HttpTestingController) };
}

async function settle(fixture: ReturnType<typeof setup>['fixture']) {
  await new Promise((r) => setTimeout(r));
  await fixture.whenStable();
  fixture.detectChanges();
  return fixture.nativeElement as HTMLElement;
}

describe('ArtistPreviewComponent', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('links a held album to the library and the others to the catalog, and opens the library artist', async () => {
    const { fixture, http } = setup();
    await settle(fixture);
    http.expectOne(CARD).flush(page(5));
    http.expectOne(DISCO).flush(discography());
    const el = await settle(fixture);
    const hrefs = [...el.querySelectorAll('a')].map((a) => a.getAttribute('href'));
    expect(hrefs).toContain('/artists/5');
    expect(hrefs).toContain('/albums/7');
    expect(hrefs).toContain('/discover/album/musicbrainz/g2');
    expect(el.querySelectorAll('[data-testid="add-album"]').length).toBe(1);
  });

  it('shows no add button for an album already requested', async () => {
    const { fixture, http } = setup();
    await settle(fixture);
    const p = discography();
    p.albums[1] = album({ title: 'Other', releaseGroupId: 'g2', requestStatus: 'pending' });
    http.expectOne(CARD).flush(page(5));
    http.expectOne(DISCO).flush(p);
    const el = await settle(fixture);
    expect(el.querySelectorAll('[data-testid="add-album"]').length).toBe(0);
  });

  it('offers no library link while the artist is not in the library', async () => {
    const { fixture, http } = setup();
    await settle(fixture);
    http.expectOne(CARD).flush(page(null));
    http.expectOne(DISCO).flush(discography());
    const el = await settle(fixture);
    expect([...el.querySelectorAll('a')].some((a) => a.getAttribute('href')?.startsWith('/artists/'))).toBe(false);
  });

  it('offers a retry when the page fails', async () => {
    const { fixture, http } = setup();
    await settle(fixture);
    http.expectOne(CARD).flush('x', { status: 500, statusText: 'err' });
    http.expectOne(DISCO).flush(discography());
    const el = await settle(fixture);
    expect(el.querySelector('[data-testid="preview-failed"]')).not.toBeNull();
  });

  it('shows the header and a retry in the discography only when the discography fails', async () => {
    const { fixture, http } = setup();
    await settle(fixture);
    http.expectOne(CARD).flush(page(5));
    let el = await settle(fixture);
    expect(el.querySelector('[data-testid="discography-skeleton"]')).not.toBeNull();
    http.expectOne(DISCO).flush('x', { status: 503, statusText: 'err' });
    el = await settle(fixture);
    expect(el.textContent).toContain('Ana');
    expect(el.querySelector('[data-testid="preview-failed"]')).toBeNull();
    (el.querySelector('[data-testid="discography-failed"] button') as HTMLButtonElement).click();
    await settle(fixture);
    http.expectOne(DISCO).flush(discography());
    el = await settle(fixture);
    expect(el.querySelector('[data-testid="discography-failed"]')).toBeNull();
    expect(el.querySelectorAll('[data-testid="add-album"]').length).toBe(1);
  });

  it('still shows the similar artists when the discography fails', async () => {
    const { fixture, http } = setup();
    await settle(fixture);
    http.expectOne(CARD).flush(page(5));
    await settle(fixture);
    http.expectOne(DISCO).flush('x', { status: 503, statusText: 'err' });
    const similar = http.match((r) => r.url.endsWith('/similar'));
    expect(similar.length).toBe(1);
    similar[0]!.flush([{ name: 'Beta', provider: 'musicbrainz', externalId: 'm2', imageUrl: null, personId: null, resolve: false }]);
    const el = await settle(fixture);
    expect(el.querySelector('[data-testid="discography-failed"]')).not.toBeNull();
    expect(el.querySelector('[data-testid="artist-row"]')).not.toBeNull();
  });
});
