import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { vi } from 'vitest';
import { NetworkService, REACH_GRACE_MS, type Reach, type ServerLink } from './network.service';

function setup(linkUp: boolean, server: ServerLink, restarting = false): NetworkService {
  TestBed.resetTestingModule();
  TestBed.configureTestingModule({ providers: [provideZonelessChangeDetection()] });
  const network = TestBed.inject(NetworkService);
  network.linkUp.set(linkUp);
  network.server.set(server);
  if (restarting) network.restarting.set('restarting');
  TestBed.tick();
  return network;
}

describe('NetworkService.reach', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  // [OS link, server, restarting, reach once the grace is over]
  it.each<[boolean, ServerLink, boolean, Reach]>([
    [true, 'live', false, 'online'],
    [false, 'live', false, 'online'],
    [false, 'live', true, 'online'],
    [true, 'silent', false, 'server_down'],
    [false, 'silent', false, 'no_network'],
    [true, 'silent', true, 'server_down'],
    [false, 'silent', true, 'no_network'],
    [true, 'idle', false, 'online'],
    [false, 'idle', false, 'no_network'],
    [true, 'idle', true, 'server_down'],
    [false, 'idle', true, 'no_network'],
    [true, 'answered', false, 'online'],
    [false, 'answered', false, 'online'],
    [true, 'answered', true, 'server_down'],
  ])('link %s, server %s, restarting %s: %s', (linkUp, server, restarting, reach) => {
    const network = setup(linkUp, server, restarting);
    vi.advanceTimersByTime(REACH_GRACE_MS);
    expect(network.reach()).toBe(reach);
  });

  it('keeps reading online until the grace ends, while isOnline drops with the link', () => {
    const network = setup(false, 'silent');
    expect(network.isOnline()).toBe(false);
    vi.advanceTimersByTime(REACH_GRACE_MS - 1);
    expect(network.reach()).toBe('online');
    vi.advanceTimersByTime(1);
    expect(network.reach()).toBe('no_network');
    network.server.set('live');
    TestBed.tick();
    expect(network.reach()).toBe('online');
  });

  it('flags a restarting server without waiting', () => {
    expect(setup(true, 'silent', true).reach()).toBe('server_down');
  });

  it('drops the answer of the server after a link change', () => {
    const network = setup(true, 'answered');
    window.dispatchEvent(new Event('offline'));
    expect(network.server()).toBe('silent');
  });

  it('counts a link change once, not an unchanged report', () => {
    const network = setup(true, 'live');
    window.dispatchEvent(new Event('online'));
    expect(network.linkChanges()).toBe(0);
    window.dispatchEvent(new Event('offline'));
    window.dispatchEvent(new Event('offline'));
    expect(network.linkChanges()).toBe(1);
  });
});
