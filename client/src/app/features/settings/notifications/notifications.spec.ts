import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { HttpClient } from '@angular/common/http';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { vi } from 'vitest';
import { NotificationsSettingsComponent } from './notifications';
import { ConfirmationService } from '../../../core/services/confirmation.service';

beforeAll(() => {
  if (!HTMLDialogElement.prototype.showModal) {
    HTMLDialogElement.prototype.showModal = function (this: HTMLDialogElement) {
      this.setAttribute('open', '');
    };
  }
  if (!HTMLDialogElement.prototype.close) {
    HTMLDialogElement.prototype.close = function (this: HTMLDialogElement) {
      this.removeAttribute('open');
    };
  }
});

async function createComponent(events: string[] = []) {
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService({
        lang: 'en',
        loader: {
          provide: TranslateLoader,
          useValue: { getTranslation: () => of({}) },
        },
      }),
      {
        provide: HttpClient,
        useValue: {
          get: (url: string) => of(url.endsWith('/events') ? events : []),
        } as unknown as HttpClient,
      },
      {
        provide: ConfirmationService,
        useValue: {
          confirm: () => Promise.resolve(true),
          alert: () => Promise.resolve(),
        },
      },
    ],
  });
  const fixture = TestBed.createComponent(NotificationsSettingsComponent);
  fixture.detectChanges();
  await fixture.whenStable();
  return fixture.componentInstance;
}

/* eslint-disable @typescript-eslint/no-explicit-any */
const settingsOf = (c: NotificationsSettingsComponent) =>
  (c as any).buildSettings() as Record<string, unknown>;
/* eslint-enable @typescript-eslint/no-explicit-any */

describe('NotificationsSettingsComponent — endpoint settings key', () => {
  it('sends the endpoint as url for the types that read url', async () => {
    const c = await createComponent();
    c.formWebhookUrl.set('https://ntfy.example.com');
    c.formTopic.set('media');
    c.formToken.set('tok');

    c.formType.set('ntfy');
    expect(settingsOf(c)).toEqual({
      url: 'https://ntfy.example.com',
      topic: 'media',
      token: 'tok',
    });

    c.formType.set('gotify');
    expect(settingsOf(c)).toEqual({
      url: 'https://ntfy.example.com',
      token: 'tok',
    });

    c.formType.set('webhook');
    expect(settingsOf(c)).toEqual({
      url: 'https://ntfy.example.com',
      token: 'tok',
    });
  });

  it('sends apprise urls in place of a token and keeps stored urls on edit', async () => {
    const c = await createComponent();
    c.formType.set('apprise');
    c.formWebhookUrl.set('http://apprise:8000');
    c.formKey.set('cfg');
    c.formTag.set('admins');
    c.formToken.set('tgram://bot/chat');
    expect(settingsOf(c)).toEqual({
      url: 'http://apprise:8000',
      key: 'cfg',
      tag: 'admins',
      urls: 'tgram://bot/chat',
    });

    c.openEdit({
      id: 3,
      name: 'Apprise',
      type: 'apprise',
      enabled: true,
      events: [],
      settings: { url: 'http://apprise:8000', key: 'cfg', secretsSet: ['urls'] },
    });
    expect(c.tokenStored()).toBe(true);
    expect(c.formKey()).toBe('cfg');
    expect(settingsOf(c)).toEqual({ url: 'http://apprise:8000', key: 'cfg', tag: '' });
    c.formTokenCleared.set(true);
    expect(settingsOf(c)['urls']).toBeNull();
  });

  it('keeps discord and slack on webhookUrl', async () => {
    const c = await createComponent();
    c.formWebhookUrl.set('https://discord.test/hook');
    for (const type of ['discord', 'slack'] as const) {
      c.formType.set(type);
      expect(settingsOf(c)).toEqual({ webhookUrl: 'https://discord.test/hook' });
    }
  });

  it('hydrates the editor instead of blanking it, so an edit keeps the endpoint', async () => {
    const c = await createComponent();
    c.openEdit({
      id: 1,
      name: 'Ntfy',
      type: 'ntfy',
      enabled: true,
      events: ['health.issue'],
      settings: { url: 'https://ntfy.example.com', topic: 'media' },
    });

    expect(c.formWebhookUrl()).toBe('https://ntfy.example.com');
    expect(c.formTopic()).toBe('media');
    // Renaming and saving must not wipe the endpoint.
    c.formName.set('Renamed');
    expect(settingsOf(c)).toEqual({
      url: 'https://ntfy.example.com',
      topic: 'media',
    });
  });

  it('hydrates a not-yet-migrated row stored under webhookUrl', async () => {
    const c = await createComponent();
    c.openEdit({
      id: 2,
      name: 'Legacy',
      type: 'ntfy',
      enabled: true,
      events: [],
      settings: { webhookUrl: 'https://legacy.example.com', topic: 'old' },
    });

    expect(c.formWebhookUrl()).toBe('https://legacy.example.com');
    expect(settingsOf(c)).toEqual({
      url: 'https://legacy.example.com',
      topic: 'old',
    });
  });
});

