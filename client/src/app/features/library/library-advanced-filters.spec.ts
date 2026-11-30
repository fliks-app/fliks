import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideTranslateService, TranslateLoader } from '@ngx-translate/core';
import { of } from 'rxjs';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { MediaService, type MediaFacets } from '../../core/services/api/media.service';
import { PersonsApiService } from '../../core/services/api/persons-api.service';
import { LibraryAdvancedFiltersComponent } from './library-advanced-filters';
import { EMPTY_ADVANCED_FILTERS } from './library-advanced-filters.model';

const facets: MediaFacets = {
  countries: [{ value: 'JP', count: 3 }, { value: 'United States', count: 1 }],
  originalLanguages: [], studios: [], keywords: [], audioLanguages: [], subtitleLanguages: [],
  ageRatings: [], resolutions: [{ value: 2160, count: 2 }], hdrFormats: [], year: { min: 1990, max: 2024 }, runtime: null,
};

async function open() {
  HTMLDialogElement.prototype.showModal ??= function (this: HTMLDialogElement) {
    this.setAttribute('open', '');
  };
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService({ lang: 'en', loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } } }),
      { provide: MediaService, useValue: { facets: vi.fn().mockResolvedValue(facets), getGenres: vi.fn().mockResolvedValue([]) } },
      { provide: PersonsApiService, useValue: { search: vi.fn() } },
    ],
  });
  const fixture = TestBed.createComponent(LibraryAdvancedFiltersComponent);
  fixture.componentRef.setInput('libraryId', 1);
  fixture.componentRef.setInput('value', EMPTY_ADVANCED_FILTERS);
  fixture.componentRef.setInput('open', true);
  fixture.detectChanges();
  await vi.waitFor(() => {
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelector('input[type=checkbox]')).not.toBeNull();
  });
  return fixture;
}

describe('LibraryAdvancedFiltersComponent', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('offers only the sections the library has facets for', async () => {
    const el = (await open()).nativeElement as HTMLElement;
    const titles = [...el.querySelectorAll('ul')].length;
    expect(titles).toBe(2);
    expect(el.textContent).toContain('United States');
    expect(el.textContent).toContain('4K');
  });

  it('applies the ticked values', async () => {
    const fixture = await open();
    const applied = vi.fn();
    fixture.componentInstance.applied.subscribe(applied);
    const box = (fixture.nativeElement as HTMLElement).querySelector<HTMLInputElement>('input[type=checkbox]')!;
    box.click();
    fixture.detectChanges();
    fixture.nativeElement.querySelector('app-modal-footer .btn-primary').click();
    expect(applied).toHaveBeenCalledWith(expect.objectContaining({ countries: ['JP'] }));
  });
});
