import { HttpErrorResponse } from '@angular/common/http';
import { TestBed } from '@angular/core/testing';
import { describe, expect, it, vi } from 'vitest';
import { TranslateService } from '@ngx-translate/core';
import { PlayerStateService } from './player-state.service';
import type { PlaybackEngine, EngineState } from './playback-engine/playback-engine';

/** Records the handlers `bindEngine` registers so a test can fire them. */
function fakeEngine() {
  const handlers = new Map<string, ((data: unknown) => void)[]>();
  const engine = {
    volume: 1,
    muted: false,
    currentTime: 0,
    on: (event: string, handler: (data: unknown) => void) => {
      if (!handlers.has(event)) handlers.set(event, []);
      handlers.get(event)!.push(handler);
    },
  } as unknown as PlaybackEngine;
  const fire = (event: string, data: unknown) =>
    handlers.get(event)?.forEach((h) => h(data));
  return { engine, fire };
}

function setup() {
  TestBed.configureTestingModule({
    providers: [
      PlayerStateService,
      { provide: TranslateService, useValue: { instant: (k: string) => k } },
    ],
  });
  const service = TestBed.inject(PlayerStateService);
  const { engine, fire } = fakeEngine();
  service.bindEngine(engine);
  const state = (s: EngineState) => fire('stateChanged', { state: s });
  return { service, engine, state, fire };
}

/** The spinner as the player composes it from this service. */
const spins = (s: PlayerStateService) => s.buffering() || s.holding();

/**
 * The spinner hides the play button, so a buffering flag that cannot clear
 * strands the viewer: the only clear path needs a playhead that advances, and
 * a paused one never does.
 */
describe('PlayerStateService buffering latch', () => {
  it('shows the spinner for a stall during playback', () => {
    const { service, state } = setup();
    state('playing');
    state('buffering');
    expect(service.buffering()).toBe(true);
  });

  it('does not latch a stall reported after a pause', () => {
    const { service, state } = setup();
    state('playing');
    state('paused');
    // Engines keep filling their buffer while paused and report it.
    state('buffering');
    expect(service.paused()).toBe(true);
    expect(service.buffering()).toBe(false);
  });

  it('clears a latched spinner once the playhead advances', () => {
    const { service, state, fire } = setup();
    state('playing');
    state('buffering');
    fire('timeUpdate', { position: 1, duration: 100, buffered: 20 });
    expect(service.buffering()).toBe(false);
  });
});

describe('PlayerStateService at the end of an unfinished copy', () => {
  it('reads it as a stall, not as the end of the media', () => {
    const { service, state, fire } = setup();
    state('playing');
    service.setEarlyEndProbe(() => true);
    state('ended');
    fire('ended', undefined);
    expect([service.ended(), service.paused(), service.buffering()]).toEqual([false, false, true]);
  });

  it('shows a real end as paused: an engine may report `ended` alone', () => {
    const { service, state } = setup();
    state('playing');
    state('ended');
    expect(service.paused()).toBe(true);
  });
});

describe('PlayerStateService with a known media length', () => {
  it('never reports the part an engine sees as the whole', () => {
    const { service, fire } = setup();
    service.setMinDuration(600);
    fire('timeUpdate', { position: 1, duration: 90, buffered: 2 });
    expect(service.duration()).toBe(600);
    service.setMinDuration(0);
    fire('timeUpdate', { position: 1, duration: 90, buffered: 2 });
    expect(service.duration()).toBe(90);
  });
});

describe('PlayerStateService engine errors', () => {
  it('reads an engine error as buffering and leaves the card to the recovery', () => {
    const { service, state, fire } = setup();
    state('playing');
    fire('error', { source: 'media', code: 2, message: 'network' });
    state('error');
    expect(service.error()).toBeNull();
    expect(service.buffering()).toBe(true);
  });

  it('cards an engine error on demand with its own message key', () => {
    const { service } = setup();
    service.failWithEngineError({ code: -1, message: 'AVPlay failed', errorKey: 'player.playback_error' });
    expect(service.error()).toMatchObject({ source: 'engine', code: -1, message: 'AVPlay failed' });
  });
});

describe('PlayerStateService.failWith', () => {
  it('classifies a Shaka-shaped error and sets source/code/message', () => {
    const { service } = setup();
    const msg = service.failWith({ category: 4, code: 4032, message: 'nope' });
    expect(service.error()?.source).toBe('shaka');
    expect(service.error()?.code).toBe(4032);
    expect(service.error()?.message).toBe('nope');
    expect(msg).toBe('player.error_unsupported');
  });

  it('honors an explicit source override for a synthetic (non-exception) failure', () => {
    const { service } = setup();
    service.failWith(undefined, { source: 'session' });
    expect(service.error()?.source).toBe('session');
  });

  it("shows the server's reason for a failed playback-info request", () => {
    const { service } = setup();
    const msg = service.failWith(new HttpErrorResponse({ status: 404, error: { message: 'Invalid file path' } }));
    expect(msg).toBe('Invalid file path');
    expect(service.error()?.code).toBe(404);
  });
});

