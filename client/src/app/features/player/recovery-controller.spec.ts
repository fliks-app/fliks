import { HttpErrorResponse } from '@angular/common/http';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { SEGMENT_WAIT_MS, SERVER_WAIT_TIMEOUT_MS } from '../../core/services/playback-engine/server-wait';
import { RecoveryController } from './recovery-controller';

function setup(overrides: Record<string, unknown> = {}) {
  const engine = {
    currentTime: 100,
    duration: 3600,
    waitingForData: false,
    serverHoldsRequests: true,
    loadTimeoutMs: SERVER_WAIT_TIMEOUT_MS,
    resetRecoveryGuard: vi.fn(),
    unload: vi.fn(async () => {}),
    retry: undefined as undefined | (() => Promise<boolean>),
  };
  let online = true;
  let away = false;
  let carded = false;
  const host: any = {
    playhead: () => engine,
    isDestroyed: () => false,
    isCasting: () => false,
    isOnline: () => online,
    isNetworkAway: () => away,
    hasMedia: () => true,
    isPaused: () => false,
    isHidden: () => false,
    isAdvancing: () => false,
    isLoading: () => false,
    reloadInFlight: () => false,
    resumePosition: () => 100,
    setRecovering: vi.fn(),
    hasError: () => carded,
    showFailure: vi.fn(() => (carded = true)),
    tryFallback: vi.fn(() => false),
    abandonReload: vi.fn(),
    reloadSession: vi.fn(async (): Promise<'done' | 'superseded'> => 'done'),
    warmSession: vi.fn(async () => {}),
    beat: vi.fn(async () => {}),
    dropStall: vi.fn(() => null),
    closeStall: vi.fn(() => false),
    reportRecovery: vi.fn(),
    graceAfterReload: vi.fn(),
    ...overrides,
  };
  const ctl = new RecoveryController(host);
  return { ctl, host, engine, setOnline: (v: boolean) => (online = v), setAway: (v: boolean) => (away = v) };
}

async function flush(times = 20) {
  for (let i = 0; i < times; i++) await Promise.resolve();
}

