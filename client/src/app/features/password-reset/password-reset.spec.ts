import { HttpErrorResponse } from '@angular/common/http';
import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { ActivatedRoute, Router, convertToParamMap } from '@angular/router';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { BehaviorSubject, of } from 'rxjs';
import { describe, expect, it, vi } from 'vitest';
import { AuthService } from '../../core/services/auth.service';
import { ToastService } from '../../core/services/toast.service';
import { PasswordResetComponent } from './password-reset';

function setup(fragment: string | null, query: Record<string, string> = {}) {
  const auth = {
    requestPasswordReset: vi.fn(async () => undefined),
    confirmPasswordReset: vi.fn(async () => undefined),
  };
  const fragments = new BehaviorSubject(fragment);
  const router = { navigate: vi.fn(async () => true) };
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService({
        lang: 'en',
        loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } },
      }),
      { provide: AuthService, useValue: auth },
      { provide: ToastService, useValue: { success: vi.fn() } },
      { provide: Router, useValue: router },
      { provide: ActivatedRoute, useValue: { fragment: fragments, snapshot: { queryParamMap: convertToParamMap(query) } } },
    ],
  });
  const fixture = TestBed.createComponent(PasswordResetComponent);
  fixture.detectChanges();
  return { auth, router, fragments, fixture, cmp: fixture.componentInstance, el: fixture.nativeElement as HTMLElement };
}

describe('PasswordResetComponent', () => {
  it('asks for a link for the username typed on the login page', async () => {
    const { auth, cmp, el, fixture } = setup(null, { login: 'ana' });
    await cmp.request();
    fixture.detectChanges();
    expect(auth.requestPasswordReset).toHaveBeenCalledWith('ana', 'en');
    expect(el.querySelector('[data-testid="reset-sent"]')).not.toBeNull();
  });

  it('takes the token out of the address, saves the password and goes to login', async () => {
    const { auth, router, cmp } = setup('token=abc');
    expect(router.navigate).toHaveBeenCalledWith([], { replaceUrl: true });
    cmp.password.set('new-password');
    cmp.confirm.set('new-passwor');
    expect(cmp.canSave()).toBe(false);
    cmp.confirm.set('new-password');
    expect(cmp.canSave()).toBe(true);
    await cmp.save();
    expect(auth.confirmPasswordReset).toHaveBeenCalledWith('abc', 'new-password');
    expect(router.navigate).toHaveBeenLastCalledWith(['/login'], { replaceUrl: true });
  });

  it('takes a link opened while the page already shows', async () => {
    const { cmp, fragments } = setup(null, { login: 'ana' });
    await cmp.request();
    fragments.next('token=abc');
    expect(cmp.token()).toBe('abc');
    expect(cmp.sent()).toBe(false);
  });

  it('offers a new link once the old one is refused', async () => {
    const { auth, cmp, el, fixture } = setup('token=abc');
    auth.confirmPasswordReset.mockRejectedValueOnce(
      new HttpErrorResponse({ status: 400, error: { message: 'This link has expired' } }),
    );
    await cmp.save();
    fixture.detectChanges();
    expect(el.textContent).toContain('This link has expired');
    (el.querySelector('[data-testid="reset-again"]') as HTMLButtonElement).click();
    fixture.detectChanges();
    expect(el.querySelector('#reset-login')).not.toBeNull();
  });
});
