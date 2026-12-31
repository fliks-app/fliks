import { provideZonelessChangeDetection, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideRouter, Router } from '@angular/router';
import { provideTranslateService } from '@ngx-translate/core';
import { describe, expect, it, vi } from 'vitest';
import { TvService } from '../../core/services/tv.service';
import { TripPlanService } from '../../core/services/trip-plan.service';
import { DownloadsComponent } from './downloads';
import { DownloadManagerService } from '../../core/services/download-manager.service';
import { DownloadAssetsService } from '../../core/services/download-assets.service';
import { OfflinePlaybackSyncService } from '../../core/services/offline-playback-sync.service';
import type { DownloadTask } from '../../core/services/download-cache.service';
import { DownloadNotificationService } from '../../core/services/download-notification.service';
import { ConfirmationService } from '../../core/services/confirmation.service';
import { ToastService } from '../../core/services/toast.service';
import { AudioPlayerService } from '../../core/services/audio-player/audio-player.service';
import { AutoDownloadService } from '../../core/services/auto-download.service';
import { DownloadSettingsService } from '../../core/services/download-settings.service';
import { CardActionsService } from '../../core/services/card-actions.service';

const task = (id: number, status: DownloadTask['status'], progress = 0): DownloadTask => ({
  id,
  mediaId: id,
  mediaFileId: id,
  quality: '1080p',
  status,
  progress,
  createdAt: '',
  media: { id, title: `Movie ${id}`, posterUrl: null, type: 'movie' },
});

const play = vi.fn();
const pauseAll = vi.fn();
const resumeAll = vi.fn();

function setup(initial: DownloadTask[], isTv = false) {
  const tasks = signal(initial);
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideRouter([]),
      provideTranslateService(),
      {
        provide: DownloadManagerService,
        useValue: {
          tasks,
          percent: () => null,
          pausable: () => tasks().filter((t) => t.status === 'downloading'),
          paused: () => tasks().filter((t) => t.status === 'paused'),
          pauseAll,
          resumeAll,
          rate: () => null,
          totals: () => null,
        },
      },
      { provide: DownloadAssetsService, useValue: { refreshAllArtwork: vi.fn() } },
      { provide: OfflinePlaybackSyncService, useValue: { progressFor: () => ({ positionS: 60, percent: 40, watched: false }) } },
      { provide: DownloadNotificationService, useValue: { getFreeSpace: vi.fn().mockResolvedValue({ freeBytes: 5e9, totalBytes: 1e10 }) } },
      { provide: ConfirmationService, useValue: {} },
      { provide: ToastService, useValue: {} },
      { provide: AudioPlayerService, useValue: { play } },
      { provide: AutoDownloadService, useValue: { KEEP_OPTIONS: [], enabled: false } },
      { provide: DownloadSettingsService, useValue: { removeWatchedSince: () => 0 } },
      { provide: TvService, useValue: { isTv: () => isTv } },
      { provide: TripPlanService, useValue: {} },
    ],
  });
  const fixture = TestBed.createComponent(DownloadsComponent);
  return { tasks, fixture, component: fixture.componentInstance };
}

