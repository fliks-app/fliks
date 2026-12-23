import { provideZonelessChangeDetection, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { vi } from 'vitest';
import { NetworkService, type Reach, type ServerLink } from '../../core/services/network.service';
import { OfflinePlaybackSyncService } from '../../core/services/offline-playback-sync.service';
import { ConnectionSignalService, STRIP_MS } from './connection-signal.service';

function setup() {
  const reach = signal<Reach>('online');
  const server = signal<ServerLink>('live');
  const sentCount = signal(0);
  TestBed.resetTestingModule();
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      { provide: NetworkService, useValue: { reach, server } },
      { provide: OfflinePlaybackSyncService, useValue: { sentCount } },
    ],
  });
  const connection = TestBed.inject(ConnectionSignalService);
  TestBed.tick();
  const go = (next: Reach, nextServer: ServerLink) => {
    reach.set(next);
    server.set(nextServer);
    TestBed.tick();
  };
  return { connection, go, sentCount };
}

describe('ConnectionSignalService', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it('says nothing while the server stays reachable', () => {
    const { connection } = setup();
    expect(connection.strip()).toBe(false);
    expect(connection.chip()).toBe(false);
  });

  it('shows the cause for 4 s, then the chip, then a strip on return', () => {
    const { connection, go, sentCount } = setup();
    go('server_down', 'silent');
    expect(connection.strip()).toBe(true);
    expect(connection.copy()?.title).toBe('connectivity.server_unreachable');
    expect(connection.chip()).toBe(false);
    vi.advanceTimersByTime(STRIP_MS);
    expect(connection.strip()).toBe(false);
    expect(connection.chip()).toBe(true);

    connection.sheetOpen.set(true);
    go('online', 'live');
    expect(connection.strip()).toBe(true);
    expect(connection.copy()).toBeNull();
    expect(connection.chip()).toBe(false);
    expect(connection.sheetOpen()).toBe(false);
    expect(connection.synced()).toBe(false);
    sentCount.set(1);
    expect(connection.synced()).toBe(true);
    vi.advanceTimersByTime(STRIP_MS);
    expect(connection.strip()).toBe(false);
  });

  it('claims no return before the server has answered', () => {
    const { connection, go } = setup();
    go('no_network', 'silent');
    vi.advanceTimersByTime(STRIP_MS);
    go('online', 'silent');
    expect(connection.strip()).toBe(false);
    expect(connection.copy()?.title).toBe('connectivity.no_network');
    go('online', 'answered');
    expect(connection.strip()).toBe(true);
    expect(connection.copy()).toBeNull();
  });
});
