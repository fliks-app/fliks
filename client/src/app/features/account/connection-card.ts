import {
  Component,
  DestroyRef,
  ElementRef,
  Injector,
  OnInit,
  afterNextRender,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
} from '@angular/core';
import { DatePipe } from '@angular/common';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { TranslatePluralPipe } from '../../core/pipes/translate-plural.pipe';
import { qrDataUrl } from '../../core/utils/qr';
import type { AccountLinkConfigPage } from '@fliks/plugin-ui';
import { DeviceStart, LinkStatus, PluginLinksApiService } from '../../core/services/api/plugin-links-api.service';
import { ConfirmationService } from '../../core/services/confirmation.service';
import { ToastService } from '../../core/services/toast.service';
import { InputFieldComponent } from '../../shared/components/forms/input-field/input-field';
import { ToggleFieldComponent } from '../../shared/components/forms/toggle-field/toggle-field';

/** One `account.connections` contribution: connect with a device code or an API key, and disconnect. */
@Component({
  selector: 'app-connection-card',
  imports: [DatePipe, TranslatePipe, TranslatePluralPipe, InputFieldComponent, ToggleFieldComponent],
  templateUrl: './connection-card.html',
})
export class ConnectionCardComponent implements OnInit {
  private readonly api = inject(PluginLinksApiService);
  private readonly confirmation = inject(ConfirmationService);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);
  private readonly injector = inject(Injector);

  readonly pluginId = input.required<string>();
  readonly page = input.required<AccountLinkConfigPage>();
  readonly labelKey = input.required<string>();
  /** The core holds the user's consent for this plugin. */
  readonly consented = input.required<boolean>();
  readonly changed = output<void>();

  readonly status = signal<LinkStatus | null>(null);
  readonly device = signal<DeviceStart | null>(null);
  readonly entering = signal(false);
  readonly apiKey = signal('');
  readonly busy = signal(false);

  readonly connected = computed(() => !!this.status()?.linked && this.consented());
  readonly qr = computed(() => {
    const url = this.device()?.verificationUrl;
    if (!url) return '';
    return qrDataUrl(url);
  });

  private timer: ReturnType<typeof setTimeout> | undefined;
  private panelOpen = false;

  constructor() {
    inject(DestroyRef).onDestroy(() => this.stopPolling());
    // The focused button leaves with the panel: a remote must land on Cancel, then back on the action.
    effect(() => {
      const open = this.device() !== null || this.entering();
      if (open === this.panelOpen) return;
      this.panelOpen = open;
      afterNextRender(
        () => this.host.nativeElement.querySelector<HTMLElement>(open ? '[data-focus="cancel"]' : '[data-focus="action"]')?.focus(),
        { injector: this.injector },
      );
    });
  }

  ngOnInit(): void {
    void this.refresh();
  }

  private async refresh(): Promise<void> {
    try {
      this.status.set(await this.api.status(this.pluginId(), this.page()));
    } catch {
      // The interceptor surfaces the error; an unknown status reads as not connected.
      this.status.set({ linked: false });
    }
  }

  async connect(): Promise<void> {
    if (this.busy()) return;
    this.busy.set(true);
    try {
      if (this.status()?.linked) await this.confirm();
      else if (this.page().mode === 'apiKey') this.entering.set(true);
      else await this.startDevice();
    } catch {
      // Errors are surfaced by the global HTTP interceptor.
    } finally {
      this.busy.set(false);
    }
  }

  async submitKey(): Promise<void> {
    const apiKey = this.apiKey().trim();
    if (!apiKey || this.busy()) return;
    this.busy.set(true);
    try {
      const done = await this.api.start(this.pluginId(), this.page(), { apiKey });
      if (done.linked) {
        this.cancel();
        await this.confirm();
      }
    } catch {
      // Errors are surfaced by the global HTTP interceptor.
    } finally {
      this.busy.set(false);
    }
  }

  async setOption(key: string, on: boolean): Promise<void> {
    // Shown at once: the refresh only moves the switch back when the bound value changes.
    this.status.update((s) => s && { ...s, options: { ...s.options, [key]: on } });
    try {
      await this.api.setOption(this.pluginId(), this.page(), key, on);
    } catch {
      // Errors are surfaced by the global HTTP interceptor.
    } finally {
      await this.refresh();
    }
  }

  cancel(): void {
    this.stopPolling();
    this.device.set(null);
    this.entering.set(false);
    this.apiKey.set('');
  }

  async disconnect(): Promise<void> {
    const ok = await this.confirmation.confirm({
      title: this.translate.instant('account_links.disconnect_title'),
      message: this.translate.instant('account_links.disconnect_message', { name: this.translate.instant(this.labelKey()) }),
      confirmLabel: this.translate.instant('account_links.disconnect'),
      variant: 'danger',
    });
    if (!ok) return;
    this.busy.set(true);
    try {
      // The consent goes first: the sync stops even when the plugin cannot forget the account.
      await this.api.unlink(this.pluginId());
      await this.api.disconnect(this.pluginId(), this.page());
      this.toast.success(this.translate.instant('account_links.disconnected'));
    } catch {
      // Errors are surfaced by the global HTTP interceptor.
    } finally {
      await this.refresh();
      this.changed.emit();
      this.busy.set(false);
    }
  }

  private async startDevice(): Promise<void> {
    const start = await this.api.start(this.pluginId(), this.page());
    this.device.set(start);
    this.schedule(start.interval, Date.now() + start.expiresIn * 1000);
  }

  private schedule(seconds: number, deadline: number): void {
    this.timer = setTimeout(() => void this.tick(deadline), Math.max(1, seconds) * 1000);
  }

  private async tick(deadline: number): Promise<void> {
    const device = this.device();
    if (!device) return;
    if (Date.now() >= deadline) return this.fail('account_links.expired');
    try {
      const poll = await this.api.poll(this.pluginId(), this.page());
      if (this.device() !== device) return;
      if (poll.status === 'pending') return this.schedule(poll.interval ?? device.interval, deadline);
      if (poll.status === 'linked') {
        this.cancel();
        return await this.confirm();
      }
      this.fail(poll.status === 'denied' ? 'account_links.denied' : 'account_links.expired');
    } catch {
      // The interceptor surfaces the error; the code stays unusable once a poll failed.
      if (this.device() === device) this.cancel();
    }
  }

  private fail(key: string): void {
    this.cancel();
    this.toast.error(this.translate.instant(key));
  }

  private stopPolling(): void {
    clearTimeout(this.timer);
    this.timer = undefined;
  }

  /** The service holds the account: record the consent so the sync may start. */
  private async confirm(): Promise<void> {
    await this.api.link(this.pluginId());
    await this.refresh();
    this.changed.emit();
    this.toast.success(this.translate.instant('account_links.connected'));
  }
}