describe('RecoveryController', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it('a clock gap warms the session and beats, without a reload', async () => {
    const { ctl, host } = setup();
    ctl.armClock();
    vi.advanceTimersByTime(10 * 60_000);
    ctl.tickClockWatch();
    await flush();
    expect(host.warmSession).toHaveBeenCalledTimes(1);
    expect(host.beat).toHaveBeenCalledTimes(1);
    expect(host.reloadSession).not.toHaveBeenCalled();
  });

  it('the frozen interval does not read as a stalled playhead', async () => {
    const { ctl, host } = setup();
    ctl.resetStallWatchdog();
    ctl.armClock();
    vi.advanceTimersByTime(60_000);
    ctl.tickClockWatch();
    ctl.checkStall();
    await flush();
    expect(host.reloadSession).not.toHaveBeenCalled();
  });

  it('a playhead frozen past the timeout reloads the session at the resume position', async () => {
    const { ctl, host } = setup();
    ctl.resetStallWatchdog();
    vi.advanceTimersByTime(16_000);
    ctl.checkStall();
    await flush();
    expect(host.reloadSession).toHaveBeenCalledWith(100);
    expect(host.reportRecovery).toHaveBeenCalledWith(100, expect.objectContaining({ reason: 'stall' }), undefined);
  });

  it('a starved playhead waits past the server\'s own segment wait', async () => {
    const { ctl, host, engine } = setup();
    engine.waitingForData = true;
    ctl.resetStallWatchdog();
    vi.advanceTimersByTime(SEGMENT_WAIT_MS + 1_000);
    ctl.checkStall();
    await flush();
    expect(host.reloadSession).not.toHaveBeenCalled();
    vi.advanceTimersByTime(SERVER_WAIT_TIMEOUT_MS - SEGMENT_WAIT_MS);
    ctl.checkStall();
    await flush();
    expect(host.reloadSession).toHaveBeenCalledWith(100);
  });

  it('a starved playhead keeps the short window while the server is unreachable', async () => {
    const { ctl, host, engine, setOnline } = setup();
    engine.waitingForData = true;
    setOnline(false);
    ctl.resetStallWatchdog();
    vi.advanceTimersByTime(16_000);
    ctl.checkStall();
    expect(host.setRecovering).toHaveBeenCalledWith(true);
  });

  it.each(['video_conversion_off', 'livetv_conversion_off'])('does not retry a %s refusal', async (code) => {
    const reloadSession = vi.fn(async () => {
      throw new HttpErrorResponse({ status: 409, error: { code } });
    });
    const { ctl, host } = setup({ reloadSession });
    await ctl.recoverFromLostSession();
    await flush();
    expect(host.showFailure).toHaveBeenCalledTimes(1);
    expect(reloadSession).toHaveBeenCalledTimes(1);
  });

  it.each([
    ['reloads at once when the server gives no answer', false, 1],
    ['keeps waiting while the server answers', true, 0],
  ])('a starved playhead %s', async (_, answers, reloads) => {
    const serverAnswers = vi.fn(async () => answers);
    const { ctl, host, engine } = setup({ serverAnswers });
    engine.waitingForData = true;
    ctl.resetStallWatchdog();
    vi.advanceTimersByTime(16_000);
    ctl.checkStall();
    await flush();
    ctl.checkStall();
    await flush();
    expect(serverAnswers).toHaveBeenCalledTimes(1);
    expect(host.reloadSession).toHaveBeenCalledTimes(reloads);
  });

  it('a live playhead keeps the short window, starved or not', async () => {
    const serverAnswers = vi.fn(async () => true);
    const { ctl, host, engine } = setup({ serverAnswers });
    Object.assign(engine, { waitingForData: true, serverHoldsRequests: false });
    ctl.resetStallWatchdog();
    vi.advanceTimersByTime(16_000);
    ctl.checkStall();
    await flush();
    expect(host.reloadSession).toHaveBeenCalledTimes(1);
    expect(serverAnswers).not.toHaveBeenCalled();
  });

  it('a reload that never lands ends on the card with no host tick', async () => {
    const { ctl, host } = setup({ reloadSession: vi.fn(() => new Promise<never>(() => {})) });
    void ctl.recoverFromLostSession('other');
    await vi.advanceTimersByTimeAsync(SERVER_WAIT_TIMEOUT_MS + 16_000);
    expect(host.showFailure).toHaveBeenCalledTimes(1);
  });

  it('gives up after three failed attempts and unloads the engine behind the error card', async () => {
    const { ctl, host, engine } = setup({ reloadSession: vi.fn(async () => { throw new Error('gone'); }) });
    await ctl.recoverFromLostSession('stall');
    await vi.advanceTimersByTimeAsync(2_000);
    await vi.advanceTimersByTimeAsync(4_000);
    expect(host.reloadSession).toHaveBeenCalledTimes(3);
    expect(engine.unload).toHaveBeenCalled();
    expect(host.showFailure).toHaveBeenCalledExactlyOnceWith({ thrown: new Error('gone') });
  });

  it('a superseded reload spends no attempt and reports nothing; a later recovery still gets three', async () => {
    const reloadSession = vi.fn(async (): Promise<'done' | 'superseded'> => 'superseded');
    const { ctl, host, engine } = setup({ reloadSession });
    for (let i = 0; i < 5; i++) await ctl.recoverFromLostSession('stall');
    expect(reloadSession).toHaveBeenCalledTimes(5);
    expect(host.reportRecovery).not.toHaveBeenCalled();
    expect(host.setRecovering).toHaveBeenLastCalledWith(false);
    expect(host.showFailure).not.toHaveBeenCalled();
    ctl.checkStall();
    expect(host.showFailure).not.toHaveBeenCalled();

    reloadSession.mockImplementation(async () => { throw new Error('gone'); });
    await ctl.recoverFromLostSession('stall');
    await vi.advanceTimersByTimeAsync(2_000);
    await vi.advanceTimersByTimeAsync(4_000);
    expect(reloadSession).toHaveBeenCalledTimes(8);
    expect(engine.unload).toHaveBeenCalled();
    expect(host.showFailure).toHaveBeenCalledExactlyOnceWith({ thrown: new Error('gone') });
  });

  it('a session lost while paused reports no wait', async () => {
    const { ctl, host } = setup({ isPaused: () => true });
    vi.advanceTimersByTime(40_000);
    await ctl.recoverFromLostSession('session_lost', Date.now() - 30_000);
    expect(host.reportRecovery).toHaveBeenCalledWith(100, { reason: 'session_lost', durationMs: 0 }, undefined);
  });

  it('a session lost within a heartbeat of resuming reports no wait', async () => {
    let paused = true;
    const { ctl, host } = setup({ isPaused: () => paused });
    ctl.armClock();
    vi.advanceTimersByTime(1_000);
    ctl.tickClockWatch();
    paused = false;
    vi.advanceTimersByTime(3_000);
    await ctl.recoverFromLostSession('session_expired');
    expect(host.reportRecovery).toHaveBeenLastCalledWith(100, { reason: 'session_expired', durationMs: 0 }, undefined);
  });

  it('a wake clamps the wait to the time since the wake', async () => {
    const { ctl, host } = setup();
    ctl.armClock();
    vi.advanceTimersByTime(10 * 60_000);
    ctl.tickClockWatch();
    await flush();
    vi.advanceTimersByTime(4_000);
    await ctl.recoverFromLostSession('session_lost', Date.now() - 10 * 60_000);
    expect(host.reportRecovery).toHaveBeenCalledWith(100, { reason: 'session_lost', durationMs: 4_000 }, undefined);
  });

  it('with the card up, nothing retries any more', async () => {
    const { ctl, host } = setup({ reloadSession: vi.fn(async () => { throw new Error('gone'); }) });
    await ctl.recoverFromLostSession('stall');
    await vi.advanceTimersByTimeAsync(6_000);
    host.reloadSession.mockClear();
    await ctl.recoverFromLostSession('session_lost');
    ctl.onEngineError({ code: 2, message: 'network', source: 'media' });
    ctl.resetStallWatchdog();
    vi.advanceTimersByTime(60_000);
    ctl.checkStall();
    ctl.markResumeDue();
    ctl.tickClockWatch();
    await flush();
    expect(host.reloadSession).not.toHaveBeenCalled();
    expect(host.beat).not.toHaveBeenCalled();
    expect(host.showFailure).toHaveBeenCalledTimes(1);
  });

  it('a network error from the engine retries before any card', async () => {
    const { ctl, host } = setup();
    ctl.onEngineError({ code: 2, message: 'network', source: 'media' });
    await flush();
    expect(host.reloadSession).toHaveBeenCalledWith(100);
    expect(host.showFailure).not.toHaveBeenCalled();
    expect(host.reportRecovery).toHaveBeenCalledWith(100, expect.anything(), { code: 2, message: 'network', category: 'media' });
  });

  it('an undecodable copy goes to the fallback, and to the card only when none is left', async () => {
    const decode = { code: 3, message: 'decode', source: 'media' as const };
    const withFallback = setup({ tryFallback: vi.fn(() => true) });
    withFallback.ctl.onEngineError(decode);
    await flush();
    expect(withFallback.host.showFailure).not.toHaveBeenCalled();
    expect(withFallback.host.reloadSession).not.toHaveBeenCalled();

    const { ctl, host } = setup();
    ctl.onEngineError(decode);
    await flush();
    expect(host.reloadSession).not.toHaveBeenCalled();
    expect(host.showFailure).toHaveBeenCalledExactlyOnceWith({ engine: decode });
  });

  it('an engine error during a reload is left to that reload; the card shows it once retries run out', async () => {
    let fail!: (e: Error) => void;
    const { ctl, host } = setup({
      reloadSession: vi.fn(() => new Promise<void>((_, reject) => (fail = reject))),
    });
    void ctl.recoverFromLostSession('stall');
    await flush();
    const e = { code: 2, message: 'network', source: 'media' as const };
    ctl.onEngineError(e);
    expect(host.reloadSession).toHaveBeenCalledTimes(1);
    fail(new Error('load failed'));
    await flush();
    expect(host.showFailure).not.toHaveBeenCalled();
  });

  it('ignores an error the engine reports as recoverable', async () => {
    const { ctl, host } = setup();
    ctl.onEngineError({ code: 1001, message: 'blip', source: 'shaka', category: 1, severity: 1 });
    await flush();
    expect(host.reloadSession).not.toHaveBeenCalled();
    expect(host.showFailure).not.toHaveBeenCalled();
  });

  it('a reload that never plays ends on the error card at the deadline; its late settle is dropped', async () => {
    let settle!: () => void;
    const { ctl, host, engine } = setup({
      reloadSession: vi.fn(() => new Promise<void>((r) => (settle = r))),
    });
    void ctl.recoverFromLostSession('stall');
    await flush();
    vi.advanceTimersByTime(SERVER_WAIT_TIMEOUT_MS + 14_000);
    ctl.checkStall();
    expect(host.showFailure).not.toHaveBeenCalled();

    vi.advanceTimersByTime(1_000);
    ctl.checkStall();
    expect(engine.unload).toHaveBeenCalled();
    expect(host.abandonReload).toHaveBeenCalled();
    expect(host.showFailure).toHaveBeenCalledWith({ source: 'session', code: 0 });
    expect(ctl.active).toBe(false);

    settle();
    await flush();
    expect(host.reportRecovery).not.toHaveBeenCalled();
  });

  it('a recovery parked offline past the deadline ends on the error card', async () => {
    const { ctl, host, setOnline } = setup();
    setOnline(false);
    await ctl.recoverFromLostSession('stall');
    vi.advanceTimersByTime(SERVER_WAIT_TIMEOUT_MS + 15_000);
    ctl.checkStall();
    expect(host.showFailure).toHaveBeenCalledWith({ source: 'session', code: 0 });

    setOnline(true);
    ctl.tickClockWatch();
    await flush();
    expect(host.reloadSession).not.toHaveBeenCalled();
  });

  it('a stall while offline spends no attempt and recovers once back online', async () => {
    const { ctl, host, setOnline } = setup();
    setOnline(false);
    for (let i = 0; i < 5; i++) await ctl.recoverFromLostSession('stall');
    expect(host.reloadSession).not.toHaveBeenCalled();
    expect(host.showFailure).not.toHaveBeenCalled();

    setOnline(true);
    ctl.armClock();
    ctl.tickClockWatch();
    await flush();
    expect(host.reloadSession).toHaveBeenCalledTimes(1);
  });

  it('back online, an engine that retries in place keeps the session; a second failure reloads', async () => {
    const { ctl, host, engine, setOnline } = setup();
    engine.retry = vi.fn(async () => true);
    setOnline(false);
    await ctl.recoverFromLostSession('session_expired');
    setOnline(true);
    ctl.armClock();
    ctl.tickClockWatch();
    await flush();
    expect(engine.retry).toHaveBeenCalledTimes(1);
    expect(host.reloadSession).not.toHaveBeenCalled();

    await ctl.recoverFromLostSession('session_expired', undefined, true);
    await flush();
    expect(engine.retry).toHaveBeenCalledTimes(1);
    expect(host.reloadSession).toHaveBeenCalledTimes(1);
  });

  it('playback sustained after a recovery clears the attempt count and re-arms the engine guard', async () => {
    const { ctl, engine } = setup();
    await ctl.recoverFromLostSession('stall');
    engine.currentTime = 101;
    vi.advanceTimersByTime(5_000);
    engine.currentTime = 106;
    ctl.checkStall();
    expect(engine.resetRecoveryGuard).toHaveBeenCalledTimes(1);
  });

  it('a session lost again before the recovered stream plays backs off instead of reloading at once', async () => {
    const { ctl, host } = setup();
    await ctl.recoverFromLostSession('stall');
    await ctl.recoverFromLostSession('session_expired');
    expect(host.reloadSession).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(1_999);
    await flush();
    expect(host.reloadSession).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(1);
    await flush();
    expect(host.reloadSession).toHaveBeenCalledTimes(2);
    // The second re-fail waits 4s, and the third attempt of the episode ends on the card.
    await ctl.recoverFromLostSession('session_expired');
    vi.advanceTimersByTime(3_999);
    await flush();
    expect(host.reloadSession).toHaveBeenCalledTimes(2);
    vi.advanceTimersByTime(1);
    await flush();
    expect(host.reloadSession).toHaveBeenCalledTimes(3);
    await ctl.recoverFromLostSession('session_expired');
    expect(host.showFailure).toHaveBeenCalledTimes(1);
  });

  it('a backed-off recovery keeps the freeze start for its stall duration', async () => {
    const { ctl, host } = setup();
    await ctl.recoverFromLostSession('stall');
    const frozenSince = Date.now();
    await ctl.recoverFromLostSession('stall', frozenSince);
    vi.advanceTimersByTime(2_000);
    await flush();
    expect(host.reportRecovery).toHaveBeenLastCalledWith(100, { reason: 'stall', durationMs: 2_000 }, undefined);
  });

  it('a backed-off recovery reloads at the position the host reads when it fires', async () => {
    let seen = 100;
    const { ctl, host } = setup({ resumePosition: () => seen });
    await ctl.recoverFromLostSession('stall');
    await ctl.recoverFromLostSession('session_expired');
    seen = 250;
    vi.advanceTimersByTime(2_000);
    await flush();
    expect(host.reloadSession).toHaveBeenLastCalledWith(250);
  });

  it('an episode ended during the wait leaves no stale reload behind', async () => {
    const { ctl, host } = setup();
    await ctl.recoverFromLostSession('stall');
    await ctl.recoverFromLostSession('session_expired');
    ctl.clearEpisode();
    vi.advanceTimersByTime(10_000);
    await flush();
    expect(host.reloadSession).toHaveBeenCalledTimes(1);
    expect(host.setRecovering).toHaveBeenLastCalledWith(false);
  });

  it('a trigger while another output plays ends the episode before the attempt cap can raise the card', async () => {
    let casting = false;
    const { ctl, host } = setup({ isCasting: () => casting });
    for (let i = 0; i < 3; i++) {
      await ctl.recoverFromLostSession('session_expired');
      vi.advanceTimersByTime(4_000);
      await flush();
    }
    casting = true;
    await ctl.recoverFromLostSession('session_expired');
    expect(host.showFailure).not.toHaveBeenCalled();
  });

  it('a backed-off retry absorbed by a load in flight ends the episode and its counters', async () => {
    let busy = false;
    const { ctl, host } = setup({ reloadInFlight: () => busy });
    await ctl.recoverFromLostSession('stall');
    await ctl.recoverFromLostSession('session_expired');
    busy = true;
    vi.advanceTimersByTime(2_000);
    await flush();
    expect(host.setRecovering).toHaveBeenLastCalledWith(false);
    busy = false;
    for (let i = 0; i < 3; i++) {
      await ctl.recoverFromLostSession('stall');
      vi.advanceTimersByTime(4_000);
      await flush();
    }
    expect(host.showFailure).not.toHaveBeenCalled();
  });

  it('a recovery already running, or a user reload in flight, absorbs the trigger', async () => {
    const busy = setup({ reloadInFlight: () => true });
    await busy.ctl.recoverFromLostSession('session_lost');
    expect(busy.host.reloadSession).not.toHaveBeenCalled();
    expect(busy.host.setRecovering).toHaveBeenCalledWith(false);
  });

  it('a heartbeat lost to the network is retried once the player is online', async () => {
    const { ctl, host } = setup();
    ctl.markResumeDue();
    ctl.armClock();
    vi.advanceTimersByTime(6_000);
    ctl.tickClockWatch();
    await flush();
    expect(host.beat).toHaveBeenCalledTimes(1);
  });
});

