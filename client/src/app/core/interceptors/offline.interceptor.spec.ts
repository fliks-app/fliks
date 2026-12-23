import { HttpClient, provideHttpClient, withInterceptors } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { AuthService } from '../services/auth.service';
import { ServerConfigService } from '../services/server-config.service';
import { SessionStoreService } from '../services/session-store.service';
import { NetworkService } from '../services/network.service';
import { offlineInterceptor } from './offline.interceptor';

function setup(signedIn: boolean) {
  TestBed.resetTestingModule();
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideHttpClient(withInterceptors([offlineInterceptor])),
      provideHttpClientTesting(),
      { provide: ServerConfigService, useValue: { serverUrl: () => '' } },
      { provide: SessionStoreService, useValue: { active: () => (signedIn ? {} : null) } },
      { provide: AuthService, useValue: { isAuthenticated: () => signedIn } },
    ],
  });
  TestBed.inject(NetworkService).setOfflineMode(true);
  return { client: TestBed.inject(HttpClient), http: TestBed.inject(HttpTestingController) };
}

describe('offlineInterceptor', () => {
  afterEach(() => localStorage.clear());

  it('answers for the server with a dead-link error', () => {
    const { client, http } = setup(true);
    let status: number | undefined;
    client.get('/api/media').subscribe({ error: (e) => (status = e.status) });
    http.expectNone('/api/media');
    expect(status).toBe(0);
  });

  it.each(['/api/auth/refresh', '/api/auth/download-token'])('holds back %s, which nobody asked for', (url) => {
    const { client, http } = setup(true);
    let status: number | undefined;
    client.post(url, {}).subscribe({ error: (e) => (status = e.status) });
    http.expectNone(url);
    expect(status).toBe(0);
  });

  it.each([
    ['a sign-in', true, 'POST', '/api/auth/login'],
    ['an OIDC exchange', true, 'POST', '/api/auth/oidc/exchange'],
    ['a passkey sign-in start', true, 'POST', '/api/auth/passkeys/login/start'],
    ['a passkey exchange', true, 'POST', '/api/auth/passkeys/login/exchange'],
    ['a passkey ceremony', true, 'POST', '/api/auth/passkeys/ceremony'],
    ['a passkey answer', true, 'POST', '/api/auth/passkeys/ceremony/finish'],
    ['a sign-out the user asks for', true, 'POST', '/api/auth/logout'],
    ['anything while signed out', false, 'GET', '/api/auth/users-public'],
    ['bundled files', true, 'GET', 'i18n/en.json'],
  ])('lets through %s', (_, signedIn, method, url) => {
    const { client, http } = setup(signedIn);
    client.request(method, url).subscribe();
    http.expectOne(url).flush({});
  });
});
