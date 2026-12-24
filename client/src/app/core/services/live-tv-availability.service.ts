import { Injectable, effect, inject, signal, untracked } from '@angular/core';
import { AuthService } from './auth.service';
import { LiveTvApiService, RecordingStatus } from './api/livetv-api.service';

/** Whether Live TV has anything to show; read by every nav surface via the `liveTv` when-predicate, so the entry hides until a lineup exists. */
@Injectable({ providedIn: 'root' })
export class LiveTvAvailabilityService {
  private readonly api = inject(LiveTvApiService);
  private readonly auth = inject(AuthService);
  private readonly _available = signal(false);
  readonly available = this._available.asReadonly();
  private readonly _recording = signal<RecordingStatus | null>(null);
  /** Null on a server without recordings. */
  readonly recording = this._recording.asReadonly();

  private readonly onUser = effect(() => {
    if (this.auth.user()) untracked(() => void this.refresh());
    else {
      this._available.set(false);
      this._recording.set(null);
    }
  });

  /** Re-asked when leaving the Live TV admin pages, where the lineup changes. */
  async refresh(): Promise<void> {
    try {
      const status = await this.api.getStatus();
      this._available.set(status.available);
      this._recording.set(status.recording ?? null);
    } catch (err) {
      console.warn('[live-tv] status unavailable, hiding the entry', err);
      this._available.set(false);
    }
  }
}
