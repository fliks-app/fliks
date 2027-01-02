import { Injectable, computed, effect, inject, signal, untracked } from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { fromEvent } from 'rxjs';
import { NetworkService, type Reach } from '../../core/services/network.service';
import { OfflinePlaybackSyncService } from '../../core/services/offline-playback-sync.service';

export const STRIP_MS = 4000;

type Cause = Exclude<Reach, 'online'>;

/** What each cause says: strip, chip, sheet and the TV rail. */
export const CAUSES: Record<Cause, { title: string; hint: string }> = {
  no_network: { title: 'connectivity.no_network', hint: 'connectivity.hint.no_network' },
  server_down: { title: 'connectivity.server_unreachable', hint: 'connectivity.hint.server_down' },
};

/** What the app says about `reach`: a strip on each change, a chip while not online. */
@Injectable({ providedIn: 'root' })
export class ConnectionSignalService {
  private readonly network = inject(NetworkService);
  private readonly sync = inject(OfflinePlaybackSyncService);

  /** The cause last announced; null once the server is confirmed back. */
  private readonly cause = signal<Cause | null>(null);
  readonly copy = computed(() => {
    const cause = this.cause();
    return cause && CAUSES[cause];
  });
  readonly strip = signal(false);
  readonly sheetOpen = signal(false);
  readonly chip = computed(() => this.cause() !== null && !this.strip());
  private readonly sentBefore = signal(0);
  /** Something queued on the device reached the server since it went away. */
  readonly synced = computed(() => this.sync.sentCount() > this.sentBefore());

  private timer: ReturnType<typeof setTimeout> | null = null;
  private readonly hidden = signal(document.visibilityState === 'hidden');

  constructor() {
    fromEvent(document, 'visibilitychange').pipe(takeUntilDestroyed()).subscribe(() => {
      const hidden = document.visibilityState === 'hidden';
      // Before the effect reads it: a loss counted in the background is not one yet.
      if (!hidden) this.network.restartGrace();
      this.hidden.set(hidden);
    });
    effect(() => {
      const reach = this.network.reach();
      // A grace reads online before the server has answered: not a return yet.
      if (reach === 'online' && this.network.server() === 'silent') return;
      // The OS cuts a background app's network: that says nothing about the server.
      if (reach !== 'online' && this.hidden()) return;
      untracked(() => this.announce(reach === 'online' ? null : reach));
    });
  }

  private announce(cause: Cause | null): void {
    if (cause === this.cause()) return;
    if (this.cause() === null) this.sentBefore.set(this.sync.sentCount());
    this.cause.set(cause);
    this.strip.set(true);
    if (cause === null) this.sheetOpen.set(false);
    if (this.timer) clearTimeout(this.timer);
    this.timer = setTimeout(() => this.strip.set(false), STRIP_MS);
  }
}
