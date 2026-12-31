import { Component, OnInit, inject, signal } from '@angular/core';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { ToggleFieldComponent } from '../../shared/components/forms/toggle-field/toggle-field';
import {
  UpdateUserBody,
  UsersApiService,
} from '../../core/services/api/users-api.service';
import { AuthService } from '../../core/services/auth.service';
import { ConfirmationService } from '../../core/services/confirmation.service';
import { StreamingApiService } from '../../core/services/api/streaming-api.service';
import { TranslatePluralPipe, translatePlural } from '../../core/pipes/translate-plural.pipe';
import { ToastService } from '../../core/services/toast.service';

/** What the account hides: spoilers, and the titles dismissed from the recommendations. */
@Component({
  selector: 'app-hidden-content',
  imports: [TranslatePipe, TranslatePluralPipe, ToggleFieldComponent],
  templateUrl: './hidden-content.html',
})
export class HiddenContentComponent implements OnInit {
  private readonly api = inject(UsersApiService);
  private readonly auth = inject(AuthService);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);

  private readonly streaming = inject(StreamingApiService);
  private readonly confirmation = inject(ConfirmationService);

  protected readonly dismissed = signal(0);
  protected readonly resetting = signal(false);
  readonly hideSpoilers = signal(false);
  readonly hideStills = signal(true);
  readonly hideOverviews = signal(true);
  readonly hideTitles = signal(true);

  constructor() {
    this.syncFromUser();
  }

  ngOnInit() {
    void this.streaming.countDismissedRecommendations().then(
      (res) => this.dismissed.set(res.count),
      () => undefined,
    );
  }

  protected async resetDismissed(): Promise<void> {
    const count = this.dismissed();
    const ok = await this.confirmation.confirm({
      title: this.translate.instant('account_settings.recommendations.confirm_title'),
      message: translatePlural(this.translate, 'account_settings.recommendations.confirm_body', count),
      confirmLabel: this.translate.instant('account_settings.recommendations.reset'),
    });
    if (!ok) return;
    this.resetting.set(true);
    try {
      const res = await this.streaming.resetDismissedRecommendations();
      this.toast.success(translatePlural(this.translate, 'account_settings.recommendations.reset_success', res.removed));
      this.dismissed.set(0);
    } catch {
      // The global interceptor reports it.
    } finally {
      this.resetting.set(false);
    }
  }

  /** (Re)seed the toggles from the auth user — also reverts a failed save. */
  private syncFromUser(): void {
    const u = this.auth.user();
    if (!u) return;
    this.hideSpoilers.set(u.hideSpoilers);
    this.hideStills.set(u.spoilerHideStills);
    this.hideOverviews.set(u.spoilerHideOverviews);
    this.hideTitles.set(u.spoilerHideTitles);
  }

  async onHideSpoilersChange(value: boolean): Promise<void> {
    this.hideSpoilers.set(value);
    await this.persist({ hideSpoilers: value });
  }

  async onHideStillsChange(value: boolean): Promise<void> {
    this.hideStills.set(value);
    await this.persist({ spoilerHideStills: value });
  }

  async onHideOverviewsChange(value: boolean): Promise<void> {
    this.hideOverviews.set(value);
    await this.persist({ spoilerHideOverviews: value });
  }

  async onHideTitlesChange(value: boolean): Promise<void> {
    this.hideTitles.set(value);
    await this.persist({ spoilerHideTitles: value });
  }

  private async persist(patch: UpdateUserBody): Promise<void> {
    const user = this.auth.user();
    if (!user) return;
    try {
      await this.api.update(user.id, patch);
      this.auth.patchUser(patch);
      this.toast.success(this.translate.instant('spoilers.saved'));
    } catch {
      // Revert the optimistic toggle — the server still holds the old value.
      this.syncFromUser();
    }
  }
}
