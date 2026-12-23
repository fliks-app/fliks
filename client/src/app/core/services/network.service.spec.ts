import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { vi } from 'vitest';
import { NetworkService, REACH_GRACE_MS, type Reach, type ServerLink } from './network.service';

function setup(linkUp: boolean, server: ServerLink, manual = false, restarting = false): NetworkService {
  TestBed.resetTestingModule();
  TestBed.configureTestingModule({ providers: [provideZonelessChangeDetection()] });
  localStorage.clear();
  const network = TestBed.inject(NetworkService);
  network.linkUp.set(linkUp);
  network.server.set(server);
  if (manual) network.setOfflineMode(true);
  if (restarting) network.restarting.set('restarting');
  TestBed.tick();
  return network;
}

describe('NetworkService.reach', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => {
    vi.useRealTimers();
    localStorage.clear();
  });

  // [OS link, server, manual, restarting, reach once the grace is over]
  it.each<[boolean, ServerLink, boolean, boolean, Reach]>([
    [true, 'live', false, false, 'online'],
    [false, 'live', false, false, 'online'],
    [false, 'live', false, true, 'online'],
    [true, 'silent', false, false, 'server_down'],
    [false, 'silent', false, false, 'no_network'],
    [true, 'silent', false, true, 'server_down'],
    [false, 'silent', false, true, 'no_network'],
    [true, 'idle', false, false, 'online'],
    [false, 'idle', false, false, 'no_network'],
    [true, 'idle', false, true, 'server_down'],
    [false, 'idle', false, true, 'no_network'],
    [true, 'answered', false, false, 'online'],
    [false, 'answered', false, false, 'online'],
    [true, 'answered', false, true, 'server_down'],
    [true, 'live', true, false, 'offline_mode'],
    [false, 'silent', true, true, 'offline_mode'],
  ])('link %s, server %s, manual %s, restarting %s: %s', (linkUp, server, manual, restarting, reach) => {
    const network = setup(linkUp, server, manual, restarting);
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
    expect(setup(true, 'silent', false, true).reach()).toBe('server_down');
  });

  it('keeps offline mode across launches and gives a fresh grace on leaving it', () => {
    const network = setup(true, 'silent', true);
    vi.advanceTimersByTime(REACH_GRACE_MS);
    expect(localStorage.getItem('fliks.offlineMode')).toBe('1');
    network.setOfflineMode(false);
    expect(network.reach()).toBe('online');
    vi.advanceTimersByTime(REACH_GRACE_MS);
    expect(network.reach()).toBe('server_down');
  });

  it.each([
    ['a link change', (network: NetworkService) => window.dispatchEvent(new Event(network.linkUp() ? 'offline' : 'online'))],
    ['leaving offline mode', (network: NetworkService) => (network.setOfflineMode(true), network.setOfflineMode(false))],
  ])('drops the answer of the server after %s', (_, act) => {
    const network = setup(true, 'answered');
    act(network);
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
