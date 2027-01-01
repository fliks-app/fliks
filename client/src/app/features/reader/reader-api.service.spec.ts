import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { TranslateService } from '@ngx-translate/core';
import { Subject, firstValueFrom } from 'rxjs';
import { NetworkService } from '../../core/services/network.service';
import { OfflineBookStoreService } from '../../core/services/offline-book-store.service';
import { OfflinePlaybackSyncService } from '../../core/services/offline-playback-sync.service';
import { SseService } from '../../core/services/sse.service';
import { StreamingApiService } from '../../core/services/api/streaming-api.service';
import { ToastService } from '../../core/services/toast.service';
import { ReaderApiService } from './reader-api.service';

const target = { mediaId: 3, itemId: 7, fileId: 9 };
const progress = { progression: 0.4, locator: {} };

describe('ReaderApiService, progress', () => {
  const setup = () => {
    const sent = new Subject<void>();
    const scope = signal('a');
    const sync = { owner: () => scope(), now: () => Date.now(), queue: vi.fn(), record: vi.fn(), flush: vi.fn(async () => {}), queuedPositionFor: () => null, resumePositionFor: vi.fn((): object | null => null), pullItem: vi.fn(async (): Promise<object | null> => null) };
    const toast = { error: vi.fn() };
    const http = { put: vi.fn(() => sent) };
    TestBed.configureTestingModule({
      providers: [
        { provide: OfflineBookStoreService, useValue: {} },
        { provide: NetworkService, useValue: { isOnline: () => true } },
        { provide: OfflinePlaybackSyncService, useValue: sync },
        { provide: SseService, useValue: { connectionId: () => 'c' } },
        {
          provide: StreamingApiService,
          useValue: {
            positionRequest: () => ({ url: '/x', init: {} }),
            updatePlaybackState: () => firstValueFrom(http.put()),
            getPlaybackState: async () => null,
          },
        },
        { provide: ToastService, useValue: toast },
        { provide: TranslateService, useValue: { instant: (k: string) => k } },
      ],
    });
    return { api: TestBed.inject(ReaderApiService), sent, scope, sync, http, toast };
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

  it('saves nothing over a place it could not read', async () => {
    const { api, sync, http, toast } = setup();
    sync.pullItem.mockRejectedValue(new Error('lost'));
    expect(await api.loadProgress(target)).toBeNull();
    const save = api.stamp(target, progress);
    api.queueProgress(save);
    await expect(api.saveProgress(save)).rejects.toThrow('lost');
    api.saveProgressOnExit(save);
    expect(sync.queue).not.toHaveBeenCalled();
    expect(http.put).not.toHaveBeenCalled();
    expect(toast.error).toHaveBeenCalledWith('reader.position_not_saved');

    sync.pullItem.mockResolvedValue(null);
    await api.loadProgress(target);
    api.queueProgress(save);
    expect(sync.queue).toHaveBeenCalled();
  });

  it('saves again once the server says there was no place to lose', async () => {
    const { api, sync, sent, http } = setup();
    sync.pullItem.mockRejectedValueOnce(new Error('lost'));
    await api.loadProgress(target);
    sync.pullItem.mockResolvedValueOnce({ progression: 0.6 });
    await api.saveProgress(api.stamp(target, progress));
    expect(http.put).not.toHaveBeenCalled();
    const done = api.saveProgress(api.stamp(target, progress));
    await vi.waitFor(() => expect(http.put).toHaveBeenCalled());
    sent.next();
    await done;
    expect(sync.queue).toHaveBeenCalled();
    expect(sync.record).toHaveBeenCalled();
  });

  it('goes on from the place kept on the device when the server does not answer', async () => {
    const { api, sync, toast } = setup();
    sync.pullItem.mockRejectedValueOnce(new Error('lost'));
    sync.resumePositionFor.mockReturnValue({ extra: progress });
    expect(await api.loadProgress(target)).toEqual(progress);
    api.queueProgress(api.stamp(target, progress));
    expect(sync.queue).toHaveBeenCalled();
    expect(toast.error).not.toHaveBeenCalled();
  });
});
