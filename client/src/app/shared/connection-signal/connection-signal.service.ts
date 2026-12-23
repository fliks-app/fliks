import { Injectable, computed, effect, inject, signal, untracked } from '@angular/core';
import { NetworkService, type Reach } from '../../core/services/network.service';
import { OfflinePlaybackSyncService } from '../../core/services/offline-playback-sync.service';

export const STRIP_MS = 4000;

/** What the app says about `reach`: a strip on each change, a chip while not online. */
@Injectable({ providedIn: 'root' })
export class ConnectionSignalService {
  private readonly network = inject(NetworkService);
  private readonly sync = inject(OfflinePlaybackSyncService);

  readonly strip = signal<'cause' | 'back' | null>(null);
  readonly sheetOpen = signal(false);
  readonly chip = computed(() => this.network.reach() !== 'online' && this.strip() !== 'cause');
  private readonly sentBefore = signal(0);
  /** Something queued on the device reached the server since it went away. */
  readonly synced = computed(() => this.sync.sentCount() > this.sentBefore());

  private announced: Reach = 'online';
  private timer: ReturnType<typeof setTimeout> | null = null;

  constructor() {
    effect(() => {
      const reach = this.network.reach();
      // A restarted grace reads online before the stream is back: not a return yet.
      if (reach === 'online' && this.network.stream() === 'down') return;
      untracked(() => this.announce(reach));
    });
  }

  private announce(reach: Reach): void {
    if (reach === this.announced) return;
    if (this.announced === 'online') this.sentBefore.set(this.sync.sentCount());
    this.announced = reach;
    this.strip.set(reach === 'online' ? 'back' : 'cause');
    if (reach === 'online') this.sheetOpen.set(false);
    if (this.timer) clearTimeout(this.timer);
    this.timer = setTimeout(() => this.strip.set(null), STRIP_MS);
  }
}

/** The cause in a few words, shared by the strip, the chip and the sheet. */
export const REACH_LABELS: Record<Exclude<Reach, 'online'>, string> = {
  no_network: 'connectivity.no_network',
  server_down: 'connectivity.server_unreachable',
  offline_mode: 'connectivity.offline_mode',
};
