import { TestBed } from '@angular/core/testing';
import { signal } from '@angular/core';
import { Router } from '@angular/router';
import { TranslateService } from '@ngx-translate/core';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { FinishedDownloadsService } from './finished-downloads.service';
import { AudioPlayerService } from './audio-player/audio-player.service';
import { DownloadManagerService } from './download-manager.service';
import { DownloadCacheService, type DownloadTask } from './download-cache.service';
import { DownloadSettingsService } from './download-settings.service';
import { AccountStreamingApi, StreamingApiService } from './api/streaming-api.service';
import { PlaybackSession } from './playback/playback-session';
import { OfflinePlaybackSyncService } from './offline-playback-sync.service';
import { ToastService, type ToastAction } from './toast.service';

const saved = { id: 1, mediaId: 7, mediaFileId: 70, status: 'ready', createdAt: '2026-01-01T00:00:00Z' } as DownloadTask;

function setup(opts: { task?: DownloadTask; watchedSince?: number; turnedOn?: number } = {}) {
  vi.useFakeTimers();
  let tasks = [opts.task ?? saved];
  const playing = signal<number | undefined>(undefined);
  const deleteDownload = vi.fn(async () => undefined);
  const actions: ToastAction[] = [];
  const getWatchedMediaIds = vi.fn(async () => [7]);
  TestBed.configureTestingModule({
    providers: [
      { provide: DownloadManagerService, useValue: { deleteDownload, tasks: signal(tasks) } },
      { provide: DownloadCacheService, useValue: { load: () => tasks, save: (t: DownloadTask[]) => (tasks = t) } },
      { provide: DownloadSettingsService, useValue: { removeWatchedSince: () => opts.turnedOn ?? Date.parse('2026-01-01') } },
      { provide: AccountStreamingApi, useExisting: StreamingApiService },
      { provide: StreamingApiService, useValue: { getWatchedMediaIds } },
      { provide: AudioPlayerService, useValue: { track: () => null } },
      { provide: Router, useValue: { url: '/' } },
      { provide: PlaybackSession, useValue: { playingHereFileId: () => playing() } },
      { provide: OfflinePlaybackSyncService, useValue: { progressFor: () => ({ watchedSince: opts.watchedSince }) } },
      { provide: TranslateService, useValue: { instant: (k: string) => k } },
      { provide: ToastService, useValue: { info: (_: string, __: number, a: ToastAction) => actions.push(a) } },
    ],
  });
  const svc = TestBed.inject(FinishedDownloadsService);
  TestBed.tick();
  return { svc, playing, deleteDownload, actions, getWatchedMediaIds, tasks: () => tasks };
}

describe('FinishedDownloadsService', () => {
  afterEach(() => {
    vi.useRealTimers();
    TestBed.resetTestingModule();
  });
  const later = Date.parse('2026-01-02');

  it('leaves a list that changed account while the server answered', async () => {
    const { svc, deleteDownload, getWatchedMediaIds, tasks } = setup({ task: { ...saved, auto: true } });
    getWatchedMediaIds.mockImplementationOnce(async () => (tasks().splice(0), [7]));
    await svc.removeWatchedAuto();
    expect(deleteDownload).not.toHaveBeenCalled();
  });

  it('removes a download finished since it was saved, once the undo window has passed', () => {
    const { deleteDownload, actions } = setup({ watchedSince: later });
    expect(actions).toHaveLength(1);
    expect(deleteDownload).not.toHaveBeenCalled();
    vi.advanceTimersByTime(8000);
    expect(deleteDownload).toHaveBeenCalledWith(saved);
  });

  it('keeps it for good on undo', () => {
    const { deleteDownload, actions, tasks } = setup({ watchedSince: later });
    actions[0].run();
    vi.advanceTimersByTime(8000);
    expect(deleteDownload).not.toHaveBeenCalled();
    expect(tasks()[0].kept).toBe(true);
  });

  it('offers the undo again once a title started during the window, and still finished, is left', () => {
    const { deleteDownload, playing, actions } = setup({ watchedSince: later });
    playing.set(70);
    vi.advanceTimersByTime(8000);
    expect(deleteDownload).not.toHaveBeenCalled();
    playing.set(undefined);
    TestBed.tick();
    expect(actions).toHaveLength(2);
    vi.advanceTimersByTime(8000);
    expect(deleteDownload).toHaveBeenCalledTimes(1);
  });

  it('keeps a title started over and left before the window ends', () => {
    const progress = { watchedSince: later as number | undefined };
    const { deleteDownload } = setup(progress);
    progress.watchedSince = undefined;
    vi.advanceTimersByTime(8000);
    expect(deleteDownload).not.toHaveBeenCalled();
  });

  it('leaves a film saved to watch again', () => {
    expect(setup({ watchedSince: Date.parse('2025-12-01') }).actions).toHaveLength(0);
  });

  it('leaves what was watched before the rule was turned on', () => {
    expect(setup({ watchedSince: later, turnedOn: Date.parse('2026-01-03') }).actions).toHaveLength(0);
  });

  it('deletes a completed automatic item once playback has left it', async () => {
    const { svc, playing, deleteDownload } = setup({ task: { ...saved, auto: true }, turnedOn: 0 });
    playing.set(70);
    await svc.onItemCompleted(70);
    await svc.onItemCompleted(70);
    expect(deleteDownload).not.toHaveBeenCalled();
    playing.set(undefined);
    TestBed.tick();
    expect(deleteDownload).toHaveBeenCalledTimes(1);
  });
});
