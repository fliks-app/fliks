import { Injectable, inject, DestroyRef, signal } from '@angular/core';
import { SwUpdate } from '@angular/service-worker';

/** Reloads the PWA unconditionally when the service worker has a new version ready: hashed lazy chunks of the old shell would 404 (`ChunkLoadError`).
 * A full reload, not `activateUpdate()`, since the loaded JS keeps the old chunk hashes; web builds only. */
@Injectable({ providedIn: 'root' })
export class PwaAutoUpdateService {
  private readonly swUpdate = inject(SwUpdate);
  private readonly destroyRef = inject(DestroyRef);
  /** True once the reload is under way. */
  readonly installing = signal(false);

  init(): void {
    if (!this.swUpdate.isEnabled) return;

    // Only VERSION_READY reloads: a detected version can still fail or already be the one this tab runs.
    const sub = this.swUpdate.versionUpdates.subscribe((evt) => {
      if (evt.type !== 'VERSION_READY') return;
      this.installing.set(true);
      document.location.reload();
    });

    this.destroyRef.onDestroy(() => sub.unsubscribe());
  }
}
