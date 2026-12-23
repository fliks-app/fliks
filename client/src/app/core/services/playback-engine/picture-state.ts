import { computed, signal } from '@angular/core';
import type { PlaybackEngine } from './playback-engine';

/** Whether an engine's picture is moving: its current load has rendered and it last said `playing`. */
export class PictureState {
  private readonly rendered = signal(false);
  /** Also set by an owner that sees the playhead move on an engine which never says `playing`. */
  readonly playing = signal(false);
  readonly advancing = computed(() => this.rendered() && this.playing());

  bind(engine: PlaybackEngine): void {
    this.forget();
    engine.on('loadStart', () => this.forget());
    engine.on('firstFrame', () => this.rendered.set(true));
    engine.on('stateChanged', ({ state }) => this.playing.set(state === 'playing'));
    engine.on('error', () => this.playing.set(false));
  }

  forget(): void {
    this.rendered.set(false);
    this.playing.set(false);
  }
}
