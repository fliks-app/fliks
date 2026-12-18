import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { provideZonelessChangeDetection, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideRouter, Router } from '@angular/router';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { AuthService } from './auth.service';
import { DeviceService } from './device.service';
import { lastProvider, noteOidcFailure, oidcPlatform, savePending, takePending, type OidcInfo } from './oidc';

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

const info = (over: Partial<OidcInfo> = {}): OidcInfo => ({
  providers: [{ id: 3, name: 'Authentik' }],
  autoLaunch: null,
  passwordLogin: 'everyone',
  origin: '',
  ...over,
});
const loginBody = { user: { id: 5, username: 'ada', permissions: [], isAdmin: false }, accessToken: 'a', refreshToken: 'r' };

describe('AuthService OpenID Connect', () => {
  let auth: AuthService;
  let http: HttpTestingController;
  const next = (url: string) => vi.waitFor(() => http.expectOne(url));
  let assign: ReturnType<typeof vi.fn>;
  let replace: ReturnType<typeof vi.fn>;
  let tv: ReturnType<typeof signal<boolean>>;

  beforeEach(() => {
    localStorage.clear();
    sessionStorage.clear();
    assign = vi.fn();
    replace = vi.fn();
    vi.stubGlobal('isSecureContext', true);
    vi.stubGlobal('location', { origin: 'https://fliks.test', protocol: 'https:', href: 'https://fliks.test/', assign, replace });
    tv = signal(false);
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideHttpClient(),
        provideHttpClientTesting(),
        provideRouter([{ path: 'select-user', children: [] }]),
        provideTranslateService({
          lang: 'en',
          loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } },
        }),
        { provide: DeviceService, useValue: { isTv: tv, isDesktopNative: () => false, reducedEffects: tv, tvPlatform: signal('none') } },
      ],
    });
    auth = TestBed.inject(AuthService);
    http = TestBed.inject(HttpTestingController);
  });

  const loadInfo = async (value: OidcInfo) => {
    const p = auth.oidcInfo();
    http.expectOne('/api/auth/oidc').flush(value);
    await p;
  };

  const pending = (over = {}) =>
    savePending({
      serverUrl: '',
      providerId: 3,
      state: 'st',
      verifier: 'ver',
      link: false,
      silent: false,
      expiresAt: Date.now() + 60_000,
      ...over,
    });

  describe('buttons', () => {
    it('shows the providers of the server', async () => {
      await loadInfo(info());
      expect(auth.ssoProviders().map((p) => p.name)).toEqual(['Authentik']);
    });

    it('shows none when the server is older (404)', async () => {
      const p = auth.oidcInfo();
      http.expectOne('/api/auth/oidc').flush('nope', { status: 404, statusText: 'Not Found' });
      await p;
      expect(auth.ssoProviders()).toEqual([]);
    });

    it('hides them on a TV', async () => {
      await loadInfo(info());
      tv.set(true);
      expect(auth.ssoProviders()).toEqual([]);
    });

    it('hides them where the shell has no auth bridge', async () => {
      await loadInfo(info());
      vi.stubGlobal('fliksDesktop', {});
      expect(auth.ssoProviders()).toEqual([]);
    });
  });

  describe('begin', () => {
    it('stores the verifier under the state, then leaves for the provider', async () => {
      void auth.oidcBegin(3);
      const req = await next('/api/auth/oidc/3/start');
      expect(req.request.body.returnTo).toBe('web');
      expect(req.request.body.challenge).toMatch(/^[A-Za-z0-9_-]{43}$/);
      req.flush({ authorizeUrl: 'https://idp/authorize?x=1', state: 'st1' });
      await vi.waitFor(() => expect(replace).toHaveBeenCalled());
      const stored = JSON.parse(sessionStorage.getItem('fliks.oidc.st1')!);
      expect(stored).toMatchObject({ providerId: 3, link: false, silent: false });
      expect(stored.verifier).toMatch(/^[A-Za-z0-9_-]{43}$/);
      expect(replace).toHaveBeenCalledWith('https://idp/authorize?x=1');
    });

    it('ignores a second start while one is in flight', async () => {
      void auth.oidcBegin(3);
      void auth.oidcBegin(3);
      expect(auth.oidcBusy()).toBe(true);
      (await next('/api/auth/oidc/3/start')).flush({ authorizeUrl: 'https://idp/a', state: 's9' });
      await vi.waitFor(() => expect(replace).toHaveBeenCalledTimes(1));
      http.expectNone('/api/auth/oidc/3/start');
    });

    describe('on the desktop shell', () => {
      let open: ReturnType<typeof vi.fn>;
      let oidcWait: ReturnType<typeof vi.fn>;
      let oidcCancel: ReturnType<typeof vi.fn>;

      beforeEach(() => {
        open = vi.fn();
        vi.stubGlobal('open', open);
        oidcWait = vi.fn().mockResolvedValue('error=idp&state=st3');
        oidcCancel = vi.fn().mockResolvedValue(undefined);
        vi.stubGlobal('fliksDesktop', {
          oidcListen: vi.fn().mockResolvedValue({ id: 7, port: 49321 }),
          oidcWait,
          oidcCancel,
        });
      });

      it('returns to the loopback listener and lands on /oidc/complete with the callback query', async () => {
        const navigateByUrl = vi.spyOn(TestBed.inject(Router), 'navigateByUrl').mockResolvedValue(true);
        const done = auth.oidcBegin(3);
        const req = await next('/api/auth/oidc/3/start');
        expect(req.request.body.returnTo).toBe('http://127.0.0.1:49321/oidc');
        req.flush({ authorizeUrl: 'https://idp/a?state=st3&x=1', state: 'st3' });
        await done;
        expect(open).toHaveBeenCalledWith('https://idp/a?state=st3&x=1', '_blank');
        expect(oidcWait).toHaveBeenCalledWith(7, 'st3');
        expect(navigateByUrl).toHaveBeenCalledWith('/oidc/complete?error=idp&state=st3');
      });

      it('frees the buttons once the browser is open, and a new click replaces the wait', async () => {
        let release!: (q: string | null) => void;
        oidcWait.mockReturnValueOnce(new Promise((r) => (release = r)));
        const first = auth.oidcBegin(3);
        (await next('/api/auth/oidc/3/start')).flush({ authorizeUrl: 'https://idp/a?state=s1', state: 's1' });
        await vi.waitFor(() => expect(oidcWait).toHaveBeenCalledWith(7, 's1'));
        expect(auth.oidcBusy()).toBe(false);
        const second = auth.oidcBegin(3);
        release(null);
        await first;
        expect(auth.oidcBusy()).toBe(true);
        expect(localStorage.getItem('fliks.oidcErrorAt')).toBeNull();
        (await next('/api/auth/oidc/3/start')).flush({ authorizeUrl: 'https://idp/a?state=s2', state: 's2' });
        vi.spyOn(TestBed.inject(Router), 'navigateByUrl').mockResolvedValue(true);
        await second;
        expect(oidcWait).toHaveBeenLastCalledWith(7, 's2');
      });

      it('closes the listener when start fails', async () => {
        const done = auth.oidcBegin(3, { silent: true }).catch(() => 'failed');
        (await next('/api/auth/oidc/3/start')).flush(null, { status: 429, statusText: 'Too Many Requests' });
        expect(await done).toBe('failed');
        expect(oidcCancel).toHaveBeenCalledWith(7);
        expect(open).not.toHaveBeenCalled();
      });

      it('drops the pending sign-in when the wait fails', async () => {
        oidcWait.mockRejectedValueOnce(new Error('ipc'));
        const done = auth.oidcBegin(3).catch(() => 'failed');
        (await next('/api/auth/oidc/3/start')).flush({ authorizeUrl: 'https://idp/a?state=st4', state: 'st4' });
        expect(await done).toBe('failed');
        expect(Object.keys(localStorage).filter((k) => k.endsWith('st4'))).toEqual([]);
      });

      it('waits on the state it is given, also when the url carries it in the fragment', async () => {
        const platform = oidcPlatform()!;
        await (platform.returnTo as (pages: () => never) => Promise<string>)(() => undefined as never);
        await platform.open('https://srv/passkey#state=pk1', 'pk1');
        expect(oidcWait).toHaveBeenCalledWith(7, 'pk1');
      });

      it('hides the SSO buttons on a shell without the loopback bridge', async () => {
        vi.stubGlobal('fliksDesktop', {});
        await loadInfo(info());
        expect(auth.ssoProviders()).toEqual([]);
      });
    });

    it('asks for prompt=none on a silent re-run and a link on request', async () => {
      void auth.oidcBegin(3, { silent: true, link: true });
      const req = await vi.waitFor(() => http.expectOne('/api/auth/oidc/3/start'));
      expect(req.request.body).toMatchObject({ prompt: 'none', link: true });
      req.flush({ authorizeUrl: 'https://idp/a', state: 's2' });
    });
  });

  describe('complete', () => {
    it('refuses a state this client never started', async () => {
      const res = await auth.oidcReturned({ code: 'c', state: 'unknown' });
      expect(res).toMatchObject({ ok: false, kind: 'expired' });
      http.expectNone('/api/auth/oidc/exchange');
    });

    it('exchanges with the stored verifier, then starts the session', async () => {
      pending();
      const done = auth.oidcReturned({ code: 'c', state: 'st' });
      const req = await next('/api/auth/oidc/exchange');
      expect(req.request.body).toEqual({ state: 'st', code: 'c', verifier: 'ver' });
      req.flush(loginBody);
      expect(await done).toMatchObject({ ok: true });
      expect(auth.user()?.username).toBe('ada');
      expect(auth.refreshToken).toBe('r');
      expect(lastProvider('', 5)).toBe(3);
      expect(sessionStorage.getItem('fliks.oidc.st')).toBeNull();
    });

    it('turns a refusal into its error kind', async () => {
      pending();
      const done = auth.oidcReturned({ code: 'c', state: 'st' });
      (await next('/api/auth/oidc/exchange')).flush({ error: 'no_account' }, { status: 403, statusText: 'Forbidden' });
      expect(await done).toMatchObject({ ok: false, kind: 'no_account' });
      expect(auth.user()).toBeNull();
    });

    it('refreshes the profile after a link instead of signing in', async () => {
      pending({ link: true });
      const done = auth.oidcReturned({ code: 'c', state: 'st' });
      (await next('/api/auth/oidc/exchange')).flush(null, { status: 204, statusText: 'No Content' });
      (await next('/api/auth/me')).flush({ ...loginBody.user });
      expect(await done).toMatchObject({ ok: true });
      expect(lastProvider('', 5)).toBeNull();
    });

    it('exchanges a passkey login on its own route and signs in', async () => {
      pending({ providerId: 0, kind: 'passkey-login' });
      const done = auth.oidcReturned({ code: 'c', state: 'st' });
      const req = await next('/api/auth/passkeys/login/exchange');
      expect(req.request.body).toEqual({ state: 'st', code: 'c', verifier: 'ver' });
      req.flush(loginBody);
      expect(await done).toMatchObject({ ok: true });
      expect(auth.user()?.username).toBe('ada');
      expect(lastProvider('', 5)).toBeNull();
    });

    it('does not exchange a passkey registration', async () => {
      pending({ providerId: 0, kind: 'passkey-register' });
      expect(await auth.oidcReturned({ code: 'c', state: 'st' })).toMatchObject({ ok: true });
      http.expectNone('/api/auth/passkeys/login/exchange');
    });

    it('reads the translation key of a passkey refusal', async () => {
      pending({ providerId: 0, kind: 'passkey-login' });
      const done = auth.oidcReturned({ code: 'c', state: 'st' });
      (await next('/api/auth/passkeys/login/exchange')).flush(
        { message: 'Unauthorized', key: 'passkey.invalid' },
        { status: 401, statusText: 'Unauthorized' },
      );
      expect(await done).toMatchObject({ ok: false, kind: 'passkey.invalid' });
    });

    it('reports a provider error with the pending entry of its state', async () => {
      pending({ silent: true });
      const res = await auth.oidcReturned({ error: 'idp' }, 'st');
      expect(res).toMatchObject({ ok: false, kind: 'idp', pending: { silent: true } });
    });
  });

  describe('shell and context', () => {
    it('hides every button where Web Crypto is missing (plain http)', async () => {
      vi.stubGlobal('isSecureContext', false);
      await loadInfo(info());
      expect(auth.ssoProviders()).toHaveLength(0);
    });

    it('purges expired pending entries when it saves a new one', () => {
      pending({ state: 'old', expiresAt: Date.now() - 1 });
      pending({ state: 'fresh' });
      expect(sessionStorage.getItem('fliks.oidc.old')).toBeNull();
      expect(takePending('fresh')).not.toBeNull();
    });

    it('keeps the provider per account, not per server', async () => {
      await loadInfo(info());
      pending();
      const done = auth.oidcReturned({ code: 'c', state: 'st' });
      (await next('/api/auth/oidc/exchange')).flush(loginBody);
      await done;
      expect(lastProvider('', 5)).toBe(3);
      expect(lastProvider('', 6)).toBeNull();
    });
  });

  describe('origin redirect', () => {
    it('moves to the public origin before starting', async () => {
      await loadInfo(info({ origin: 'https://public.test' }));
      await auth.oidcSignIn(3);
      expect(assign).toHaveBeenCalledWith('https://public.test/login?sso=3');
      http.expectNone('/api/auth/oidc/3/start');
    });

    it('starts in place when already on the public origin', async () => {
      await loadInfo(info({ origin: 'https://fliks.test' }));
      void auth.oidcSignIn(3);
      const req = await vi.waitFor(() => http.expectOne('/api/auth/oidc/3/start'));
      req.flush({ authorizeUrl: 'https://idp/a', state: 's3' });
    });
  });

  describe('auto-launch', () => {
    it('starts the configured provider', async () => {
      await loadInfo(info({ autoLaunch: 3 }));
      expect(auth.oidcAutoLaunch(false)).toBe(true);
      await next('/api/auth/oidc/3/start');
    });

    it('stays off with autoLaunch=0, on a TV, and with no provider configured', async () => {
      await loadInfo(info({ autoLaunch: 3 }));
      expect(auth.oidcAutoLaunch(true)).toBe(false);
      tv.set(true);
      expect(auth.oidcAutoLaunch(false)).toBe(false);
      tv.set(false);
      await loadInfo(info({ autoLaunch: null }));
      expect(auth.oidcAutoLaunch(false)).toBe(false);
    });

    it('stops for a minute after an error or a cancel (loop guard)', async () => {
      await loadInfo(info({ autoLaunch: 3 }));
      noteOidcFailure();
      expect(auth.oidcAutoLaunch(false)).toBe(false);
    });
  });

  describe('session cap', () => {
    const expired = { status: 401, statusText: 'Unauthorized' };

    async function signedInViaProvider() {
      await loadInfo(info());
      pending();
      const done = auth.oidcReturned({ code: 'c', state: 'st' });
      (await next('/api/auth/oidc/exchange')).flush(loginBody);
      await done;
    }

    it('re-runs the last provider silently after "Refresh token expired"', async () => {
      await signedInViaProvider();
      const refreshed = auth.refreshAccessToken();
      (await next('/api/auth/refresh')).flush({ message: 'Refresh token expired' }, expired);
      expect(await refreshed).toBe(false);
      const body = (await next('/api/auth/oidc/3/start')).request.body;
      expect(body).toMatchObject({ prompt: 'none', expectUserId: 5 });
    });

    it('re-runs on a standalone shell too, bound to the same user', async () => {
      (auth as unknown as { cookieAuth: boolean }).cookieAuth = false;
      await loadInfo(info({ origin: 'https://public.test' }));
      pending();
      const done = auth.oidcReturned({ code: 'c', state: 'st' });
      (await next('/api/auth/oidc/exchange')).flush(loginBody);
      await done;
      const refreshed = auth.refreshAccessToken();
      (await next('/api/auth/refresh')).flush({ message: 'Refresh token expired' }, expired);
      expect(await refreshed).toBe(false);
      const body = (await next('/api/auth/oidc/3/start')).request.body;
      expect(body).toMatchObject({ prompt: 'none', expectUserId: 5 });
    });

    it('skips the silent run on a host that is not the public origin, and says so', async () => {
      await signedInViaProvider();
      await loadInfo(info({ origin: 'https://public.test' }));
      expect(auth.ssoOtherOrigin()).toBe(true);
      const refreshed = auth.refreshAccessToken();
      (await next('/api/auth/refresh')).flush({ message: 'Refresh token expired' }, expired);
      await refreshed;
      await settle();
      http.expectNone('/api/auth/oidc/3/start');
    });

    it('does not re-run after another kind of refusal, or right after a failure', async () => {
      await signedInViaProvider();
      const refreshed = auth.refreshAccessToken();
      (await next('/api/auth/refresh')).flush({ message: 'Invalid refresh token' }, expired);
      await refreshed;
      await settle();
      http.expectNone('/api/auth/oidc/3/start');
    });
  });

  it('forgets the provider after a password login', async () => {
    pending();
    const done = auth.oidcReturned({ code: 'c', state: 'st' });
    (await next('/api/auth/oidc/exchange')).flush(loginBody);
    await done;
    const login = auth.login('ada', 'pw');
    (await next('/api/auth/login')).flush(loginBody);
    await login;
    expect(lastProvider('', 5)).toBeNull();
  });
});
