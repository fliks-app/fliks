import { inject } from '@angular/core';
import { CanActivateFn, Router } from '@angular/router';
import { AuthService } from '../services/auth.service';
import { ServerConfigService } from '../services/server-config.service';
import { SessionStoreService } from '../services/session-store.service';

/** Sends a server with no account yet to the first-admin page. */
export const setupGuard: CanActivateFn = async () => {
  const auth = inject(AuthService);
  const router = inject(Router);
  // A server this device has signed into has an account: no request to open on, online or not.
  if (inject(SessionStoreService).forServer(inject(ServerConfigService).serverUrl()).length) return true;
  return (await auth.setupRequired()) ? router.createUrlTree(['/create-admin']) : true;
};
