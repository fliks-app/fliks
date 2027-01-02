import { HttpErrorResponse } from '@angular/common/http';
import { isUnreachable } from '../../core/interceptors/error.interceptor';
import type { EngineEventMap, PlaybackEngine } from '../../core/services/playback-engine/playback-engine';
import type { QoeRecoveryReason } from '../../core/services/api/qoe-api.service';
import { isUndecodableError, limitRefusalOf, type PlaybackError } from '../../core/services/playback-engine/playback-error';
import { HEARTBEAT_MS } from '../../core/services/playback/playback-heartbeat';
import type { QoeFailure } from './player-qoe';

export type EngineError = EngineEventMap['error'];

/** What ended playback: an engine error event, or a thrown error (a failed request or load). */
export type PlaybackFailure =
  | { engine: EngineError }
  | { thrown?: unknown; source?: PlaybackError['source']; code?: number };

/** Shaka's RECOVERABLE severity: the engine heals it itself. */
const SEVERITY_RECOVERABLE = 1;

/** The playhead the watchdog reads and the stream it can reset or retry: an engine, or whatever mirrors one. */
export type RecoveryPlayhead = Pick<PlaybackEngine, 'currentTime' | 'duration' | 'waitingForData' | 'serverHoldsRequests' | 'loadTimeoutMs' | 'resetRecoveryGuard' | 'retry' | 'unload'>;

/** What the controller needs from its player, so it never reaches into the component directly. Everything
 *  below `isLoading` is optional: a player without that concept leaves it out. */
export interface RecoveryHost {
  playhead(): RecoveryPlayhead | null;
  isDestroyed(): boolean;
  isOnline(): boolean;
  /** Asks the server itself; absent when no playhead here waits on it. */
  serverAnswers?(): Promise<boolean>;
  /** The network or the server is gone: the recovery waits, however long. */
  isNetworkAway(): boolean;
  hasMedia(): boolean;
  isPaused(): boolean;
  isLoading(): boolean;
  /** A load (launch, reload, switch, recovery) owns the engine. */
  reloadInFlight(): boolean;
  /** Playhead to resume from: the engine's, else the last mirrored one. */
  resumePosition(): number;
  setRecovering(recovering: boolean): void;
  /** The current load is on screen and its playhead moves. */
  isAdvancing(): boolean;
  /** Nothing is left to reload: waiting would never end. */
  isDeadEnd?(): boolean;
  /** The error card is up: playback ended and nothing retries any more. */
  hasError(): boolean;
  /** Puts up the error card for `failure`. */
  showFailure(failure: PlaybackFailure): void;
  /** Ends the load left hanging, so the next one can clear the spinner. */
  abandonReload(): void;
  /** Mint a fresh session and reload the engine at `pos`; `superseded` when another load owns the session. */
  reloadSession(pos: number): Promise<'done' | 'superseded'>;
  reportRecovery(position: number, wait?: { reason: QoeRecoveryReason; durationMs: number }, error?: QoeFailure): void;

  /** The receiver owns the session: no stall watch, wake resume or recovery. */
  isCasting?(): boolean;
  /** The tab or app is in the background. */
  isHidden?(): boolean;
  /** Reloads with a fallback stream for an error the current copy can't play; false when none applies. */
  tryFallback?(e: EngineError): boolean;
  /** Refresh the stream token, then warm the live session; best effort. */
  warmSession?(): Promise<void>;
  /** Push one heartbeat now. */
  beat?(): Promise<void>;
  /** Stall bookkeeping on the QoE session. */
  dropStall?(): number | null;
  closeStall?(): boolean;
  /** Buffering right after a reload or recovery settles is not a stall. */
  graceAfterReload?(): void;
}

/** A 1 s tick this late means the process was frozen (sleep, throttled tab); `visibilitychange` doesn't
 *  fire for a sleep, so the clock gap is the signal. */
const WAKE_GAP_MS = 5_000;
/** A playhead frozen with data ahead of it: the decoder is wedged. */
const STALL_TIMEOUT_MS = 15_000;
const MAX_RECOVER_ATTEMPTS = 3;
const RECOVER_CONFIRM_MS = 5_000;
const RESUME_RETRY_MS = 5_000;
/** On top of the load timeout: a recovery that has played no frame by then ends on the error card. */
const DEADLINE_MARGIN_MS = 15_000;

