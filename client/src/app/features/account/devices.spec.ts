import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { describe, expect, it, vi } from 'vitest';
import {
  DeviceToken,
  DeviceTokensApiService,
} from '../../core/services/api/device-tokens-api.service';
import { ConfirmationService } from '../../core/services/confirmation.service';
import { AuthService } from '../../core/services/auth.service';
import { ToastService } from '../../core/services/toast.service';
import { ServerConfigService } from '../../core/services/server-config.service';
import { ServerVersionService } from '../../core/services/server-version.service';
import { AccountDevicesComponent } from './devices';

const row = (id: number): DeviceToken => ({
  id,
  name: `reader ${id}`,
  kind: 'opds',
  createdAt: '2026-11-02T10:00:00.000Z',
  lastUsedAt: null,
  scopes: null,
  expiresAt: null,
});

function setup(confirmed = true, base = '', apiKeys = true) {
  const api = {
    list: vi.fn(async () => [row(1)]),
    create: vi.fn(async (name: string) => ({ ...row(2), name, token: 'fkd_secret' })),
    renew: vi.fn(async (id: number) => ({ ...row(id), token: 'fkd_renewed' })),
    update: vi.fn(async (id: number) => ({ ...row(id), kind: 'api' as const, scopes: ['media.read'] })),
    revoke: vi.fn(async () => undefined),
  };
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService({
        lang: 'en',
        loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } },
      }),
      { provide: DeviceTokensApiService, useValue: api },
      { provide: AuthService, useValue: { user: () => ({ isAdmin: false, permissions: ['media.read'] }), hasPermission: (p: string) => p === 'media.read' } },
      { provide: ServerVersionService, useValue: { supports: () => apiKeys } },
      { provide: ToastService, useValue: { success: vi.fn() } },
      { provide: ConfirmationService, useValue: { confirm: async () => confirmed } },
      { provide: ServerConfigService, useValue: { resolveUrl: (p: string) => base + p } },
    ],
  });
  const fixture = TestBed.createComponent(AccountDevicesComponent);
  fixture.detectChanges();
  return { api, cmp: fixture.componentInstance, fixture };
}

