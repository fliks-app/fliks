import { TestBed } from '@angular/core/testing';
import { signal } from '@angular/core';
import { TranslateService } from '@ngx-translate/core';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { DesktopDownloadsService } from './desktop-downloads.service';
import { DownloadManagerService } from './download-manager.service';
import { PushService } from './push.service';

const task = (id: number, status: string, progress = 0) => ({ id, status, progress });

describe('DesktopDownloadsService', () => {
  afterEach(() => {
    delete (window as { fliksDesktop?: unknown }).fliksDesktop;
    TestBed.resetTestingModule();
  });

  function setup() {
    const bridge = { setDownloads: vi.fn(async (..._: unknown[]) => {}), onDownloadsToggle: vi.fn() };
    (window as { fliksDesktop?: unknown }).fliksDesktop = bridge;
    const tasks = signal<ReturnType<typeof task>[]>([]);
    const manager = { tasks, paused: signal<unknown[]>([]), pausable: signal<unknown[]>([]), percent: signal<number | null>(null), totals: signal(null), pauseAll: vi.fn(), resumeAll: vi.fn() };
    const push = { notifyDesktop: vi.fn() };
    TestBed.configureTestingModule({
      providers: [
        { provide: DownloadManagerService, useValue: manager },
        { provide: PushService, useValue: push },
        { provide: TranslateService, useValue: { instant: (k: string, p?: { count: number }) => (p ? `${k}:${p.count}` : k), currentLang: () => 'en' } },
      ],
    });
    TestBed.inject(DesktopDownloadsService);
    const set = (next: ReturnType<typeof task>[]) => {
      tasks.set(next);
      TestBed.tick();
    };
    return { bridge, manager, push, set };
  }

  it('notifies once when the queue ends, successes and failures together', () => {
    const { push, set } = setup();
    set([task(1, 'ready'), task(2, 'downloading'), task(3, 'queued')]);
    set([task(1, 'ready'), task(2, 'ready'), task(3, 'paused')]);
    expect(push.notifyDesktop).not.toHaveBeenCalled();
    set([task(1, 'ready'), task(2, 'ready'), task(3, 'failed')]);
    expect(push.notifyDesktop).toHaveBeenCalledTimes(1);
    expect(push.notifyDesktop.mock.calls[0][0]).toMatchObject({ url: '/downloads', body: 'downloads.queue_ready:1 · downloads.queue_failed:1' });
  });

  it('draws nothing when nothing moves and offers to resume what is paused', () => {
    const { bridge, manager, set } = setup();
    set([]);
    expect(bridge.setDownloads.mock.lastCall![0]).toEqual({ progress: null, paused: false, tooltip: '' });
    manager.paused.set([task(1, 'paused', 30)]);
    set([task(1, 'paused', 30)]);
    expect(bridge.setDownloads.mock.lastCall![0]).toMatchObject({ progress: 0.3, paused: true, toggle: { action: 'resume' } });
  });
});
