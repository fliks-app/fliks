import { HttpClient, HttpErrorResponse } from '@angular/common/http';
import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { NEVER, Subject, throwError } from 'rxjs';
import { BrandingService } from './branding.service';
import { ServerConfigService } from './server-config.service';

const STORED = { name: 'Home', logoUrl: '/logo', accent: 'teal', seasonal: [], logoData: 'data:image/png;base64,AA==' };

function setup(get: () => unknown, serverUrl = () => '') {
  TestBed.resetTestingModule();
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      { provide: HttpClient, useValue: { get } },
      { provide: ServerConfigService, useValue: { isNative: false, serverUrl, resolveUrl: (u: string) => u } },
    ],
  });
  return TestBed.inject(BrandingService);
}

describe('BrandingService: cold start without the server', () => {
  beforeEach(() => localStorage.setItem('fliks.branding::', JSON.stringify(STORED)));
  afterEach(() => localStorage.clear());

  it('applies the stored name, logo and accent without waiting for a silent server', async () => {
    const branding = setup(() => NEVER);
    await branding.load();
    expect(branding.name()).toBe('Home');
    expect(branding.logoSrc()).toBe(STORED.logoData);
    expect(branding.accent()).toBe('teal');
  });

  it('keeps them when the request fails', async () => {
    const branding = setup(() => throwError(() => new HttpErrorResponse({ status: 0 })));
    await branding.load();
    await Promise.resolve();
    expect(branding.name()).toBe('Home');
  });

  it('drops the answer of a server left while it was in flight', async () => {
    let url = '';
    const answer = new Subject<typeof STORED>();
    const branding = setup(() => answer, () => url);
    await branding.load();
    url = 'https://other';
    answer.next({ ...STORED, name: 'Late', logoUrl: null as unknown as string });
    await Promise.resolve();
    expect(branding.name()).toBe('Home');
    expect(localStorage.getItem('fliks.branding::https://other')).toBeNull();
    expect(JSON.parse(localStorage.getItem('fliks.branding::')!).name).toBe('Home');
  });
});
