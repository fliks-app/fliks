import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { describe, expect, it, vi } from 'vitest';
import { ImportsApiService } from '../../core/services/api/imports-api.service';
import { AuthService } from '../../core/services/auth.service';
import { LetterboxdCardComponent } from './letterboxd-card';

async function setup(canRequest: boolean, importLetterboxd: ReturnType<typeof vi.fn>) {
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService({
        lang: 'en',
        loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } },
      }),
      { provide: ImportsApiService, useValue: { importLetterboxd } },
      { provide: AuthService, useValue: { hasPermission: () => canRequest } },
    ],
  });
  const fixture = TestBed.createComponent(LetterboxdCardComponent);
  await fixture.whenStable();
  const el = fixture.nativeElement as HTMLElement;
  const pick = async () => {
    const file = new File(['x'], 'export.zip');
    await fixture.componentInstance.importFile({ files: [file], value: 'x' } as unknown as HTMLInputElement);
    await fixture.whenStable();
    return file;
  };
  return { fixture, el, pick };
}

describe('LetterboxdCardComponent', () => {
  it('sends the file with the choice made and lists the films it could not place', async () => {
    const api = vi.fn(async () => ({
      plays: 2, ratings: 1, watchlist: 0, requested: 0,
      missing: [{ title: 'Alpha', year: 2001 }, { title: 'Beta', year: null }],
      ambiguous: [],
    }));
    const { fixture, el, pick } = await setup(true, api);
    fixture.componentInstance.requestMissing.set(true);
    const file = await pick();
    expect(api).toHaveBeenCalledWith(file, true);
    const films = [...el.querySelectorAll('ul.overflow-y-auto li')].map((l) => l.textContent?.trim());
    expect(films).toEqual(['Alpha (2001)', 'Beta']);
    expect(fixture.componentInstance.busy()).toBe(false);
  });

  it('offers no request to a user who cannot make one, and survives a refused file', async () => {
    const { fixture, el, pick } = await setup(false, vi.fn(async () => Promise.reject(new Error('400'))));
    expect(el.querySelector('input.toggle')).toBeNull();
    await pick();
    expect(fixture.componentInstance.busy()).toBe(false);
    expect(el.querySelector('[data-testid="letterboxd-report"]')).toBeNull();
  });
});
