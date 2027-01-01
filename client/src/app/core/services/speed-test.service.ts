import { Injectable, inject, signal } from '@angular/core';
import { StreamingApiService } from './api/streaming-api.service';
import { PlaybackAccess } from './playback/playback-access';
import { NetworkService } from './network.service';
import { PlayerSettingsService } from './player-settings.service';
import { QualityManagerService } from './quality-manager.service';

const MB = 1_000_000;
const STALE_MS = 7 * 24 * 3600 * 1000;
/** Fewer bytes than this say nothing about the link. */
const MIN_BYTES = 256 * 1024;

interface Run {
  bytes: number;
  maxMs: number;
}

/** `short` read too little to say anything; `unavailable` is a server without the route or a failed request. */
export type SpeedResult = { bps: number } | { error: 'offline' | 'short' | 'unavailable' | 'aborted' };

export const AUTO_RUN: Run = { bytes: 25 * MB, maxMs: 10_000 };
export const MANUAL_RUN: Run = { bytes: 100 * MB, maxMs: 30_000 };

/** Times the link to the server with `GET /api/speedtest` and stores the rate as the ABR seed. */
@Injectable({ providedIn: 'root' })
export class SpeedTestService {
  private readonly api = inject(StreamingApiService);
  private readonly playbackAccess = inject(PlaybackAccess);
  private get access() {
    return this.playbackAccess.current();
  }
  private readonly network = inject(NetworkService);
  private readonly settings = inject(PlayerSettingsService);
  private readonly quality = inject(QualityManagerService);

  readonly running = signal(false);
  /** 0 to 1 of the run's byte budget. */
  readonly progress = signal(0);
  /** Rate so far, in bits per second. */
  readonly rateBps = signal(0);

  /** Runs before a play when the last attempt is a week old and the link is not metered; aborts with `signal`. */
  async measureIfStale(signal?: AbortSignal): Promise<void> {
    if (!this.access.allows().qoe) return;
    if (!this.settings.get().autoSpeedTest || (await this.isMetered())) return;
    const at = this.quality.speedTestAttemptedAt();
    if (at !== null && Date.now() - at < STALE_MS) return;
    await this.measure(AUTO_RUN, signal);
  }

  /** The measured rate (stored as the ABR seed), or why the run gave none. A run aborted by `signal` leaves no trace. */
  async measure(run: Run, signal?: AbortSignal): Promise<SpeedResult> {
    if (signal?.aborted || this.running()) return { error: 'aborted' };
    this.running.set(true);
    this.progress.set(0);
    this.rateBps.set(0);
    const ctl = new AbortController();
    const onAbort = () => ctl.abort();
    signal?.addEventListener('abort', onAbort);
    let timedOut = false;
    const timer = setTimeout(() => {
      timedOut = true;
      ctl.abort();
    }, run.maxMs);
    let got = 0;
    let first = 0;
    try {
      const { url, init } = this.api.speedTestRequest(run.bytes);
      const res = await fetch(url, { ...init, signal: ctl.signal });
      if (!res.ok || !res.body) return this.finish({ error: 'unavailable' });
      const reader = res.body.getReader();
      // Timing starts at the first chunk, so the round trip does not count against the rate.
      for (;;) {
        const { done, value } = await reader.read();
        if (done) break;
        const now = performance.now();
        if (!first) first = now;
        else got += value.length;
        const elapsed = now - first;
        if (elapsed > 0) this.rateBps.set((got * 8000) / elapsed);
        this.progress.set(Math.min(1, (got + 1) / run.bytes));
      }
    } catch {
      if (signal?.aborted) return { error: 'aborted' };
      if (!timedOut) return this.finish({ error: this.network.isOnline() ? 'unavailable' : 'offline' });
    } finally {
      clearTimeout(timer);
      signal?.removeEventListener('abort', onAbort);
      this.running.set(false);
    }
    if (got < MIN_BYTES) return this.finish({ error: 'short' });
    const bps = this.rateBps();
    this.quality.rememberBandwidth(bps);
    return this.finish({ bps });
  }

  private finish(result: SpeedResult): SpeedResult {
    this.quality.markSpeedTest('bps' in result);
    return result;
  }

  private async isMetered(): Promise<boolean> {
    const c = (navigator as Navigator & { connection?: { saveData?: boolean; type?: string } }).connection;
    if (c?.saveData || c?.type === 'cellular') return true;
    return (await this.network.status()) === 'cellular';
  }
}
