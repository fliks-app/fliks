import { provideZonelessChangeDetection, signal } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { MediaDetailSeasonsComponent } from './media-detail-seasons.component';
import { Episode, Media, Season } from '../../../../core/services/api/media.service';
import { PlayableMediaService } from '../../../../core/services/playable-media.service';
import { AddToPlaylistService } from '../../../../core/services/add-to-playlist.service';
import { WatchQueueService } from '../../../../core/services/watch-queue.service';
import { DownloadActionsService } from '../../../../core/services/download-actions.service';
import { DownloadManagerService } from '../../../../core/services/download-manager.service';
import { TvService } from '../../../../core/services/tv.service';
import { ServerVersionService } from '../../../../core/services/server-version.service';
import { AuthService } from '../../../../core/services/auth.service';
import { DeviceService } from '../../../../core/services/device.service';
import { PluginUiRegistryService } from '../../../../core/plugin-ui/plugin-ui-registry.service';
import type { SlotId, UiContribution } from '@fliks/plugin-ui';
import { WantsStore } from '../../../../core/acquisition/acquisition';
import type { Want } from '../../../../core/services/api/wants-api.service';
import { TrackingModalService } from '../../../../core/services/tracking-modal.service';
import { ReleaseGrabController } from '../../release-grab-controller';
import { DownloadProgressService } from '../../../../core/services/download-progress.service';

const WANT = { id: 1, family: 'video', language: null, qualityProfileId: 4, folderId: null, satisfied: true } as Want;

/**
 * `media.group.actions` is a plugin-only slot: core contributes nothing to it,
 * so the two release-picker rows in the season dropdown (search/grab) exist only
 * once a plugin declares them. This mirrors the `media.actions` characterisation
 * style in detail-hero.spec.ts, scoped to the season actions dropdown.
 */

const SEASON: Season = {
  id: 11,
  seasonNumber: 1,
  monitored: false,
  posterUrl: null,
  episodes: [],
};

function makeMedia(overrides: Partial<Media> = {}): Media {
  return {
    id: 5,
    title: 'Title',
    originalTitle: 'Title',
    year: 2020,
    type: 'series',
    tmdbId: 1,
    overview: '',
    status: 'released',
    monitored: true,
    posterUrl: null,
    fanartUrl: null,
    logoUrl: null,
    additionalFanartUrls: [],
    rating: 0,
    runtime: 30,
    files: [],
    seasons: [SEASON],
    qualityProfile: { id: 1, name: 'HD-1080p', cutoff: 1, upgradeAllowed: true, items: [] },
    ...overrides,
  } as Media;
}

interface FixtureOpts {
  registry?: Partial<Record<SlotId, UiContribution[]>>;
  /** A search is open on the selected season. */
  searching?: boolean;
  /** A release grabbed by hand in the modal locks every grab-best. */
  grabBusy?: boolean;
  /** Ids of the groups with a grab-best in flight. */
  bestBusyGroupIds?: ReadonlySet<number>;
  media?: Media;
  grabs?: Partial<ReleaseGrabController>;
  season?: Season;
}

async function createFixture(opts: FixtureOpts = {}): Promise<ComponentFixture<MediaDetailSeasonsComponent>> {
  TestBed.resetTestingModule();
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideRouter([]),
      provideTranslateService({
        lang: 'en',
        loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } },
      }),
      { provide: ServerVersionService, useValue: { supports: () => true } },
      { provide: TvService, useValue: { isTv: () => false } },
      { provide: DownloadManagerService, useValue: { tasks: signal([]) } },
      { provide: DownloadActionsService, useValue: {} },
      { provide: DownloadProgressService, useValue: { progress: signal(new Map()), rereadOnEnd: () => () => {} } },
      { provide: AuthService, useValue: { hasPermission: () => false, sharingDisabled: () => false, user: () => null } },
      { provide: DeviceService, useValue: { input: () => 'mouse', isTouch: () => false } },
      { provide: PlayableMediaService, useValue: { play: () => Promise.resolve() } },
      { provide: AddToPlaylistService, useValue: { open: () => {} } },
      { provide: WatchQueueService, useValue: { offered: () => false } },
      {
        provide: PluginUiRegistryService,
        useValue: { contributionsFor: (slot: SlotId) => opts.registry?.[slot] ?? [], providersFor: () => [] },
      },
      { provide: WantsStore, useValue: { load: async () => {}, wantsOf: () => [WANT] } },
      {
        provide: ReleaseGrabController,
        useValue: {
          search: async () => {},
          grabBest: async () => {},
          isBestBusy: (b: { groupId?: number | null }) => opts.bestBusyGroupIds?.has(b.groupId ?? -1) ?? false,
          isSearching: () => !!opts.searching,
          grabBusy: () => (opts.grabBusy ? 'k' : null),
          ...opts.grabs,
        },
      },
    ],
  });

  const fixture = TestBed.createComponent(MediaDetailSeasonsComponent);
  fixture.componentRef.setInput('media', opts.media ?? makeMedia());
  fixture.componentRef.setInput('selectedSeason', opts.season ?? SEASON);
  fixture.componentRef.setInput('activeSeasonId', (opts.season ?? SEASON).id);
  fixture.componentRef.setInput('filteredEpisodes', []);

  fixture.detectChanges();
  await fixture.whenStable();
  fixture.detectChanges();
  return fixture;
}

