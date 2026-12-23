import { TestBed } from '@angular/core/testing';
import { Router } from '@angular/router';
import { TranslateService } from '@ngx-translate/core';
import { describe, expect, it, vi } from 'vitest';
import { UserMenuComponent } from './user-menu';
import { AuthService } from '../../core/services/auth.service';
import { ConfirmationService } from '../../core/services/confirmation.service';
import { CountsApiService } from '../../core/services/api/counts-api.service';
import { DownloadCacheService } from '../../core/services/download-cache.service';
import { ServerConfigService } from '../../core/services/server-config.service';
import { ServerVersionService } from '../../core/services/server-version.service';
import { TvService } from '../../core/services/tv.service';

describe('UserMenuComponent sign-out', () => {
  it('asks before a sign-out that deletes downloads', async () => {
    const logout = vi.fn(async () => {});
    const confirm = vi.fn(async (_o: { message: string }) => false);
    TestBed.configureTestingModule({
      providers: [
        { provide: AuthService, useValue: { logout } },
        { provide: ConfirmationService, useValue: { confirm } },
        { provide: DownloadCacheService, useValue: { tasks: () => [{ sizeBytes: 1024 }, {}] } },
        { provide: TranslateService, useValue: { instant: (k: string, p?: object) => (p ? JSON.stringify(p) : k) } },
        { provide: CountsApiService, useValue: {} },
        { provide: ServerConfigService, useValue: {} },
        { provide: ServerVersionService, useValue: {} },
        { provide: TvService, useValue: {} },
        { provide: Router, useValue: {} },
      ],
    });
    const menu = TestBed.runInInjectionContext(() => new UserMenuComponent()) as unknown as { logout(): Promise<void> };
    await menu.logout();
    expect(JSON.parse(confirm.mock.calls[0][0].message)).toMatchObject({ count: 2 });
    expect(logout).not.toHaveBeenCalled();
    confirm.mockResolvedValue(true);
    await menu.logout();
    expect(logout).toHaveBeenCalledTimes(1);
  });
});
