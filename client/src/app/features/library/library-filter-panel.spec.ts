import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideTranslateService, TranslateLoader } from '@ngx-translate/core';
import { of } from 'rxjs';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { MediaService, type MediaFacets } from '../../core/services/api/media.service';
import { PersonsApiService } from '../../core/services/api/persons-api.service';
import { EMPTY_ADVANCED_FILTERS, type LibraryAdvancedFilters } from './library-advanced-filters.model';
import { LibraryFilterPanelComponent } from './library-filter-panel';

const facets: MediaFacets = {
  countries: [{ value: 'JP', count: 3 }, { value: 'FR', count: 1 }],
  originalLanguages: [], studios: [], keywords: [], audioLanguages: [], subtitleLanguages: [],
  ageRatings: [], resolutions: [], hdrFormats: [], year: { min: 1990, max: 2024 }, runtime: null,
};

async function create(advanced: LibraryAdvancedFilters = EMPTY_ADVANCED_FILTERS, values: Record<string, string> = {}) {
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService({
        lang: 'en',
        loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({ 'library.filters.all': 'All', 'library.filters.n_selected': '{{count}} selected' }) } },
      }),
      { provide: MediaService, useValue: { facets: vi.fn().mockResolvedValue(facets) } },
      { provide: PersonsApiService, useValue: { search: vi.fn() } },
    ],
  });
  const fixture = TestBed.createComponent(LibraryFilterPanelComponent);
  fixture.componentRef.setInput('libraryId', 1);
  fixture.componentRef.setInput('canAdvanced', true);
  fixture.componentRef.setInput('values', values);
  fixture.componentRef.setInput('advanced', advanced);
  fixture.detectChanges();
  await vi.waitFor(() => {
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelector('[data-testid=filter-field-countries]')).not.toBeNull();
  });
  const el = fixture.nativeElement as HTMLElement;
  return {
    fixture,
    el,
    field: (id: string) => el.querySelector<HTMLElement>(`[data-testid=filter-field-${id}]`),
    trigger: (id: string) => el.querySelector<HTMLElement>(`[data-testid=filter-trigger-${id}]`)!,
  };
}

describe('LibraryFilterPanelComponent', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('shows a field only when its facet has values', async () => {
    const { field } = await create();
    expect(field('year')).not.toBeNull();
    expect(field('runtime')).toBeNull();
    expect(field('studios')).toBeNull();
  });

  it('does not render a section without visible fields', async () => {
    const { el } = await create();
    expect(el.querySelector('[data-testid=filter-section-title]')).not.toBeNull();
    expect(el.querySelector('[data-testid=filter-section-file]')).toBeNull();
    expect(el.querySelector('[data-testid=filter-section-books]')).toBeNull();
  });

  it('summarises a multi field as All, one value or a count', async () => {
    const all = await create();
    expect(all.trigger('countries').textContent!.trim()).toBe('All');
    expect(all.trigger('countries').className).not.toContain('text-primary');
    TestBed.resetTestingModule();
    const one = await create({ ...EMPTY_ADVANCED_FILTERS, countries: ['JP'] });
    expect(one.trigger('countries').textContent).toMatch(/JP|Japan/);
    expect(one.trigger('countries').className).toContain('text-primary');
    TestBed.resetTestingModule();
    const many = await create({ ...EMPTY_ADVANCED_FILTERS, countries: ['JP', 'FR', 'DE'] });
    expect(many.trigger('countries').textContent!.trim()).toBe('3 selected');
  });

  it('emits the new state when a value is ticked', async () => {
    const { fixture, el } = await create();
    const changed = vi.fn();
    fixture.componentInstance.advancedChange.subscribe(changed);
    el.querySelector<HTMLInputElement>('input[type=checkbox]')!.click();
    expect(changed).toHaveBeenCalledWith(expect.objectContaining({ countries: ['JP'] }));
  });

  it('emits a simple filter change from its select', async () => {
    const { fixture, field } = await create();
    const changed = vi.fn();
    fixture.componentInstance.valueChange.subscribe(changed);
    const select = field('watched')!.querySelector('select')!;
    select.value = 'watched';
    select.dispatchEvent(new Event('change'));
    expect(changed).toHaveBeenCalledWith({ key: 'watched', value: 'watched' });
  });

  it('offers clear all only when a filter is active', async () => {
    const { fixture, el } = await create();
    expect(el.querySelector('.btn-ghost')).toBeNull();
    fixture.componentRef.setInput('hasActive', true);
    fixture.detectChanges();
    const cleared = vi.fn();
    fixture.componentInstance.cleared.subscribe(cleared);
    el.querySelector<HTMLElement>('.btn-ghost')!.click();
    expect(cleared).toHaveBeenCalled();
  });
});