/** The one owner of playback failures: stall watchdog, engine errors, lost-session recovery with backoff,
 *  offline parking with one in-place retry, the wake-gap resume, and the error card once every retry is spent.
 *  Driven by the player's 1 s tick. With the card up, nothing here retries again. */
export class RecoveryController {
  /** Only one recovery at a time, so a slow one can't race the next heartbeat's `sessionLost`. */
  private recovering = false;
  /** The recovery in progress: what triggered it and when the picture froze, kept across retries. */
  private episode: { reason: QoeRecoveryReason; since: number; quiet: boolean } | null = null;
  /** Attempts in this loss episode, cleared only once a reload sustains playback, so a quick re-fail keeps
   *  counting toward the cap. */
  private attempts = 0;
  /** A recovery that found the network down: re-run on reconnect without spending an attempt. */
  private whenOnline: { reason: QoeRecoveryReason; frozenSince?: number } | null = null;
  /** Pending backoff retry between failed attempts (2s, 4s). */
  private retryTimer: ReturnType<typeof setTimeout> | null = null;
  /** A recovery reload just resolved; counters clear after the playhead advances for the confirm window. */
  private confirmPending = false;
  private confirmAt = 0;
  /** A reload failed, which may have stopped the old session: only another one restores it. */
  private sessionStopped = false;
  /** One in-place retry per outage: if it fails too, the next recovery mints a new session. */
  private retriedInPlace = false;
  /** When the recovery in progress gives up, counted again from the network's return; 0 when none runs. */
  private deadlineAt = 0;
  private deadlineTimer: ReturnType<typeof setInterval> | null = null;
  /** The freeze the server was already asked about. */
  private askedFor = 0;
  /** Bumped by a give-up, so a reload still in flight from before it is dropped when it settles. */
  private gen = 0;
  /** The last failure seen in this episode: what the card shows if the retries run out without a newer one. */
  private lastFailure: PlaybackFailure | null = null;

  /** Last playhead position and when seen: no advance for the stall timeout while playing reloads. */
  private lastProgressPos = 0;
  private lastProgressAt = 0;

  private lastTickAt = 0;
  private lastWakeAt = 0;
  /** Last tick the viewer could not have seen the picture (paused or in the background). */
  private idleAt = 0;
  /** A heartbeat lost on the network (e.g. right after a wake) leaves the session state unknown; retry the
   *  resume path once online. */
  private resumeDue = false;
  private lastResumeAt = 0;

  constructor(private readonly host: RecoveryHost) {}

  /** A recovery is running: other reloads and engine errors defer to it. */
  get active(): boolean {
    return this.recovering;
  }

  /** Starts the wake-gap clock from now. */
  armClock(): void {
    this.lastTickAt = Date.now();
  }

  markResumeDue(): void {
    this.resumeDue = true;
  }

  /** The episode is over, whatever it had pending: a load that owns the session took over, the route changed or a
   *  cast started. Veil, counters and a queued backoff retry go with it. */
  clearEpisode(): void {
    this.clearRetry();
    this.host.setRecovering(false);
    this.episode = null;
    this.stopDeadline();
    this.attempts = 0;
    this.confirmPending = false;
    this.retriedInPlace = false;
    this.lastFailure = null;
    this.sessionStopped = false;
    this.whenOnline = null;
  }

  /** A stall the stream healed by itself while the recovery waited needs no new session. */
  private healed(reason: QoeRecoveryReason): boolean {
    if ((reason !== 'stall' && reason !== 'other') || this.sessionStopped) return false;
    if (!this.host.isOnline() || !this.host.isAdvancing()) return false;
    this.clearEpisode();
    return true;
  }

  dispose(): void {
    this.clearRetry();
    this.stopDeadline();
  }

  private deadlineFromNow(): number {
    return Date.now() + (this.host.playhead()?.loadTimeoutMs ?? 0) + DEADLINE_MARGIN_MS;
  }

  /** Its own clock: a launch that never lands has no host tick. */
  private startDeadline(): void {
    if (this.deadlineAt) return;
    this.deadlineAt = this.deadlineFromNow();
    this.deadlineTimer = setInterval(() => this.tickDeadline(), 1_000);
  }

  private stopDeadline(): void {
    this.deadlineAt = 0;
    if (this.deadlineTimer) clearInterval(this.deadlineTimer);
    this.deadlineTimer = null;
  }

