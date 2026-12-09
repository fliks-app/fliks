import { Injectable, inject } from '@angular/core';
import { Capacitor } from '@capacitor/core';
import { TranslateService } from '@ngx-translate/core';
import { firstValueFrom } from 'rxjs';
import { LocalNetwork } from '../plugins/local-network.plugin';
import { ToastService } from './toast.service';

/** A literal LAN address or a name that only resolves on one (`.local`, single label). */
export function isLocalNetworkHost(url: string): boolean {
  let host: string;
  try {
    host = new URL(url).hostname.toLowerCase();
  } catch {
    return false;
  }
  if (host.startsWith('[')) return /^\[(f[cd]|fe80)/.test(host);
  if (/^\d+\.\d+\.\d+\.\d+$/.test(host)) {
    const [a, b] = host.split('.').map(Number);
    return a === 10 || (a === 172 && b >= 16 && b <= 31) || (a === 192 && b === 168) || (a === 169 && b === 254);
  }
  return host.endsWith('.local') || (host !== 'localhost' && !host.includes('.'));
}

/** A refused connection that the missing permission can explain: it blocks the TCP connect until it times out. */
const looksBlocked = (err: unknown) => {
  const e = err as { status?: number; name?: string };
  return e?.status === 0 || e?.name === 'TimeoutError';
};

/** Asks Android 17 for the local network permission when the app is about to reach a LAN server; public servers are never prompted. */
@Injectable({ providedIn: 'root' })
export class LocalNetworkService {
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);
  private readonly enabled = Capacitor.getPlatform() === 'android';
  private pending: Promise<boolean> | null = null;

  /** Resolves true when the permission is held, after the system dialog if it can still show; false shows how to give it back. */
  ensure(): Promise<boolean> {
    if (!this.enabled) return Promise.resolve(true);
    return (this.pending ??= this.ask().catch(() => true).finally(() => (this.pending = null)));
  }

  /** Before the launch-time requests: only a LAN server needs the permission. */
  ensureFor(url: string): Promise<boolean> {
    return isLocalNetworkHost(url) ? this.ensure() : Promise.resolve(true);
  }

  /** Runs a request to `url`; a LAN address asks first, and a name that turns out to be on the LAN asks after its first failure. */
  async guard<T>(url: string, request: () => Promise<T>): Promise<T> {
    if (!this.enabled) return request();
    if (isLocalNetworkHost(url)) await this.ensure();
    try {
      return await request();
    } catch (err) {
      if (!looksBlocked(err) || (await LocalNetwork.status()).permission !== 'prompt' || !(await this.ensure())) throw err;
      return request();
    }
  }

  private async ask(): Promise<boolean> {
    let { permission } = await LocalNetwork.status();
    if (permission === 'prompt') permission = (await LocalNetwork.requestPermission()).permission;
    if (permission === 'granted') return true;
    void this.explainDenied();
    return false;
  }

  private async explainDenied(): Promise<void> {
    const [message, label] = await Promise.all(
      ['local_network.denied', 'local_network.open_settings'].map((key) => firstValueFrom(this.translate.get(key))),
    );
    this.toast.warning(message, 10_000, { label, run: () => void LocalNetwork.openSettings() });
  }
}