describe('NotificationsSettingsComponent — toggle enabled', () => {
  it('sends the full DTO with settings echoed back so the stored token survives', async () => {
    const put = vi.fn(() => of({}));
    const row = {
      id: 1,
      name: 'Ntfy',
      type: 'ntfy',
      enabled: true,
      events: ['health.issue'],
      settings: { url: 'https://ntfy.example.com', topic: 'media' },
    };
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideTranslateService({
          lang: 'en',
          loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } },
        }),
        {
          provide: HttpClient,
          useValue: {
            get: (url: string) => of(url.endsWith('/events') ? [] : [row]),
            put,
          } as unknown as HttpClient,
        },
        {
          provide: ConfirmationService,
          useValue: { confirm: () => Promise.resolve(true), alert: () => Promise.resolve() },
        },
      ],
    });
    const fixture = TestBed.createComponent(NotificationsSettingsComponent);
    fixture.detectChanges();
    await fixture.whenStable();
    const c = fixture.componentInstance;

    await c.toggleEnabled(c.rows()[0]);

    expect(put).toHaveBeenCalledWith('/api/notifications/1', {
      name: 'Ntfy',
      type: 'ntfy',
      settings: { url: 'https://ntfy.example.com', topic: 'media' },
      events: ['health.issue'],
      enabled: false,
    });
    expect(c.togglingId()).toBeNull();
  });
});

describe('NotificationsSettingsComponent — event vocabulary', () => {
  it('lists what the API advertises rather than a hardcoded set', async () => {
    const c = await createComponent(['request.created', 'subtitle.downloaded']);
    expect(c.allEvents()).toEqual(['request.created', 'subtitle.downloaded']);
  });

  const ALL = ['request.created', 'grab.started', 'subtitle.downloaded', 'media.cleaned_up', 'livetv.account_expired', 'health.corrupt'];

  it('groups the events and starts a new connection with Requests and System only', async () => {
    const c = await createComponent(ALL);
    expect(c.eventGroups().map((g) => g.id)).toEqual(['requests', 'downloads', 'subtitles', 'library', 'livetv', 'system']);
    c.openCreate();
    expect(c.formEvents()).toEqual(['request.created', 'health.corrupt']);
  });

  it('toggles a whole group: all when partial or empty, none when full', async () => {
    const c = await createComponent(['optimize.completed', 'media.cleaned_up']);
    const lib = c.eventGroups()[0].events;
    c.formEvents.set(['media.cleaned_up']);
    c.toggleGroup(lib);
    expect(c.groupCount(lib)).toBe(2);
    c.toggleGroup(lib);
    expect(c.groupCount(lib)).toBe(0);
  });
});

