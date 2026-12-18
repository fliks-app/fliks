import { HttpErrorResponse } from '@angular/common/http';
import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { describe, expect, it, vi } from 'vitest';
import { PasskeysApiService } from '../../core/services/api/passkeys-api.service';
import { PasskeyComponent } from './passkey';

// The authenticator answers at once; the server's answer is what each test varies.
(globalThis as Record<string, unknown>)['PublicKeyCredential'] = class {};
Object.defineProperty(navigator, 'credentials', {
  configurable: true,
  value: { get: async () => ({ toJSON: () => ({ id: 'cred' }) }), create: async () => ({ toJSON: () => ({ id: 'cred' }) }) },
});

const refused = (key: string, status: number) => new HttpErrorResponse({ status, error: { message: key, key } });

async function page(finish: () => Promise<unknown>) {
  history.replaceState(null, '', '/passkey#state=s');
  const api = { ceremony: vi.fn(async () => ({ kind: 'login', publicKey: { challenge: 'AAAA' } })), finish: vi.fn(finish) };
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService({ lang: 'en', loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } } }),
      { provide: PasskeysApiService, useValue: api },
    ],
  });
  const c = TestBed.createComponent(PasskeyComponent).componentInstance;
  await c.ngOnInit();
  return { c, api };
}

describe('PasskeyComponent', () => {
  it('keeps the button after a refused passkey, so the user can try again', async () => {
    const { c, api } = await page(() => Promise.reject(refused('passkey.invalid', 401)));
    await c.run();
    expect(c.dead()).toBe(false);
    expect(c.error()).not.toBe('');
    await c.run();
    expect(api.finish).toHaveBeenCalledTimes(2);
  });

  it('ends the page once the request expired', async () => {
    const { c } = await page(() => Promise.reject(refused('passkey.expired', 400)));
    await c.run();
    expect(c.dead()).toBe(true);
    expect(c.error()).toBe('passkey.expired_app');
  });
});