describe('RecoveryController with a picture that moves', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it('drops a parked stall that healed by itself, without a negotiation', async () => {
    let advancing = false;
    const { ctl, host, setOnline } = setup({ isAdvancing: () => advancing });
    ctl.armClock();
    setOnline(false);
    await ctl.recoverFromLostSession('stall');
    advancing = true;
    setOnline(true);
    ctl.tickClockWatch();
    await flush();
    expect(host.reloadSession).not.toHaveBeenCalled();
    expect(host.setRecovering).toHaveBeenLastCalledWith(false);
  });

  it('still reloads a lost session', async () => {
    const { ctl, host, setOnline } = setup({ isAdvancing: () => true });
    ctl.armClock();
    setOnline(false);
    await ctl.recoverFromLostSession('session_lost');
    setOnline(true);
    ctl.tickClockWatch();
    await flush();
    expect(host.reloadSession).toHaveBeenCalledTimes(1);
  });

  it('goes on after a failed reload, which may have stopped the old session', async () => {
    const reloadSession = vi.fn().mockRejectedValueOnce(new Error('502')).mockResolvedValue('done');
    const { ctl } = setup({ isAdvancing: () => true, reloadSession });
    await ctl.recoverFromLostSession('stall');
    await vi.advanceTimersByTimeAsync(2_000);
    expect(reloadSession).toHaveBeenCalledTimes(2);
  });

  it('never ends on the card while the picture moves', async () => {
    let advancing = true;
    const { ctl, host } = setup({ isAdvancing: () => advancing, reloadSession: vi.fn(() => new Promise(() => {})) });
    void ctl.recoverFromLostSession('session_lost');
    await flush();
    vi.advanceTimersByTime(SERVER_WAIT_TIMEOUT_MS * 2);
    ctl.checkStall();
    expect(host.showFailure).not.toHaveBeenCalled();
    advancing = false;
    vi.advanceTimersByTime(1_000);
    expect(host.showFailure).toHaveBeenCalled();
  });

  it('waits without a deadline while the network is away, and resumes on its return', async () => {
    const { ctl, host, setOnline, setAway } = setup();
    setOnline(false);
    setAway(true);
    ctl.armClock();
    await ctl.recoverFromLostSession('other');
    for (let s = 0; s < 120; s++) {
      vi.advanceTimersByTime(1000);
      ctl.tickClockWatch();
      ctl.checkStall();
    }
    expect(host.showFailure).not.toHaveBeenCalled();
    setOnline(true);
    setAway(false);
    ctl.tickClockWatch();
    await flush();
    expect(host.reloadSession).toHaveBeenCalledTimes(1);
    expect(host.showFailure).not.toHaveBeenCalled();
  });

  it('a request with no answer spends no attempt, and the deadline still ends it', async () => {
    const reloadSession = vi.fn(async () => Promise.reject(new HttpErrorResponse({ status: 0 })));
    const { ctl, host } = setup({ reloadSession });
    await ctl.recoverFromLostSession('other');
    await vi.advanceTimersByTimeAsync(20_000);
    expect(reloadSession.mock.calls.length).toBeGreaterThan(3);
    expect(host.showFailure).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(SERVER_WAIT_TIMEOUT_MS);
    ctl.checkStall();
    expect(host.showFailure).toHaveBeenCalledTimes(1);
  });
});
