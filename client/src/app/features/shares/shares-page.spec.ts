import { provideZonelessChangeDetection, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { ActivatedRoute } from '@angular/router';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { describe, expect, it, vi } from 'vitest';
import { SettingsApiService } from '../../core/services/api/settings-api.service';
import { SharesApiService, type Share } from '../../core/services/api/shares-api.service';
import { AuthService } from '../../core/services/auth.service';
import { ConfirmationService } from '../../core/services/confirmation.service';
import { LinkShareService } from '../../core/services/link-share.service';
import { ShareService } from '../../core/services/share.service';
import { SharesPageComponent } from './shares-page';

const share = (id: number, o: Partial<Share> = {}) =>
  ({
    id, kind: 'link', name: `S${id}`, targets: [], members: [], url: `https://x/${id}`, expiresAt: '2027-01-01T00:00:00Z', opens: 0,
    lastOpenedAt: null, state: 'active', ...o,
  }) as unknown as Share;

async function setup(list: () => Promise<unknown>, links = { canCopy: false, hasSheet: () => false }, admin = true) {
  const api = { list: vi.fn(list), renewLink: vi.fn().mockResolvedValue(share(1, { url: 'https://x/new' })) };
  const dialog = { changed: signal(0), open: vi.fn() };
  TestBed.resetTestingModule();
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService({ lang: 'en', loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } } }),
      { provide: ActivatedRoute, useValue: { data: of({ all: true }) } },
      { provide: SharesApiService, useValue: api },
      { provide: SettingsApiService, useValue: {} },
      { provide: AuthService, useValue: { hasPermission: (p: string) => admin || p !== 'manage:all' } },
      { provide: ShareService, useValue: dialog },
      { provide: ConfirmationService, useValue: { confirm: vi.fn().mockResolvedValue(true) } },
      { provide: LinkShareService, useValue: links },
    ],
  });
  const fixture = TestBed.createComponent(SharesPageComponent);
  await fixture.whenStable();
  return { fixture, api, dialog, el: fixture.nativeElement as HTMLElement };
}

const options = { linkPasswordRequired: false, linkMaxDays: null };

describe('SharesPageComponent', () => {
  it('shows neither the rules form nor an empty list when the load fails', async () => {
    const { el } = await setup(() => Promise.reject(new Error('down')));
    expect(el.querySelector('form')).toBeNull();
    expect(el.textContent).not.toContain('share.none');
    expect(el.textContent).toContain('share.load_failed');
  });

  it('offers the link rules to admins only', async () => {
    const list = async () => ({ items: [], options });
    expect((await setup(list)).el.querySelector('form')).not.toBeNull();
    expect((await setup(list, undefined, false)).el.querySelector('form')).toBeNull();
  });

  it('keeps Copy beside Share', async () => {
    const { el } = await setup(async () => ({ items: [share(1)], options }), { canCopy: true, hasSheet: () => true });
    expect(el.querySelector('[data-testid="copy"]')).not.toBeNull();
    expect(el.querySelector('[data-testid="share"]')).not.toBeNull();
  });

  it('says an expired share has expired and offers it no new link', async () => {
    const { el } = await setup(async () => ({ items: [share(1, { state: 'expired' })], options }));
    expect(el.textContent).toContain('share.expired_on');
    expect(el.querySelector('[data-testid="renew"]')).toBeNull();
  });

  it('opens a renewed share so its new link can be read', async () => {
    const { fixture, dialog } = await setup(async () => ({ items: [share(1)], options }));
    await fixture.componentInstance.renew(share(1));
    expect(dialog.open).toHaveBeenCalledWith(expect.objectContaining({ share: expect.objectContaining({ url: 'https://x/new' }) }));
  });
});
