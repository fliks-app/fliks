import { HttpErrorResponse } from '@angular/common/http';
import { Injectable, computed, effect, inject, signal, untracked } from '@angular/core';
import { Capacitor } from '@capacitor/core';
import type { ConnectionStatus } from '@capacitor/network';
import { isUnreachable } from '../interceptors/error.interceptor';
import { ServerConfigService } from './server-config.service';

export type Reach = 'online' | 'no_network' | 'server_down';
/** `idle`: signed out. `answered`: HTTP answers but no stream is open. `silent`: no answer yet. */
export type ServerLink = 'idle' | 'live' | 'answered' | 'silent';
export type ServerRestart = 'restarting' | 'upgrading';

/** A Wi-Fi wake-up or a re-dial must not flash the offline signal. */
export const REACH_GRACE_MS = 5000;
const PROBE_TIMEOUT_MS = 10_000;

@Injectable({ providedIn: 'root' })
export class NetworkService {
  private readonly serverConfig = inject(ServerConfigService);
  private probing: Promise<boolean> | null = null;
  /** The OS link; wrong on a Wi-Fi without internet (Android), so a live stream outranks it. */
  readonly linkUp = signal(navigator.onLine);
  /** Fed by `SseService`. */
  readonly server = signal<ServerLink>('idle');
  /** Fed by `ServerBootService`. */
  readonly restarting = signal<ServerRestart | null>(null);
  /** No answer and no reason to expect one, for longer than the grace. */
  private readonly lost = signal(false);
  private graceTimer: ReturnType<typeof setTimeout> | null = null;

  readonly reach = computed<Reach>(() => {
    if (this.server() === 'live' || !(this.lost() || this.restarting())) return 'online';
    return this.linkUp() ? 'server_down' : 'no_network';
  });
  readonly away = computed(() => this.reach() !== 'online');
  /** Whether calling the server is worth it now: unlike `reach`, it drops with the link at once. */
  readonly isOnline = computed(
    () => this.reach() === 'online' && (this.linkUp() || this.server() === 'live' || this.server() === 'answered'),
  );
  /** Bumped when an API call dies without an answer: a VPN with no underlying link keeps `isOnline` true. */
  readonly connectivityDoubt = signal(0);

  /** The OS connection type on native ('cellular', 'wifi', ...), 'unknown' elsewhere. */
  readonly connectionType = signal('unknown');
  /** Bumped on each change of the OS link; the first native read is not one. */
  readonly linkChanges = signal(0);

  private ready: Promise<unknown> = Promise.resolve();

  /** The connection type once the first native read has landed. */
  async status(): Promise<string> {
    await this.ready;
    return this.connectionType();
  }

  /** A fresh dial gets the full grace period: what died in the background says nothing about the server. */
  restartGrace(): void {
    this.clearGrace();
    this.syncGrace();
  }

  private setLink(up: boolean, type = this.connectionType()): void {
    if (up === this.linkUp() && type === this.connectionType()) return;
    this.linkUp.set(up);
    this.connectionType.set(type);
    // An answer got before the change says nothing about now.
    if (this.server() === 'answered') this.server.set('silent');
    this.linkChanges.update((n) => n + 1);
  }

  private listenToDom(): void {
    window.addEventListener('online', () => this.setLink(true));
    window.addEventListener('offline', () => this.setLink(false));
  }

  private syncGrace(): void {
    const server = this.server();
    if (server === 'live' || server === 'answered' || (server === 'idle' && this.linkUp())) {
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

  /** Whether the server answers at all; callers share the request in flight. */
  serverAnswers(): Promise<boolean> {
    return (this.probing ??= this.probe().finally(() => (this.probing = null)));
  }

  /** Liveness reads neither disk nor database; `fetch` skips the interceptors, which raise the doubt. */
  private async probe(): Promise<boolean> {
    const abort = new AbortController();
    const timer = setTimeout(() => abort.abort(), PROBE_TIMEOUT_MS);
    try {
      const r = await fetch(this.serverConfig.resolveUrl('/api/system/liveness'), { cache: 'no-store', signal: abort.signal });
      // Only a 503 needs its body: the engine's own "still starting".
      const error = r.status === 503 ? await r.json().catch(() => null) : null;
      return !isUnreachable(new HttpErrorResponse({ status: r.status, error }));
    } catch {
      return false;
    } finally {
      clearTimeout(timer);
    }
  }

  reportDoubt(): void {
    this.connectivityDoubt.update((n) => n + 1);
  }

  constructor() {
    effect(() => {
      this.server();
      this.linkUp();
      untracked(() => this.syncGrace());
    });

    // WKWebView keeps `navigator.onLine` true with no route and never fires the DOM events, so native uses the OS reachability API (lazy import keeps it out of the web bundle).
    if (!Capacitor.isNativePlatform()) {
      this.listenToDom();
      return;
    }
    this.ready = import('@capacitor/network')
      .then(async ({ Network }) => {
        const first = await Network.getStatus();
        this.linkUp.set(first.connected);
        this.connectionType.set(first.connectionType);
        // `setLink` drops the unchanged status Android repeats every few seconds on some phones.
        void Network.addListener('networkStatusChange', (s: ConnectionStatus) => this.setLink(s.connected, s.connectionType));
      })
      // Plugin missing on this build: the DOM events are the only source.
      .catch(() => this.listenToDom());
  }
}
