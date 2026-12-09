import { Component, Signal, computed, inject, input, output, signal } from '@angular/core';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { RouterLink } from '@angular/router';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../icons';
import { AirPlayService } from '../../core/services/airplay.service';
import { CastService } from '../../core/services/cast.service';
import { CastPlaybackTarget } from '../../core/services/cast-playback-target';
import { RemoteService, RemoteTarget } from '../../core/services/remote.service';
import { sameTarget } from '../../core/services/remote-target-id';
import { ToastService } from '../../core/services/toast.service';
import { NowPlayingMetadataService, nowPlayingLine } from '../../core/services/playback/now-playing-metadata.service';
import { PlaybackSession } from '../../core/services/playback/playback-session';
import { SessionSyncService } from '../../core/services/session-sync.service';
import { PlaybackSurface } from '../../core/services/playback/playback-surface';
import { formatTime } from '../../core/utils/player.utils';
import { DeviceService } from '../../core/services/device.service';
import { deviceLabelText } from '../../core/utils/format-device-label';
import { PlaybackDevice } from '../../core/services/playback-device.service';
import { deviceIconFor, type DeviceIcon } from '../../core/utils/device-icon';
import { DeviceIconComponent } from '../device-chip/device-icon';

const LAST_USED_KEY = 'fliks.remote.lastUsedPickerRow';

export interface PickerRow {
  kind: 'local' | 'remote' | 'cast' | 'cast-web' | 'cast-access' | 'airplay';
  id: string;
  icon: DeviceIcon;
  label: string;
  /** Tells two tabs of one device apart; shown after the label so a long label never hides it. */
  tab?: string;
  subtitle: string | null;
  /** Casting to this row already: pressing it leaves the device instead. */
  connected?: boolean;
  /** Pressing it does nothing: the session already sits on this device. */
  disabled?: boolean;
}

/** The destination list (Cast devices + remote targets) without its surface: wrapped by `app-remote-picker` in the top bar, a dropdown/sheet in the player. */
@Component({
  selector: 'app-remote-picker-list',
  imports: [
    TranslatePipe,
    DeviceIconComponent,
    RouterLink, LucideDynamicIcon,
  ],
  styles: [':host { display: block; }'],
  templateUrl: './remote-picker-list.html',
})
export class RemotePickerListComponent {
  protected readonly icons = icons;

  /** Emit the pick instead of acting, so a host with a running session moves that playback itself; leaving a device is never delegated. */
  readonly delegate = input(false);
  readonly picked = output<PickerRow>();
  /** The main press of a device row moves the account session to it instead of selecting it. */
  readonly transferOnly = input(false);
  /** Shows the device playing now above the rows. */
  readonly card = input(false);

