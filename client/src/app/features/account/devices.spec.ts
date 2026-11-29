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
});

function setup(confirmed = true, base = '') {
  const api = {
    list: vi.fn(async () => [row(1)]),
    create: vi.fn(async (name: string) => ({ ...row(2), name, token: 'fkd_secret' })),
    renew: vi.fn(async (id: number) => ({ ...row(id), token: 'fkd_renewed' })),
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
      { provide: ServerVersionService, useValue: { supports: () => true } },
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
});
