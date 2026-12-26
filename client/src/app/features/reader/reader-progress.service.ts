import { Injectable, inject } from '@angular/core';
import { ReaderApiService, type ProgressSave, type ReaderProgress, type ReaderTarget } from './reader-api.service';

/** A page turn fires several position events; one save per pause is enough. */
export const PROGRESS_DEBOUNCE_MS = 2000;

/** Debounces what the navigator reports into one save per pause, flushed when the reader closes. */
@Injectable()
export class ReaderProgressService {
  private readonly api = inject(ReaderApiService);
  private pending: ProgressSave | null = null;
  private timer: ReturnType<typeof setTimeout> | null = null;
  private inflight: Promise<void> = Promise.resolve();
  private latest: ProgressSave | null = null;

  report(target: ReaderTarget, progress: ReaderProgress): void {
    this.pending = this.api.stamp(target, progress);
    if (this.timer) clearTimeout(this.timer);
    this.timer = setTimeout(() => void this.flush(), PROGRESS_DEBOUNCE_MS);
  }

  /** Hands the latest report to a request that survives the page going away. */
  flushOnExit(): void {
    if (this.timer) clearTimeout(this.timer);
    this.timer = null;
    const send = this.pending;
    this.pending = null;
    if (!send) return;
    this.latest = send;
    this.api.saveProgressOnExit(send);
  }

  /** Queues the latest report and sends it now; a failed send stays queued. */
  async flush(): Promise<void> {
    if (this.timer) clearTimeout(this.timer);
    this.timer = null;
    const send = this.pending;
    this.pending = null;
    if (!send) return;
    this.latest = send;
    // Outside the chain: a request still hanging must not keep this one off the device.
    this.api.queueProgress(send);
    // Chained so a late flush cannot overtake an earlier request and move the position back.
    this.inflight = this.inflight.then(async () => {
      // A later one took over: sent now, this page would replace it on the server.
      if (send !== this.latest) return;
      try {
        await this.api.saveProgress(send);
      } catch {
        // Queued already: reading goes on without a server.
      }
    });
    return this.inflight;
  }
}
