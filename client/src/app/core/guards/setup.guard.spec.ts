import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { UrlTree, provideRouter } from '@angular/router';
import { setupGuard } from './setup.guard';
import { AuthService } from '../services/auth.service';
import { ServerConfigService } from '../services/server-config.service';
import { SessionStoreService } from '../services/session-store.service';

async function run(required: boolean, sessions: unknown[] = []) {
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideRouter([]),
      { provide: AuthService, useValue: { setupRequired: async () => required } },
      { provide: ServerConfigService, useValue: { serverUrl: () => '' } },
      { provide: SessionStoreService, useValue: { forServer: () => sessions } },
    ],
  });
  return TestBed.runInInjectionContext(() => setupGuard({} as never, {} as never));
}

describe('setupGuard', () => {
  it('sends a server with no account to the first-admin page', async () => {
    const res = await run(true);
    expect(res instanceof UrlTree && res.toString()).toBe('/create-admin');
  });

  it('opens a server with a stored session without asking it', async () => {
    expect(await run(true, [{}])).toBe(true);
  });

  it('lets an installed server through', async () => {
    expect(await run(false)).toBe(true);
  });
});
