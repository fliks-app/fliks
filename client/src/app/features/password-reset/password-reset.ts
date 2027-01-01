import { HttpErrorResponse } from '@angular/common/http';
import { Component, computed, inject, signal } from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { FormsModule } from '@angular/forms';
import { ActivatedRoute, Router } from '@angular/router';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { DEFAULT_LOCALE } from '../../core/constants/app-locale';
import { extractMessage } from '../../core/interceptors/error.interceptor';
import { AuthService } from '../../core/services/auth.service';
import { ToastService } from '../../core/services/toast.service';

const MIN_PASSWORD = 8;

/** "Forgot password?": asks for a link or, opened from the mailed one (`#token=`), for the new password. */
@Component({
  selector: 'app-password-reset',
  imports: [FormsModule, TranslatePipe],
  templateUrl: './password-reset.html',
})
export class PasswordResetComponent {
  private readonly auth = inject(AuthService);
  private readonly router = inject(Router);
  private readonly translate = inject(TranslateService);
  private readonly toast = inject(ToastService);
  private readonly route = inject(ActivatedRoute);

  readonly token = signal('');
  readonly login = signal(this.route.snapshot.queryParamMap.get('login') ?? '');
  readonly password = signal('');
  readonly confirm = signal('');
  readonly sent = signal(false);
  readonly busy = signal(false);
  readonly error = signal('');
  readonly mismatch = computed(() => !!this.confirm() && this.password() !== this.confirm());
  readonly canSave = computed(
    () => !this.busy() && this.password().length >= MIN_PASSWORD && this.password() === this.confirm(),
  );

  constructor() {
    // The stream, not the snapshot: a link opened while this page shows reuses the component.
    this.route.fragment.pipe(takeUntilDestroyed()).subscribe((fragment) => {
      const token = new URLSearchParams(fragment ?? '').get('token');
      if (!token) return;
      this.token.set(token);
      this.sent.set(false);
      this.error.set('');
      // Out of the history entry: the link is a credential until it is used.
      void this.router.navigate([], { replaceUrl: true });
    });
  }

  request(): Promise<void> {
    return this.run(async () => {
      await this.auth.requestPasswordReset(this.login().trim(), this.translate.currentLang() ?? DEFAULT_LOCALE);
      this.sent.set(true);
    });
  }

  save(): Promise<void> {
    return this.run(async () => {
      await this.auth.confirmPasswordReset(this.token(), this.password());
      this.toast.success(this.translate.instant('password_reset.done'));
      this.back();
    });
  }

  back(): void {
    void this.router.navigate(['/login'], { replaceUrl: true });
  }

  private async run(action: () => Promise<void>): Promise<void> {
    if (this.busy()) return;
    this.busy.set(true);
    this.error.set('');
    try {
      await action();
    } catch (err) {
      this.error.set(extractMessage(err as HttpErrorResponse, this.translate));
    } finally {
      this.busy.set(false);
    }
  }
}
