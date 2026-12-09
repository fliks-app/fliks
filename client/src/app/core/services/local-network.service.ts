import { Injectable, inject } from '@angular/core';
import { NavigationEnd, Router } from '@angular/router';
import { Capacitor } from '@capacitor/core';
import { TranslateService } from '@ngx-translate/core';
import { filter, firstValueFrom } from 'rxjs';
import { LocalNetwork } from '../plugins/local-network.plugin';
import { DeviceService } from './device.service';
import { ToastService } from './toast.service';

/** The OS refused the local network permission: the request was not sent. */
export class LocalNetworkDeniedError extends Error {
  constructor() {
    super('local network permission denied');
  }
}

const SPLASH_FADE_MS = 500;

/** Asks Android 17 for the local network permission when the app is about to reach a LAN address; never otherwise. */
@Injectable({ providedIn: 'root' })
export class LocalNetworkService {
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);
  private readonly router = inject(Router);
  private readonly device = inject(DeviceService);
  private readonly enabled = Capacitor.getPlatform() === 'android';
  private pending: Promise<boolean> | null = null;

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
    if (!(await this.ensureFor(url))) throw new LocalNetworkDeniedError();
    return request();
  }

  private async ask(): Promise<boolean> {
    if ((await LocalNetwork.requestPermission()).granted) return true;
    void this.explainDenied();
    return false;
  }

  /** Waits for the first page: the splash would hide the toast. */
  private async explainDenied(): Promise<void> {
    const [message, label] = await Promise.all(
      ['local_network.denied', 'local_network.open_settings'].map((key) => firstValueFrom(this.translate.get(key))),
    );
    if (!this.router.navigated) await firstValueFrom(this.router.events.pipe(filter((e) => e instanceof NavigationEnd)));
    await new Promise((resolve) => setTimeout(resolve, SPLASH_FADE_MS));
    if (this.device.isTv()) this.toast.notify({ title: 'Fliks', body: message, tv: true, actions: [] });
    else this.toast.warning(message, 10_000, { label, run: () => void LocalNetwork.openSettings() });
  }
}
