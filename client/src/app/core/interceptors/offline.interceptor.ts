import { HttpErrorResponse, HttpInterceptorFn } from '@angular/common/http';
import { inject } from '@angular/core';
import { throwError } from 'rxjs';
import { AuthService } from '../services/auth.service';
import { NetworkService } from '../services/network.service';
import { ServerConfigService } from '../services/server-config.service';
import { SessionStoreService } from '../services/session-store.service';
import { targetsActiveServer } from '../utils/targets-active-server';

/** The auth writes the user makes by hand; the app's own refresh and tokens wait. */
const BY_HAND = /\/api\/auth\/(login|logout|oidc\/(exchange|end-session|[^/]+\/start)|passkeys\/(login\/(start|exchange)|ceremony(\/finish)?))$/;

/** Offline mode answers like a dead link, so the request cache serves what it has. */
export const offlineInterceptor: HttpInterceptorFn = (req, next) => {
  const network = inject(NetworkService);
  if (!network.offlineMode()) return next(req);
  if (
    (req.method === 'POST' && BY_HAND.test(req.url)) ||
    !(inject(SessionStoreService).active() || inject(AuthService).isAuthenticated()) ||
    !targetsActiveServer(req.url, inject(ServerConfigService).serverUrl())
  ) {
    return next(req);
  }
  return throwError(() => new HttpErrorResponse({ status: 0, statusText: 'Offline mode', url: req.urlWithParams }));
};
