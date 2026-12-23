import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { NavigationEnd, Router } from '@angular/router';
import { Subject } from 'rxjs';
import { afterEach, describe, expect, it } from 'vitest';
import { NetworkService, type Reach } from './network.service';
import { OfflineViewService } from './offline-view.service';
import { TvService } from './tv.service';

function setup(tv = false) {
  const reach = signal<Reach>('online');
  const events = new Subject<NavigationEnd>();
  TestBed.configureTestingModule({
    providers: [
      { provide: NetworkService, useValue: { reach } },
      { provide: TvService, useValue: { isTv: () => tv } },
      { provide: Router, useValue: { events } },
    ],
  });
  const view = TestBed.inject(OfflineViewService);
  const go = (url: string) => events.next(new NavigationEnd(1, url, url));
  return { reach, view, go };
}

describe('OfflineViewService', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('keeps a page that shows content through a lost server, until the next entry', () => {
    const { reach, view, go } = setup();
    const page = view.pageView(() => true);
    expect(page()).toBe(false);
    reach.set('server_down');
    expect(page()).toBe(false);
    reach.set('no_network');
    expect(page()).toBe(false);
    go('/libraries/a');
    expect(page()).toBe(true);
    reach.set('online');
    expect(page()).toBe(false);
  });

  it('does not take a new query for an entry', () => {
    const { reach, view, go } = setup();
    go('/libraries/a');
    const page = view.pageView(() => true);
    expect(page()).toBe(false);
    reach.set('server_down');
    expect(page()).toBe(false);
    go('/libraries/a?sortBy=year');
    expect(page()).toBe(false);
  });

  it('changes an empty page at once, and any page on the manual switch', () => {
    const { reach, view } = setup();
    const empty = view.pageView(() => false);
    const full = view.pageView(() => true);
    expect([empty(), full()]).toEqual([false, false]);
    reach.set('server_down');
    expect([empty(), full()]).toEqual([true, false]);
    reach.set('offline_mode');
    expect([empty(), full()]).toEqual([true, true]);
  });

  it('gives back the cached page to a viewer who asks, until the server returns', () => {
    const { reach, view } = setup();
    const page = view.pageView(() => false);
    reach.set('offline_mode');
    expect(page()).toBe(true);
    view.showEverything();
    expect([view.active(), page()]).toEqual([true, false]);
    reach.set('online');
    expect(page()).toBe(false);
    reach.set('offline_mode');
    expect(page()).toBe(true);
  });

  it('never applies on TV', () => {
    const { reach, view } = setup(true);
    reach.set('offline_mode');
    expect([view.active(), view.pageView(() => false)()]).toEqual([false, false]);
  });
});
