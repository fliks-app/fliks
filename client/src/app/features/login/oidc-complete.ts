import { Component, OnInit, inject } from '@angular/core';
import { ActivatedRoute, Router } from '@angular/router';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { AuthService } from '../../core/services/auth.service';
import { oidcErrorText } from '../../core/services/oidc';
import { ToastService } from '../../core/services/toast.service';

/** Landing page of the provider callback: `code` and `state` (or `error`) arrive in the fragment. */
@Component({
  selector: 'app-oidc-complete',
  imports: [TranslatePipe],
  templateUrl: './oidc-complete.html',
})
export class OidcCompleteComponent implements OnInit {
  private readonly auth = inject(AuthService);
  private readonly router = inject(Router);
  private readonly route = inject(ActivatedRoute);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);

  async ngOnInit(): Promise<void> {
    const { fragment, queryParamMap } = this.route.snapshot;
    const params = new URLSearchParams(fragment ?? '');
    const get = (k: string) => params.get(k) ?? queryParamMap.get(k);
    const [code, state, error] = [get('code'), get('state'), get('error')];

    const res =
      error || !code || !state
        ? await this.auth.oidcReturned({ error: error ?? 'expired' }, state ?? undefined)
        : await this.auth.oidcReturned({ code, state });

    // A passkey registration, like an SSO link, started from the account page.
    const toAccount = (p: typeof res.pending) => !!p && (p.link || p.kind === 'passkey-register');
    if (res.ok) {
      if (res.pending.kind === 'passkey-register') this.toast.success(this.translate.instant('passkey.added'));
      await this.router.navigate([toAccount(res.pending) ? '/settings/security' : this.auth.takeSignInReturn()], { replaceUrl: true });
      return;
    }
    // Back from the app to the provider's page and on to a spent state: the sign-in already worked.
    if (res.kind === 'expired' && !toAccount(res.pending) && this.auth.user()) {
      await this.router.navigate(['/'], { replaceUrl: true });
      return;
    }
    if (toAccount(res.pending)) {
      this.toast.error(oidcErrorText(this.translate, res.kind));
      await this.router.navigate(['/settings/security'], { replaceUrl: true });
      return;
    }
    await this.router.navigate(['/login'], {
      replaceUrl: true,
      queryParams: { autoLaunch: 0, ...(res.pending?.silent ? {} : { oidcError: res.kind }) },
    });
  }
}
