import { TestBed } from '@angular/core/testing';
import { signal } from '@angular/core';
import { Router } from '@angular/router';
import { TranslateService } from '@ngx-translate/core';
import { Subject } from 'rxjs';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { AutoDownloadService } from './auto-download.service';
import { AudioPlayerService } from './audio-player/audio-player.service';
import { AuthService } from './auth.service';
import { TvService } from './tv.service';
import { AppResumeService } from './app-resume.service';
import { DownloadManagerService } from './download-manager.service';
import { DownloadCacheService, type DownloadTask } from './download-cache.service';
import { DownloadSettingsService } from './download-settings.service';
import { StorageScopeService } from './storage-scope.service';
import { MediaService } from './api/media.service';
import { StreamingApiService } from './api/streaming-api.service';
import { PlaylistsApiService } from './api/playlists-api.service';
import { PlaybackSession } from './playback/playback-session';
import { OfflinePlaybackSyncService } from './offline-playback-sync.service';
import { ToastService, type ToastAction } from './toast.service';

const task = { id: 1, mediaId: 7, mediaFileId: 70, status: 'ready', createdAt: '2026-01-01T00:00:00Z' } as DownloadTask;

function setup(watchedSince: number) {
  vi.useFakeTimers();
  let tasks = [task];
  const deleteDownload = vi.fn(async () => undefined);
  const actions: ToastAction[] = [];
  TestBed.configureTestingModule({
    providers: [
      AutoDownloadService,
      { provide: TvService, useValue: { isTv: () => false } },
      { provide: AuthService, useValue: {} },
      { provide: AppResumeService, useValue: { resume$: new Subject() } },
      { provide: DownloadManagerService, useValue: { deleteDownload, tasks: signal(tasks), recoveredAt: () => 0 } },
      { provide: DownloadCacheService, useValue: { load: () => tasks, save: (t: DownloadTask[]) => (tasks = t) } },
      { provide: DownloadSettingsService, useValue: { removeWatched: () => true } },
      { provide: StorageScopeService, useValue: { scope: () => 's', suffix: () => 's' } },
      { provide: StreamingApiService, useValue: {} },
      { provide: PlaylistsApiService, useValue: {} },
      { provide: MediaService, useValue: {} },
      { provide: AudioPlayerService, useValue: { track: () => null } },
      { provide: Router, useValue: { url: '/' } },
      { provide: PlaybackSession, useValue: { playingHereFileId: () => undefined } },
      { provide: OfflinePlaybackSyncService, useValue: { progressFor: () => ({ watched: true, watchedSince }) } },
      { provide: TranslateService, useValue: { instant: (k: string) => k } },
      { provide: ToastService, useValue: { info: (_: string, __: number, a: ToastAction) => actions.push(a) } },
    ],
  });
  TestBed.inject(AutoDownloadService);
  TestBed.tick();
  return { deleteDownload, actions, tasks: () => tasks };
}

describe('AutoDownloadService, remove once watched', () => {
  afterEach(() => {
    vi.useRealTimers();
    TestBed.resetTestingModule();
  });

  it('removes a download finished since it was saved, once the undo window has passed', () => {
    const { deleteDownload, actions } = setup(Date.parse('2026-01-02'));
    expect(actions).toHaveLength(1);
    expect(deleteDownload).not.toHaveBeenCalled();
    vi.advanceTimersByTime(8000);
    expect(deleteDownload).toHaveBeenCalledWith(task);
  });

  it('keeps it for good on undo', () => {
    const { deleteDownload, actions, tasks } = setup(Date.parse('2026-01-02'));
    actions[0].run();
    vi.advanceTimersByTime(8000);
    expect(deleteDownload).not.toHaveBeenCalled();
    expect(tasks()[0].kept).toBe(true);
  });

  it('leaves a film saved to watch again', () => {
    expect(setup(Date.parse('2025-12-01')).actions).toHaveLength(0);
  });
});
