import { TestBed } from '@angular/core/testing';
import { SwUpdate, type VersionEvent } from '@angular/service-worker';
import { Subject } from 'rxjs';
import { describe, expect, it } from 'vitest';
import { PwaAutoUpdateService } from './pwa-auto-update.service';

describe('PwaAutoUpdateService', () => {
  it('stays hidden for a detected version that never becomes ready', () => {
    const versionUpdates = new Subject<VersionEvent>();
    TestBed.configureTestingModule({
      providers: [{ provide: SwUpdate, useValue: { isEnabled: true, versionUpdates } }],
    });
    const service = TestBed.inject(PwaAutoUpdateService);
    service.init();
    versionUpdates.next({ type: 'VERSION_DETECTED', version: { hash: 'b' } });
    expect(service.installing()).toBe(false);
  });
});
