import { provideZonelessChangeDetection, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { vi } from 'vitest';
import { NetworkService, type Reach, type ServerStream } from '../../core/services/network.service';
import { OfflinePlaybackSyncService } from '../../core/services/offline-playback-sync.service';
import { ConnectionSignalService, STRIP_MS } from './connection-signal.service';

function setup() {
  const reach = signal<Reach>('online');
  const stream = signal<ServerStream>('live');
  const sentCount = signal(0);
  TestBed.resetTestingModule();
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      { provide: NetworkService, useValue: { reach, stream } },
      { provide: OfflinePlaybackSyncService, useValue: { sentCount } },
    ],
  });
  const connection = TestBed.inject(ConnectionSignalService);
  TestBed.tick();
  const go = (next: Reach, nextStream: ServerStream) => {
    reach.set(next);
    stream.set(nextStream);
    TestBed.tick();
  };
  return { connection, go, sentCount };
}

describe('ConnectionSignalService', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it('says nothing while the server stays reachable', () => {
    const { connection } = setup();
    expect(connection.strip()).toBeNull();
    expect(connection.chip()).toBe(false);
  });

  it('shows the cause for 4 s, then the chip, then a strip on return', () => {
    const { connection, go, sentCount } = setup();
    go('server_down', 'down');
    expect(connection.strip()).toBe('cause');
    expect(connection.chip()).toBe(false);
    vi.advanceTimersByTime(STRIP_MS);
    expect(connection.strip()).toBeNull();
    expect(connection.chip()).toBe(true);

    connection.sheetOpen.set(true);
    go('online', 'live');
    expect(connection.strip()).toBe('back');
    expect(connection.chip()).toBe(false);
    expect(connection.sheetOpen()).toBe(false);
    expect(connection.synced()).toBe(false);
    sentCount.set(1);
    expect(connection.synced()).toBe(true);
    vi.advanceTimersByTime(STRIP_MS);
    expect(connection.strip()).toBeNull();
  });

  it('claims no return while a restarted grace has no stream yet', () => {
    const { connection, go } = setup();
    go('no_network', 'down');
    vi.advanceTimersByTime(STRIP_MS);
    go('online', 'down');
    expect(connection.strip()).toBeNull();
    go('no_network', 'down');
    expect(connection.strip()).toBeNull();
  });
});