describe('NotificationsSettingsComponent — provider tokens', () => {
  it('offers a token only to the providers that can use one', async () => {
    const c = await createComponent();
    for (const type of ['webhook', 'gotify', 'ntfy'] as const) {
      c.formType.set(type);
      expect(c.supportsToken()).toBe(true);
    }
    for (const type of ['discord', 'slack'] as const) {
      c.formType.set(type);
      expect(c.supportsToken()).toBe(false);
    }
  });

  it('omits a blank token so a public topic stores no credential', async () => {
    const c = await createComponent();
    c.formWebhookUrl.set('https://ntfy.sh');
    c.formTopic.set('media');
    c.formToken.set('   ');
    c.formType.set('ntfy');

    expect(settingsOf(c)).toEqual({ url: 'https://ntfy.sh', topic: 'media' });
  });

  it('sends an explicit null once the stored token is erased, and only where erasing is allowed', async () => {
    const c = await createComponent();
    c.openEdit({
      id: 1,
      name: 'Ntfy',
      type: 'ntfy',
      enabled: true,
      events: [],
      settings: { url: 'https://ntfy.sh', topic: 'media', secretsSet: ['token'] },
    });
    expect(c.tokenStored()).toBe(true);
    expect(c.canClearToken()).toBe(true);

    c.formTokenCleared.set(true);
    expect(settingsOf(c)).toEqual({ url: 'https://ntfy.sh', topic: 'media', token: null });

    // gotify cannot send without one, so the affordance is not offered there.
    c.formType.set('gotify');
    expect(c.canClearToken()).toBe(false);
  });

  it('cancels a pending erase as soon as a replacement token is typed', async () => {
    const c = await createComponent();
    c.formType.set('ntfy');
    c.formWebhookUrl.set('https://ntfy.sh');
    c.formTopic.set('media');
    c.formTokenCleared.set(true);

    c.onTokenInput('fresh');

    expect(c.formTokenCleared()).toBe(false);
    expect(settingsOf(c)).toEqual({ url: 'https://ntfy.sh', topic: 'media', token: 'fresh' });
  });

  it('reports no stored token when the response lists none', async () => {
    const c = await createComponent();
    c.openEdit({
      id: 1,
      name: 'Ntfy',
      type: 'ntfy',
      enabled: true,
      events: [],
      settings: { url: 'https://ntfy.sh', secretsSet: [] },
    });
    expect(c.tokenStored()).toBe(false);
    expect(c.canClearToken()).toBe(false);
  });

  it('drops the stored token mask once the type differs from the stored one', async () => {
    const c = await createComponent();
    c.openEdit({
      id: 1,
      name: 'Ntfy',
      type: 'ntfy',
      enabled: true,
      events: [],
      settings: { url: 'https://ntfy.sh', secretsSet: ['token'] },
    });
    c.formTokenCleared.set(true);
    c.formType.set('webhook');
    expect(c.tokenStored()).toBe(false);
    expect(c.canClearToken()).toBe(false);
    expect(settingsOf(c)).toEqual({ url: 'https://ntfy.sh' });

    c.formType.set('ntfy');
    expect(c.tokenStored()).toBe(true);
  });

  it('leaves the token blank on edit, so saving keeps the stored one', async () => {
    const c = await createComponent();
    c.openEdit({
      id: 1,
      name: 'Ntfy',
      type: 'ntfy',
      enabled: true,
      events: [],
      settings: { url: 'https://ntfy.example.com', topic: 'media' },
    });

    expect(c.formToken()).toBe('');
    expect(settingsOf(c)).not.toHaveProperty('token');
  });

  it('shows a stored discord webhook as set and keeps it while the field stays blank', async () => {
    const c = await createComponent();
    c.openEdit({
      id: 3,
      name: 'Discord',
      type: 'discord',
      enabled: true,
      events: [],
      settings: { secretsSet: ['webhookUrl'] },
    });
    expect(c.webhookUrlStored()).toBe(true);
    expect(c.formWebhookUrl()).toBe('');
    expect(settingsOf(c)).toEqual({ webhookUrl: '' });

    c.formType.set('slack');
    expect(c.webhookUrlStored()).toBe(false);

    c.openCreate();
    expect(c.webhookUrlStored()).toBe(false);
  });
});

describe('NotificationsSettingsComponent: delivery status', () => {
  const ago = (ms: number) => new Date(Date.now() - ms).toISOString();
  const row = (o: object) => ({ id: 1, name: 'n', type: 'ntfy', enabled: true, events: [], ...o });

  it('picks failed, sent, never or per-user from the timestamps', async () => {
    const c = await createComponent();
    const key = (o: object) => c.deliveryStatus(row(o)).key.replace('settings.notifications.delivery_', '');
    expect(key({ lastError: 'x', lastErrorAt: ago(1000) })).toBe('failed');
    expect(key({ lastError: 'x', lastErrorAt: ago(1000), lastSentAt: ago(5000) })).toBe('failed');
    expect(key({ lastError: 'x', lastErrorAt: ago(5000), lastSentAt: ago(1000) })).toBe('sent');
    expect(key({})).toBe('never');
    expect(key({ type: 'fliks-relay', lastSentAt: ago(1000) })).toBe('per_user');
    expect(c.deliveryStatus(row({ lastError: 'boom', lastErrorAt: ago(1000) })).params['error']).toBe('boom');
  });
});
