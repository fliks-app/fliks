import { Injectable, inject, signal } from '@angular/core';
import { App } from '@capacitor/app';
import { Capacitor } from '@capacitor/core';
import { TranslateService } from '@ngx-translate/core';
import { firstValueFrom } from 'rxjs';
import { LocalNetwork } from '../plugins/local-network.plugin';
import { splashHidden } from '../utils/splash';
import { DeviceService } from './device.service';
import { ToastService } from './toast.service';

/** The OS refused the local network permission: the request was not sent. */
export class LocalNetworkDeniedError extends Error {
  constructor() {
    super('local network permission denied');
  }
}

/** Asks Android 17 for the local network permission when the app is about to reach a LAN address; never otherwise. */
@Injectable({ providedIn: 'root' })
export class LocalNetworkService {
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);
  private readonly device = inject(DeviceService);
  private readonly enabled = Capacitor.getPlatform() === 'android';
  private pending: Promise<boolean> | null = null;
  private explained = false;

  /** Android 17 permission held; always true elsewhere. */
  readonly granted = signal(true);
  /** Refused for good: only the app settings give it back. */
  readonly refused = signal(false);

  constructor() {
    if (!this.enabled) return;
    void this.refresh();
    void App.addListener('resume', () => void this.refresh());
  }

  private async refresh(): Promise<void> {
    try {
      const { granted, blocked } = await LocalNetwork.checkPermission();
      this.granted.set(granted);
      this.refused.set(!granted && blocked);
    } catch { /* plugin missing: stays granted */ }
  }

  /** Resolves true when the permission is held, after the system dialog; false shows how to give it back. */
  ensure(): Promise<boolean> {
    if (!this.enabled) return Promise.resolve(true);
    return (this.pending ??= this.ask().catch(() => true).finally(() => (this.pending = null)));
  }

  /** The host is resolved natively: only an address on the LAN needs the permission. */
  async ensureFor(url: string): Promise<boolean> {
    if (!this.enabled) return true;
    try {
      const host = new URL(url).hostname.replace(/^\[|\]$/g, '');
      if (!(await LocalNetwork.needsPermission({ host })).needed) return true;
    } catch {
      return true;
    }
    return this.ensure();
  }

  /** Runs a request to `url` once the permission is settled; a refusal fails it at once. */
  async guard<T>(url: string, request: () => Promise<T>): Promise<T> {
    if (!this.enabled) return request();
    const explained = this.explained;
    if (!(await this.ensureFor(url))) {
      // An explicit action always answers; the first refusal was explained by the ask itself.
      if (explained) void this.explainDenied();
      throw new LocalNetworkDeniedError();
    }
    return request();
  }

  openSettings(): Promise<void> {
    return LocalNetwork.openSettings();
  }

  private async ask(): Promise<boolean> {
    const { granted, blocked } = await LocalNetwork.requestPermission();
    this.granted.set(granted);
    this.refused.set(!granted && blocked);
    if (granted) return true;
    if (!this.explained) {
      this.explained = true;
      void this.explainDenied();
    }
    return false;
  }

  /** Waits for the first page: the splash would hide the toast. */
  async explainDenied(): Promise<void> {
    const [message, label] = await Promise.all(
      ['local_network.denied', 'local_network.open_settings'].map((key) => firstValueFrom(this.translate.get(key))),
    );
    await splashHidden;
    if (this.device.isTv()) this.toast.notify({ title: 'Fliks', body: message, tv: true, actions: [] });
    else this.toast.warning(message, 10_000, { label, run: () => void this.openSettings() });
  }
}
