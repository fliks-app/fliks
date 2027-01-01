import { TestBed } from '@angular/core/testing';
import { TranslateService } from '@ngx-translate/core';
import { describe, expect, it, vi } from 'vitest';
import { LinkShareService } from './link-share.service';
import { ToastService } from './toast.service';

async function setup({ sheet = false, clipboard }: { sheet?: boolean; clipboard?: { writeText: () => Promise<void> } }) {
  Object.defineProperty(navigator, 'clipboard', { value: clipboard, configurable: true });
  // The web build of the share plugin is `navigator.share`.
  const share = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, 'share', { value: sheet ? share : undefined, configurable: true });
  const toast = { success: vi.fn(), error: vi.fn() };
  TestBed.resetTestingModule();
  TestBed.configureTestingModule({
    providers: [
      { provide: ToastService, useValue: toast },
      { provide: TranslateService, useValue: { instant: (k: string) => k } },
    ],
  });
  const links = TestBed.inject(LinkShareService);
  await vi.waitFor(() => expect(links.hasSheet()).toBe(sheet));
  return { links, share, toast };
}

describe('LinkShareService', () => {
  it('opens the share sheet where there is one', async () => {
    const { links, share, toast } = await setup({ sheet: true });
    await links.send('https://x', 'Dune');
    expect(share).toHaveBeenCalledWith(expect.objectContaining({ title: 'Dune', url: 'https://x' }));
    expect(toast.success).not.toHaveBeenCalled();
  });

  it('copies without a sheet, and says when the clipboard refuses', async () => {
    const writeText = vi.fn().mockResolvedValueOnce(undefined).mockRejectedValueOnce(new Error('denied'));
    const { links, toast } = await setup({ clipboard: { writeText } });
    await links.send('https://x', 'Dune');
    expect(toast.success).toHaveBeenCalledWith('share.copied');
    await links.send('https://x', 'Dune');
    expect(toast.error).toHaveBeenCalledWith('share.copy_failed');
  });

  it('copies beside a sheet without opening it', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    const { links, share } = await setup({ sheet: true, clipboard: { writeText } });
    await links.copy('https://x');
    expect(writeText).toHaveBeenCalledWith('https://x');
    expect(share).not.toHaveBeenCalled();
  });

  it('offers nothing on plain HTTP without a sheet', async () => {
    const { links } = await setup({});
    expect(links.canCopy).toBe(false);
  });
});
