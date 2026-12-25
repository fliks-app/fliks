import { HttpErrorResponse } from '@angular/common/http';
import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { Router } from '@angular/router';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { Subject, of } from 'rxjs';
import { describe, expect, it, vi } from 'vitest';
import { UsersApiService } from '../../core/services/api/users-api.service';
import { AuthService } from '../../core/services/auth.service';
import { BoxesApiService } from '../../core/services/api/boxes-api.service';
import { SseService } from '../../core/services/sse.service';
import { ToastService } from '../../core/services/toast.service';
import { PendingRequestsComponent } from './pending-requests';

const found = {
  pairingId: 'pid-1',
  deviceName: 'TV',
  systemName: 'tvOS 26',
  clientIp: '10.0.0.2',
  requestedAt: new Date().toISOString(),
};

function setup(admin = false, isAdmin = false) {
  const auth = {
    user: () => ({ id: 1, isAdmin }),
    hasPermission: () => admin,
    pairingPending: vi.fn(async () => []),
    pairingLookup: vi.fn(async () => found),
    pairingApprove: vi.fn(async () => undefined),
  };
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService({
        lang: 'en',
        loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } },
      }),
      { provide: AuthService, useValue: auth },
      { provide: BoxesApiService, useValue: { supported: async () => true } },
      {
        provide: UsersApiService,
        useValue: {
          list: async () => [
            { id: 1, username: 'me', enabled: true },
            { id: 2, username: 'other', enabled: true },
            { id: 3, username: 'off', enabled: false },
            { id: 4, username: 'root', enabled: true, isAdmin: true },
          ],
        },
      },
      { provide: SseService, useValue: { pairingEvents: new Subject() } },
      { provide: ToastService, useValue: { success: vi.fn(), error: vi.fn() } },
      { provide: Router, useValue: {} },
    ],
  });
  const fixture = TestBed.createComponent(PendingRequestsComponent);
  fixture.detectChanges();
  return { auth, cmp: fixture.componentInstance, toast: TestBed.inject(ToastService) };
}

describe('PendingRequestsComponent: code confirmation', () => {
  it('looks the code up, then approves the looked-up request', async () => {
    const { auth, cmp } = setup();
    cmp.code.set('123 456');
    await cmp.lookup(new Event('submit'));
    expect(auth.pairingLookup).toHaveBeenCalledWith('123 456');
    expect(auth.pairingApprove).not.toHaveBeenCalled();
    await cmp.approve();
    expect(auth.pairingApprove).toHaveBeenCalledWith('123 456', 'pid-1', undefined);
    expect(cmp.found()).toBeNull();
  });

  it('lets an administrator only sign the device in for another account', async () => {
    const { auth, cmp } = setup(true);
    await vi.waitFor(() => expect(cmp.accounts().map((u) => u.id)).toEqual([2]));
    cmp.code.set('123456');
    await cmp.lookup(new Event('submit'));
    cmp.forUser.set(2);
    await cmp.approve();
    expect(auth.pairingApprove).toHaveBeenCalledWith('123456', 'pid-1', 2);
  });

  it('offers an `isAdmin` account to another one only', async () => {
    const { cmp } = setup(true, true);
    await vi.waitFor(() => expect(cmp.accounts().map((u) => u.id)).toEqual([2, 4]));
  });

  it('offers no account to anyone else', async () => {
    const { cmp } = setup();
    await Promise.resolve();
    expect(cmp.accounts()).toEqual([]);
  });

  it('drops the confirmation when it is cancelled', async () => {
    const { cmp } = setup();
    cmp.code.set('123456');
    await cmp.lookup(new Event('submit'));
    cmp.cancelLookup();
    await cmp.approve();
    expect(cmp.found()).toBeNull();
  });

  it('names an expired request when the approve is refused as expired', async () => {
    const { auth, cmp, toast } = setup();
    auth.pairingApprove.mockRejectedValue(
      new HttpErrorResponse({ status: 400, error: { message: 'Pairing request expired' } }),
    );
    cmp.code.set('123456');
    await cmp.lookup(new Event('submit'));
    await cmp.approve();
    expect(toast.error).toHaveBeenCalledWith('pending_requests.expired');
  });
});
