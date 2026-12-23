import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { afterEach, describe, expect, it } from 'vitest';
import { NetworkService, type Reach } from './network.service';
import { OfflineViewService } from './offline-view.service';
import { TvService } from './tv.service';

function setup(tv = false) {
  const reach = signal<Reach>('online');
  TestBed.configureTestingModule({
    providers: [
      { provide: NetworkService, useValue: { reach } },
      { provide: TvService, useValue: { isTv: () => tv } },
    ],
  });
  return { reach, view: TestBed.inject(OfflineViewService) };
}

describe('OfflineViewService', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('shows the device only while away, until the viewer asks for everything', () => {
    const { reach, view } = setup();
    expect(view.deviceOnly()).toBe(false);
    reach.set('server_down');
    expect(view.deviceOnly()).toBe(true);
    view.showEverything();
    reach.set('no_network');
    expect([view.active(), view.deviceOnly()]).toEqual([true, false]);
    reach.set('online');
    expect(view.active()).toBe(false);
    reach.set('offline_mode');
    expect(view.deviceOnly()).toBe(true);
  });

  it('never applies on TV', () => {
    const { reach, view } = setup(true);
    reach.set('server_down');
    expect(view.active()).toBe(false);
  });
});
