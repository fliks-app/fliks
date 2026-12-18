import { ErrorBadgeComponent } from '../../../shared/components/error-badge';
import {
  Component,
  ElementRef,
  computed,
  signal,
  inject,
  OnInit,
  viewChild,
} from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TvSelectDirective } from '../../../shared/directives/tv-select.directive';
import { HttpClient } from '@angular/common/http';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { TranslatePluralPipe } from '../../../core/pipes/translate-plural.pipe';
import { firstValueFrom } from 'rxjs';
import { SECRETS_SET_KEY } from '@fliks/plugin-ui';
import { formatRelativeTime } from '../../../core/utils/relative-time';
import { ConfirmationService } from '../../../core/services/confirmation.service';
import { SECRET_MASK } from '../../../shared/components/schema-form/schema-form';
import { ModalHeaderComponent } from '../../../shared/components/modal-header';
import { ModalFooterComponent } from '../../../shared/components/modal-footer';
import { EnabledSwitchComponent } from '../../../shared/components/enabled-switch';
import { ModalComponent } from '../../../shared/components/modal';

/** The types this editor knows how to render fields for — adding one server-side is not enough,
 *  each needs its own field set below. */
const NOTIFICATION_TYPES = ['discord', 'slack', 'webhook', 'gotify', 'ntfy', 'apprise'] as const;

type NotificationType = (typeof NOTIFICATION_TYPES)[number];

const isNotificationType = (t: string): t is NotificationType => (NOTIFICATION_TYPES as readonly string[]).includes(t);

/** The settings key the secret field edits: Apprise URLs carry the services' credentials. */
const secretKeyOf = (t: string) => (t === 'apprise' ? 'urls' : 'token');

const EVENT_GROUPS = [
  { id: 'requests', prefixes: ['request.'], onByDefault: true },
  { id: 'downloads', prefixes: ['grab.', 'download.'], onByDefault: false },
  { id: 'subtitles', prefixes: ['subtitle.'], onByDefault: false },
  { id: 'library', prefixes: ['media.', 'optimize.'], onByDefault: false },
  { id: 'livetv', prefixes: ['livetv.'], onByDefault: false },
  { id: 'system', prefixes: ['health.'], onByDefault: true },
] as const;

interface NotificationConnection {
  id: number;
  name: string;
  type: string;
  enabled: boolean;
  events: string[];
  settings?: Record<string, unknown>;
  lastSentAt?: string | null;
  lastError?: string | null;
  lastErrorAt?: string | null;
}

/** The built-in connection that switches mobile push on: it has no settings and cannot be created or deleted. */
const RELAY_TYPE = 'fliks-relay';

interface PushStatus {
  relay: {
    state: 'disabled' | 'ready' | 'error';
    url: string | null;
    error: string | null;
    pendingDeletions: { relay: string; key: string }[];
    stats: { days: { notifications: number; accepted: number; limited: number; failed: number; dead: number }[] } | null;
  };
  web: { subscriptions: number };
  mobile: { subscriptions: number };
}

interface CreateNotificationBody {
  name: string;
  type: string;
  settings: Record<string, unknown>;
  events?: string[];
  enabled?: boolean;
}

@Component({
  selector: 'app-notifications-settings',
  imports: [
    ErrorBadgeComponent,
    ModalComponent,
    TvSelectDirective,
    ModalFooterComponent,
    ModalHeaderComponent,
    FormsModule,
    TranslatePipe, TranslatePluralPipe,
    EnabledSwitchComponent,
  ],
  templateUrl: './notifications.html',
})
export class NotificationsSettingsComponent implements OnInit {
  private readonly http = inject(HttpClient);
  private readonly translate = inject(TranslateService);
  private readonly confirmation = inject(ConfirmationService);
  private readonly editorDialog = viewChild<string, ElementRef<HTMLDialogElement>>('editorDialog', { read: ElementRef });

