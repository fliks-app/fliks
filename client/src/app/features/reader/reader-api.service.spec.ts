import { HttpClient } from '@angular/common/http';
import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { Subject } from 'rxjs';
import { NetworkService } from '../../core/services/network.service';
import { OfflineBookStoreService } from '../../core/services/offline-book-store.service';
import { OfflinePlaybackSyncService } from '../../core/services/offline-playback-sync.service';
import { SseService } from '../../core/services/sse.service';
import { StreamingApiService } from '../../core/services/api/streaming-api.service';
import { ReaderApiService } from './reader-api.service';

const target = { mediaId: 3, itemId: 7, fileId: 9 };
const progress = { progression: 0.4, locator: {} };

describe('ReaderApiService, progress', () => {
  const setup = () => {
    const sent = new Subject<void>();
    const scope = signal('a');
    const sync = { owner: () => scope(), queue: vi.fn(), record: vi.fn() };
    const http = { put: vi.fn(() => sent) };
    TestBed.configureTestingModule({
      providers: [
        { provide: HttpClient, useValue: http },
        { provide: OfflineBookStoreService, useValue: {} },
        { provide: NetworkService, useValue: { isOnline: () => true } },
        { provide: OfflinePlaybackSyncService, useValue: sync },
        { provide: SseService, useValue: { connectionId: () => 'c' } },
        { provide: StreamingApiService, useValue: {} },
      ],
    });
    return { api: TestBed.inject(ReaderApiService), sent, scope, sync, http };
  };

  it('keeps the date of the page read, however late the request fails', async () => {
    vi.spyOn(Date, 'now').mockReturnValue(1000);
    const { api, sent, sync } = setup();
    const save = api.stamp(target, progress);
    api.queueProgress(save);
    vi.spyOn(Date, 'now').mockReturnValue(5000);
    const done = api.saveProgress(save);
    sent.error(new Error('lost'));
    await expect(done).rejects.toThrow('lost');
    expect(sync.queue.mock.calls).toEqual([[expect.objectContaining({ itemId: 7, updatedAt: 1000 }), 'a', false]]);
    expect(sync.record).not.toHaveBeenCalled();
    vi.restoreAllMocks();
  });

  it('keeps a page read before a switch for its account, and sends nothing as the next', async () => {
    const { api, scope, sync, http } = setup();
    const save = api.stamp(target, progress);
    scope.set('b');
    api.queueProgress(save);
    await api.saveProgress(save);
    expect(sync.queue).toHaveBeenCalledWith(expect.objectContaining({ itemId: 7 }), 'a', false);
    expect(http.put).not.toHaveBeenCalled();
  });
});
