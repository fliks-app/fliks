import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { describe, expect, it, vi } from 'vitest';
import { ApiKey, ApiKeysApiService } from '../../../core/services/api/api-keys-api.service';
import { LibrariesApiService } from '../../../core/services/api/libraries-api.service';
import { RolesApiService } from '../../../core/services/api/roles-api.service';
import { ConfirmationService } from '../../../core/services/confirmation.service';
import { ServerConfigService } from '../../../core/services/server-config.service';
import { ToastService } from '../../../core/services/toast.service';
import { ApiKeysSettingsComponent } from './api-keys';

const key = (id: number, over: Partial<ApiKey> = {}): ApiKey => ({
  id,
  name: `key ${id}`,
  scopes: ['media.read'],
  libraryIds: [10],
  createdAt: '2026-11-02T10:00:00.000Z',
  lastUsedAt: null,
  expiresAt: null,
  ...over,
});

function setup(confirmed = true) {
  const api = {
    list: vi.fn(async () => [key(1), key(2)]),
    create: vi.fn(async (b: { name: string }) => ({ ...key(3), name: b.name, token: 'fka_secret' })),
    update: vi.fn(async (id: number) => key(id)),
    renew: vi.fn(async (id: number) => ({ ...key(id), token: 'fka_renewed' })),
    revoke: vi.fn(async () => undefined),
  };
  const confirm = vi.fn(async (_: { message: string }) => confirmed);
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService({
        lang: 'en',
        loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } },
      }),
      { provide: ApiKeysApiService, useValue: api },
      { provide: LibrariesApiService, useValue: { list: async () => [{ id: 10, name: 'Movies' }, { id: 11, name: 'Music' }] } },
      { provide: RolesApiService, useValue: { getPermissions: async () => ['media.read', 'plugin:acme:thing'] } },
      { provide: ConfirmationService, useValue: { confirm } },
      { provide: ServerConfigService, useValue: { resolveUrl: (p: string) => p } },
      { provide: ToastService, useValue: { success: vi.fn() } },
    ],
  });
  const fixture = TestBed.createComponent(ApiKeysSettingsComponent);
  fixture.detectChanges();
  return { api, cmp: fixture.componentInstance, confirm, fixture };
}

describe('ApiKeysSettingsComponent', () => {
  it('lists the keys with library names and the plugin grants on offer', async () => {
    const { cmp } = setup();
    await vi.waitFor(() => expect(cmp.keys().length).toBe(2));
    await vi.waitFor(() => expect(cmp.libraries().length).toBe(2));
    expect(cmp.libraryLabels(key(1, { libraryIds: [10, 99] }))).toBe('Movies, #99');
    expect(cmp.pluginGrants()).toEqual(['plugin:acme:thing']);
  });

  it('needs a name and a scope, then shows the token once and clears the form', async () => {
    const { api, cmp } = setup();
    cmp.name.set(' Dashboard ');
    await cmp.create();
    expect(api.create).not.toHaveBeenCalled();
    cmp.scopes.set(['media.read']);
    cmp.libraryIds.set([11]);
    cmp.expiry.set('30');
    await cmp.create();
    const body = api.create.mock.calls[0][0] as { name: string; scopes: string[]; libraryIds: number[]; expiresAt: string };
    expect([body.name, body.scopes, body.libraryIds]).toEqual(['Dashboard', ['media.read'], [11]]);
    expect(Date.parse(body.expiresAt) - Date.now()).toBeGreaterThan(29 * 86_400_000);
    expect(cmp.issued()?.token).toBe('fka_secret');
    expect([cmp.name(), cmp.scopes(), cmp.libraryIds()]).toEqual(['', [], []]);
  });

  it('allows a key with no library and a null expiry for one that never expires', async () => {
    const { api, cmp } = setup();
    cmp.name.set('Bot');
    cmp.scopes.set(['media.read']);
    await cmp.create();
    expect(api.create).toHaveBeenCalledWith({ name: 'Bot', scopes: ['media.read'], libraryIds: [], expiresAt: null });
  });

  it('checks libraries from the rendered list', async () => {
    const { cmp, fixture } = setup();
    await vi.waitFor(() => expect(cmp.libraries().length).toBe(2));
    fixture.detectChanges();
    const box = fixture.nativeElement.querySelector(
      '[data-testid="api-key-create-dialog"] [data-testid="api-key-library-11"]',
    ) as HTMLInputElement;
    box.click();
    expect(cmp.libraryIds()).toEqual([11]);
    box.click();
    expect(cmp.libraryIds()).toEqual([]);
  });

  it('revokes only after the confirmation', async () => {
    const declined = setup(false);
    await vi.waitFor(() => expect(declined.cmp.keys().length).toBe(2));
    await declined.cmp.revoke(declined.cmp.keys()[0]);
    expect(declined.api.revoke).not.toHaveBeenCalled();
    TestBed.resetTestingModule();
    const ok = setup(true);
    await vi.waitFor(() => expect(ok.cmp.keys().length).toBe(2));
    await ok.cmp.revoke(ok.cmp.keys()[0]);
    expect(ok.api.revoke).toHaveBeenCalledWith(1);
    expect(ok.cmp.keys().map((k) => k.id)).toEqual([2]);
  });

  it('renews after the confirmation and shows the new token', async () => {
    const { api, cmp } = setup();
    await vi.waitFor(() => expect(cmp.keys().length).toBe(2));
    await cmp.renew(cmp.keys()[0]);
    expect(api.renew).toHaveBeenCalledWith(1);
    expect(cmp.issued()?.token).toBe('fka_renewed');
  });

  it('warns that a renewed expired key stays expired', async () => {
    const { cmp, confirm } = setup();
    await cmp.renew(key(1));
    expect(confirm.mock.calls[0][0].message).not.toContain('renew_expired');
    await cmp.renew(key(1, { expiresAt: '2020-01-01T00:00:00.000Z' }));
    expect(confirm.mock.calls[1][0].message).toContain('settings.api_keys.renew_expired');
  });

  it('names full access instead of its raw scope', () => {
    const { cmp } = setup();
    expect(cmp.scopeLabels(key(1, { scopes: ['manage:all'] }))).toBe('settings.api_keys.scope_full');
  });

  it('sends only the changed fields of an edit, expiry only when chosen', async () => {
    const { api, cmp } = setup();
    const k = key(7, { scopes: ['media.read', 'media.edit'], libraryIds: [10] });
    cmp.openEdit(k);
    cmp.editName.set(' Renamed ');
    cmp.editScopes.set(['media.edit', 'media.read']);
    await cmp.saveEdit();
    expect(api.update).toHaveBeenLastCalledWith(7, { name: 'Renamed' });
    cmp.openEdit(k);
    cmp.editLibraryIds.set([10, 11]);
    cmp.editExpiry.set('never');
    await cmp.saveEdit();
    expect(api.update).toHaveBeenLastCalledWith(7, { libraryIds: [10, 11], expiresAt: null });
    expect(cmp.editing()).toBeNull();
  });

  it('flags an expired key and builds a curl line with the X-Api-Key header', () => {
    const { cmp } = setup();
    expect(cmp.expired(key(1, { expiresAt: '2020-01-01T00:00:00.000Z' }))).toBe(true);
    expect(cmp.expired(key(1, { expiresAt: '2999-01-01T00:00:00.000Z' }))).toBe(false);
    expect(cmp.expired(key(1))).toBe(false);
    expect(cmp.curlExample('fka_x')).toBe(`curl -H "X-Api-Key: fka_x" ${location.origin}/api/system/version`);
  });
});
