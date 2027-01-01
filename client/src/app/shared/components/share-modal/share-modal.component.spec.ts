import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { describe, expect, it, vi } from 'vitest';
import { SocialApiService } from '../../../core/services/api/social-api.service';
import { SharesApiService } from '../../../core/services/api/shares-api.service';
import { AuthService } from '../../../core/services/auth.service';
import { ServerVersionService } from '../../../core/services/server-version.service';
import { itemShare, titleShare } from '../../../core/services/share.service';
import { ToastService } from '../../../core/services/toast.service';
import { ShareModalComponent } from './share-modal.component';

async function setup(rights: { canShareMembers?: boolean; canSharePublic?: boolean }) {
  HTMLDialogElement.prototype.showModal ??= () => {};
  HTMLDialogElement.prototype.close ??= () => {};
  const api = {
    list: vi.fn().mockResolvedValue({ items: [], options: { linkPasswordRequired: true, linkMaxDays: 14 } }),
    create: vi.fn().mockResolvedValue({ url: 'https://x/share/t' }),
    update: vi.fn().mockResolvedValue({}),
  };
  const social = { searchConnectable: vi.fn().mockResolvedValue([]), recommend: vi.fn().mockResolvedValue({}) };
  TestBed.resetTestingModule();
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService({ lang: 'en', loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } } }),
      { provide: SharesApiService, useValue: api },
      { provide: SocialApiService, useValue: social },
      { provide: AuthService, useValue: { sharingDisabled: () => false, user: () => rights } },
      { provide: ServerVersionService, useValue: { supports: () => true } },
      { provide: ToastService, useValue: { success: vi.fn() } },
    ],
  });
  const fixture = TestBed.createComponent(ShareModalComponent);
  fixture.detectChanges();
  return { modal: fixture.componentInstance, api, social };
}

describe('ShareModalComponent', () => {
  it('sends a plain recommendation without the member right', async () => {
    const { modal, social, api } = await setup({});
    await modal.open(titleShare(7, 'Show', { episodeId: 3 }));
    await modal.pick({ id: 2, username: 'bo', avatar: null });
    expect(social.recommend).toHaveBeenCalledWith({ recipientId: 2, mediaId: 7, episodeId: 3, message: undefined });
    expect(api.create).not.toHaveBeenCalled();
  });

  it('creates a link within the server rules, for the items picked', async () => {
    const { modal, api } = await setup({ canSharePublic: true });
    const choices = [1, 2].map((itemId) => ({ target: { mediaId: 7, itemId }, label: `${itemId}` }));
    await modal.open(itemShare(7, 'Album', 1, choices));
    modal.toggleChoice(2);
    expect(modal.expiryChoices()).toEqual([1, 7, 14]);
    expect(modal.ready()).toBe(false);
    modal.password.set('7 chars');
    expect(modal.ready()).toBe(false);
    modal.password.set('secret12');
    await modal.submit();
    expect(api.create).toHaveBeenCalledWith(
      expect.objectContaining({ kind: 'link', password: 'secret12', targets: choices.map((c) => c.target), maxViewers: 2 }),
    );
    expect(modal.created()?.url).toBe('https://x/share/t');
  });

  it('keeps the expiry and password of a link edited without touching them', async () => {
    const { modal, api } = await setup({ canSharePublic: true });
    await modal.open({ name: 'Dune', targets: [], share: { id: 4, kind: 'link', hasPassword: true, message: null, maxViewers: 3 } as never });
    await modal.submit();
    expect(api.update).toHaveBeenCalledWith(4, { message: null, maxViewers: 3 });
  });
});