/** Opens the season-actions menu and returns its rows, submenu flyouts included (each popover is relocated under <html>). */
function seasonDropdownItems(fixture: ComponentFixture<MediaDetailSeasonsComponent>): HTMLButtonElement[] {
  fixture.componentInstance.seasonMenuOpen.set(true);
  fixture.detectChanges();
  return Array.from(document.querySelectorAll('app-popover-menu .dropdown-item')) as HTMLButtonElement[];
}

function seasonDropdownLabels(fixture: ComponentFixture<MediaDetailSeasonsComponent>): string[] {
  return seasonDropdownItems(fixture).map(
    (el) => (el.querySelector(':scope > span:not(.badge)') ?? el).textContent?.trim() ?? '',
  );
}

const SEASON_ACTIONS_REGISTRY: Partial<Record<SlotId, UiContribution[]>> = {
  'media.group.actions': [
    {
      id: 'fliks.acme.season-search',
      slot: 'media.group.actions',
      weight: 500,
      labelKey: 'x.search_releases',
      icon: 'package',
      action: { kind: 'action', actionId: 'group.search-releases' },
    },
    {
      id: 'fliks.acme.season-grab',
      slot: 'media.group.actions',
      weight: 600,
      labelKey: 'x.grab_best',
      icon: 'download',
      action: { kind: 'action', actionId: 'group.grab-best' },
    },
  ],
};

describe('MediaDetailSeasonsComponent, media.group.actions is plugin-only', () => {

  it('VERDICT: with no plugin installed, no release-picker row renders in the season dropdown', async () => {
    const fixture = await createFixture();
    const labels = seasonDropdownLabels(fixture);
    expect(labels).not.toContain('x.search_releases');
    expect(labels).not.toContain('x.grab_best');
  });

  it('a plugin contribution surfaces both season actions and routes clicks to the release picker', async () => {
    const grabs = { search: vi.fn(async () => {}), grabBest: vi.fn(async () => {}) };
    const fixture = await createFixture({ registry: SEASON_ACTIONS_REGISTRY, grabs });
    const labels = seasonDropdownLabels(fixture);
    const searchIdx = labels.indexOf('x.search_releases');
    const grabIdx = labels.indexOf('x.grab_best');
    expect(searchIdx).toBeGreaterThanOrEqual(0);
    expect(grabIdx).toBeGreaterThanOrEqual(0);

    const items = seasonDropdownItems(fixture);
    items[searchIdx].click();
    items[grabIdx].click();

    const base = { mediaId: 5, kind: 'series', level: 'group', groupId: SEASON.id };
    expect(grabs.search).toHaveBeenCalledWith(base, [WANT]);
    expect(grabs.grabBest).toHaveBeenCalledWith(base, [WANT]);
  });

  it('the picker search and grab state still drive the busy spinner + disabled state for the plugin-contributed rows', async () => {
    // Busy swaps the icon slot for a spinner, which shifts the label lookup — locate
    // rows by index from an idle fixture rather than by their now-blank label.
    const idle = await createFixture({ registry: SEASON_ACTIONS_REGISTRY });
    const idleLabels = seasonDropdownLabels(idle);
    const searchIdx = idleLabels.indexOf('x.search_releases');
    const grabIdx = idleLabels.indexOf('x.grab_best');
    expect(seasonDropdownItems(idle)[searchIdx].disabled).toBe(false);
    expect(seasonDropdownItems(idle)[grabIdx].disabled).toBe(false);

    const busySearch = await createFixture({
      registry: SEASON_ACTIONS_REGISTRY,
      searching: true,
    });
    expect(seasonDropdownItems(busySearch)[searchIdx].disabled).toBe(true);
    expect(seasonDropdownItems(busySearch)[grabIdx].disabled).toBe(false);

    const busyGrab = await createFixture({ registry: SEASON_ACTIONS_REGISTRY, grabBusy: true });
    expect(seasonDropdownItems(busyGrab)[grabIdx].disabled).toBe(true);
    expect(seasonDropdownItems(busyGrab)[searchIdx].disabled).toBe(false);
  });

  it('VERDICT: a grab-best running on another season leaves this one clickable', async () => {
    const idle = await createFixture({ registry: SEASON_ACTIONS_REGISTRY });
    const grabIdx = seasonDropdownLabels(idle).indexOf('x.grab_best');

    const own = await createFixture({
      registry: SEASON_ACTIONS_REGISTRY,
      bestBusyGroupIds: new Set([SEASON.id]),
    });
    expect(seasonDropdownItems(own)[grabIdx].disabled).toBe(true);

    const other = await createFixture({
      registry: SEASON_ACTIONS_REGISTRY,
      bestBusyGroupIds: new Set([SEASON.id + 1]),
    });
    expect(seasonDropdownItems(other)[grabIdx].disabled).toBe(false);
  });
});

