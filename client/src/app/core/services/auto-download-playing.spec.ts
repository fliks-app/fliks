import { TestBed } from '@angular/core/testing';
import { signal } from '@angular/core';
import { Router } from '@angular/router';
import { Subject } from 'rxjs';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { AutoDownloadService } from './auto-download.service';
import { AudioPlayerService } from './audio-player/audio-player.service';
import { AuthService } from './auth.service';
import { TvService } from './tv.service';
import { AppResumeService } from './app-resume.service';
import { DownloadManagerService } from './download-manager.service';
import { DownloadCacheService } from './download-cache.service';
import { DownloadSettingsService } from './download-settings.service';
import { StorageScopeService } from './storage-scope.service';
import { MediaService } from './api/media.service';
import { StreamingApiService } from './api/streaming-api.service';
import { PlaylistsApiService } from './api/playlists-api.service';
import { PlaybackSession } from './playback/playback-session';

describe('AutoDownloadService, the item that is playing', () => {
  afterEach(() => {
    delete (window as any).fliksDownloader;
    TestBed.resetTestingModule();
  });

  it('is deleted once playback has left it', async () => {
    (window as any).fliksDownloader = {};
    const deleteDownload = vi.fn(async () => undefined);
    const playing = signal<number | undefined>(70);
    TestBed.configureTestingModule({
      providers: [
        AutoDownloadService,
        { provide: TvService, useValue: { isTv: () => false } },
        { provide: AuthService, useValue: {} },
        { provide: AppResumeService, useValue: { resume$: new Subject() } },
        { provide: DownloadManagerService, useValue: { deleteDownload, recoveredAt: () => 0 } },
        { provide: DownloadCacheService, useValue: { load: () => [{ id: 1, mediaId: 7, mediaFileId: 70, auto: true }] } },
        { provide: DownloadSettingsService, useValue: { removeWatched: () => false } },
        { provide: StorageScopeService, useValue: { scope: () => 's', suffix: () => 's' } },
        { provide: StreamingApiService, useValue: {} },
        { provide: PlaylistsApiService, useValue: {} },
        { provide: MediaService, useValue: {} },
        { provide: AudioPlayerService, useValue: { track: () => null } },
        { provide: Router, useValue: { url: '/' } },
        { provide: PlaybackSession, useValue: { playingHereFileId: () => playing() } },
      ],
    });
    const svc = TestBed.inject(AutoDownloadService);

    await svc.onItemCompleted(70);
    await svc.onItemCompleted(70);
    expect(deleteDownload).not.toHaveBeenCalled();

    playing.set(undefined);
    TestBed.tick();
    await new Promise((r) => setTimeout(r, 0));
    expect(deleteDownload).toHaveBeenCalledTimes(1);
  });
});
