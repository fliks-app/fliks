import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideTranslateService, TranslateLoader } from '@ngx-translate/core';
import { of } from 'rxjs';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { MediaService, type MediaFacets } from '../../core/services/api/media.service';
import { PersonsApiService } from '../../core/services/api/persons-api.service';
import { EMPTY_ADVANCED_FILTERS, type LibraryAdvancedFilters } from './library-advanced-filters.model';
import { LibraryFilterBarComponent } from './library-filter-bar';

const facets: MediaFacets = {
  countries: [{ value: 'JP', count: 3 }, { value: 'FR', count: 1 }],
  originalLanguages: [], studios: [], keywords: [], audioLanguages: [], subtitleLanguages: [],
  ageRatings: [], resolutions: [], hdrFormats: [], year: { min: 1990, max: 2024 }, runtime: null,
};

async function create(advanced: LibraryAdvancedFilters = EMPTY_ADVANCED_FILTERS, values: Record<string, string> = {}) {
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService({ lang: 'en', loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } } }),
      { provide: MediaService, useValue: { facets: vi.fn().mockResolvedValue(facets) } },
      { provide: PersonsApiService, useValue: { search: vi.fn() } },
    ],
  });
  const fixture = TestBed.createComponent(LibraryFilterBarComponent);
  fixture.componentRef.setInput('libraryId', 1);
  fixture.componentRef.setInput('canAdvanced', true);
  fixture.componentRef.setInput('values', values);
  fixture.componentRef.setInput('advanced', advanced);
  fixture.detectChanges();
  await vi.waitFor(() => {
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelector('[data-testid=filter-chip-countries]')).not.toBeNull();
  });
  const el = fixture.nativeElement as HTMLElement;
  return { fixture, el, chip: (id: string) => el.querySelector<HTMLElement>(`[data-testid=filter-chip-${id}]`) };
}

describe('LibraryFilterBarComponent', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('shows a chip only when its facet has values', async () => {
    const { chip } = await create();
    expect(chip('year')).not.toBeNull();
    expect(chip('runtime')).toBeNull();
    expect(chip('studios')).toBeNull();
  });

  it('labels an inactive chip with its name and an active one with its value', async () => {
    const { chip } = await create();
    expect(chip('countries')!.textContent).not.toContain(':');
    TestBed.resetTestingModule();
    const one = await create({ ...EMPTY_ADVANCED_FILTERS, countries: ['JP'] });
    expect(one.chip('countries')!.textContent).toMatch(/: .*JP|: Japan/);
    expect(one.chip('countries')!.className).toContain('text-primary');
    TestBed.resetTestingModule();
    const two = await create({ ...EMPTY_ADVANCED_FILTERS, countries: ['JP', 'FR'] });
    expect(two.chip('countries')!.textContent).toContain(': 2');
  });

  it('emits the new state when a value is ticked', async () => {
    const { fixture, el } = await create();
    const changed = vi.fn();
    fixture.componentInstance.advancedChange.subscribe(changed);
    el.querySelector<HTMLInputElement>('input[type=checkbox]')!.click();
    expect(changed).toHaveBeenCalledWith(expect.objectContaining({ countries: ['JP'] }));
  });

  it('emits a simple filter change', async () => {
    const { fixture, el } = await create();
    const changed = vi.fn();
    fixture.componentInstance.valueChange.subscribe(changed);
    el.querySelectorAll<HTMLInputElement>('input[name=library-filter-watched]')[1].click();
    expect(changed).toHaveBeenCalledWith({ key: 'watched', value: 'watched' });
  });

  it('clears all from the end of the row only when a filter is active', async () => {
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
