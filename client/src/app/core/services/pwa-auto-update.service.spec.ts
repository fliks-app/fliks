import { TestBed } from '@angular/core/testing';
import { SwUpdate, type VersionEvent } from '@angular/service-worker';
import { Subject } from 'rxjs';
import { describe, expect, it, vi } from 'vitest';
import { PwaAutoUpdateService } from './pwa-auto-update.service';

describe('PwaAutoUpdateService', () => {
  function setup() {
    const versionUpdates = new Subject<VersionEvent>();
    TestBed.configureTestingModule({
      providers: [{ provide: SwUpdate, useValue: { isEnabled: true, versionUpdates } }],
    });
    const service = TestBed.inject(PwaAutoUpdateService);
    service.init();
    return { service, versionUpdates };
  }

  it('stays hidden for a detected version that never becomes ready', () => {
    const { service, versionUpdates } = setup();
    versionUpdates.next({ type: 'VERSION_DETECTED', version: { hash: 'b' } });
    expect(service.installing()).toBe(false);
  });

  it('shows the overlay and holds the reload when a version is ready', () => {
    vi.useFakeTimers();
    const { service, versionUpdates } = setup();
    versionUpdates.next({ type: 'VERSION_READY', currentVersion: { hash: 'a' }, latestVersion: { hash: 'b' } });
    expect(service.installing()).toBe(true);
    expect(vi.getTimerCount()).toBe(1);
    vi.clearAllTimers();
    vi.useRealTimers();
  });
});
