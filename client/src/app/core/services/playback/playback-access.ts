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

  async use(next: PlaybackSource): Promise<void> {
    if (next === this.current()) return;
    await this.stopAll();
    this.source.set(next);
  }

  async stopAll(): Promise<void> {
    await Promise.all(this.stops.map((stop) => stop()));
  }
}
