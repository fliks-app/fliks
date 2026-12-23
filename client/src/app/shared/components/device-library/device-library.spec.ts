import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideTranslateService } from '@ngx-translate/core';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { DeviceLibraryService } from '../../../core/services/device-library.service';
import { MediaStartService } from '../../../core/services/media-start.service';
import type { DownloadTask } from '../../../core/services/download-cache.service';
import { groupDownloads, type ShowGroup } from '../../../core/services/downloads-grouping';
import { OfflinePlaybackSyncService } from '../../../core/services/offline-playback-sync.service';
import { OfflineViewService } from '../../../core/services/offline-view.service';
import { DeviceLibraryComponent } from './device-library';

const dl = (id: number, title: string, over: Partial<DownloadTask> = {}): DownloadTask =>
  ({ id, mediaId: id, mediaFileId: id, status: 'ready', createdAt: '', media: { title, type: 'movie', posterUrl: null }, ...over }) as DownloadTask;

const TASKS = [
  dl(1, 'Started', {}),
  dl(2, 'Fresh', {}),
  dl(3, 'Series', { episodeId: 30, episodeLabel: 'S01E01 Pilot', media: { id: 3, title: 'Series', type: 'series', posterUrl: null } }),
  dl(4, 'Unfinished', { status: 'downloading' }),
];

function setup(layout: 'rails' | 'grid', kinds: string[] | null = null, watched = false) {
  TestBed.configureTestingModule({
    providers: [
      provideTranslateService(),
      { provide: MediaStartService, useValue: { startDownload: vi.fn() } },
      {
        provide: DeviceLibraryService,
        useValue: { entries: signal(groupDownloads(TASKS)), nextUp: (s: ShowGroup) => s.tasks[0] },
      },
      {
        provide: OfflinePlaybackSyncService,
        useValue: { progressFor: (t: DownloadTask) => ({ percent: t.id === 1 ? 40 : 0, watched }) },
      },
      { provide: OfflineViewService, useValue: { showEverything: vi.fn() } },
    ],
  });
  const fixture = TestBed.createComponent(DeviceLibraryComponent);
  fixture.componentRef.setInput('layout', layout);
  fixture.componentRef.setInput('kinds', kinds);
  return { component: fixture.componentInstance };
}

describe('DeviceLibraryComponent', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('rails what was started, then next episodes, then the rest, finished copies only', () => {
    const { component } = setup('rails');
    expect(component.rails().map((r) => [r.titleKey, r.tiles.map((t) => t.title)])).toEqual([
      ['home.continue_watching', ['Started']],
      ['home.next_episodes', ['Series']],
      ['search.filter_movies', ['Fresh']],
    ]);
  });

  it('keeps a show watched to its end on a rail of its own', () => {
    const { component } = setup('rails', ['series'], true);
    expect(component.rails().map((r) => r.titleKey)).toEqual(['search.filter_series']);
  });

  it('narrows a library to its kinds and searches titles and episodes', () => {
    const { component } = setup('grid', ['series']);
    expect(component.matches().map((t) => t.title)).toEqual(['Series']);
    component.query.set('PILOT');
    expect(component.matches()).toHaveLength(1);
    component.query.set('fresh');
    expect(component.matches()).toEqual([]);
  });
});
