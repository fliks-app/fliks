import { HttpClient, HttpContext, HttpErrorResponse } from '@angular/common/http';
import { Injectable, inject } from '@angular/core';
import { SwUpdate } from '@angular/service-worker';
import { firstValueFrom } from 'rxjs';
import { isUnreachable, SKIP_ERROR_TOAST } from '../interceptors/error.interceptor';
import { IS_STANDALONE_BUNDLE, restartApp } from '../utils/standalone-bundle';
import { NetworkService, type ServerRestart } from './network.service';

const POLL_MS = 2000;

/** Blocks the app while the active server is down for a restart, then reloads it once the server answers. */
@Injectable({ providedIn: 'root' })
export class ServerBootService {
  private readonly http = inject(HttpClient);
  private readonly swUpdate = inject(SwUpdate, { optional: true });
  private readonly network = inject(NetworkService);
  private polling = false;
  private dismissed = false;

  /** `upgrading` sticks: a restart that turns into a migration keeps saying so. */
  waitAndReload(state: ServerRestart): void {
    if (this.dismissed) return;
    if (this.network.restarting() !== 'upgrading') this.network.restarting.set(state);
    if (this.polling) return;
    this.polling = true;
    void this.poll();
  }

  /** Leaves the app usable offline (downloads) until the server is back, then lets it reconnect in place. */
  dismiss(): void {
    this.dismissed = true;
    this.network.restarting.set(null);
  }

  private async poll(): Promise<void> {
    const context = new HttpContext().set(SKIP_ERROR_TOAST, true);
    for (;;) {
      await new Promise((resolve) => setTimeout(resolve, POLL_MS));
      try {
        // Public and cheap: answers once the app is published, signed in or not.
        await firstValueFrom(this.http.get('/api/auth/setup', { context }));
        break;
      } catch (err) {
        if (!(err instanceof HttpErrorResponse && isUnreachable(err))) break;
      }
    }
    // Without it the reload boots the cached build, then reloads again once the worker sees the new one.
    if (this.swUpdate?.isEnabled && navigator.serviceWorker.controller) await this.swUpdate.checkForUpdate().catch(() => false);
    if (this.dismissed) {
      this.polling = this.dismissed = false;
      return;
    }
    if (IS_STANDALONE_BUNDLE) restartApp();
    else location.reload();
  }
}