describe('AccountDevicesComponent', () => {
  it('lists the tokens and keeps the plaintext of a new one in memory only', async () => {
    const { api, cmp } = setup();
    await vi.waitFor(() => expect(cmp.devices().length).toBe(1));
    cmp.name.set('  Kitchen  ');
    cmp.kind.set('kosync');
    await cmp.create();
    expect(api.create).toHaveBeenCalledWith('Kitchen', 'kosync');
    expect(cmp.issued()?.token).toBe('fkd_secret');
    expect(cmp.name()).toBe('');
    expect(api.list).toHaveBeenCalledTimes(2);
  });

  it('does not create with a blank name', async () => {
    const { api, cmp } = setup();
    cmp.name.set('   ');
    await cmp.create();
    expect(api.create).not.toHaveBeenCalled();
  });

  it('revokes only after the confirmation, and drops the row and a shown token', async () => {
    const { api, cmp } = setup(false);
    await vi.waitFor(() => expect(cmp.devices().length).toBe(1));
    await cmp.revoke(cmp.devices()[0]);
    expect(api.revoke).not.toHaveBeenCalled();
    TestBed.resetTestingModule();
    const ok = setup(true);
    await vi.waitFor(() => expect(ok.cmp.devices().length).toBe(1));
    ok.cmp.issued.set({ ...row(1), token: 'fkd_x' });
    await ok.cmp.revoke(ok.cmp.devices()[0]);
    expect(ok.api.revoke).toHaveBeenCalledWith(1);
    expect(ok.cmp.devices()).toEqual([]);
    expect(ok.cmp.issued()).toBeNull();
  });

  it('shows the renewed token once', async () => {
    const { api, cmp } = setup();
    await vi.waitFor(() => expect(cmp.devices().length).toBe(1));
    await cmp.renew(cmp.devices()[0]);
    expect(api.renew).toHaveBeenCalledWith(1);
    expect(cmp.issued()?.token).toBe('fkd_renewed');
  });

  it('builds the Kobo endpoint line from the app origin and the token', () => {
    expect(setup().cmp.koboEndpoint('fkd_x')).toBe(`api_endpoint=${location.origin}/kobo/fkd_x`);
    TestBed.resetTestingModule();
    const remote = setup(true, 'https://fliks.example').cmp;
    expect(remote.koboEndpoint('fkd_x')).toBe('api_endpoint=https://fliks.example/kobo/fkd_x');
  });

  it('gives a music app the server origin without a path', () => {
    expect(setup().cmp.subsonicServer()).toBe(location.origin);
    TestBed.resetTestingModule();
    expect(setup(true, 'https://fliks.example').cmp.subsonicServer()).toBe('https://fliks.example');
  });

  it('gives an audiobook app the origin and the /abs base path', () => {
    expect(setup().cmp.absServer()).toBe(`${location.origin}/abs`);
    TestBed.resetTestingModule();
    expect(setup(true, 'https://fliks.example').cmp.absServer()).toBe('https://fliks.example/abs');
  });

  it('creates an app password for an audiobook app in one step', async () => {
    const { api, cmp } = setup();
    await cmp.createAbsPassword();
    expect(api.create).toHaveBeenCalledWith('device_tokens.abs_default_name', 'abs');
    expect(cmp.issued()).not.toBeNull();
  });

  it('creates an API key with its scopes and a dated expiry, and needs a scope', async () => {
    const { api, cmp } = setup();
    cmp.name.set('Dashboard');
    cmp.kind.set('api');
    await cmp.create();
    expect(api.create).not.toHaveBeenCalled();
    cmp.scopes.set(['media.read']);
    cmp.expiry.set('30');
    await cmp.create();
    const [name, kind, fields] = api.create.mock.calls[0] as unknown as [string, string, { scopes: string[]; expiresAt: string }];
    expect([name, kind, fields.scopes]).toEqual(['Dashboard', 'api', ['media.read']]);
    expect(Date.parse(fields.expiresAt) - Date.now()).toBeGreaterThan(29 * 86_400_000);
  });

  it('sends a null expiry for a key that never expires', async () => {
    const { api, cmp } = setup();
    cmp.name.set('Bot');
    cmp.kind.set('api');
    cmp.scopes.set(['media.read']);
    await cmp.create();
    expect(api.create).toHaveBeenCalledWith('Bot', 'api', { scopes: ['media.read'], expiresAt: null });
  });

  it('edits name and scopes, leaving the expiry out unless changed', async () => {
    const { api, cmp } = setup();
    const key = { ...row(7), kind: 'api' as const, scopes: ['media.read'] };
    cmp.openEdit(key);
    cmp.editName.set(' Renamed ');
    await cmp.saveEdit();
    expect(api.update).toHaveBeenCalledWith(7, { name: 'Renamed' });
    expect(cmp.editing()).toBeNull();
    cmp.openEdit(key);
    cmp.editExpiry.set('never');
    await cmp.saveEdit();
    expect(api.update).toHaveBeenLastCalledWith(7, { name: 'reader 7', expiresAt: null });
  });

  it('sends the scopes only when the selection changed, order aside', async () => {
    const { api, cmp } = setup();
    const key = { ...row(7), kind: 'api' as const, scopes: ['media.read', 'media.edit'] };
    cmp.openEdit(key);
    cmp.editScopes.set(['media.edit', 'media.read']);
    await cmp.saveEdit();
    expect(api.update).toHaveBeenLastCalledWith(7, { name: 'reader 7' });
    cmp.openEdit(key);
    cmp.editScopes.set(['media.read']);
    await cmp.saveEdit();
    expect(api.update).toHaveBeenLastCalledWith(7, { name: 'reader 7', scopes: ['media.read'] });
  });

  it('offers the API key kind only on a server that has the routes', () => {
    expect(setup().cmp.kinds()).toContain('api');
    TestBed.resetTestingModule();
    expect(setup(true, '', false).cmp.kinds()).not.toContain('api');
  });

  it('flags an expired key and builds a curl line with the X-Api-Key header', () => {
    const { cmp } = setup();
    expect(cmp.expired({ ...row(1), expiresAt: '2020-01-01T00:00:00.000Z' })).toBe(true);
    expect(cmp.expired({ ...row(1), expiresAt: '2999-01-01T00:00:00.000Z' })).toBe(false);
    expect(cmp.expired(row(1))).toBe(false);
    expect(cmp.curlExample('fkd_x')).toBe(`curl -H "X-Api-Key: fkd_x" ${location.origin}/api/system/version`);
  });
});
