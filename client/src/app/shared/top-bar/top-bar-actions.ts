import { Component, computed, inject, output } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { AppUpdateService } from '../../core/services/app-update.service';
import { DeviceService } from '../../core/services/device.service';
import { PlaybackDevice } from '../../core/services/playback-device.service';
import { PlaybackSession } from '../../core/services/playback/playback-session';
import { TvRemoteService } from '../../core/services/tv-remote.service';
import { ConnectionChipComponent } from '../connection-signal/connection-chip';
import { icons } from '../icons';
import { RemotePickerComponent } from '../remote-picker/remote-picker';
import { WatchQueueButtonComponent } from '../watch-queue/watch-queue-button';
import { TopBarButtonComponent } from './top-bar-button';

/** The buttons every top bar ends with: update, queue, TV remote, playback device. */
@Component({
  selector: 'app-top-bar-actions',
  imports: [TranslatePipe, LucideDynamicIcon, ConnectionChipComponent, RemotePickerComponent, TopBarButtonComponent, WatchQueueButtonComponent],
  templateUrl: './top-bar-actions.html',
  host: {
    class: 'flex items-center gap-1 md:gap-1.5',
    // A button's height, so the page does not shift when the first one appears.
    '[class.min-h-10]': '!device.isTv()',
  },
})
export class TopBarActionsComponent {
  readonly updateRequested = output<void>();

  protected readonly icons = icons;
  protected readonly device = inject(DeviceService);
  protected readonly appUpdate = inject(AppUpdateService);
  protected readonly tvRemote = inject(TvRemoteService);
  protected readonly session = inject(PlaybackSession);
  private readonly playingDevice = inject(PlaybackDevice);

  /** What plays on another device, when there is something to open; an idle device only offers the picker. */
  protected readonly chip = computed(() => {
    if (!this.session.playingAway()) return null;
    const title = this.session.kind() !== 'remote' ? this.session.nowPlaying()?.title : null;
    return title || this.playingDevice.name() || this.session.deviceName();
  });
  protected readonly pickerLabel = computed(() => (this.session.kind() === 'remote' ? (this.playingDevice.name() ?? '') : ''));
}
