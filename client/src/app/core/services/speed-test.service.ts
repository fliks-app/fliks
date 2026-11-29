import { Injectable, inject, signal } from '@angular/core';
import { StreamingApiService } from './api/streaming-api.service';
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

export const AUTO_RUN: Run = { bytes: 25 * MB, maxMs: 10_000 };
export const MANUAL_RUN: Run = { bytes: 100 * MB, maxMs: 30_000 };

/** Times the link to the server with `GET /api/speedtest` and stores the rate as the ABR seed. */
@Injectable({ providedIn: 'root' })
export class SpeedTestService {
  private readonly api = inject(StreamingApiService);
  private readonly network = inject(NetworkService);
  private readonly settings = inject(PlayerSettingsService);
  private readonly quality = inject(QualityManagerService);

  readonly running = signal(false);
  /** 0 to 1 of the run's byte budget. */
  readonly progress = signal(0);
  /** Rate so far, in bits per second. */
  readonly rateBps = signal(0);

  /** Runs before a play when the stored estimate is a week old and the link is not metered. */
  async measureIfStale(): Promise<void> {
    if (!this.settings.get().autoSpeedTest || this.isMetered()) return;
    const at = this.quality.bandwidthStoredAt();
    if (at !== null && Date.now() - at < STALE_MS) return;
    await this.measure(AUTO_RUN);
  }

  /** The measured rate in bps (stored), or null when the server has no speed test or the run read too little. */
  async measure(run: Run): Promise<number | null> {
    if (this.running()) return null;
    this.running.set(true);
    this.progress.set(0);
    this.rateBps.set(0);
    try {
      const { url, init } = this.api.speedTestRequest(run.bytes);
      const res = await fetch(url, init);
      if (!res.ok || !res.body) return null;
      const reader = res.body.getReader();
      let got = 0;
      let first = 0;
      const deadline = Date.now() + run.maxMs;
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
        if (Date.now() >= deadline) {
          await reader.cancel();
          break;
        }
      }
      if (got < MIN_BYTES) return null;
      const bps = this.rateBps();
      this.quality.rememberBandwidth(bps);
      return bps;
    } catch {
      return null;
    } finally {
      this.running.set(false);
    }
  }

  private isMetered(): boolean {
    const c = (navigator as Navigator & { connection?: { saveData?: boolean; type?: string } }).connection;
    return !!c?.saveData || c?.type === 'cellular' || this.network.connectionType() === 'cellular';
  }
}
