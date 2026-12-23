import { Component, computed, inject, input, model } from '@angular/core';
import { Router, RouterLink } from '@angular/router';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { CountsApiService } from '../../core/services/api/counts-api.service';
import { AuthService } from '../../core/services/auth.service';
import { NetworkService } from '../../core/services/network.service';
import { ServerConfigService } from '../../core/services/server-config.service';
import { SERVER_SINCE, ServerVersionService } from '../../core/services/server-version.service';
import { TvService } from '../../core/services/tv.service';
import { ConfirmationService } from '../../core/services/confirmation.service';
import { DownloadCacheService } from '../../core/services/download-cache.service';
import { formatBytes } from '../../core/utils/format-bytes';
import { PopoverMenuComponent } from './popover-menu';
import { UserAvatarComponent } from './user-avatar/user-avatar';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../icons';

@Component({
  selector: 'app-user-menu',
  imports: [
    RouterLink, TranslatePipe,
    PopoverMenuComponent, UserAvatarComponent, LucideDynamicIcon],
  templateUrl: './user-menu.html',
})
export class UserMenuComponent {
  protected readonly icons = icons;

  /** Where the dropdown opens; the rail footer opens it upward. */
  readonly placement = input<'bottom-end' | 'top-start'>('bottom-end');
  /** A rail row (avatar in the icon column, the name as its label) in place of the round avatar button. */
  readonly row = input(false);
  readonly open = model(false);
  readonly auth = inject(AuthService);
  readonly tv = inject(TvService);
  protected readonly network = inject(NetworkService);
  private readonly counts = inject(CountsApiService);
  private readonly downloads = inject(DownloadCacheService);
  private readonly confirmation = inject(ConfirmationService);
  private readonly translate = inject(TranslateService);
  protected readonly systemAttention = this.counts.systemAttention;
  protected readonly openProblems = this.counts.openProblems;
  protected readonly showProblems = computed(
    () => !this.tv.isTv() && this.serverVersion.supports(SERVER_SINCE.problems),
  );
  private readonly router = inject(Router);
  private readonly serverConfig = inject(ServerConfigService);
  private readonly serverVersion = inject(ServerVersionService);
  /** Only a standalone bundle can point elsewhere: web is served by the very
   *  backend it talks to. */
  protected readonly canChangeServer = this.serverConfig.isNative;

  /** Leaves the account signed in on this device: the picker offers it back in
   *  one tap. `replaceUrl` so hardware back can't land on the shell we left. */
  protected async switchUser() {
    await this.auth.beginUserSwitch();
    void this.router.navigate(['/select-user'], { replaceUrl: true });
  }

  /** Sessions — this one included — are kept: /setup resumes whichever server
   *  the user picks. */
  protected changeServer() {
    void this.router.navigate(['/setup']);
  }

  protected closeOnItem(event: Event) {
    if ((event.target as HTMLElement | null)?.closest('a, button')) this.open.set(false);
  }

  protected async logout() {
    const downloads = this.downloads.tasks();
    if (downloads.length) {
      const size = formatBytes(downloads.reduce((n, t) => n + (t.sizeBytes ?? 0), 0));
      const ok = await this.confirmation.confirm({
        title: this.translate.instant('nav.logout_downloads_title'),
        message: this.translate.instant('nav.logout_downloads_message', { count: downloads.length, size }),
        confirmLabel: this.translate.instant('nav.logout'),
        variant: 'danger',
      });
      if (!ok) return;
    }
    await this.auth.logout();
  }
}