describe('PlayerStateService startup transport', () => {
  it('never exposes paused between ready and playing', () => {
    const { service, state } = setup();
    service.reset();
    state('paused');
    state('buffering');
    expect(service.paused()).toBe(true);
    expect(service.uiPaused()).toBe(false);
    state('playing');
    expect(service.uiPaused()).toBe(false);
  });

  it('shows play for a refused autoplay', () => {
    const { service, state } = setup();
    service.reset();
    state('paused');
    service.autoplayBlocked.set(true);
    expect(service.uiPaused()).toBe(true);
  });

  it('shows play for a pause after playback started', () => {
    const { service, state } = setup();
    service.reset();
    state('playing');
    state('paused');
    expect(service.uiPaused()).toBe(true);
  });

  it('stops counting the launch as in flight on an engine error event', () => {
    const { service, state, fire } = setup();
    service.reset();
    state('paused');
    fire('error', { source: 'engine', code: 1 });
    expect(service.startingPlayback()).toBe(false);
  });

  it('arms again for the next session', () => {
    const { service, state } = setup();
    state('playing');
    service.reset();
    state('paused');
    expect(service.uiPaused()).toBe(false);
  });
});

describe('PlayerStateService engine reload', () => {
  it('flags the reload until its last bracket closes', () => {
    const { service } = setup();
    const end1 = service.beginReload();
    const end2 = service.beginReload();
    expect(service.reloading()).toBe(true);
    end1();
    expect(service.reloading()).toBe(true);
    end2();
    expect(service.reloading()).toBe(false);
  });

  it('shows no spinner while the old stream plays behind a reload or a recovery', () => {
    const { service, state, fire } = setup();
    state('playing');
    fire('firstFrame', undefined);
    const end = service.beginReload();
    service.setRecovering(true);
    fire('timeUpdate', { position: 12, duration: 100, buffered: 20 });
    expect(spins(service)).toBe(false);
    end();
    expect(spins(service)).toBe(false);
  });

  it('keeps the viewer playing and the spinner on through the teardown', () => {
    const { service, state, fire } = setup();
    state('playing');
    fire('firstFrame', undefined);
    const end = service.beginReload();
    fire('loadStart', undefined);
    state('idle');
    state('paused');
    expect(service.paused()).toBe(false);
    expect(spins(service)).toBe(true);
    state('playing');
    expect(spins(service)).toBe(true);
    fire('firstFrame', undefined);
    expect(spins(service)).toBe(false);
    end();
  });

  it('keeps the spinner after the load ends until playback resumes', () => {
    const { service, state } = setup();
    state('playing');
    const end = service.beginReload();
    state('idle');
    end();
    expect(service.buffering()).toBe(true);
    state('buffering');
    expect(service.buffering()).toBe(true);
    state('playing');
    expect(service.buffering()).toBe(false);
  });

  it('keeps the spinner when the reloaded stream lands on its start position', () => {
    const { service, state, fire } = setup();
    state('playing');
    fire('timeUpdate', { position: 120, duration: 300, buffered: 130 });
    const end = service.beginReload();
    fire('timeUpdate', { position: 0, duration: 0, buffered: 0 });
    end();
    state('buffering');
    fire('timeUpdate', { position: 120, duration: 300, buffered: 120 });
    expect(service.buffering()).toBe(true);
    fire('timeUpdate', { position: 121, duration: 300, buffered: 126 });
    expect(service.buffering()).toBe(false);
  });

  it('lets playback clear the spinner after a reload left hanging is abandoned', () => {
    const { service, state, fire } = setup();
    state('playing');
    const hung = service.beginReload();
    service.reset();
    state('playing');
    state('buffering');
    fire('timeUpdate', { position: 1, duration: 100, buffered: 20 });
    expect(service.buffering()).toBe(false);
    hung();
    expect(service.reloading()).toBe(false);
    expect(service.buffering()).toBe(false);
  });

  it('shows no spinner after a reload of a paused viewer', () => {
    const { service, state } = setup();
    state('playing');
    state('paused');
    const end = service.beginReload();
    end();
    expect(service.paused()).toBe(true);
    expect(service.buffering()).toBe(false);
  });

  it('reports a pause again after the reload', () => {
    const { service, state } = setup();
    state('playing');
    service.beginReload()();
    state('paused');
    expect(service.paused()).toBe(true);
  });

  it('holds until the outermost of nested reloads ends', () => {
    const { service, state } = setup();
    state('playing');
    const outer = service.beginReload();
    const inner = service.beginReload();
    inner();
    state('paused');
    expect(service.paused()).toBe(false);
    outer();
  });
});

describe('PlayerStateService end of stream', () => {
  it('drops the end once playback resumes', () => {
    const { service, state, fire } = setup();
    fire('ended', undefined);
    expect(service.ended()).toBe(true);
    state('playing');
    expect(service.ended()).toBe(false);
  });
});

describe('PlayerStateService position', () => {
  it('reads the engine clock on the first frame, before any time update', () => {
    const { service, engine, fire } = setup();
    (engine as { currentTime: number }).currentTime = 600;
    fire('firstFrame', undefined);
    expect(service.currentTime()).toBe(600);
  });
});