  private tickDeadline(): void {
    if (this.host.isDestroyed() || this.host.hasError()) return this.stopDeadline();
    if (this.host.isNetworkAway()) this.deadlineAt = this.deadlineFromNow();
    if (this.resumeParked()) return;
    if (Date.now() >= this.deadlineAt && !this.host.isAdvancing()) this.fail();
  }

  /** Re-runs a recovery that found the network down, once it is back. */
  private resumeParked(): boolean {
    if (!this.whenOnline || !this.host.isOnline()) return false;
    const { reason, frozenSince } = this.whenOnline;
    this.whenOnline = null;
    if (!this.healed(reason)) void this.recoverFromLostSession(reason, frozenSince, true);
    return true;
  }

  private clearRetry(): void {
    if (this.retryTimer) clearTimeout(this.retryTimer);
    this.retryTimer = null;
  }

  /** Re-baseline the stall watchdog so the next window starts from the current playhead; call wherever the
   *  playhead legitimately jumps (load, seek, recovery). */
  resetStallWatchdog(): void {
    this.lastProgressPos = this.host.playhead()?.currentTime ?? 0;
    this.lastProgressAt = Date.now();
  }

  /** Ticked once a second before {@link checkStall}; keyed off the wall clock, it detects a frozen-and-back
   *  process. */
  tickClockWatch(): void {
    const now = Date.now();
    const gap = now - this.lastTickAt;
    this.lastTickAt = now;
    if (this.host.isPaused() || this.host.isHidden?.()) this.idleAt = now;
    if (gap > WAKE_GAP_MS) {
      this.lastWakeAt = now;
      // A frozen interval is not a frozen playhead: skip the stall watchdog's black-screen reload this tick.
      this.resetStallWatchdog();
      void this.resumeAfterGap();
    } else if (!this.resumeParked() && this.resumeDue && this.host.isOnline() && now - this.lastResumeAt >= RESUME_RETRY_MS) {
      void this.resumeAfterGap();
    }
  }

  /** The player was frozen (sleep) or cut off and is back; the backend killed our encoder but knows the sid.
   *  Refresh the token, re-fetch the manifest at the playhead (respawns ffmpeg), beat once; no engine reload. */
  async resumeAfterGap(): Promise<void> {
    if (this.host.isDestroyed() || !this.host.hasMedia() || this.host.hasError()) return;
    if (this.host.isCasting?.()) return;
    if (!this.host.isOnline()) {
      this.resumeDue = true;
      return;
    }
    this.resumeDue = false;
    this.lastResumeAt = Date.now();
    try {
      await this.host.warmSession?.();
    } catch {
      // Best effort: the heartbeat below is what actually drives recovery.
    }
    await this.host.beat?.();
  }

  /** Ticked once a second; detects a frozen playhead during intended playback and routes it through the
   *  lost-session recovery (re-mint sid + reload at position). */
  checkStall(): void {
    if (this.host.isDestroyed() || this.host.hasError()) return;
    const engine = this.host.playhead();
    if (!engine) return;
    if (this.host.isCasting?.()) return;
    // Not playing (yet): keep the baseline fresh.
    if (this.host.isPaused() || this.host.isLoading() || this.recovering || this.host.reloadInFlight()) {
      this.resetStallWatchdog();
      return;
    }
    const pos = engine.currentTime;
    const dur = engine.duration;
    if (dur && pos >= dur - 1) {
      this.resetStallWatchdog();
      return;
    }
    // Any meaningful move (forward play or a seek in either direction) counts as progress and rearms the window.
    if (Math.abs(pos - this.lastProgressPos) > 0.25) {
      this.lastProgressPos = pos;
      this.lastProgressAt = Date.now();
      // Playback sustained for the confirm window means a clean recovery: clear the counter and re-arm the
      // native one-shot guard so a later blip gets its own recovery.
      if (this.confirmPending && Date.now() - this.confirmAt >= RECOVER_CONFIRM_MS) {
        this.confirmPending = false;
        this.attempts = 0;
        this.retriedInPlace = false;
        this.lastFailure = null;
        engine.resetRecoveryGuard();
      }
      return;
    }
    // A starved playhead waits as long as the server may hold its request; a dead session reports itself.
    const waiting = engine.serverHoldsRequests && engine.waitingForData && this.host.isOnline();
    const frozenFor = Date.now() - this.lastProgressAt;
    if (frozenFor >= (waiting ? engine.loadTimeoutMs : STALL_TIMEOUT_MS)) this.recoverStall();
    else if (waiting && frozenFor >= STALL_TIMEOUT_MS) void this.recoverIfServerSilent(this.lastProgressAt);
  }

