import { Injectable, computed, effect, signal, untracked } from '@angular/core';
import { Capacitor } from '@capacitor/core';
import type { ConnectionStatus } from '@capacitor/network';
import { readFlag, writeFlag } from '../utils/local-flag';

export type Reach = 'online' | 'no_network' | 'server_down' | 'offline_mode';
/** `idle`: signed out, so no stream is expected. */
export type ServerStream = 'idle' | 'live' | 'down';
export type ServerRestart = 'restarting' | 'upgrading';

/** A Wi-Fi wake-up or a re-dial must not flash the offline signal. */
export const REACH_GRACE_MS = 5000;
const OFFLINE_MODE_KEY = 'fliks.offlineMode';

@Injectable({ providedIn: 'root' })
export class NetworkService {
  /** The OS link; wrong on a Wi-Fi without internet (Android), so a live stream outranks it. */
  readonly linkUp = signal(navigator.onLine);
  /** Fed by `SseService`. */
  readonly stream = signal<ServerStream>('idle');
  /** Fed by `ServerBootService`. */
  readonly restarting = signal<ServerRestart | null>(null);
  private readonly _offlineMode = signal(readFlag(OFFLINE_MODE_KEY, false));
  readonly offlineMode = this._offlineMode.asReadonly();
  /** No stream and no reason to expect one, for longer than the grace. */
  private readonly lost = signal(false);
  private graceTimer: ReturnType<typeof setTimeout> | null = null;

  readonly reach = computed<Reach>(() => {
    if (this.offlineMode()) return 'offline_mode';
    if (this.stream() === 'live' || !(this.lost() || this.restarting())) return 'online';
    return this.linkUp() ? 'server_down' : 'no_network';
  });
  /** Whether calling the server is worth it now: unlike `reach`, it drops with the link at once. */
  readonly isOnline = computed(() => this.reach() === 'online' && (this.linkUp() || this.stream() === 'live'));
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

  setOfflineMode(on: boolean): void {
    writeFlag(OFFLINE_MODE_KEY, on);
    this._offlineMode.set(on);
    if (!on) this.restartGrace();
  }

  /** A fresh dial gets the full grace period: what died in the background says nothing about the server. */
  restartGrace(): void {
    this.clearGrace();
    this.syncGrace();
  }

  private syncGrace(): void {
    const stream = this.stream();
    if (stream === 'live' || (stream === 'idle' && this.linkUp())) {
      this.clearGrace();
      return;
    }
    this.graceTimer ??= setTimeout(() => this.lost.set(true), REACH_GRACE_MS);
  }

  private clearGrace(): void {
    if (this.graceTimer) clearTimeout(this.graceTimer);
    this.graceTimer = null;
    this.lost.set(false);
  }

  reportDoubt(): void {
    this.connectivityDoubt.update((n) => n + 1);
  }

  constructor() {
    effect(() => {
      this.stream();
      this.linkUp();
      untracked(() => this.syncGrace());
    });
    window.addEventListener('online', () => this.linkUp.set(true));
    window.addEventListener('offline', () => this.linkUp.set(false));

    // WKWebView keeps `navigator.onLine` true with no route and never fires the DOM events, so native uses the OS reachability API (lazy import keeps it out of the web bundle).
    if (Capacitor.isNativePlatform()) {
      this.ready = import('@capacitor/network')
        .then(async ({ Network }) => {
          let last = '';
          const key = (s: ConnectionStatus) => `${s.connected}:${s.connectionType}`;
          const s = await Network.getStatus();
          last = key(s);
          this.linkUp.set(s.connected);
          this.connectionType.set(s.connectionType);
          // Android repeats an unchanged status on every link-property update, every few seconds on some phones.
          void Network.addListener('networkStatusChange', (s) => {
            if (key(s) === last) return;
            last = key(s);
            this.linkUp.set(s.connected);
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
