import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { signal } from '@angular/core';
import { CueController, type CueHost } from './cue-controller';
import type { QueueItem } from '../../core/services/playback-queue.service';

function setup(autoplay = true) {
  const time = signal(0);
  const engaged = signal(false);
  const videoStarted = signal(true);
  const playNext = vi.fn();
  const host = {
    edl: { commercialCue: signal(null) },
    chrome: { resetHideTimer: vi.fn() },
    preRollActive: () => false,
    videoStarted,
    introMarker: () => ({ startSeconds: 0, endSeconds: 70 }),
    outroMarker: () => ({ startSeconds: 1000, endSeconds: 1100 }),
    currentTime: time,
    upNext: () => ({ mediaId: 1, title: 'Next' }) as QueueItem,
    autoplay: () => autoplay,
    playNext,
    engaged,
    hasEngine: () => true,
    seek: vi.fn(),
  } as unknown as CueHost;
  const cues = new CueController(host);
  const enterOutro = () => {
    time.set(1010);
    cues.syncNextEpisodeCue();
  };
  return { cues, time, engaged, videoStarted, playNext, enterOutro };
}

describe('CueController', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it('keeps the skip cue for the whole intro', () => {
    const { cues, time } = setup();
    time.set(20);
    expect(cues.inIntroRange()).toBe(true);
    time.set(68);
    expect(cues.inIntroRange()).toBe(true);
    time.set(71);
    expect(cues.inIntroRange()).toBe(false);
  });

  it('shows no skip cue before the first frame of a resume past the intro', () => {
    const { cues, time, videoStarted } = setup();
    videoStarted.set(false);
    expect(cues.inIntroRange()).toBe(false);
    time.set(600);
    videoStarted.set(true);
    expect(cues.inIntroRange()).toBe(false);
  });

  it('plays the next item when the end card countdown runs out', () => {
    const { cues, playNext, enterOutro } = setup();
    enterOutro();
    expect(cues.nextEpisodeVisible()).toBe(true);
    vi.advanceTimersByTime(cues.cueRevealMs);
    expect(playNext).toHaveBeenCalledOnce();
    expect(cues.nextEpisodeVisible()).toBe(false);
  });

  it('holds the countdown while the viewer is engaged', () => {
    const { cues, engaged, playNext, enterOutro } = setup();
    enterOutro();
    engaged.set(true);
    cues.syncTimers();
    vi.advanceTimersByTime(cues.cueRevealMs * 2);
    expect(playNext).not.toHaveBeenCalled();
    engaged.set(false);
    cues.syncTimers();
    vi.advanceTimersByTime(cues.cueRevealMs);
    expect(playNext).toHaveBeenCalledOnce();
  });

  it('cancel dismisses the card for this outro', () => {
    const { cues, playNext, enterOutro } = setup();
    enterOutro();
    cues.cancelNext();
    cues.syncNextEpisodeCue();
    vi.advanceTimersByTime(cues.cueRevealMs);
    expect(cues.nextEpisodeVisible()).toBe(false);
    expect(playNext).not.toHaveBeenCalled();
  });

  it('only retracts the card when autoplay is off', () => {
    const { cues, playNext, enterOutro } = setup(false);
    enterOutro();
    expect(cues.nextCountdownMs()).toBeNull();
    vi.advanceTimersByTime(cues.cueRevealMs);
    expect(cues.nextEpisodeVisible()).toBe(false);
    expect(playNext).not.toHaveBeenCalled();
  });
});