  private recoverStall(): void {
    const frozenSince = this.lastProgressAt;
    this.resetStallWatchdog();
    void this.recoverFromLostSession('stall', frozenSince);
  }

  private async recoverIfServerSilent(frozenSince: number): Promise<void> {
    if (this.askedFor === frozenSince || !this.host.serverAnswers) return;
    this.askedFor = frozenSince;
    if (!(await this.host.serverAnswers()) && this.lastProgressAt === frozenSince) this.recoverStall();
  }

  /** An engine error is a retry trigger, never the card itself: a fallback stream for an undecodable copy, else
   *  a recovery. Only an undecodable copy with no fallback left ends playback at once. */
  onEngineError(e: EngineError): void {
    if (this.host.isDestroyed() || this.host.hasError()) return;
    if (e.severity === SEVERITY_RECOVERABLE) return;
    this.lastFailure = { engine: e };
    // The recovery's own reload reports its outcome.
    if (this.recovering || this.retryTimer) return;
    // The fallback waits for a load in flight itself.
    if (this.host.tryFallback?.(e)) return;
    if (this.host.isLoading() || this.host.reloadInFlight()) return;
    if (isUndecodableError(e) || limitRefusalOf(e)) {
      this.fail({ engine: e });
      return;
    }
    void this.recoverFromLostSession('other');
  }

