import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { ActivatedRoute, convertToParamMap, provideRouter } from '@angular/router';
import { provideTranslateService, TranslateLoader } from '@ngx-translate/core';
import { of } from 'rxjs';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { PersonPreviewComponent } from './person-preview.component';
import { ServerVersionService } from '../../../../core/services/server-version.service';
import { PREVIEW_HOST } from '../../preview-host';

const credit = (o: object) => ({
  externalId: 1, title: 'Film', mediaType: 'movie', posterUrl: null, releaseDate: '2001-01-01', rating: 7, mediaId: null, ...o,
});
const book = (o: object) => ({ provider: 'openlibrary', externalId: 'W1', mediaType: 'book', title: 'Book', year: 1990, posterUrl: null, existingMediaId: null, ...o });

const page = (personId: number | null) => ({
  person: { provider: 'tmdb', externalId: '9', name: 'Zed', avatarUrl: null, biography: null, birthday: null, deathday: null, placeOfBirth: null, knownForDepartment: 'Acting', personId },
  cast: [credit({ externalId: 11, title: 'Held', mediaId: 3 }), credit({ externalId: 12, title: 'Other', mediaType: 'series' })],
  crew: [],
  works: [book({}), book({ externalId: 'W2', existingMediaId: 4 })],
});

function setup(provider = 'tmdb', query: Record<string, string> = {}) {
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideHttpClient(),
      provideHttpClientTesting(),
      provideTranslateService({ lang: 'en', loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } } }),
      provideRouter([]),
      { provide: ActivatedRoute, useValue: { snapshot: { queryParamMap: convertToParamMap(query) } } },
      { provide: ServerVersionService, useValue: { supports: () => true, supportsWhenKnown: async () => true } },
      { provide: PREVIEW_HOST, useValue: { setTitle: vi.fn(), setBackground: vi.fn() } },
    ],
  });
  const fixture = TestBed.createComponent(PersonPreviewComponent);
  fixture.componentRef.setInput('provider', provider);
  fixture.componentRef.setInput('externalId', '9');
  fixture.detectChanges();
  return { fixture, http: TestBed.inject(HttpTestingController) };
}

async function settle(fixture: ReturnType<typeof setup>['fixture']) {
  await new Promise((r) => setTimeout(r));
  await fixture.whenStable();
  fixture.detectChanges();
  return fixture.nativeElement as HTMLElement;
}

describe('PersonPreviewComponent', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('links held credits and works to the library and the others to the catalog', async () => {
    const { fixture, http } = setup();
    await settle(fixture);
    http.expectOne('/api/metadata/tmdb/person/9').flush(page(2));
    const el = await settle(fixture);
    const hrefs = [...el.querySelectorAll('a')].map((a) => a.getAttribute('href'));
    expect(hrefs).toContain('/persons/2');
    expect(hrefs).toContain('/movies/3');
    expect(hrefs).toContain('/discover/tv/tmdb/12');
    expect(hrefs).toContain('/books/4');
    expect(hrefs).toContain('/discover/book/openlibrary/W1');
  });

  it('forwards the name of an openlibrary author', async () => {
    const { fixture, http } = setup('openlibrary', { name: 'Ann Lee' });
    await settle(fixture);
    http.expectOne((r) => r.url === '/api/metadata/openlibrary/person/9' && r.params.get('name') === 'Ann Lee').flush(page(null));
    const el = await settle(fixture);
    expect([...el.querySelectorAll('a')].some((a) => a.getAttribute('href')?.startsWith('/persons/'))).toBe(false);
  });
});