  readonly rows = signal<NotificationConnection[]>([]);
  readonly loading = signal(true);
  readonly listError = signal('');
  readonly saving = signal(false);
  readonly togglingId = signal<number | null>(null);

  readonly editingId = signal<number | null>(null);
  readonly relayType = RELAY_TYPE;
  /** The editor shows the Fliks Relay connection. */
  readonly isRelay = signal(false);
  readonly pushStatus = signal<PushStatus | null>(null);
  /** The relay's counters of the last 30 days. */
  readonly relayTotals = computed(() => {
    const days = this.pushStatus()?.relay.stats?.days ?? [];
    const sum = (k: 'notifications' | 'accepted' | 'limited' | 'failed' | 'dead') => days.reduce((n, d) => n + d[k], 0);
    return { notifications: sum('notifications'), accepted: sum('accepted'), limited: sum('limited'), failed: sum('failed'), dead: sum('dead') };
  });
  readonly testLoading = signal(false);
  readonly testResult = signal<{ ok: boolean; message: string } | null>(null);

  readonly formName = signal('');
  readonly formType = signal<NotificationType>('discord');
  readonly formEnabled = signal(true);
  readonly formWebhookUrl = signal('');
  readonly formToken = signal('');
  /** The connection stores a token the response never carries; `●●●●` stands in for it. */
  private readonly tokenStoredType = signal<NotificationType | null>(null);
  readonly tokenStored = computed(() => this.tokenStoredType() === this.formType());
  readonly formTokenCleared = signal(false);
  /** The Discord/Slack type whose webhook URL is stored; a type switch drops it (F28). */
  private readonly webhookUrlStoredType = signal<NotificationType | null>(null);
  readonly webhookUrlStored = computed(() => this.webhookUrlStoredType() === this.formType());
  readonly formTopic = signal('');
  readonly formKey = signal('');
  readonly formTag = signal('');
  readonly formEvents = signal<string[]>([]);

  /** Advertised by the API rather than restated here, so an event added server-side shows up. */
  readonly allEvents = signal<string[]>([]);

  /** The advertised events by group; an id no prefix claims lands in System. */
  readonly eventGroups = computed(() => {
    const events = this.allEvents();
    const claimed = (g: (typeof EVENT_GROUPS)[number]) => events.filter((e) => g.prefixes.some((p) => e.startsWith(p)));
    const all = new Set(EVENT_GROUPS.flatMap(claimed));
    return EVENT_GROUPS.map((g) => ({
      ...g,
      events: g.id === 'system' ? [...claimed(g), ...events.filter((e) => !all.has(e))] : claimed(g),
    })).filter((g) => g.events.length > 0);
  });

  readonly connectionTypes = NOTIFICATION_TYPES;
  readonly secretMask = SECRET_MASK;

  /** Discord and Slack authenticate through the webhook URL itself. */
  readonly supportsToken = computed(
    () => this.formType() !== 'discord' && this.formType() !== 'slack',
  );

  /** gotify cannot send without a token, so erasing one is never offered there. */
  readonly canClearToken = computed(() => this.tokenStored() && this.formType() !== 'gotify');

  /** The translation key and params of a row's delivery status line. */
  deliveryStatus(nc: NotificationConnection): { key: string; params: Record<string, string>; failed: boolean } {
    const lang = this.translate.currentLang() ?? 'en';
    const prefix = 'settings.notifications.delivery_';
    if (nc.type === RELAY_TYPE) return { key: prefix + 'per_user', params: {}, failed: false };
    const sent = nc.lastSentAt ? new Date(nc.lastSentAt).getTime() : null;
    const err = nc.lastErrorAt ? new Date(nc.lastErrorAt).getTime() : null;
    if (nc.lastError && (sent === null || (err !== null && err >= sent))) {
      return { key: prefix + 'failed', params: { when: formatRelativeTime(nc.lastErrorAt, lang), error: nc.lastError }, failed: true };
    }
    if (nc.lastSentAt) return { key: prefix + 'sent', params: { when: formatRelativeTime(nc.lastSentAt, lang) }, failed: false };
    return { key: prefix + 'never', params: {}, failed: false };
  }