describe('MediaDetailSeasonsComponent, Files status row', () => {
  it('unfolds the Files row of a monitored season and opens the tracking modal with the season scope', async () => {
    const season = { ...SEASON, seasonNumber: 3, monitored: true };
    const fixture = await createFixture({ season, media: makeMedia({ seasons: [season] }) });
    const files = seasonDropdownLabels(fixture).indexOf('media_detail.files_group');
    expect(files).toBeGreaterThanOrEqual(0);
    seasonDropdownItems(fixture)[files].click();
    fixture.detectChanges();

    const labels = seasonDropdownLabels(fixture);
    expect(labels).not.toContain('x.search_releases');
    seasonDropdownItems(fixture)[labels.lastIndexOf('tracking.menu_item')].click();
    expect(TestBed.inject(TrackingModalService).request()).toMatchObject({ mediaId: 5, scope: { kind: 'season', seasonNumber: 3 } });
  });
});

describe('MediaDetailSeasonsComponent — unreleased greyscale', () => {
  const future = '2999-01-01';
  const ep = (id: number, episodeNumber: number, hasFile: boolean) =>
    ({ id, episodeNumber, hasFile, airDate: future, monitored: true }) as Episode;

  it('keeps colour on an unreleased episode whose file is already there', async () => {
    // The air date is the source's view, and the video can land before it.
    const fixture = await createFixture();

    expect(fixture.componentInstance.episodeGrayscale(ep(9, 3, true))).toBe(false);
    expect(fixture.componentInstance.episodeGrayscale(ep(10, 4, false))).toBe(true);
  });
});

describe('MediaDetailSeasonsComponent — episode dimming', () => {
  const ep = (monitored: boolean) => ({ id: 1, monitored }) as Episode;
  const withSeason = (seasonMonitored: boolean, seriesMonitoring: Media['monitoring'] = 'partial') => {
    const season = { ...SEASON, monitored: seasonMonitored, episodes: [ep(false)] };
    return { media: makeMedia({ monitored: true, monitoring: seriesMonitoring, seasons: [season] }), season };
  };

  it('dims an unmonitored episode of a monitored season', async () => {
    const fixture = await createFixture(withSeason(true));
    expect(fixture.componentInstance.episodeDimmed(ep(false))).toBe(true);
  });

  it('leaves a monitored episode alone', async () => {
    const fixture = await createFixture(withSeason(true));
    expect(fixture.componentInstance.episodeDimmed(ep(true))).toBe(false);
  });

  it('dims nothing in an unmonitored season, even when the series is partially monitored', async () => {
    const fixture = await createFixture(withSeason(false));
    expect(fixture.componentInstance.episodeDimmed(ep(false))).toBe(false);
  });
});

describe('MediaDetailSeasonsComponent — unmonitored marker', () => {
  const season = (...files: boolean[]) =>
    ({ ...SEASON, monitored: false, episodes: files.map((hasFile, i) => ({ id: i, hasFile }) as Episode) });

  it('hides it once every episode of the season is on disk', async () => {
    const fixture = await createFixture();
    expect(fixture.componentInstance.showUnmonitored(season(true, true))).toBe(false);
    expect(fixture.componentInstance.showUnmonitored(season(true, false))).toBe(true);
    expect(fixture.componentInstance.showUnmonitored(season())).toBe(true);
  });
});
