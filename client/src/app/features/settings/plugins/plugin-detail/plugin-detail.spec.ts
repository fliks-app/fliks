import { provideZonelessChangeDetection } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { ActivatedRoute, convertToParamMap, provideRouter } from '@angular/router';
import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { AuthService } from '../../../../core/services/auth.service';
import type { PluginSummary } from '../../../../core/services/api/plugins-api.service';
import { PluginDetailComponent } from './plugin-detail';

const ROW: PluginSummary = {
  pluginId: 'fliks.acme',
  name: 'Acme',
  updatePolicy: 'auto',
  version: '1.1.0',
  kind: 'data',
  origin: 'manual',
  status: 'active',
  statusReason: null,
  signature: 'unsigned',
  verifiedByKeyId: null,
  enabled: true,
  description: '',
  author: 'a',
  homepage: null,
  capabilities: [],
  descriptions: {},
};

const OFFER = {
  id: 'fliks.acme',
  name: 'Acme',
  description: 'd',
  author: 'a',
  kind: 'data',
  installable: ['1.0.0', '1.1.0'].map((version) => ({ version, pluginApi: 3, fliks: '*' })),
  hidden: null,
};

async function settle(fixture: ComponentFixture<unknown>) {
  await fixture.whenStable();
  await new Promise((r) => setTimeout(r, 0));
  fixture.detectChanges();
}

async function createComponent(allowOlder: boolean, rows: PluginSummary[] = [ROW], offer: object = OFFER) {
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideRouter([]),
      provideHttpClient(),
      provideHttpClientTesting(),
      provideTranslateService({
        lang: 'en',
        loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } },
      }),
      { provide: ActivatedRoute, useValue: { paramMap: of(convertToParamMap({ pluginId: 'fliks.acme' })) } },
      { provide: AuthService, useValue: { user: () => ({ isAdmin: true }), sessionEpoch: () => 0, isAuthenticated: () => false } },
    ],
  });
  const http = TestBed.inject(HttpTestingController);
  const fixture = TestBed.createComponent(PluginDetailComponent);
  fixture.detectChanges();
  http.expectOne('/api/settings/plugins.allow_older_versions').flush({ key: 'plugins.allow_older_versions', value: String(allowOlder) });
  http.expectOne({ url: '/api/plugins', method: 'GET' }).flush(rows);
  await settle(fixture);
  http.expectOne({ url: '/api/plugins/sources', method: 'GET' }).flush([{ id: 1, url: 'https://example.com/c.json', enabled: true }]);
  http.expectOne({ url: '/api/plugins/metrics', method: 'GET' }).flush([]);
  await settle(fixture);
  http.expectOne('/api/plugins/sources/1/catalog').flush({ cachedCatalog: { plugins: [offer] }, lastRefreshedAt: null, lastRefreshError: null });
  await settle(fixture);
  http.match('/api/system/version').forEach((r) => r.flush({ version: '7.1.1' }));
  http.match((r) => r.url.endsWith('/jobs')).forEach((r) => r.flush([]));
  await settle(fixture);
  return { fixture, http };
}

function versionButtons(fixture: ComponentFixture<unknown>): HTMLButtonElement[] {
  return Array.from((fixture.nativeElement as HTMLElement).querySelectorAll<HTMLButtonElement>('.dropdown-content button'));
}

describe('PluginDetailComponent: the version picker', () => {
  afterEach(() => TestBed.inject(HttpTestingController).verify());

  it('offers no picker while older versions are not allowed', async () => {
    const { fixture } = await createComponent(false);
    expect(versionButtons(fixture)).toEqual([]);
  });

  it('VERDICT: lists every version the source offers, newest first', async () => {
    const { fixture } = await createComponent(true);
    expect(versionButtons(fixture).map((b) => b.querySelector('span')?.textContent?.trim())).toEqual(['1.1.0', '1.0.0']);
  });

  it('VERDICT: installs the version picked, not the newest', async () => {
    const { fixture, http } = await createComponent(true);
    versionButtons(fixture).find((b) => b.textContent?.includes('1.0.0'))!.click();
    await settle(fixture);

    const req = http.expectOne({ url: '/api/plugins/sources/1/inspect', method: 'POST' });
    expect(req.request.body).toEqual({ pluginId: 'fliks.acme', version: '1.0.0' });
    req.flush({ installable: false, refusalCode: 'x' });
    await settle(fixture);
  });

  it('leaves the running version focusable but unpickable', async () => {
    const { fixture, http } = await createComponent(true);
    const running = versionButtons(fixture).find((b) => b.textContent?.includes('1.1.0'))!;
    expect(running.getAttribute('aria-disabled')).toBe('true');
    expect(running.disabled).toBe(false);

    running.click();
    await settle(fixture);
    http.expectNone({ url: '/api/plugins/sources/1/inspect', method: 'POST' });
  });
});

describe('PluginDetailComponent: permissions of a catalogue plugin', () => {
  const offerWith = (capabilities?: string[]) => ({
    ...OFFER,
    installable: [
      { version: '1.0.0', pluginApi: 3, fliks: '*', capabilities: ['webhook'] },
      { version: '1.1.0', pluginApi: 3, fliks: '*', ...(capabilities ? { capabilities } : {}) },
    ],
  });
  const text = (f: ComponentFixture<unknown>) => (f.nativeElement as HTMLElement).textContent ?? '';

  it('lists the permissions of the latest installable version before installing', async () => {
    const { fixture } = await createComponent(false, [], offerWith(['scope:library:read']));
    expect(text(fixture)).toContain('settings.plugins.consent.capability.scope');
    expect(text(fixture)).not.toContain('permissions_on_install');
  });

  it('says there are none when the latest version asks for nothing', async () => {
    const { fixture } = await createComponent(false, [], offerWith([]));
    expect(text(fixture)).toContain('settings.plugins.detail.no_permissions');
  });

  it('keeps the on-install text when the catalog publishes no manifest', async () => {
    const { fixture } = await createComponent(false, [], offerWith());
    expect(text(fixture)).toContain('settings.plugins.detail.permissions_on_install');
  });
});