  ngOnInit() {
    this.reloadAll();
    void this.loadEvents();
  }

  private async loadEvents() {
    try {
      this.allEvents.set(
        await firstValueFrom(this.http.get<string[]>('/api/notifications/events')),
      );
    } catch {
      this.listError.set(this.translate.instant('settings.notifications.load_error'));
    }
  }

  async reloadAll() {
    this.loading.set(true);
    try {
      const list = await firstValueFrom(
        this.http.get<NotificationConnection[]>('/api/notifications'),
      );
      this.rows.set(list);
    } catch {
      this.listError.set(this.translate.instant('settings.notifications.load_error'));
    } finally {
      this.loading.set(false);
    }
  }

  openCreate() {
    this.isRelay.set(false);
    this.editingId.set(null);
    this.formName.set('');
    this.formType.set('discord');
    this.formEnabled.set(true);
    this.formWebhookUrl.set('');
    this.webhookUrlStoredType.set(null);
    this.formToken.set('');
    this.tokenStoredType.set(null);
    this.formTokenCleared.set(false);
    this.formTopic.set('');
    this.formKey.set('');
    this.formTag.set('');
    this.formEvents.set(
      this.eventGroups().filter((g) => g.onByDefault).flatMap((g) => g.events),
    );
    this.testResult.set(null);
    this.editorDialog()?.nativeElement.showModal();
  }

  openEdit(nc: NotificationConnection) {
    this.isRelay.set(nc.type === RELAY_TYPE);
    if (nc.type === RELAY_TYPE) void this.loadPushStatus();
    this.editingId.set(nc.id);
    this.formName.set(nc.name);
    if (isNotificationType(nc.type)) this.formType.set(nc.type);
    this.formEnabled.set(nc.enabled);
    const s = nc.settings ?? {};
    this.formWebhookUrl.set(String(s['webhookUrl'] ?? s['url'] ?? ''));
    this.formToken.set('');
    const secretsSet = s[SECRETS_SET_KEY];
    const urlStored = Array.isArray(secretsSet) && secretsSet.includes('webhookUrl');
    this.webhookUrlStoredType.set(urlStored && isNotificationType(nc.type) ? nc.type : null);
    const tokenStored = Array.isArray(secretsSet) && secretsSet.includes(secretKeyOf(nc.type));
    this.tokenStoredType.set(tokenStored && isNotificationType(nc.type) ? nc.type : null);
    this.formTokenCleared.set(false);
    this.formTopic.set(String(s['topic'] ?? ''));
    this.formKey.set(String(s['key'] ?? ''));
    this.formTag.set(String(s['tag'] ?? ''));
    this.formEvents.set([...nc.events]);
    this.testResult.set(null);
    this.editorDialog()?.nativeElement.showModal();
  }

  private async loadPushStatus() {
    try {
      this.pushStatus.set(await firstValueFrom(this.http.get<PushStatus>('/api/push/status')));
    } catch {
      this.pushStatus.set(null);
    }
  }

  /** A deletion the relay will never answer (it is gone): the admin gives up on it. */
  async dropPending(relay: string) {
    try {
      await firstValueFrom(this.http.delete(`/api/push/pending/${encodeURIComponent(relay)}`));
    } catch {
      // handled by global error interceptor
    }
    await this.loadPushStatus();
  }

  closeEditor() {
    this.editorDialog()?.nativeElement.close();
  }

  onTokenInput(value: string) {
    this.formToken.set(value);
    if (value.trim()) this.formTokenCleared.set(false);
  }

  toggleEvent(event: string) {
    this.formEvents.update((evts) =>
      evts.includes(event) ? evts.filter((e) => e !== event) : [...evts, event],
    );
  }

  groupCount(events: readonly string[]): number {
    return events.filter((e) => this.formEvents().includes(e)).length;
  }

