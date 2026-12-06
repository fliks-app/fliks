import { TestBed } from '@angular/core/testing';
import { HttpTestingController, type TestRequest } from '@angular/common/http/testing';
import { beforeAll, describe, expect, it } from 'vitest';
import { AuthService } from '../../../core/services/auth.service';
import { MetadataEditorService } from '../../../core/services/metadata-editor.service';
import { TvService } from '../../../core/services/tv.service';
import type { Media } from '../../../core/services/api/media.service';
import { bookSpecProviders } from '../../../features/media-detail/book/book-test-setup';
import { MetadataEditorComponent } from './metadata-editor';

beforeAll(() => {
  HTMLDialogElement.prototype.showModal = function (this: HTMLDialogElement) {
    this.setAttribute('open', '');
  };
  HTMLDialogElement.prototype.close = function (this: HTMLDialogElement) {
    this.removeAttribute('open');
    this.dispatchEvent(new Event('close'));
  };
});

const movie = {
  id: 7,
  type: 'movie',
  title: 'Alpha',
  originalTitle: '',
  year: 2020,
  runtime: 100,
  rating: 7,
  overview: 'Text',
  status: '',
  genres: [],
  alternativeTitles: [],
  posterUrl: null,
  providers: [{ provider: 'tmdb', name: 'TMDB', url: null }],
  fieldSources: { title: { provider: 'tmdb', locked: false }, overview: { provider: null, locked: true } },
  files: [{ id: 30, quality: '', relativePath: 'a.mkv', size: 1, episodeId: null }],
} as unknown as Media;

function setup(tv = false) {
  TestBed.configureTestingModule({
    providers: bookSpecProviders(
      { provide: AuthService, useValue: { user: () => null, hasPermission: () => true } },
      { provide: TvService, useValue: { isTv: () => tv } },
    ),
  });
  const fixture = TestBed.createComponent(MetadataEditorComponent);
  const service = TestBed.inject(MetadataEditorService);
  const http = TestBed.inject(HttpTestingController);
  const el = fixture.nativeElement as HTMLElement;
  const settle = async () => {
    await fixture.whenStable();
    fixture.detectChanges();
  };
  const type = (selector: string, value: string) => {
    const input = el.querySelector(selector) as HTMLInputElement;
    input.value = value;
    input.dispatchEvent(new Event('input'));
    fixture.detectChanges();
  };
  const click = (testid: string) => {
    (el.querySelector(`[data-testid="${testid}"]`) as HTMLButtonElement).click();
    fixture.detectChanges();
  };
  fixture.detectChanges();
  return { fixture, service, http, el, settle, type, click };
}

