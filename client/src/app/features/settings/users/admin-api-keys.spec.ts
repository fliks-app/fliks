import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { describe, expect, it, vi } from 'vitest';
import { AdminApiKey, DeviceTokensApiService } from '../../../core/services/api/device-tokens-api.service';
import { ConfirmationService } from '../../../core/services/confirmation.service';
import { ToastService } from '../../../core/services/toast.service';
import { AdminApiKeysComponent } from './admin-api-keys';

const key = (id: number): AdminApiKey => ({
  id,
  name: `key ${id}`,
  scopes: ['media.read'],
  createdAt: '2026-11-02T10:00:00.000Z',
  lastUsedAt: null,
  expiresAt: null,
  owner: { id: 1, username: 'ada' },
});

function setup(confirmed: boolean) {
  const api = { listAllApiKeys: vi.fn(async () => [key(1), key(2)]), revokeApiKey: vi.fn(async () => undefined) };
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService({
        lang: 'en',
        loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } },
      }),
      { provide: DeviceTokensApiService, useValue: api },
      { provide: ConfirmationService, useValue: { confirm: async () => confirmed } },
      { provide: ToastService, useValue: { success: vi.fn() } },
    ],
  });
  const fixture = TestBed.createComponent(AdminApiKeysComponent);
  fixture.detectChanges();
  return { api, cmp: fixture.componentInstance };
}

describe('AdminApiKeysComponent', () => {
  it('lists every key and revokes one only after the confirmation', async () => {
    const declined = setup(false);
    await vi.waitFor(() => expect(declined.cmp.keys().length).toBe(2));
    await declined.cmp.revoke(declined.cmp.keys()[0]);
    expect(declined.api.revokeApiKey).not.toHaveBeenCalled();
    TestBed.resetTestingModule();
    const ok = setup(true);
    await vi.waitFor(() => expect(ok.cmp.keys().length).toBe(2));
    await ok.cmp.revoke(ok.cmp.keys()[0]);
    expect(ok.api.revokeApiKey).toHaveBeenCalledWith(1);
    expect(ok.cmp.keys().map((k) => k.id)).toEqual([2]);
  });
});
