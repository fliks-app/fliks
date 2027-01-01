import { Injectable, computed, inject, signal } from '@angular/core';
import { AccountSource } from './account-source';
import type { PlaybackSource } from './playback-source';

export type { PlaybackAllows, PlaybackMedia, PlaybackSource } from './playback-source';

/** The source the players read. Downloads and the account's background work inject {@link AccountSource}. */
@Injectable({ providedIn: 'root' })
export class PlaybackAccess {
  private readonly source = signal<PlaybackSource>(inject(AccountSource));
  readonly current = this.source.asReadonly();
  readonly allows = computed(() => this.current().allows());
  private readonly stops: (() => unknown)[] = [];

  /** A root player registers how to stop what it plays before the source changes. */
  beforeSwitch(stop: () => unknown): void {
    this.stops.push(stop);
  }

  private wanted = this.source();
  private switching: Promise<unknown> = Promise.resolve();

  /** Switches in turn, the last wanted source winning; resolves whether `next` is the one. */
  use(next: PlaybackSource): Promise<boolean> {
    this.wanted = next;
    const done = this.switching.then(async () => {
      if (this.wanted !== this.current()) {
        await this.stopAll();
        this.source.set(this.wanted);
      }
      return this.current() === next;
    });
    this.switching = done;
    return done;
  }

  /** A failed stop never blocks the others, nor the switch. */
  async stopAll(): Promise<void> {
    await Promise.allSettled(this.stops.map(async (stop) => stop()));
  }
}