describe('MetadataEditorComponent', () => {
  it('edits a movie: locks the typed field and sends only it', async () => {
    const { service, http, el, settle, type, click } = setup();
    service.open({ kind: 'media', media: movie });
    await settle();
    http.expectOne((r) => r.url === '/api/media/7').flush(movie);
    await settle();
    http.expectOne('/api/media/7/cast').flush([]);
    http.expectOne('/api/media/7/crew').flush([]);
    await settle();

    expect(el.querySelector('[data-testid="subtitle"]')!.textContent).toContain('2020');
    expect(el.querySelector('[data-testid="locked-count"]')).not.toBeNull();
    expect((el.querySelector('[data-testid="save"]') as HTMLButtonElement).disabled).toBe(true);

    type('input[type="text"]', 'Beta');
    expect((el.querySelector('[data-testid="save"]') as HTMLButtonElement).disabled).toBe(false);
    click('save');
    const req = http.expectOne((r) => r.method === 'PATCH' && r.url === '/api/media/7/metadata');
    expect(req.request.body).toEqual({ set: { title: 'Beta' } });
    req.flush({ ...movie, title: 'Beta', fieldSources: { title: { provider: null, locked: true } } });
    await settle();
    expect(service.saved()).toBe(1);
  });

  it('applies a picked image only on save', async () => {
    const { service, http, el, settle, click } = setup();
    service.open({ kind: 'media', media: movie });
    await settle();
    http.expectOne((r) => r.url === '/api/media/7').flush(movie);
    await settle();
    http.expectOne('/api/media/7/cast').flush([]);
    http.expectOne('/api/media/7/crew').flush([]);
    await settle();
    click('tab-images');
    http.expectOne('/api/media/7/images/poster/candidates').flush({
      current: { url: '/api/images/media/7/poster?v=a', source: null, locked: false },
      candidates: [{ id: 'c1', previewUrl: '/api/images/preview/c1', source: 'tmdb', language: null, width: 1, height: 1, score: 1, origin: 'provider' }],
    });
    await settle();
    click('candidate');
    http.expectNone((r) => r.method === 'PUT');
    expect((el.querySelector('[data-testid="save"]') as HTMLButtonElement).disabled).toBe(false);
    click('save');
    await settle();
    const put = http.expectOne((r) => r.method === 'PUT' && r.url === '/api/media/7/images/poster');
    expect(put.request.body).toEqual({ candidateId: 'c1' });
    put.flush({ url: '/api/images/x', locked: true });
    await settle();
    expect(service.saved()).toBe(1);
  });

  it('offers the collection section on a movie, locked by fieldSources.collection', async () => {
    const { service, http, el, settle } = setup();
    service.open({ kind: 'media', media: movie });
    await settle();
    http.expectOne((r) => r.url === '/api/media/7').flush({ ...movie, collection: { id: 40, name: 'Saga', position: 2, positionLabel: null }, fieldSources: { collection: { provider: null, locked: true } } });
    await settle();
    http.expectOne('/api/media/7/cast').flush([]);
    http.expectOne('/api/media/7/crew').flush([]);
    await settle();
    const section = el.querySelector('[data-testid="series-section"]')!;
    expect(section.textContent).toContain('collection_edit.edit');
    expect(section.querySelector('[data-testid="series-reset"]')).not.toBeNull();
    expect(section.querySelector('[data-testid="series-remove"]')).not.toBeNull();
  });

  it('restores every lock of a title with Tout rétablir', async () => {
    const { service, http, settle, click } = setup();
    service.open({ kind: 'media', media: movie });
    await settle();
    http.expectOne((r) => r.url === '/api/media/7').flush(movie);
    await settle();
    http.expectOne('/api/media/7/cast').flush([]);
    http.expectOne('/api/media/7/crew').flush([]);
    await settle();
    click('reset-all');
    click('save');
    const req: TestRequest = http.expectOne((r) => r.method === 'PATCH' && r.url === '/api/media/7/metadata');
    expect(req.request.body).toEqual({ unlock: ['overview'] });
  });

  it('shows the Distribution tab with the credits of a movie and sends them reordered', async () => {
    const { service, http, el, settle, click } = setup();
    service.open({ kind: 'media', media: movie });
    await settle();
    http.expectOne((r) => r.url === '/api/media/7').flush(movie);
    await settle();
    http.expectOne('/api/media/7/cast').flush([
      { id: 1, character: 'Mara', order: 0, person: { id: 11, name: 'A', avatarUrl: null } },
      { id: 2, character: 'Ines', order: 1, person: { id: 12, name: 'B', avatarUrl: null } },
    ]);
    http.expectOne('/api/media/7/crew').flush([]);
    await settle();
    click('tab-credits');
    expect(el.querySelectorAll('[data-testid="credit"]')).toHaveLength(2);
    ((el.querySelectorAll('[data-testid="credit"]')[0].querySelectorAll('button')[1]) as HTMLButtonElement).click();
    await settle();
    click('save');
    const req = http.expectOne((r) => r.method === 'PATCH' && r.url === '/api/media/7/metadata');
    expect(req.request.body.set.credits).toEqual([
      { personId: 12, role: 'cast', character: 'Ines' },
      { personId: 11, role: 'cast', character: 'Mara' },
    ]);
  });

  it('edits a person with the locks the server reports', async () => {
    const { service, http, el, settle, type, click } = setup();
    service.open({ kind: 'person', person: { id: 5, name: 'Nora', avatarUrl: null, biography: null } });
    await settle();
    http.expectOne('/api/persons/5').flush({ person: { id: 5, name: 'Nora', avatarUrl: null, biography: null, fieldSources: { name: { provider: null, locked: true } } }, cast: [], crew: [] });
    await settle();
    await settle();
    expect(el.querySelector('[data-testid="locked-count"]')).not.toBeNull();
    type('input[type="text"]', 'Nora V');
    click('save');
    const req = http.expectOne((r) => r.method === 'PATCH' && r.url === '/api/persons/5/metadata');
    expect(req.request.body).toEqual({ set: { name: 'Nora V' } });
  });

  it('refuses a blank required field', async () => {
    const { service, http, settle, type, click } = setup();
    service.open({ kind: 'person', person: { id: 5, name: 'Nora', avatarUrl: null, biography: null } });
    await settle();
    http.expectOne('/api/persons/5').flush({ person: { id: 5, name: 'Nora', avatarUrl: null, biography: null, fieldSources: { name: { provider: null, locked: true } } }, cast: [], crew: [] });
    await settle();
    await settle();
    type('input[type="text"]', '  ');
    click('save');
    http.expectNone((r) => r.method === 'PATCH');
  });

  it('is not offered on a TV', () => {
    setup(true);
    expect(TestBed.inject(MetadataEditorService).canEdit()).toBe(false);
  });
});