  protected readonly remote = inject(RemoteService);
  protected readonly castService = inject(CastService);
  private readonly airPlay = inject(AirPlayService);
  private readonly castTarget = inject(CastPlaybackTarget);
  protected readonly session = inject(PlaybackSession);
  protected readonly sync = inject(SessionSyncService);
  private readonly device = inject(DeviceService);
  private readonly surface = inject(PlaybackSurface);
  protected readonly playing = inject(PlaybackDevice);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);

  /** Whether the Cast backend lists devices itself; a browser has no enumeration API and delegates to the single `cast-web` row. */
  protected readonly enumerates = this.castService.enumerates;

  private readonly lastUsedId = signal<string | null>(this.readLastUsed());

  protected readonly castSearching = computed(
    () => this.enumerates && !this.castService.discoveryBlocked() && this.castService.isAvailable() && this.castService.castDevices().length === 0,
  );

  /** The account session another device plays, offered above the rows; null once this device owns it. */
  protected readonly followed = computed(() => {
    const s = this.sync.session();
    if (!s || this.sync.role() !== 'observer') return null;
    // The card shows a live session of its own device; a parked one is never a device's playback.
    const owner = this.remote.observedTargetId();
    const onCard = this.card() && !!this.playing.name() && this.session.kind() !== 'cast' && s.state !== 'parked' && !!owner && !!s.owner.targetId && sameTarget(s.owner.targetId, owner);
    if (this.surface.here() || onCard) return null;
    const reading = this.sync.isReading(s);
    const position = reading ? `${this.readPercent(s)}%` : formatTime(this.sync.positionNow(s));
    const track = this.sessionTrack();
    const album = s.item.kind === 'album';
    const sub = album ? track?.artist : s.item.subtitle;
    return {
      title: track?.title || (album ? (s.item.subtitle ?? s.item.title) : s.item.title),
      detail: sub ? `${sub} · ${position}` : position,
      line: this.sync.line(s),
    };
  });

  /** The parked or observed album session's track, whose item title is the album. */
  private readonly sessionTrack = inject(NowPlayingMetadataService).track(() => {
    const item = this.sync.session()?.item;
    return item?.kind === 'album' ? { mediaId: item.mediaId, episodeId: item.episodeId ?? undefined, itemId: item.id } : null;
  });

  /** What the selected output plays; a parked account session is never shown as it. */
  protected readonly cardTrack = computed(() => nowPlayingLine(this.session.nowPlaying()) || null);

  private readPercent(s: { positionSeconds: number; durationSeconds: number | null }): number {
    return Math.round(Math.min(1, s.positionSeconds / (s.durationSeconds || 1)) * 100);
  }

  /** This device's row; while it can take the account session back it shows as the primary button instead. */
  private readonly localRow = computed<PickerRow>(() => ({
    kind: 'local',
    id: 'local',
    icon: this.device.isTouch() ? 'phone' : 'monitor',
    label: this.translate.instant('remote.this_device'),
    subtitle: null,
    connected: this.session.isLocal() && !this.session.observing() && !this.resumable(),
    disabled: this.surface.here() && this.session.isLocal(),
  }));

  private readonly resumable = computed(() => this.sync.canPlayHere() && this.session.isLocal() && !this.surface.here());

  /** The label of the take-back button, under the device that plays. */
  protected readonly takeHere = computed(() => {
    const session = this.sync.session();
    if (!this.resumable() || !session) return null;
    return this.translate.instant(this.sync.isReading(session) ? 'session.open_here' : 'session.take_here') as string;
  });

  protected takeBack(): void {
    this.selectRow(this.localRow());
  }

  protected readonly pickerRows: Signal<PickerRow[]> = computed(() => {
    const rows: PickerRow[] = [];
    if (!this.takeHere()) rows.push(this.localRow());
    if (this.castService.discoveryBlocked()) {
      const off = this.castService.discoveryRefused();
      rows.push({
        kind: 'cast-access',
        id: 'cast-access',
        icon: 'cast',
        label: this.translate.instant(off ? 'remote.cast_access_off' : 'remote.cast_find'),
        subtitle: off ? this.translate.instant('remote.cast_access_off_hint') : null,
      });
    }
    if (!this.enumerates && this.castService.canRequestSession()) {
      const connected = this.castService.isConnected();
      rows.push({
        kind: 'cast-web',
        id: 'web-chromecast',
        icon: 'cast',
        label: this.translate.instant('remote.chromecast_row'),
        subtitle: connected ? this.translate.instant('remote.disconnect_row') : null,
        connected,
      });
    }
    for (const d of this.castService.castDevices()) {
      rows.push({
        kind: 'cast',
        id: d.id,
        icon: 'cast',
        label: d.name,
        // The device's own model name is what the row says until we are on it;
        // then the row's only remaining action is to leave, so it says that.
        subtitle: d.connected
          ? this.translate.instant('remote.disconnect_row')
          : (d.modelName ?? null),
        connected: d.connected,
      });
    }
    if (this.airPlay.available()) {
      const name = this.airPlay.deviceName();
      const active = this.airPlay.routeActive() || this.airPlay.videoActive();
      rows.push({
        kind: 'airplay',
        id: 'airplay',
        icon: 'airplay',
        label: this.translate.instant('remote.airplay_row'),
        subtitle: name ?? (active ? this.translate.instant('remote.airplay_connected') : null),
        connected: active,
      });
    }
    const selected = this.remote.selectedTargetId();
    const labels = this.remote.targets().map((t) => this.deviceLabel(t));
    this.remote.targets().forEach((t, i) => {
      const connected = t.targetId === selected;
      // Two tabs of one device read alike: the tab part of the id tells them apart.
      const tab = labels.filter((l) => l === labels[i]).length > 1 ? t.targetId.split('#')[1] : undefined;
      rows.push({
        kind: 'remote',
        id: t.targetId,
        icon: deviceIconFor(t.formFactor),
        label: labels[i],
        tab: tab?.slice(0, 4),
        subtitle: t.ownerUsername
            ? this.translate.instant('remote.owned_by', { username: t.ownerUsername })
            : null,
        connected,
      });
    });
    // AirPlay, then Cast devices, then remote targets, last-used first inside
    // each group. The sort is stable, so rows that tie keep discovery order.
    const last = this.lastUsedId();
    const group = (r: PickerRow) => (r.kind === 'local' ? -1 : r.kind === 'airplay' ? 0 : r.kind === 'remote' ? 2 : 1);
    const recent = (r: PickerRow) => (r.id === last ? 0 : 1);
    rows.sort((a, b) => group(a) - group(b) || recent(a) - recent(b));
    // A transfer list has nothing to do with a device it cannot transfer to, the session's owner included.
    const listed = this.transferOnly() ? rows.filter((r) => r.kind !== 'remote' || r.connected || this.canTransfer(r)) : rows;
    // The device card already names the connected device and carries the way out.
    if (!this.card() || !this.playing.name()) return listed;
    const casting = this.session.kind() === 'cast';
    return listed.filter((r) => (r.kind === 'remote' ? this.session.kind() === 'cast' || r.id !== this.remote.observedTarget()?.targetId : !(casting && r.connected && (r.kind === 'cast' || r.kind === 'cast-web'))));
  });

  /** Ends the Cast session the card shows. */
  protected leave(): void {
    this.castTarget.disconnect();
  }

  /** Lists are created eagerly with their host, open or not: only a passive read here. */
  constructor() {
    void this.read(false);
  }

  /** The user opened the picker: re-read both sources, which push no full listing, and scan for Cast devices. */
  browse(): void {
    void this.read(true);
  }

  private read(browse: boolean): void {
    void this.remote.refreshTargets();
    if (this.enumerates) void this.castService.getCastDevices({ browse });
  }

  /** Another device of the account can take the session over, unless it already plays it. */
  protected canTransfer(row: PickerRow): boolean {
    return row.kind === 'remote' && this.session.transfersTo(row.id);
  }

  protected pressable(row: PickerRow): boolean {
    if (row.disabled) return false;
    if (this.delegate() && row.kind === 'remote' && !row.connected && !this.session.canMoveTo('remote', row.id)) return false;
    return !(this.transferOnly() && row.kind === 'remote' && !this.canTransfer(row));
  }

  selectRow(row: PickerRow): void {
    if (row.kind === 'cast-access') {
      void this.castService.enableDiscovery();
      return;
    }
    // The system picker is also where AirPlay is left, so `connected` changes
    // nothing here.
    if (row.kind === 'airplay') {
      this.setLastUsed(row.id);
      if (this.delegate()) this.picked.emit(row);
      else this.airPlay.showPicker();
      return;
    }
    if (row.kind === 'local') {
      if (this.sync.canPlayHere() && this.session.isLocal()) void this.sync.playHere();
      else if (!row.connected) this.session.takeBack();
      return;
    }
    // Pressing the Cast device in use ends its session; the selected remote device has no way out here.
    if (row.connected) {
      if (row.kind !== 'remote') this.leave();
      return;
    }
    this.setLastUsed(row.id);
    if (this.delegate()) {
      this.picked.emit(row);
      return;
    }
    // The device that owns the account session is watched, not selected: the full player opens on it.
    const owned = this.sync.session();
    if (row.kind === 'remote' && owned && this.remote.watchable(row.id)) {
      if (this.surface.canOpen(owned)) this.surface.open(owned);
      return;
    }
    // The account session moves to the device with its queue, instead of a second device being selected.
    if (row.kind === 'remote' && this.canTransfer(row)) {
      void this.session.moveTo('remote', row.id);
      return;
    }
    if (row.kind === 'cast' || row.kind === 'cast-web') {
      // One destination at a time, the same rule `selectTarget` applies the
      // other way round.
      this.remote.selectTarget(null);
      // From this device a connect is a move: what plays here, else the account session, starts on the receiver.
      if (this.session.isLocal()) {
        void this.session.moveTo('cast', row.kind === 'cast' ? row.id : undefined);
        return;
      }
    }
    if (row.kind === 'cast') {
      void this.selectCastDevice(row.id);
    } else if (row.kind === 'cast-web') {
      this.castService.requestSession();
    } else {
      // The selection reads what the device already plays, if anything: the player of its family opens on it.
      this.remote.selectTarget(row.id);
      this.session.openPlayer();
    }
  }

  private async selectCastDevice(id: string): Promise<void> {
    try {
      await this.castService.selectCastDevice(id);
    } catch (err) {
      console.warn('[remote-picker] selectCastDevice failed', id, err);
      this.toast.error(this.translate.instant('remote.error_cast_select_failed'));
    }
  }

  deviceLabel(t: RemoteTarget): string {
    return deviceLabelText(this.translate, t.userAgent, t.systemName, t.deviceName) ?? t.targetId;
  }

  private readLastUsed(): string | null {
    try {
      return localStorage.getItem(LAST_USED_KEY);
    } catch {
      return null;
    }
  }

  private setLastUsed(id: string): void {
    this.lastUsedId.set(id);
    try {
      localStorage.setItem(LAST_USED_KEY, id);
    } catch { /* private mode / blocked storage: ordering just resets */ }
  }
}
