import { TestBed } from '@angular/core/testing';
import { HttpTestingController } from '@angular/common/http/testing';
import { afterEach, describe, expect, it } from 'vitest';
import { SKIP_ERROR_TOAST } from '../../core/interceptors/error.interceptor';
import type { WantedRow } from '../../core/services/api/wants-api.service';
import { bookSpecProviders } from '../media-detail/book/book-test-setup';
import { WantedComponent } from './wanted';

const row = (id: number, title: string): WantedRow => ({
  mediaId: id, type: 'book', title, year: 2027, posterUrl: null, releaseDate: '2027-01-01',
  family: 'text', language: 'fr', wantId: id, lastSearch: null,
});

describe('WantedComponent', () => {
  afterEach(() => TestBed.resetTestingModule());

  async function setup() {
    TestBed.configureTestingModule({ providers: bookSpecProviders() });
    const fixture = TestBed.createComponent(WantedComponent);
    fixture.detectChanges();
    const http = TestBed.inject(HttpTestingController);
    const settle = async () => {
      await fixture.whenStable();
      fixture.detectChanges();
    };
    return { fixture, http, settle, el: fixture.nativeElement as HTMLElement };
  }

  it('lists the wanted rows and pages on demand', async () => {
    const { http, settle, el } = await setup();
    http.expectOne((r) => r.url === '/api/wanted' && r.params.get('page') === '1').flush({
      data: [row(1, 'Alpha')],
      total: 2,
    });
    await settle();
    expect(el.querySelectorAll('[data-testid="wanted-row"]')).toHaveLength(1);
    (el.querySelector('[data-testid="wanted-more"]') as HTMLButtonElement).click();
    http.expectOne((r) => r.url === '/api/wanted' && r.params.get('page') === '2').flush({
      data: [row(2, 'Beta')],
      total: 2,
    });
    await settle();
    expect(el.querySelectorAll('[data-testid="wanted-row"]')).toHaveLength(2);
    expect(el.querySelector('[data-testid="wanted-more"]')).toBeNull();
  });

  it('shows the acquisition line of each row from its last search', async () => {
    const { http, settle, el } = await setup();
    const searched: WantedRow = {
      ...row(2, 'Beta'),
      lastSearch: { at: new Date(Date.now() - 2 * 3600_000).toISOString(), outcome: 'none', found: 14, eligible: 0, rejections: [], nextAt: null },
    };
    http.expectOne('/api/wanted?page=1&limit=25').flush({ data: [row(1, 'Alpha'), searched], total: 2 });
    await settle();
    const cells = [...el.querySelectorAll('[data-testid="wanted-last-search"]')];
    expect(cells).toHaveLength(2);
    expect(cells[1].textContent).toContain('none_matched');
  });

  it('tells a row without a quality profile that it is never searched', async () => {
    const { http, settle, el } = await setup();
    http.expectOne('/api/wanted?page=1&limit=25').flush({ data: [{ ...row(1, 'Alpha'), qualityProfileId: null }, { ...row(2, 'Beta'), qualityProfileId: 3 }], total: 2 });
    await settle();
    const cells = [...el.querySelectorAll('[data-testid="wanted-last-search"]')];
    expect(cells[0].textContent).toContain('unprofiled');
    expect(cells[1].textContent).toContain('never');
  });

  it('filters by release from the phone select', async () => {
    const { http, settle, el } = await setup();
    http.expectOne('/api/wanted?page=1&limit=25').flush({ data: [], total: 0 });
    await settle();
    const select = el.querySelectorAll<HTMLSelectElement>('[data-testid="wanted-filters"] select')[1];
    select.value = 'false';
    select.dispatchEvent(new Event('change'));
    http.expectOne((r) => r.url === '/api/wanted' && r.params.get('released') === 'false').flush({ data: [], total: 0 });
  });

  it('asks again with the kind filter and shows the empty state', async () => {
    const { http, settle, el } = await setup();
    http.expectOne('/api/wanted?page=1&limit=25').flush({ data: [row(1, 'Alpha')], total: 1 });
    await settle();
    (el.querySelectorAll('[data-testid="wanted-filters"] button')[3] as HTMLButtonElement).click();
    const req = http.expectOne((r) => r.url === '/api/wanted' && r.params.get('type') === 'book');
    req.flush({ data: [], total: 0 });
    await settle();
    expect(el.querySelector('[data-testid="wanted-empty"]')).not.toBeNull();
  });

  it('shows one failed state with a retry, and no error toast on the first load', async () => {
    const { http, settle, el } = await setup();
    const first = http.expectOne((r) => r.url === '/api/wanted');
    expect(first.request.context.get(SKIP_ERROR_TOAST)).toBe(true);
    first.flush('x', { status: 500, statusText: 'Server Error' });
    await settle();
    expect(el.querySelector('app-load-failed')).not.toBeNull();
    (el.querySelector('app-load-failed button') as HTMLButtonElement).click();
    http.expectOne((r) => r.url === '/api/wanted').flush({ data: [row(1, 'Alpha')], total: 1 });
    await settle();
    expect(el.querySelector('app-load-failed')).toBeNull();
    expect(el.querySelectorAll('[data-testid="wanted-row"]')).toHaveLength(1);
  });

  it('drops the previous filter rows when a filter change fails', async () => {
    const { http, settle, el } = await setup();
    http.expectOne('/api/wanted?page=1&limit=25').flush({ data: [row(1, 'Alpha')], total: 2 });
    await settle();
    (el.querySelectorAll('[data-testid="wanted-filters"] button')[3] as HTMLButtonElement).click();
    http.expectOne((r) => r.url === '/api/wanted' && r.params.get('type') === 'book').flush('x', {
      status: 500,
      statusText: 'Server Error',
    });
    await settle();
    expect(el.querySelector('app-load-failed')).not.toBeNull();
    expect(el.querySelectorAll('[data-testid="wanted-row"]')).toHaveLength(0);
    expect(el.querySelector('[data-testid="wanted-more"]')).toBeNull();
  });

  it('offers an inline retry when a page append fails, and keeps the rows', async () => {
    const { http, settle, el } = await setup();
    http.expectOne('/api/wanted?page=1&limit=25').flush({ data: [row(1, 'Alpha')], total: 2 });
    await settle();
    (el.querySelector('[data-testid="wanted-more"]') as HTMLButtonElement).click();
    http.expectOne((r) => r.params.get('page') === '2').flush('x', { status: 0, statusText: 'Unknown' });
    await settle();
    expect(el.querySelectorAll('[data-testid="wanted-row"]')).toHaveLength(1);
    expect(el.querySelector('[data-testid="wanted-more"]')).toBeNull();
    (el.querySelector('app-load-failed button') as HTMLButtonElement).click();
    http.expectOne((r) => r.params.get('page') === '2').flush({ data: [row(2, 'Beta')], total: 2 });
    await settle();
    expect(el.querySelectorAll('[data-testid="wanted-row"]')).toHaveLength(2);
    expect(el.querySelector('app-load-failed')).toBeNull();
  });
});
