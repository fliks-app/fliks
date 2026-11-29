import { Injectable, signal } from '@angular/core';
import { Capacitor } from '@capacitor/core';
import type { ConnectionStatus } from '@capacitor/network';

@Injectable({ providedIn: 'root' })
export class NetworkService {
  readonly isOnline = signal(navigator.onLine);
  /** Bumped when an API call dies without an answer or the OS reports a
   *  network change: a VPN with no underlying link keeps `isOnline` true. */
  readonly connectivityDoubt = signal(0);

  /** The OS connection type on native ('cellular', 'wifi', ...), 'unknown' elsewhere. */
  readonly connectionType = signal('unknown');

  private ready: Promise<unknown> = Promise.resolve();

  /** The connection type once the first native read has landed. */
  async status(): Promise<string> {
    await this.ready;
    return this.connectionType();
  }

  reportDoubt(): void {
    this.connectivityDoubt.update((n) => n + 1);
  }

  constructor() {
    window.addEventListener('online', () => this.isOnline.set(true));
    window.addEventListener('offline', () => this.isOnline.set(false));

    // WKWebView keeps `navigator.onLine` true with no route and never fires the DOM events, so native uses the OS reachability API (lazy import keeps it out of the web bundle).
    if (Capacitor.isNativePlatform()) {
      this.ready = import('@capacitor/network')
        .then(async ({ Network }) => {
          let last = '';
          const key = (s: ConnectionStatus) => `${s.connected}:${s.connectionType}`;
          const s = await Network.getStatus();
          last = key(s);
          this.isOnline.set(s.connected);
          this.connectionType.set(s.connectionType);
          // Android repeats an unchanged status on every link-property update, every few seconds on some phones.
          void Network.addListener('networkStatusChange', (s) => {
            if (key(s) === last) return;
            last = key(s);
            this.isOnline.set(s.connected);
            this.connectionType.set(s.connectionType);
            this.reportDoubt();
          });
        })
        .catch(() => {
          /* plugin missing on this build — DOM events stay the only source */
        });
    }
  }
}