  toggleGroup(events: readonly string[]) {
    const all = this.groupCount(events) === events.length;
    this.formEvents.update((evts) => [
      ...evts.filter((e) => !events.includes(e)),
      ...(all ? [] : events),
    ]);
  }

  private buildSettings(): Record<string, unknown> {
    const type = this.formType();
    if (type === 'discord' || type === 'slack') {
      return { webhookUrl: this.formWebhookUrl() };
    }
    // These read `url` server-side. A blank token means "unchanged"; `null` erases the
    // stored one, the way JSON Merge Patch spells removal.
    const token = this.formTokenCleared() && this.tokenStored() ? null : this.formToken().trim();
    if (type === 'gotify') {
      return { url: this.formWebhookUrl(), token };
    }
    const optionalToken = token === null || token ? { token } : {};
    if (type === 'webhook') {
      return { url: this.formWebhookUrl(), ...optionalToken };
    }
    if (type === 'ntfy') {
      return {
        url: this.formWebhookUrl(),
        topic: this.formTopic(),
        ...optionalToken,
      };
    }
    if (type === 'apprise') {
      return {
        url: this.formWebhookUrl(),
        key: this.formKey(),
        tag: this.formTag(),
        ...(token === null || token ? { urls: token } : {}),
      };
    }
    return {};
  }

  async testConnection() {
    const id = this.editingId();
    if (id == null) return;
    this.testLoading.set(true);
    this.testResult.set(null);
    try {
      const r = await firstValueFrom(
        this.http.post<{ ok: boolean; message: string }>(`/api/notifications/${id}/test`, {}),
      );
      this.testResult.set(r);
    } catch {
      this.testResult.set({ ok: false, message: this.translate.instant('settings.notifications.test_failed') });
    } finally {
      this.testLoading.set(false);
    }
  }

  async save() {
    const name = this.formName().trim();
    if (!name) return;
    this.saving.set(true);
    const body: CreateNotificationBody = {
      name,
      type: this.isRelay() ? RELAY_TYPE : this.formType(),
      settings: this.buildSettings(),
      events: this.formEvents(),
      enabled: this.formEnabled(),
    };
    const id = this.editingId();
    try {
      await (id == null
        ? firstValueFrom(this.http.post<NotificationConnection>('/api/notifications', body))
        : firstValueFrom(this.http.put<NotificationConnection>(`/api/notifications/${id}`, body)));
      this.closeEditor();
      await this.reloadAll();
      if (this.isRelay()) void this.loadPushStatus();
    } catch {
      // handled by global error interceptor
    } finally {
      this.saving.set(false);
    }
  }

  /** Full DTO required server-side; `settings` echoes the redacted GET value so the
   *  stored secret merges back in unchanged instead of being wiped. */
  async toggleEnabled(nc: NotificationConnection): Promise<void> {
    this.togglingId.set(nc.id);
    try {
      await firstValueFrom(
        this.http.put(`/api/notifications/${nc.id}`, {
          name: nc.name,
          type: nc.type,
          settings: nc.settings ?? {},
          events: nc.events,
          enabled: !nc.enabled,
        }),
      );
      await this.reloadAll();
    } catch {
      // handled by global error interceptor
    } finally {
      this.togglingId.set(null);
    }
  }

  async deleteRow(nc: NotificationConnection) {
    if (
      !(await this.confirmation.confirm({
        title: this.translate.instant('common.confirm'),
        message: this.translate.instant('settings.notifications.confirm_delete', { name: nc.name }),
        variant: 'danger',
      }))
    )
      return;
    try {
      await firstValueFrom(this.http.delete(`/api/notifications/${nc.id}`));
      await this.reloadAll();
    } catch (err: unknown) {
      const httpErr = err as { error?: { message?: string } };
      void this.confirmation.alert({
        title: this.translate.instant('common.error'),
        message: httpErr.error?.message ?? this.translate.instant('common.error'),
        variant: 'danger',
      });
    }
  }
}
