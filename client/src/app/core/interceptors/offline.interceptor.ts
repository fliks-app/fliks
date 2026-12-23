import { HttpErrorResponse, HttpInterceptorFn } from '@angular/common/http';
import { inject } from '@angular/core';
import { throwError } from 'rxjs';
import { AuthService } from '../services/auth.service';
import { NetworkService } from '../services/network.service';
import { ServerConfigService } from '../services/server-config.service';
import { SessionStoreService } from '../services/session-store.service';
import { targetsActiveServer } from './credentials.interceptor';

/** Offline mode answers like a dead link, so the request cache serves what it has.
 *  Signing in stays possible: no session yet, and auth writes are the user's own action. */
export const offlineInterceptor: HttpInterceptorFn = (req, next) => {
  const network = inject(NetworkService);
  if (!network.offlineMode()) return next(req);
  const signingIn = req.method !== 'GET' && req.url.includes('/api/auth/');
  if (
    signingIn ||
    !(inject(SessionStoreService).active() || inject(AuthService).isAuthenticated()) ||
    !targetsActiveServer(req.url, inject(ServerConfigService).serverUrl())
  ) {
    return next(req);
  }
  return throwError(() => new HttpErrorResponse({ status: 0, statusText: 'Offline mode', url: req.urlWithParams }));
};
