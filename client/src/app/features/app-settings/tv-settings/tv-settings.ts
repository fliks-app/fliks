import { Component, inject } from '@angular/core';
import { RouterLink } from '@angular/router';
import { TranslatePipe } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { DeviceService } from '../../../core/services/device.service';
import { icons } from '../../../shared/icons';
import { armPageSlide } from '../../../shared/utils/page-slide';
import { CastSettingsPageComponent } from '../../playback-settings/cast-settings/cast-settings';
import { RemoteSettingsPageComponent } from '../remote-settings/remote-settings';
import { SessionSyncSettingsComponent } from '../session-sync-settings/session-sync-settings';

/** What this device plays on or drives, and what may drive it. */
@Component({
  selector: 'app-tv-settings',
  imports: [RouterLink, TranslatePipe, LucideDynamicIcon, RemoteSettingsPageComponent, CastSettingsPageComponent, SessionSyncSettingsComponent],
  templateUrl: './tv-settings.html',
})
export class TvSettingsPageComponent {
  protected readonly icons = icons;
  protected readonly armPageSlide = armPageSlide;
  protected readonly device = inject(DeviceService);
}
