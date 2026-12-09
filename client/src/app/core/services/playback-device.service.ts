import { Injectable, computed, inject } from '@angular/core';
import { TranslateService } from '@ngx-translate/core';
import { DeviceService } from './device.service';
import { PlaybackSession } from './playback/playback-session';
import { RemoteService } from './remote.service';
import { AirPlayService } from './airplay.service';
import { CastService } from './cast.service';
import { LocalNetworkService } from './local-network.service';
import { deviceIconFor, type DeviceIcon } from '../utils/device-icon';

/** Where the playback sounds: this device, or the Cast / remote device it is sent to or observed on. */
@Injectable({ providedIn: 'root' })
export class PlaybackDevice {
  private readonly session = inject(PlaybackSession);
  private readonly remote = inject(RemoteService);
  private readonly device = inject(DeviceService);
  private readonly translate = inject(TranslateService);
  private readonly cast = inject(CastService);
  private readonly airPlay = inject(AirPlayService);
  private readonly localNetwork = inject(LocalNetworkService);

  readonly elsewhere = computed(() => !this.session.isLocal() || this.session.observing());

  /** Null on this device. */
  readonly name = computed(() =>
    this.elsewhere() ? (this.session.deviceName() ?? this.translate.instant('session.another_device')) : null,
  );

  readonly icon = computed<DeviceIcon>(() => {
    // eslint-disable-next-line no-restricted-syntax -- 'tv' is the device class, not a media kind
    if (!this.elsewhere()) return this.device.isTv() ? 'tv' : this.device.isTouch() ? 'phone' : 'monitor';
    return this.session.kind() === 'cast' || this.remote.observedCast() ? 'cast' : deviceIconFor(this.remote.observedTarget()?.formFactor);
  });

  /** Audio or video goes to an AirPlay receiver. */
  readonly airPlayActive = computed(() => this.airPlay.routeActive() || this.airPlay.videoActive());

  /** The device button tints: playback sits on another device or an AirPlay receiver. */
  readonly connected = computed(() => this.elsewhere() || this.airPlayActive());

  /** The one visibility of every "play on another device" button: playback is elsewhere, or something there can be picked or unblocked.
   *  `delegate`: the host moves a running session, so a remote device it cannot take it to is no target. */
  canPick(delegate = true): boolean {
    return (
      !this.device.isTv() &&
      (this.connected() ||
        this.cast.isAvailable() ||
        (this.cast.discoveryBlocked() && !this.localNetwork.refused()) ||
        this.airPlay.available() ||
        this.remote.targets().some((t) => !delegate || this.session.canMoveTo('remote', t.targetId)))
    );
  }
}
