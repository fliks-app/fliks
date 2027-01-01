import { beforeEach, describe, expect, it } from 'vitest';
import { HttpClient, provideHttpClient, withInterceptors } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { firstValueFrom } from 'rxjs';
import { credentialsInterceptor } from '../../interceptors/credentials.interceptor';
import { AuthService } from '../auth.service';
import { ServerConfigService } from '../server-config.service';
import { StorageScopeService } from '../storage-scope.service';
import { PlaybackAccess } from './playback-access';
import { ShareSource } from './share-source';

const settle = () => new Promise((r) => setTimeout(r, 0));

describe('ShareSource', () => {
  let source: ShareSource;
  let ctrl: HttpTestingController;
  let scope: string;
  let server: string;
  const access = { current: vi.fn((): unknown => null), stopAll: vi.fn(async () => {}) };

  beforeEach(() => {
    sessionStorage.clear();
    localStorage.clear();
    scope = '::0';
    server = '';
    access.current.mockReturnValue(null);
    access.stopAll.mockClear();
    TestBed.configureTestingModule({
      providers: [
        provideHttpClient(withInterceptors([credentialsInterceptor])),
        provideHttpClientTesting(),
        { provide: AuthService, useValue: {} },
        { provide: ServerConfigService, useValue: { serverUrl: () => server, isNative: false, resolveUrl: (p: string) => p } },
        { provide: StorageScopeService, useValue: { scope: () => scope } },
        { provide: PlaybackAccess, useValue: access },
      ],
    });
    source = TestBed.inject(ShareSource);
    ctrl = TestBed.inject(HttpTestingController);
  });

  async function open(): Promise<void> {
    const done = source.openLink('link');
    const req = ctrl.expectOne('/api/share/open');
    expect(req.request.headers.has('Authorization')).toBe(false);
    req.flush({ token: 'T', expiresAt: Date.now() + 3_600_000, features: ['sessionReplaces'], share: { name: 'n' } });
    await done;
  }

  it('opens once for a tab and remembers what it was opened with', async () => {
    await open();
    expect(source.holds('link')).toBe(true);
    expect(source.holds('other')).toBe(false);
    expect(source.hasFeature('sessionReplaces')).toBe(true);
    expect(sessionStorage.getItem('share.session')).toContain('"T"');
  });

  // A released sender only recognises another owner when it is a number: with anything else it takes the
  // guest's Cast session for its own, and can reload the film under its account.
  it('names its Cast sessions with a number no account has', async () => {
    await open();
    expect(typeof source.castOwner).toBe('number');
    expect(source.castOwner).toBeLessThan(0);
  });

  it('no longer serves the tab once the account or the server changed', async () => {
    await open();
    scope = '::7';
    expect(source.holds('link')).toBe(false);
    expect(source.via).toBe('link');
  });

  it('sends its token as bearer, without the account interceptor', async () => {
    await open();
    const done = source.content();
    const req = ctrl.expectOne('/api/share/content');
    expect(req.request.headers.get('Authorization')).toBe('Bearer T');
    expect(req.request.withCredentials).toBe(false);
    req.flush({ share: {}, titles: [] });
    await done;
  });

  it('names a stream token in the path, not in the query', () => {
    expect(source.credentialUrl('/api/stream/5/master.m3u8', 'sid=a', 'F')).toBe('/cred/F/api/stream/5/master.m3u8?sid=a');
    expect(source.credentialUrl('https://h/api/stream/5', '', null)).toBe('https://h/api/stream/5');
  });

  it('does not add a header where the URL already names the token', async () => {
    await open();
    const done = firstValueFrom(TestBed.inject(HttpClient).get('/cred/F/api/stream/5/thumbnails/sprite.json', { context: source.context() }));
    const req = ctrl.expectOne('/cred/F/api/stream/5/thumbnails/sprite.json');
    expect(req.request.headers.has('Authorization')).toBe(false);
    req.flush({});
    await done;
  });

  for (const [status, code, refusal] of [
    [409, 'share_stopped', 'stopped'],
    [409, 'share_at_capacity', 'full'],
  ] as const) {
    it(`reads a ${status} ${code ?? ''} as ${refusal}`, async () => {
      await open();
      const done = source.content().catch(() => 'failed');
      ctrl.expectOne('/api/share/content').flush({ code }, { status, statusText: 'x' });
      expect(await done).toBe('failed');
      expect(source.refused()).toBe(refusal);
    });
  }

  it('drops a session its token no longer opens, keeping what opened it', async () => {
    await open();
    const done = source.content().catch(() => 'failed');
    ctrl.expectOne('/api/share/content').flush({}, { status: 401, statusText: 'x' });
    await done;
    expect([source.lost(), source.holds(), source.via, source.refused()]).toEqual([true, false, 'link', null]);
    expect(source.detailUrl(3, 'movie' as never)).toBe('/share?mediaId=3#link');
  });

  it('keeps a position in the browser and only beats the session to the server', async () => {
    await open();
    await source.writePosition(3, { positionSeconds: 11, durationSeconds: 100, mediaFileId: 5, episodeId: 7 });
    ctrl.expectNone(() => true);
    expect(source.startAt(3, 7)).toBe(11);
    const beat = source.writePosition(3, { positionSeconds: 98, durationSeconds: 100, mediaFileId: 5, episodeId: 7, sessionId: 's', state: 'playing' });
    await settle();
    const req = ctrl.expectOne('/api/share/sessions/s/beat');
    expect(req.request.body).toEqual({ positionSeconds: 98, state: 'playing' });
    req.flush({});
    await beat;
    expect(source.startAt(3, 7)).toBe(0);
    expect(localStorage.getItem('share.positions:')).toContain('"3:7"');
    server = 'https://other';
    expect(source.startAt(3, 7)).toBe(0);
  });
});
