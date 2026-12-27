import { computed, signal, untracked } from '@angular/core';
import { inIntroRange, inOutroRange } from '../../core/utils/player.utils';
import type { QueueItem } from '../../core/services/playback-queue.service';
import type { ControlsVisibilityService } from './controls/controls-visibility';
import type { EdlController } from './edl-controller';
import { PausableTimeout } from './pausable-timeout';

export interface CueHost {
  edl: EdlController;
  chrome: ControlsVisibilityService;
  preRollActive(): boolean;
  /** The item's first frame is up: before it, the playhead is not the item's yet. */
  videoStarted(): boolean;
  introMarker(): { startSeconds: number; endSeconds: number } | null;
  outroMarker(): { startSeconds: number; endSeconds: number } | null;
  currentTime(): number;
  upNext(): QueueItem | null;
  /** The next item starts on its own when the end card's countdown runs out. */
  autoplay(): boolean;
  /** `auto` when the countdown ran out. */
  playNext(auto: boolean): void;
  /** The viewer is on the controls bar or on the cue itself. */
  engaged(): boolean;
  hasEngine(): boolean;
  /** Move the playhead the way a user seek does. */
  seek(to: number): void;
}

/** The floating skip-intro, skip-ad and next-episode cues. The skip cue stays for its whole range;
 *  the end card counts down once per outro entry, frozen while the viewer is engaged with the controls. */
export class CueController {
  /** Lifetime of the end card, also the duration of its countdown in the controls. */
  readonly cueRevealMs = 10000;
  readonly nextEpisodeVisible = signal(false);
  /** The end card's countdown, null when it only retracts without playing anything. */
  readonly nextCountdownMs = computed(() => (this.host.autoplay() ? this.cueRevealMs : null));
  /** Identity of the cue on the button, so the pill unfolds again when it changes. */
  readonly skipCueKey = computed(() => {
    const c = this.host.edl.commercialCue();
    return c ? `ad:${c.fileId}:${c.index}` : 'intro';
  });
  /** True when the playhead is inside the detected intro. */
  readonly inIntroRange = computed(
    () =>
      this.host.videoStarted() &&
      !this.host.preRollActive() &&
      inIntroRange(this.host.introMarker(), this.host.currentTime()),
  );
  /** Skip ad cue, shown on the skip-intro button while a commercial is not auto-skipped. */
  readonly commercialCueVisible = computed(() => this.host.edl.commercialCue() !== null);
  /** True when the playhead is in the outro and something follows. */
  readonly showNextEpisodeButton = computed(
    () => inOutroRange(this.host.outroMarker(), this.host.currentTime()) && this.host.upNext() !== null,
  );

  private readonly nextEpisodeCue = new PausableTimeout(() => {
    this.nextEpisodeVisible.set(false);
    if (untracked(this.nextCountdownMs) !== null) this.host.playNext(true);
  });
  private nextEpisodeCueArmed = false;

  constructor(private readonly host: CueHost) {}

  /** Freezes the end card's countdown while the viewer is engaged, resumes it otherwise. */
  syncTimers(): void {
    if (this.host.engaged()) this.nextEpisodeCue.pause();
    else this.nextEpisodeCue.resume();
  }

  /** Reveals the end card once each time the playhead enters the outro. */
  syncNextEpisodeCue(): void {
    if (this.showNextEpisodeButton()) {
      if (this.nextEpisodeCueArmed) return;
      this.nextEpisodeCueArmed = true;
      this.nextEpisodeVisible.set(true);
      this.nextEpisodeCue.start(this.cueRevealMs);
      if (untracked(this.host.engaged)) this.nextEpisodeCue.pause();
    } else if (this.nextEpisodeCueArmed) {
      this.nextEpisodeCueArmed = false;
      this.cancelNext();
    }
  }

  /** Dismisses the end card for this outro without playing anything. */
  cancelNext(): void {
    this.nextEpisodeCue.cancel();
    this.nextEpisodeVisible.set(false);
  }

  /** Skip button click: the commercial when its cue is up, else the intro. */
  onSkipCue(): void {
    if (!this.commercialCueVisible()) return this.skipIntro();
    const t = this.host.edl.skipCommercial();
    if (t !== null) this.host.seek(t);
    this.host.chrome.resetHideTimer();
  }

  /** Seek to the end of the intro. */
  skipIntro(): void {
    const m = this.host.introMarker();
    if (!m || !this.host.hasEngine()) return;
    const t = this.host.edl.resolveSeek(m.endSeconds);
    if (t === null) return;
    this.host.seek(t);
    this.host.chrome.resetHideTimer();
  }

  cancelTimers(): void {
    this.nextEpisodeCue.cancel();
  }
}
