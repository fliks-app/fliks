import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { vi } from 'vitest';
import { NetworkService, REACH_GRACE_MS, type Reach, type ServerStream } from './network.service';

function setup(linkUp: boolean, stream: ServerStream, manual = false, restarting = false): NetworkService {
  TestBed.resetTestingModule();
  TestBed.configureTestingModule({ providers: [provideZonelessChangeDetection()] });
  localStorage.clear();
  const network = TestBed.inject(NetworkService);
  network.linkUp.set(linkUp);
  network.stream.set(stream);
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

  // [OS link, stream, manual, restarting, reach once the grace is over]
  it.each<[boolean, ServerStream, boolean, boolean, Reach]>([
    [true, 'live', false, false, 'online'],
    [false, 'live', false, false, 'online'],
    [false, 'live', false, true, 'online'],
    [true, 'down', false, false, 'server_down'],
    [false, 'down', false, false, 'no_network'],
    [true, 'down', false, true, 'server_down'],
    [false, 'down', false, true, 'no_network'],
    [true, 'idle', false, false, 'online'],
    [false, 'idle', false, false, 'no_network'],
    [true, 'idle', false, true, 'server_down'],
    [false, 'idle', false, true, 'no_network'],
    [true, 'live', true, false, 'offline_mode'],
    [false, 'down', true, true, 'offline_mode'],
  ])('link %s, stream %s, manual %s, restarting %s: %s', (linkUp, stream, manual, restarting, reach) => {
    const network = setup(linkUp, stream, manual, restarting);
    vi.advanceTimersByTime(REACH_GRACE_MS);
    expect(network.reach()).toBe(reach);
  });

  it('keeps reading online until the grace ends, while isOnline drops with the link', () => {
    const network = setup(false, 'down');
    expect(network.isOnline()).toBe(false);
    vi.advanceTimersByTime(REACH_GRACE_MS - 1);
    expect(network.reach()).toBe('online');
    vi.advanceTimersByTime(1);
    expect(network.reach()).toBe('no_network');
    network.stream.set('live');
    TestBed.tick();
    expect(network.reach()).toBe('online');
  });

  it('flags a restarting server without waiting', () => {
    expect(setup(true, 'down', false, true).reach()).toBe('server_down');
  });

  it('keeps offline mode across launches and gives a fresh grace on leaving it', () => {
    const network = setup(true, 'down', true);
    vi.advanceTimersByTime(REACH_GRACE_MS);
    expect(localStorage.getItem('fliks.offlineMode')).toBe('1');
    network.setOfflineMode(false);
    expect(network.reach()).toBe('online');
    vi.advanceTimersByTime(REACH_GRACE_MS);
    expect(network.reach()).toBe('server_down');
  });
});
