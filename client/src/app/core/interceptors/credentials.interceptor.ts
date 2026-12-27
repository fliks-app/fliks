import {
  HttpErrorResponse,
  HttpEvent,
  HttpInterceptorFn,
  HttpRequest,
} from '@angular/common/http';
import { inject } from '@angular/core';
import { catchError, from, Observable, switchMap, throwError } from 'rxjs';
import { ServerConfigService } from '../services/server-config.service';
import { AuthService } from '../services/auth.service';

/** True for the API of the server the app is signed into: a relative `/api`
 *  path, or an absolute URL under the configured base. */
export function targetsActiveServer(url: string, base: string): boolean {
  if (!url.includes('/api')) return false;
  if (!/^https?:\/\//i.test(url)) return true;
  if (!base) return false;
  try {
    return new URL(url).origin === new URL(base).origin;
  } catch {
    return false;
  }
}

/** Web: sends cookies; native (Capacitor) and Smart TV: adds `Authorization: Bearer`, as `file://` bundles get no cross-origin cookies.
 * On 401, refreshes once (single-flight in AuthService) and replays the request; a token known to be expired is refreshed first. */
export const credentialsInterceptor: HttpInterceptorFn = (req, next) => {
  const serverConfig = inject(ServerConfigService);
  const auth = inject(AuthService);

  // Credentials go only to the active server: an absolute URL elsewhere is a typed host being probed.
  if (!targetsActiveServer(req.url, serverConfig.serverUrl())) return next(req);

  // The refresh endpoint takes only the body refreshToken, never the Bearer header or a retry; its 401 is terminal.
  const isRefreshCall = req.url.includes('/api/auth/refresh');
  if (isRefreshCall) {
    return serverConfig.isNative
      ? next(req)
      : next(req.clone({ withCredentials: true }));
  }

  const attach = (r: HttpRequest<unknown>): HttpRequest<unknown> => {
    if (serverConfig.isNative) {
      const token = auth.accessToken;
      return token
        ? r.clone({ setHeaders: { Authorization: `Bearer ${token}` } })
        : r;
    }
    return r.clone({ withCredentials: true });
  };

  const session = auth.sessionEpoch();
  // A dead session is already cleared (no refresh token left): bubble the 401. Otherwise the failure was transient, and a 401 would make callers drop a live session.
  const refused = (unauthorized: HttpErrorResponse) =>
    throwError(() =>
      auth.refreshToken
        ? new HttpErrorResponse({ status: 0, url: unauthorized.url ?? undefined, error: unauthorized })
        : unauthorized,
    );
  const renewThenSend = (unauthorized: HttpErrorResponse): Observable<HttpEvent<unknown>> =>
    from(auth.refreshAccessToken()).pipe(
      switchMap((refreshed) => {
        // Another account took over meanwhile: a replay would carry its credentials.
        if (!refreshed || auth.sessionEpoch() !== session) return refused(unauthorized);
        // attach() reads the fresh credentials live from auth.accessToken / the session cookie.
        return next(attach(req));
      }),
    );

  const send = () =>
    next(attach(req)).pipe(
      catchError((err: unknown) =>
        err instanceof HttpErrorResponse && err.status === 401 && auth.refreshToken
          ? renewThenSend(err)
          : throwError(() => err),
      ),
    );
  if (!auth.needsRenewal) return send();
  // Sent even when the refresh failed: the request has its own retries, and may need no token.
  return from(auth.refreshAccessToken()).pipe(
    switchMap(() =>
      auth.sessionEpoch() === session ? send() : refused(new HttpErrorResponse({ status: 401, url: req.url })),
    ),
  );
};