describe('DownloadsComponent', () => {
  it('folds a show from its header, not from the delete button inside it', async () => {
    const { fixture } = setup([{ ...task(1, 'ready', 100), episodeId: 11, seasonNumber: 1, episodeNumber: 1, media: { id: 1, title: 'Show', posterUrl: null, type: 'series' } }]);
    await fixture.whenStable();
    const el = fixture.nativeElement as HTMLElement;
    const header = el.querySelector<HTMLElement>('[role="button"][aria-expanded]')!;
    const press = async (target: Element, key: string) => {
      target.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true }));
      await fixture.whenStable();
      return header.getAttribute('aria-expanded');
    };
    const closed = header.getAttribute('aria-expanded');
    expect(await press(header.querySelector('button')!, 'Enter')).toBe(closed);
    const open = await press(header, 'Enter');
    expect(open).not.toBe(closed);
    expect(await press(header, ' ')).toBe(closed);
  });

  it('derives its rows from the manager tasks, paused ones included', () => {
    const { component } = setup([task(1, 'paused', 30), task(2, 'downloading', 5), task(3, 'ready', 100)]);
    expect(component.items().map((t) => t.id)).toEqual([1, 2, 3]);
  });

  it('renders a paused row with its resume button, and progress as it moves', async () => {
    const { tasks, fixture } = setup([task(1, 'paused', 30), task(2, 'downloading', 5)]);
    await fixture.whenStable();
    const el: HTMLElement = fixture.nativeElement;
    expect(el.textContent).toContain('Movie 1');
    expect(el.querySelector('[aria-label="downloads.resume"]')).not.toBeNull();
    expect(el.textContent).toContain('5%');
    tasks.set([task(1, 'paused', 30), task(2, 'downloading', 64)]);
    await fixture.whenStable();
    expect(el.textContent).toContain('64%');
  });

  it('offers "prepare a trip" on the empty page too, but not on TV', async () => {
    const phone = setup([]);
    await phone.fixture.whenStable();
    // The modal carries the same title: only the buttons count.
    const offered = (el: HTMLElement) => [...el.querySelectorAll('button')].some((x) => x.textContent?.trim() === 'downloads.trip.title');
    expect(offered(phone.fixture.nativeElement)).toBe(true);
    TestBed.resetTestingModule();
    const tv = setup([], true);
    await tv.fixture.whenStable();
    expect(offered(tv.fixture.nativeElement)).toBe(false);
  });

  const openMenu = (el: HTMLElement) => {
    el.querySelector<HTMLButtonElement>('[aria-label="common.more"]')!.click();
    return TestBed.inject(CardActionsService).actions()!;
  };
  const always = ['downloads.select', 'app_settings.nav.downloads'];

  it.each([
    ['running', false, ['downloading', 'paused'], ['downloads.pause_all', 'downloads.trip.title', ...always]],
    ['all paused', false, ['paused'], ['downloads.resume_all', 'downloads.trip.title', ...always]],
    ['neither', false, ['ready'], ['downloads.trip.title', ...always]],
    ['TV', true, ['downloading'], ['downloads.pause_all', ...always]],
  ] as const)('holds its actions in the ⋮ menu (%s)', async (_, isTv, statuses, labels) => {
    const { fixture } = setup(statuses.map((status, i) => task(i + 1, status)), isTv);
    await fixture.whenStable();
    expect(openMenu(fixture.nativeElement).map((x) => x.labelKey)).toEqual(labels);
  });

  it('pauses and resumes all from the menu, not while selecting', async () => {
    const { tasks, fixture, component } = setup([task(1, 'downloading', 5)]);
    await fixture.whenStable();
    openMenu(fixture.nativeElement)[0].run();
    expect(pauseAll).toHaveBeenCalled();
    tasks.set([task(1, 'paused', 5)]);
    openMenu(fixture.nativeElement)[0].run();
    expect(resumeAll).toHaveBeenCalled();
    component.toggleSelectMode();
    expect(openMenu(fixture.nativeElement).map((x) => x.labelKey)).not.toContain('downloads.resume_all');
  });

  it('keeps the way out of a selection on the page', async () => {
    const { fixture } = setup([task(1, 'ready', 100)]);
    await fixture.whenStable();
    const el: HTMLElement = fixture.nativeElement;
    const menu = TestBed.inject(CardActionsService);
    el.querySelector<HTMLButtonElement>('[aria-label="common.more"]')!.click();
    menu.actions()!.find((x) => x.labelKey === 'downloads.select')!.run();
    await fixture.whenStable();
    [...el.querySelectorAll('button')].find((x) => x.textContent?.trim() === 'library.bulk_cancel')!.click();
    expect(fixture.componentInstance.selectMode()).toBe(false);
  });

  it('names the series of an episode on its way', async () => {
    const episode = { ...task(1, 'downloading', 5), episodeId: 4, episodeLabel: 'S01E03 Low tide' };
    const { fixture } = setup([episode]);
    await fixture.whenStable();
    expect(fixture.nativeElement.textContent).toMatch(/Movie 1\s*S01E03 Low tide/);
  });

  it('lists an in-flight movie once', async () => {
    const { fixture } = setup([task(1, 'paused', 30), task(2, 'downloading', 5), task(3, 'ready', 100)]);
    await fixture.whenStable();
    const el: HTMLElement = fixture.nativeElement;
    expect(el.textContent?.match(/Movie 2/g)).toHaveLength(1);
  });

  it('renders a waiting_wifi row as a held bar with its label', async () => {
    const { fixture } = setup([task(1, 'waiting_wifi', 40)]);
    await fixture.whenStable();
    const el: HTMLElement = fixture.nativeElement;
    expect(el.textContent).toContain('downloads.waiting_wifi');
    expect(el.querySelector('[aria-label="downloads.pause"]')).toBeNull();
  });

  it('shows free space, with no in-flight summary on the show', async () => {
    const ep = (id: number, status: DownloadTask['status'], progress: number): DownloadTask => ({
      ...task(id, status, progress),
      mediaId: 9,
      episodeId: id,
      seasonNumber: 1,
      media: { id: 9, title: 'Show', posterUrl: null, type: 'series' },
    });
    const { fixture } = setup([ep(1, 'downloading', 20), ep(2, 'queued', 0), ep(3, 'ready', 100)]);
    await fixture.whenStable();
    const text = fixture.nativeElement.textContent;
    expect(text).toContain('downloads.total_free');
    expect(text).not.toContain('downloads.group_in_progress');
  });

  it('follows progress and status changes with no reload', () => {
    const { tasks, component } = setup([task(1, 'downloading', 5)]);
    tasks.set([task(1, 'downloading', 60)]);
    expect(component.items()[0].progress).toBe(60);
    tasks.set([task(1, 'ready', 100)]);
    expect(component.items()[0].status).toBe('ready');
  });

  it('plays a downloaded book from its row, in its reader or its player, and offers no pause on it', async () => {
    const book = (id: number, family: 'text' | 'audio', status: DownloadTask['status']): DownloadTask => ({
      ...task(id, status, 10),
      mediaId: 3,
      book: { itemId: 30, family, format: null, files: [], artist: 'A' },
    });
    const { tasks, fixture } = setup([book(5, 'text', 'ready')]);
    const navigate = vi.spyOn(TestBed.inject(Router), 'navigate').mockResolvedValue(true);
    const press = async () => {
      await fixture.whenStable();
      (fixture.nativeElement as HTMLElement).querySelector<HTMLButtonElement>('section button.text-left')!.click();
    };
    await press();
    expect(navigate).toHaveBeenCalledWith(['/read', 3, 30]);
    tasks.set([book(6, 'audio', 'ready')]);
    await press();
    expect(play).toHaveBeenCalledWith(expect.objectContaining({ mediaId: 3, itemId: 30, artist: 'A' }));
    tasks.set([book(7, 'audio', 'downloading')]);
    await fixture.whenStable();
    expect(fixture.nativeElement.querySelector('[aria-label="downloads.pause"]')).toBeNull();
  });

  it('draws the resume mark of the cards on a row', async () => {
    const { fixture } = setup([task(1, 'ready', 100)]);
    await fixture.whenStable();
    expect(fixture.nativeElement.querySelector('app-media-card [style*="width: 40%"]')).not.toBeNull();
  });

  it('puts what is on its way above what is ready, and shows the rest of a long queue on demand', async () => {
    const { fixture, component } = setup([task(1, 'ready', 100), task(2, 'queued'), task(3, 'queued'), task(4, 'queued'), task(5, 'failed')]);
    await fixture.whenStable();
    const el: HTMLElement = fixture.nativeElement;
    const sections = [...el.querySelectorAll('section')].map((s) => s.textContent ?? '');
    expect(sections[0]).toContain('downloads.count_other');
    expect(sections[0]).not.toContain('Movie 5');
    expect(sections.at(-1)).toContain('Movie 1');
    component.allTransfers.set(true);
    await fixture.whenStable();
    expect(el.textContent).toContain('Movie 5');
  });
});
