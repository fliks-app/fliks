import { Component, computed, inject } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import { SettingsDrawerComponent, type SettingsNavItem } from '../../shared/components/settings-drawer/settings-drawer';
import { PluginUiRegistryService } from '../../core/plugin-ui/plugin-ui-registry.service';
import { ImportsApiService } from '../../core/services/api/imports-api.service';
import { icons } from '../../shared/icons';

const item = (id: string, icon: SettingsNavItem['icon'], route = id): SettingsNavItem => ({
  id,
  route: `/account/${route}`,
  labelKey: `account_settings.nav.${id}`,
  icon,
});

@Component({
  selector: 'app-account-shell',
  imports: [TranslatePipe, SettingsDrawerComponent],
  templateUrl: './account-shell.html',
})
export class AccountShellComponent {
  protected readonly icons = icons;

  private readonly pluginUi = inject(PluginUiRegistryService);
  private readonly imports = inject(ImportsApiService);

  /** Connected accounts exist only while they have a card to show. */
  protected readonly sections = computed(() => [{
    id: 'account',
    items: [
      item('general', icons.SlidersHorizontal),
      item('password', icons.Lock),
      item('privacy', icons.Users),
      item('spoilers', icons.EyeOff),
      item('devices', icons.TabletSmartphone),
      item('email_devices', icons.Mail, 'email-devices'),
      ...(this.imports.letterboxdSupported() || this.pluginUi.contributionsFor('account.connections').length
        ? [item('connections', icons.Link)]
        : []),
    ],
  }]);
}
