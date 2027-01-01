import { HttpErrorResponse } from '@angular/common/http';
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
  const toast = { success: vi.fn(), error: vi.fn() };
  TestBed.resetTestingModule();
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService({ lang: 'en', loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } } }),
      { provide: SharesApiService, useValue: api },
      { provide: SocialApiService, useValue: social },
      { provide: AuthService, useValue: { sharingDisabled: () => false, user: () => rights } },
      { provide: ServerVersionService, useValue: { supports: () => true } },
      { provide: ToastService, useValue: toast },
    ],
  });
  const fixture = TestBed.createComponent(ShareModalComponent);
  fixture.detectChanges();
  return { fixture, modal: fixture.componentInstance, api, social, toast, el: fixture.nativeElement as HTMLElement };
}

const refusal = (status: number, body: object) => new HttpErrorResponse({ status, error: body });
const bo = { id: 2, username: 'bo', avatar: null };
const album = () => itemShare(7, 'Album', 1, [1, 2].map((itemId) => ({ target: { mediaId: 7, itemId }, label: `${itemId}` })));
const shared = (o: object) => ({
  name: 'Dune',
  targets: [],
  share: { id: 4, kind: 'link', hasPassword: true, message: null, maxViewers: 3, members: [], url: 'https://x/share/t', ...o } as never,
});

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

  it('sends only what an edit changed', async () => {
    const { modal, api } = await setup({ canSharePublic: true });
    await modal.open(shared({}));
    await modal.submit();
    expect(api.update).toHaveBeenLastCalledWith(4, {});
    await modal.open(shared({ kind: 'members', members: [bo] }));
    modal.viewers.set(5);
    await modal.submit();
    expect(api.update).toHaveBeenLastCalledWith(4, { maxViewers: 5 });
    await modal.open(shared({ kind: 'members', members: [bo], message: 'hi' }));
    modal.message.set('');
    await modal.pick({ id: 3, username: 'al', avatar: null });
    await modal.submit();
    expect(api.update).toHaveBeenLastCalledWith(4, { message: null, memberIds: [2, 3] });
  });

  it('keeps Create off while the screens or the members are out of bounds', async () => {
    const { modal } = await setup({ canShareMembers: true });
    await modal.open(titleShare(7, 'Dune'));
    await modal.pick(bo);
    for (const viewers of [null, 0, 1.5, 21]) {
      modal.viewers.set(viewers);
      expect(modal.ready()).toBe(false);
    }
    modal.viewers.set(20);
    expect(modal.ready()).toBe(true);
    modal.members.set(Array.from({ length: 51 }, (_, id) => ({ ...bo, id })));
    expect(modal.ready()).toBe(false);
  });

  it('keeps Create link off until the server rules are there', async () => {
    const { modal, api } = await setup({ canSharePublic: true });
    let answer!: (r: unknown) => void;
    api.list.mockReturnValue(new Promise((resolve) => (answer = resolve)));
    const opening = modal.open(titleShare(7, 'Dune'));
    modal.tab.set('link');
    expect(modal.ready()).toBe(false);
    answer({ options: { linkPasswordRequired: false, linkMaxDays: null } });
    await opening;
    expect(modal.ready()).toBe(true);
  });

  it('offers a retry when the rules fail, and still saves an edit that needs none', async () => {
    const { fixture, modal, api, el } = await setup({ canSharePublic: true });
    api.list.mockRejectedValueOnce(new Error('down'));
    await modal.open(shared({}));
    fixture.detectChanges();
    expect(el.textContent).toContain('share.load_failed');
    modal.message.set('hi');
    expect(modal.ready()).toBe(true);
    modal.password.set('secret12');
    expect(modal.ready()).toBe(false);
    await modal.loadRules();
    expect(modal.ready()).toBe(true);
    fixture.detectChanges();
    expect(el.textContent).not.toContain('share.load_failed');
  });

  it('says how many screens at most', async () => {
    const { fixture, modal, el } = await setup({ canSharePublic: true });
    await modal.open(titleShare(7, 'Dune'));
    modal.tab.set('link');
    modal.viewers.set(21);
    fixture.detectChanges();
    expect(el.textContent).toContain('share.max_viewers');
  });

  it('recommends when the server finds nothing to play', async () => {
    const { modal, api, social, toast } = await setup({ canShareMembers: true });
    api.create.mockRejectedValue(refusal(400, { message: 'share_nothing_to_play', code: 'share_nothing_to_play', targets: [{ mediaId: 7 }] }));
    await modal.open(titleShare(7, 'Dune'));
    await modal.pick(bo);
    await modal.submit();
    expect(social.recommend).toHaveBeenCalledWith({ recipientId: 2, mediaId: 7, message: undefined });
    expect(toast.error).not.toHaveBeenCalled();
  });

  it('unticks the items the server cannot share and says why', async () => {
    const { modal, api, toast } = await setup({ canShareMembers: true });
    api.create.mockRejectedValue(refusal(400, { message: 'share_nothing_to_play', code: 'share_nothing_to_play', targets: [{ mediaId: 7, itemId: 2 }] }));
    await modal.open(album());
    modal.toggleChoice(2);
    await modal.pick(bo);
    await modal.submit();
    expect([...modal.picked()]).toEqual([1]);
    expect(toast.error).toHaveBeenCalledWith('errors.share_nothing_to_play');
  });

  it('says so when sharing is not allowed', async () => {
    const { modal, api, toast } = await setup({ canShareMembers: true });
    api.create.mockRejectedValue(refusal(403, { message: 'share_not_allowed', code: 'share_not_allowed' }));
    await modal.open(titleShare(7, 'Dune'));
    await modal.pick(bo);
    await modal.submit();
    expect(toast.error).toHaveBeenCalledWith('errors.share_not_allowed');
  });

  it('shows the link of the share being edited', async () => {
    const { fixture, modal, el } = await setup({ canSharePublic: true });
    await modal.open(shared({}));
    fixture.detectChanges();
    expect(el.querySelector<HTMLInputElement>('input[readonly]')?.value).toBe('https://x/share/t');
  });

  it('moves the focus to the link it created', async () => {
    const { fixture, modal, el } = await setup({ canSharePublic: true });
    // jsdom focuses nothing inside a closed dialog.
    el.querySelector('dialog')!.setAttribute('open', '');
    await modal.open(titleShare(7, 'Dune'));
    modal.tab.set('link');
    modal.password.set('secret12');
    await modal.submit();
    fixture.detectChanges();
    await fixture.whenStable();
    expect(document.activeElement).toBe(el.querySelector('input[readonly]'));
  });
});
