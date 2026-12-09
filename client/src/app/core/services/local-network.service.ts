import { Injectable, inject, signal } from '@angular/core';
import { App } from '@capacitor/app';
import { Capacitor } from '@capacitor/core';
import { LocalNetwork } from '../plugins/local-network.plugin';
import { readPreference, removePreference, writePreference } from '../utils/preference-storage';

const WARNING_HIDDEN_KEY = 'fliks.localNetwork.warningHidden';

/** The OS refused the local network permission: the request was not sent. */
export class LocalNetworkDeniedError extends Error {
  constructor() {
    super('local network permission denied');
  }
}

/** Asks Android 17 for the local network permission when the app is about to reach a LAN address; never otherwise. */
@Injectable({ providedIn: 'root' })
export class LocalNetworkService {
  private readonly enabled = Capacitor.getPlatform() === 'android';
  private pending: Promise<boolean> | null = null;

  /** Android 17 permission held; always true elsewhere. */
  readonly granted = signal(true);
  /** Refused for good: only the app settings give it back. */
  readonly refused = signal(false);

  /** The user dismissed the cast access warning; persisted. */
  readonly warningHidden = signal(false);

  constructor() {
    if (!this.enabled) return;
    void readPreference(WARNING_HIDDEN_KEY).then((v) => this.warningHidden.set(v === '1'));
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
    if (!(await this.ensureFor(url))) throw new LocalNetworkDeniedError();
    return request();
  }

  hideWarning(): void {
    this.warningHidden.set(true);
    void writePreference(WARNING_HIDDEN_KEY, '1');
  }

  showWarning(): void {
    this.warningHidden.set(false);
    void removePreference(WARNING_HIDDEN_KEY);
  }

  openSettings(): Promise<void> {
    return LocalNetwork.openSettings();
  }

  private async ask(): Promise<boolean> {
    const { granted, blocked } = await LocalNetwork.requestPermission();
    this.granted.set(granted);
    this.refused.set(!granted && blocked);
    return granted;
  }
}
