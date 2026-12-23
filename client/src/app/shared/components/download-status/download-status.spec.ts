import { provideZonelessChangeDetection, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideTranslateService } from '@ngx-translate/core';
import { describe, expect, it, vi } from 'vitest';
import { DownloadStatusComponent } from './download-status';
import { DownloadManagerService, type DownloadRate } from '../../../core/services/download-manager.service';
import { DownloadActionsService } from '../../../core/services/download-actions.service';
import { NetworkService } from '../../../core/services/network.service';
import type { DownloadTask } from '../../../core/services/download-cache.service';

const task = (id: number, status: DownloadTask['status'], change: Partial<DownloadTask> = {}): DownloadTask => ({
  id,
  mediaId: 1,
  mediaFileId: id,
  quality: '1080p',
  status,
  progress: 40,
  createdAt: '',
  ...change,
});

async function render(tasks: DownloadTask[], opts: { group?: boolean; rate?: DownloadRate } = {}) {
  const run = vi.fn(async () => {});
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService(),
      { provide: DownloadManagerService, useValue: { rate: () => opts.rate ?? null } },
      { provide: DownloadActionsService, useValue: { run, retrying: signal(new Set()) } },
      { provide: NetworkService, useValue: { isOnline: () => true } },
    ],
  });
  const fixture = TestBed.createComponent(DownloadStatusComponent);
  fixture.componentRef.setInput('tasks', tasks);
  fixture.componentRef.setInput('group', !!opts.group);
  await fixture.whenStable();
  const el = fixture.nativeElement as HTMLElement;
  return { el, run, labels: () => [...el.querySelectorAll('button')].map((b) => b.getAttribute('aria-label')) };
}

describe('DownloadStatusComponent', () => {
  it('reads as a percentage where the platform counts no bytes, else as size and time left', async () => {
    const bare = await render([task(1, 'downloading')]);
    expect(bare.el.textContent).toContain('40%');
    TestBed.resetTestingModule();
    const full = await render([task(1, 'downloading', { bytesDone: 1e9, bytesTotal: 3e9 })], {
      rate: { bytesPerSecond: 1e7, secondsLeft: 240 },
    });
    expect(full.el.textContent).toContain('downloads.bytes_of');
    expect(full.el.textContent).toContain('4min');
  });

  it('counts a season, offers no play on it, and stops only what is unfinished', async () => {
    const season = [task(1, 'ready', { progress: 100 }), task(2, 'downloading'), task(3, 'queued', { progress: 0 })];
    const { el, run, labels } = await render(season, { group: true });
    expect(el.textContent).toContain('downloads.group_done');
    expect(el.querySelector('progress')?.getAttribute('value')).toBe('47');
    expect(labels()).toEqual(['downloads.pause', 'downloads.cancel_download']);
    el.querySelector<HTMLButtonElement>('[aria-label="downloads.cancel_download"]')!.click();
    expect(run).toHaveBeenCalledWith('remove', season.slice(1));
  });
});