  /** The carried `sid` is unknown to the backend or the playhead wedged: mint a fresh session and reload at the
   *  position, backing off up to the attempt cap. Skipped for Cast (receiver owns the session). */
  async recoverFromLostSession(
    reason: QoeRecoveryReason = 'other',
    frozenSince?: number,
    afterOffline = false,
  ): Promise<void> {
    if (this.host.isDestroyed() || this.host.hasError()) return;
    if (this.recovering) return;
    if (this.host.isDeadEnd?.()) {
      this.fail();
      return;
    }
    // A user reload (quality/audio switch, episode swap) owns the session, so a 410 or sessionLost inside it is
    // expected and recovering would race a second load; also clear any veil held across a backoff.
    if (this.host.reloadInFlight()) {
      this.clearEpisode();
      return;
    }
    if (this.host.isCasting?.()) {
      this.clearEpisode();
      return;
    }
    if (this.retryTimer) return; // a backoff retry is already queued
    if (this.attempts >= MAX_RECOVER_ATTEMPTS) {
      this.fail();
      return;
    }
    const engine = this.host.playhead();
    if (!engine || !this.host.hasMedia()) return;
    this.startDeadline();
    if (!this.host.isOnline()) {
      this.retriedInPlace = false;
      this.whenOnline ??= { reason, frozenSince };
      this.host.setRecovering(true);
      return;
    }
    // The server keeps the session through a short outage: re-prepare the loaded stream, keeping the last frame up.
    if (afterOffline && !this.retriedInPlace && engine.retry) {
      const gen = this.gen;
      this.recovering = true;
      try {
        const retried = await engine.retry();
        if (gen !== this.gen) return;
        if (retried) {
          this.retriedInPlace = true;
          this.awaitConfirm();
          return;
        }
      } finally {
        if (gen === this.gen) this.recovering = false;
      }
    }
    // A fresh session that dies before it plays for the confirm window backs off like a failed reload.
    if (this.confirmPending && this.attempts > 0) {
      this.confirmPending = false;
      this.host.setRecovering(true);
      this.retryAfterBackoff(reason, frozenSince);
      return;
    }
    // The first trigger names the episode. An open stall already counts the freeze on the old sid, so the wait
    // starts now; otherwise at the last progress. A lost sid's open stall moves to the new one.
    if (!this.episode) {
      const openSince = reason === 'session_lost' ? (this.host.dropStall?.() ?? null) : null;
      const counted = openSince == null && this.host.closeStall?.();
      const since =
        openSince ??
        (counted ? Date.now() : Math.min(Date.now(), frozenSince ?? (this.lastProgressAt || Date.now())));
      // A session the server dropped while nobody watched froze nothing the viewer saw.
      const quiet =
        reason !== 'stall' &&
        reason !== 'other' &&
        (this.host.isPaused() || this.host.isHidden?.() || Date.now() - this.idleAt < HEARTBEAT_MS);
      this.episode = { reason, since: Math.max(since, this.lastWakeAt), quiet };
    }
    this.recovering = true;
    // Suppress the fatal-error overlay the engine tears off during the reload: it should read as buffering.
    this.host.setRecovering(true);
    // Count up front, not only on failure: Shaka has no per-engine one-shot latch, so a fresh sid that 410s
    // again would re-enter at 0 and loop. Cleared only after playback sustains for the confirm window.
    this.attempts += 1;
    const pos = this.host.resumePosition();
    const gen = this.gen;
    try {
      if ((await this.host.reloadSession(pos)) === 'superseded') {
        // The load that took the session reports its own outcome: no attempt spent.
        if (gen === this.gen) {
          this.attempts = Math.max(0, this.attempts - 1);
          this.host.setRecovering(false);
          this.episode = null;
          this.stopDeadline();
        }
        return;
      }
      if (gen !== this.gen) return;
      const episode = this.episode;
      this.episode = null;
      const engineError = this.lastFailure && 'engine' in this.lastFailure ? this.lastFailure.engine : undefined;
      this.host.reportRecovery(
        pos,
        episode
          ? { reason: episode.reason, durationMs: episode.quiet ? 0 : Date.now() - episode.since }
          : undefined,
        engineError && { code: engineError.code, message: engineError.message, category: engineError.source },
      );
      this.awaitConfirm();
    } catch (e) {
      if (gen !== this.gen) return;
      this.lastFailure = { thrown: e };
      this.sessionStopped = true;
      // Refused by a server setting: a retry gets the same answer.
      const code = e instanceof HttpErrorResponse ? e.error?.code : undefined;
      if (code === 'video_conversion_off' || code === 'livetv_conversion_off') {
        this.fail();
        return;
      }
      // A request with no answer spends no attempt: `reach` may not have caught up yet.
      const offline = !this.host.isOnline();
      if (offline || (e instanceof HttpErrorResponse && isUnreachable(e))) this.attempts = Math.max(0, this.attempts - 1);
      if (offline) {
        this.whenOnline ??= { reason };
      } else if (this.attempts >= MAX_RECOVER_ATTEMPTS) {
        this.fail();
      } else {
        // Hold the recovering veil up across the backoff so the user sees a reconnect, not a flash of the
        // fatal overlay between attempts.
        this.retryAfterBackoff(reason, frozenSince);
      }
    } finally {
      if (gen === this.gen) {
        this.recovering = false;
        this.host.graceAfterReload?.();
      }
    }
  }

  /** The next attempt after 2s, then 4s, from the position the host reads then. */
  private retryAfterBackoff(reason: QoeRecoveryReason, frozenSince?: number): void {
    this.retryTimer = setTimeout(() => {
      this.retryTimer = null;
      if (!this.healed(reason)) void this.recoverFromLostSession(reason, frozenSince);
    }, 2_000 * 2 ** (this.attempts - 1));
  }

  /** Keeps the episode counter until the recovered stream proves it plays ({@link checkStall} confirms), so a
   *  re-fail keeps counting. */
  private awaitConfirm(): void {
    this.stopDeadline();
    this.sessionStopped = false;
    this.resetStallWatchdog();
    this.host.setRecovering(false);
    this.confirmPending = true;
    this.confirmAt = Date.now();
  }

  /** Ends playback on the error card: every retry stops, and the engine is unloaded so it can't play on behind
   *  the card once the network comes back. Without a failure, the last one seen; with none, the network error
   *  (status 0, as a request that got no response). */
  fail(failure?: PlaybackFailure): void {
    if (this.host.hasError()) return;
    this.gen += 1;
    this.recovering = false;
    this.stopDeadline();
    this.whenOnline = null;
    this.resumeDue = false;
    this.clearRetry();
    this.episode = null;
    this.host.setRecovering(false);
    this.host.abandonReload();
    // Before the unload, which resets the position the host keeps for the next load.
    this.host.showFailure(failure ?? this.lastFailure ?? { source: 'session', code: 0 });
    void this.host.playhead()?.unload();
    this.lastFailure = null;
  }
}
