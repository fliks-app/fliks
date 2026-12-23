import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { describe, expect, it, vi } from 'vitest';
import type { AccountLinkConfigPage } from '@fliks/plugin-ui';
import { PluginLinksApiService } from '../../core/services/api/plugin-links-api.service';
import { ConfirmationService } from '../../core/services/confirmation.service';
import { ToastService } from '../../core/services/toast.service';
import { ConnectionCardComponent } from './connection-card';

const page: AccountLinkConfigPage = {
  id: 'link',
  labelKey: 'x.title',
  kind: 'account-link',
  mode: 'device',
  routes: { status: '/s', start: '/a', poll: '/p', disconnect: '/d', options: '/o' },
  options: [{ key: 'requestMissing', labelKey: 'x.request' }],
};

async function setup(consented: boolean, setOption = vi.fn(async () => ({}))) {
  const api = { status: vi.fn(async () => ({ linked: true, options: { requestMissing: false } })), setOption };
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService({
        lang: 'en',
        loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } },
      }),
      { provide: PluginLinksApiService, useValue: api },
      { provide: ConfirmationService, useValue: {} },
      { provide: ToastService, useValue: {} },
    ],
  });
  const fixture = TestBed.createComponent(ConnectionCardComponent);
  fixture.componentRef.setInput('pluginId', 'p');
  fixture.componentRef.setInput('page', page);
  fixture.componentRef.setInput('labelKey', 'x.title');
  fixture.componentRef.setInput('consented', consented);
  await fixture.whenStable();
  const toggle = () => (fixture.nativeElement as HTMLElement).querySelector<HTMLInputElement>('input.toggle');
  return { fixture, api, toggle };
}

describe('ConnectionCardComponent options', () => {
  it('sends a switched option and shows what the plugin kept', async () => {
    const { fixture, api, toggle } = await setup(true);
    api.status.mockResolvedValue({ linked: true, options: { requestMissing: true } });
    toggle()!.click();
    await fixture.whenStable();
    expect(api.setOption).toHaveBeenCalledWith('p', page, 'requestMissing', true);
    expect(toggle()!.checked).toBe(true);
  });

  it('falls back to the stored state when the change fails', async () => {
    const down = vi.fn(() => new Promise<object>((_, no) => setTimeout(() => no(new Error('down')))));
    const { fixture, api, toggle } = await setup(true, down);
    toggle()!.click();
    await vi.waitFor(() => expect(api.status).toHaveBeenCalledTimes(2));
    await fixture.whenStable();
    expect(toggle()!.checked).toBe(false);
  });

  it('hides the options until the account is connected', async () => {
    expect((await setup(false)).toggle()).toBeNull();
  });
});
