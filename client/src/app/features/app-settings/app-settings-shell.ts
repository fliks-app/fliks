import { Component, computed, inject } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import { SettingsDrawerComponent, type SettingsNavItem, type SettingsNavSection } from '../../shared/components/settings-drawer/settings-drawer';
import { icons } from '../../shared/icons';
import { SERVER_SINCE, ServerVersionService } from '../../core/services/server-version.service';
import { TvService } from '../../core/services/tv.service';
import { PushService } from '../../core/services/push.service';
import { environment } from '../../../environments/environment';

const item = (id: string, icon: SettingsNavItem['icon']): SettingsNavItem => ({
  id,
  route: `/settings/${id}`,
  labelKey: `app_settings.nav.${id}`,
  icon,
});

/** Every personal setting: what follows the account, then what stays on this device. */
@Component({
  selector: 'app-app-settings-shell',
  imports: [TranslatePipe, SettingsDrawerComponent],
  templateUrl: './app-settings-shell.html',
})
export class AppSettingsShellComponent {
  protected readonly icons = icons;

  private readonly tv = inject(TvService);
  private readonly push = inject(PushService);
  private readonly serverVersion = inject(ServerVersionService);
  readonly version = environment.version;

  protected readonly sections = computed<SettingsNavSection[]>(() => [
    {
      id: 'account',
      label: 'app_settings.section_account',
      items: [
        item('security', icons.Lock),
        item('privacy', icons.Users),
        item('hidden', icons.EyeOff),
        ...(this.push.serverSupported() ? [item('notifications', icons.Bell)] : []),
        item('services', icons.Link),
        ...(this.serverVersion.supports(SERVER_SINCE.shares) ? [{ id: 'shares', route: '/settings/shares', labelKey: 'share.mine_title', icon: icons.Share2 }] : []),
        ...(!this.tv.isTv() && this.serverVersion.supports(SERVER_SINCE.problems)
          ? [{ id: 'problems', route: '/settings/problems', labelKey: 'problems.title', icon: icons.TriangleAlert }]
          : []),
      ],
    },
    {
      id: 'device',
      label: 'app_settings.section_device',
      items: [
        item('home', icons.House),
        item('display', icons.Monitor),
        item('playback', icons.Play),
        item('tv', icons.MonitorSmartphone),
        ...(this.tv.isTv() ? [] : [item('downloads', icons.HardDrive)]),
        item('application', icons.Settings),
      ],
    },
  ]);
}
