import { provideZonelessChangeDetection } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { EmailDevicesApiService, MailAccount } from '../../../core/services/api/email-devices-api.service';
import { SettingsApiService } from '../../../core/services/api/settings-api.service';
import { ServerConfigService } from '../../../core/services/server-config.service';
import { ToastService } from '../../../core/services/toast.service';
import { TvService } from '../../../core/services/tv.service';
import { EmailSettingsComponent } from './email';

const NONE: MailAccount = { googleAvailable: true, address: null, disconnected: false };
const CONNECTED: MailAccount = { ...NONE, address: 'me@gmail.com' };

/** Lets the mocked calls answer, then renders. */
async function settle(fixture: ComponentFixture<unknown>) {
  await new Promise((r) => setTimeout(r));
  await fixture.whenStable();
}

describe('EmailSettingsComponent', () => {
  const api = {
    account: vi.fn(),
    connectAccount: vi.fn(),
    finishAccount: vi.fn(),
    disconnectAccount: vi.fn(),
    test: vi.fn(),
  };
  const settings = { getAll: vi.fn(), setBulk: vi.fn() };

  async function open(account: MailAccount, tv = false) {
    api.account.mockResolvedValue(account);
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideTranslateService({ lang: 'en', loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } } }),
        { provide: EmailDevicesApiService, useValue: api },
        { provide: SettingsApiService, useValue: settings },
        { provide: ServerConfigService, useValue: { serverUrl: () => '' } },
        { provide: TvService, useValue: { isTv: () => tv } },
        { provide: ToastService, useValue: { success: vi.fn() } },
      ],
    });
    const fixture = TestBed.createComponent(EmailSettingsComponent);
    await settle(fixture);
    const el = fixture.nativeElement as HTMLElement;
    const button = (key: string) => [...el.querySelectorAll('button')].find((b) => b.textContent?.includes(key));
    const pick = async (source: string) => {
      el.querySelector<HTMLInputElement>(`input[type=radio][value=${source}]`)!.click();
      await settle(fixture);
    };
    return { fixture, el, button, pick };
  }

  const message = (origin: string, data: unknown) => window.dispatchEvent(new MessageEvent('message', { origin, data }));

  beforeEach(() => {
    vi.resetAllMocks();
    settings.getAll.mockResolvedValue({});
    settings.setBulk.mockResolvedValue(undefined);
    api.connectAccount.mockResolvedValue({ url: 'https://accounts.google.com/x', state: 's1' });
    api.finishAccount.mockResolvedValue(CONNECTED);
  });

  afterEach(() => vi.restoreAllMocks());

  it('connects with the code of its own sign-in, from our page only', async () => {
    const popup = { location: { href: '' }, close: vi.fn() };
    vi.spyOn(window, 'open').mockReturnValue(popup as unknown as Window);
    const { fixture, el, button, pick } = await open(NONE);
    await pick('google');
    button('google_connect')!.click();
    await settle(fixture);
    expect(api.connectAccount).toHaveBeenCalledWith(location.origin);
    expect(popup.location.href).toBe('https://accounts.google.com/x');

    message('https://evil.example', { state: 's1', code: 'c' });
    message('https://fliks.media', { state: 'other', code: 'c' });
    message('https://fliks.media', null);
    expect(api.finishAccount).not.toHaveBeenCalled();

    message('https://fliks.media', { state: 's1', code: 'c' });
    await settle(fixture);
    expect(api.finishAccount).toHaveBeenCalledExactlyOnceWith('s1', 'c');
    expect(popup.close).toHaveBeenCalled();
    expect(el.textContent).toContain('me@gmail.com');
    expect(button('settings.email.save')).toBeUndefined();
  });

  it('asks for the code when the window is blocked', async () => {
    vi.spyOn(window, 'open').mockReturnValue(null);
    const { fixture, el, button, pick } = await open(NONE);
    await pick('google');
    button('google_connect')!.click();
    await settle(fixture);
    expect(el.querySelector<HTMLAnchorElement>('a[href="https://accounts.google.com/x"]')).not.toBeNull();
    fixture.componentInstance.code.set(' c ');
    await settle(fixture);
    button('account_links.connect')!.click();
    await settle(fixture);
    expect(api.finishAccount).toHaveBeenCalledWith('s1', 'c');
  });

  it('shows only what the chosen source needs, the saved one first', async () => {
    const { el, button, pick } = await open(NONE);
    expect(el.querySelectorAll('button, app-input-field')).toHaveLength(0);
    await pick('smtp');
    expect(button('settings.email.save')).toBeDefined();
    expect(button('google_connect')).toBeUndefined();
    await pick('google');
    expect(button('settings.email.save')).toBeUndefined();
    expect(button('google_connect')).toBeDefined();

    TestBed.resetTestingModule();
    settings.getAll.mockResolvedValue({ smtp_host: 'smtp.example.com' });
    const saved = await open(NONE);
    expect(saved.button('settings.email.save')).toBeDefined();
    expect(saved.button('settings.email.test_send')).toBeDefined();
  });

  it('goes back to the saved mail server once Gmail is disconnected', async () => {
    settings.getAll.mockResolvedValue({ smtp_host: 'smtp.example.com' });
    api.disconnectAccount.mockResolvedValue(undefined);
    const { fixture, button } = await open(CONNECTED);
    expect(button('settings.email.save')).toBeUndefined();
    button('account_links.disconnect')!.click();
    await settle(fixture);
    expect(button('settings.email.save')).toBeDefined();
  });

  it('words a sent test itself and shows a failure as the server gave it', async () => {
    const { fixture, el, button } = await open(CONNECTED);
    fixture.componentInstance.testTo.set('me@example.com');
    api.test.mockResolvedValue({ ok: true, message: 'Test message sent' });
    await fixture.componentInstance.test();
    await settle(fixture);
    expect(el.querySelector('.alert-success')!.textContent).toContain('settings.email.test_sent');
    api.test.mockResolvedValue({ ok: false, message: '535 refused' });
    button('settings.email.test_send')!.click();
    await settle(fixture);
    expect(el.querySelector('.alert-error')!.textContent).toContain('535 refused');
  });

  it('offers to reconnect a refused account, and no sign-in without a Google app or on a TV', async () => {
    const refused = await open({ ...CONNECTED, disconnected: true });
    expect(refused.button('google_reconnect')).toBeDefined();
    TestBed.resetTestingModule();
    const plain = await open({ ...NONE, googleAvailable: false });
    expect(plain.button('google_connect')).toBeUndefined();
    expect(plain.button('settings.email.save')).toBeDefined();
    TestBed.resetTestingModule();
    expect((await open(NONE, true)).button('google_connect')).toBeUndefined();
  });

  it('fills the mail server for Gmail and sends from the username', async () => {
    const { fixture, button } = await open({ ...NONE, googleAvailable: false });
    button('gmail_preset')!.click();
    fixture.componentInstance.username.set('me@gmail.com');
    await settle(fixture);
    button('settings.email.save')!.click();
    await settle(fixture);
    expect(settings.setBulk).toHaveBeenCalledWith(
      expect.objectContaining({ smtp_host: 'smtp.gmail.com', smtp_port: '587', smtp_security: 'starttls', smtp_from: 'me@gmail.com' }),
    );
  });
});
