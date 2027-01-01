import { provideZonelessChangeDetection } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { provideRouter, Router } from '@angular/router';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { vi } from 'vitest';
import { MediaCardComponent } from './media-card';
import { DownloadProgressService } from '../../../core/services/download-progress.service';
import { DisplaySettingsService } from '../../../core/services/display-settings.service';
import { StreamingApiService } from '../../../core/services/api/streaming-api.service';
import { Media, MediaService } from '../../../core/services/api/media.service';
import { AddToPlaylistService } from '../../../core/services/add-to-playlist.service';
import { WatchQueueService } from '../../../core/services/watch-queue.service';
import { ShareService } from '../../../core/services/share.service';
import { ServerVersionService } from '../../../core/services/server-version.service';
import { TvService } from '../../../core/services/tv.service';
import { AuthService } from '../../../core/services/auth.service';
import { DeviceService } from '../../../core/services/device.service';
import { MediaStartService } from '../../../core/services/media-start.service';
import { NavbarService } from '../../../core/services/navbar.service';
import { PluginUiRegistryService } from '../../../core/plugin-ui/plugin-ui-registry.service';
import type { SlotId, UiContribution } from '@fliks/plugin-ui';
import { clearPosterStamps, stampPoster } from '../../utils/view-transition';
import type { BookListInfo } from '../../../core/services/api/books.models';
import { bookListInfoFixture } from '../../../testing/books.fixtures';

/**
 * Characterisation test for the card's contextual actions menu. Captures the
 * action list as data ({labelKey, icon, tone}) plus each handler's real side
 * effect, across every distinct input combination a real caller uses today
 * (grepped from home/library/search/media-detail/media-detail-seasons) — a
 * silent change in what a viewer sees, or in what a row's click actually
 * does, fails here.
 *
 * `PluginUiRegistryService` is provided (empty by default) so this file
 * keeps passing whether or not the component consumes it.
 */

interface Role {
  isTv?: boolean;
  sharingDisabled?: boolean;
  isAdmin?: boolean;
  /** A server with the video queue, this account's device selected. */
  queue?: boolean;
}
const FULL_MEMBER: Role = {};
const TV_VIEWER: Role = { isTv: true };
const SHARING_DISABLED: Role = { sharingDisabled: true };
const ADMIN: Role = { isAdmin: true };

interface Harness {
  fixture: ComponentFixture<MediaCardComponent>;
  router: Router;
  addToPlaylist: { open: ReturnType<typeof vi.fn> };
  recommend: { open: ReturnType<typeof vi.fn> };
  mediaStart: { start: ReturnType<typeof vi.fn> };
  watchQueue: { offered: () => boolean; add: ReturnType<typeof vi.fn> };
}

async function createFixture(
  role: Role,
  inputs: Record<string, unknown>,
  registry: Partial<Record<SlotId, UiContribution[]>> = {},
): Promise<Harness> {
  const addToPlaylist = { open: vi.fn() };
  const watchQueue = { offered: () => !!role.queue, add: vi.fn() };
  const mediaStart = { start: vi.fn().mockResolvedValue(undefined) };
  const navbar = { markAsBackNavigation: vi.fn() };

  TestBed.resetTestingModule();
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideRouter([]),
      provideTranslateService({
        lang: 'en',
        loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } },
      }),
      { provide: TvService, useValue: { isTv: () => !!role.isTv } },
      { provide: StreamingApiService, useValue: { warmPlaybackState: vi.fn() } },
      {
        provide: AuthService,
        useValue: {
          hasPermission: () => !!role.isAdmin,
          sharingDisabled: () => !!role.sharingDisabled,
          user: () => null,
        },
      },
      { provide: DeviceService, useValue: { input: () => 'mouse', isTouch: () => false, isTv: () => !!role.isTv, isDesktopNative: () => false } },
      { provide: AddToPlaylistService, useValue: addToPlaylist },
      { provide: WatchQueueService, useValue: watchQueue },
      { provide: ServerVersionService, useValue: { supports: () => true } },
      { provide: MediaStartService, useValue: mediaStart },
      { provide: NavbarService, useValue: navbar },
      {
        provide: PluginUiRegistryService,
        useValue: { contributionsFor: (slot: SlotId) => registry[slot] ?? [] },
      },
    ],
  });

  const fixture = TestBed.createComponent(MediaCardComponent);
  for (const [key, value] of Object.entries(inputs)) {
    fixture.componentRef.setInput(key, value);
  }
  const router = TestBed.inject(Router);

  fixture.detectChanges();
  await fixture.whenStable();
  fixture.detectChanges();

  const recommend = { open: vi.spyOn(TestBed.inject(ShareService), 'open') };
  return { fixture, router, addToPlaylist, recommend, mediaStart, watchQueue };
}

function makeMedia(overrides: Partial<Media> = {}): Media {
  return {
    id: 5,
    title: 'Title',
    originalTitle: 'Title',
    year: 2020,
    type: 'movie',
    tmdbId: 1,
    overview: '',
    status: 'released',
    monitored: true,
    posterUrl: null,
    fanartUrl: null,
    logoUrl: null,
    additionalFanartUrls: [],
    rating: 0,
    runtime: 90,
    files: [],
    ...overrides,
  } as Media;
}

interface Shape {
  labelKey: string | undefined;
  icon: string | undefined;
  tone: string;
}

/* eslint-disable @typescript-eslint/no-explicit-any */
function actions(h: Harness): any[] {
  return (h.fixture.componentInstance as any).cardActions();
}
function shapes(h: Harness): Shape[] {
  return actions(h).map((a) => ({ labelKey: a.labelKey, icon: a.icon, tone: a.tone ?? 'default' }));
}
function labels(h: Harness): (string | undefined)[] {
  return shapes(h).map((s) => s.labelKey);
}
function findAction(h: Harness, labelKey: string): any {
  return actions(h).find((a) => a.labelKey === labelKey);
}
/* eslint-enable @typescript-eslint/no-explicit-any */

describe('MediaCardComponent hand-over', () => {
  it('keeps the long lists out of the browser history and passes the whole title by reference', async () => {
    const media = { id: 4, type: 'series', title: 'Placeholder', files: [{ id: 1 }], seasons: [{ id: 2 }] };
    const card = (await createFixture(FULL_MEMBER, { media })).fixture.componentInstance;

    expect(JSON.parse(JSON.stringify(card.navState()))).toEqual({ media: { id: 4, type: 'series', title: 'Placeholder' } });
    expect((card.navInfo() as { media: unknown }).media).toBe(media);
  });
});

describe('MediaCardComponent — card.actions characterisation', () => {
  it('continue-watching row (home.html): play-intent + playlist target + dismissable + interactiveWatched', async () => {
    const h = await createFixture(FULL_MEMBER, {
      link: ['/movies', '7'],
      playlistMediaId: 7,
      playlistEpisodeId: 3,
      playable: true,
      dismissable: true,
      interactiveWatched: true,
      clickIntent: 'play',
    });
    expect(shapes(h)).toEqual([
      { labelKey: 'media_card.action_play', icon: 'play', tone: 'default' },
      { labelKey: 'media_card.action_open', icon: 'external-link', tone: 'default' },
      { labelKey: 'share.menu_item', icon: 'share-2', tone: 'default' },
      { labelKey: 'media_detail.add_to_list', icon: 'list-plus', tone: 'default' },
      { labelKey: 'media_card.mark_watched', icon: 'eye', tone: 'default' },
      { labelKey: 'media_card.remove_from_list', icon: 'trash-2', tone: 'danger' },
    ]);
  });

  it('recommendation row (home.html), available: extraActions + dismissable, no interactiveWatched', async () => {
    const h = await createFixture(FULL_MEMBER, {
      link: ['/movies', '9'],
      playlistMediaId: 9,
      status: null,
      playable: true,
      dismissable: true,
      extraActions: [{ labelKey: 'media_card.mark_watched', icon: 'eye', run: () => {} }],
    });
    expect(labels(h)).toEqual([
      'media_card.action_play',
      'media_card.action_open',
      'share.menu_item',
      'media_detail.add_to_list',
      'media_card.mark_watched',
      'media_card.remove_from_list',
    ]);
  });

  it('recommendation row, unavailable: Play drops out, the rest holds', async () => {
    const h = await createFixture(FULL_MEMBER, {
      link: ['/movies', '9'],
      playlistMediaId: 9,
      playable: false,
      dismissable: true,
      extraActions: [{ labelKey: 'media_card.mark_watched', icon: 'eye', run: () => {} }],
    });
    expect(labels(h)).toEqual([
      'media_card.action_open',
      'share.menu_item',
      'media_detail.add_to_list',
      'media_card.mark_watched',
      'media_card.remove_from_list',
    ]);
  });

  it('library/search grid card with files: [media]-driven, interactiveWatched on, never dismissable', async () => {
    const h = await createFixture(FULL_MEMBER, {
      media: makeMedia({ id: 5, files: [{ id: 1, quality: '1080p', relativePath: 'x', size: 1 }] }),
      status: null,
      interactiveWatched: true,
    });
    expect(labels(h)).toEqual([
      'media_card.action_play',
      'media_card.action_open',
      'share.menu_item',
      'media_detail.add_to_list',
      'media_card.mark_watched',
      'media_detail.files_group',
    ]);
  });

  it('library/search grid card, missing files, read-only (interactiveWatched off)', async () => {
    const h = await createFixture(FULL_MEMBER, {
      media: makeMedia({ id: 5, files: [] }),
      status: null,
      interactiveWatched: false,
    });
    // A `[media]`-driven card carries the monitored flag and a media type, so the
    // rows gated on those reach it too - the same list as the detail menu, minus
    // what this surface has no handler for.
    expect(labels(h)).toEqual([
      'media_card.action_open',
      'share.menu_item',
      'media_detail.add_to_list',
      'media_detail.files_group',
    ]);
  });

  it('marks a title without its file with its acquisition icon on the poster, as on its page', async () => {
    const lastSearch = { at: '2026-01-01T00:00:00.000Z', outcome: 'none' as const, found: 0, eligible: 0, rejections: [], nextAt: null };
    const media = makeMedia({ id: 5, files: [], releaseDate: '2020-01-01', acquisition: { lastSearch, transfer: null } } as Partial<Media>);
    const h = await createFixture(FULL_MEMBER, { media, status: null });
    const el = h.fixture.nativeElement as HTMLElement;
    expect(el.querySelector('figure app-acquisition-line svg.lucide-search-x')).not.toBeNull();
    expect(el.querySelector('figure svg.lucide-circle-x')).toBeNull();
  });

  it('turns the icon of a search under way', async () => {
    const media = makeMedia({ id: 5, files: [], releaseDate: '2020-01-01' } as Partial<Media>);
    const h = await createFixture(FULL_MEMBER, { media, status: null });
    TestBed.inject(DownloadProgressService).applyProgress({
      mediaId: 5,
      mediaType: media.type,
      downloads: [{ ref: 'search::', progress: 0, dlspeed: 0, eta: 0, state: 'searching' }],
    });
    h.fixture.detectChanges();
    const svg = (h.fixture.nativeElement as HTMLElement).querySelector('figure app-acquisition-line svg')!;
    expect(svg.classList).toContain('animate-spin');
    expect(svg.classList).toContain('size-5');
  });

  it('draws no acquisition icon on a title that has its file', async () => {
    const h = await createFixture(FULL_MEMBER, { media: makeMedia({ id: 5, files: [{ id: 1 }] as Media['files'] }), status: null });
    expect((h.fixture.nativeElement as HTMLElement).querySelector('figure app-acquisition-line svg')).toBeNull();
  });

  it('an album card shows no Files status row, the server tracks video kinds only', async () => {
    const h = await createFixture(FULL_MEMBER, { media: makeMedia({ id: 5, type: 'album' as Media['type'], files: [] }), status: null });
    expect(labels(h)).not.toContain('media_detail.files_group');
  });

  it('episode row (media-detail-seasons) with a file: play-intent via clickIntent, playlist target from ids', async () => {
    const h = await createFixture(FULL_MEMBER, {
      link: ['/series', '1', 'episode', '2'],
      playlistMediaId: 1,
      playlistEpisodeId: 2,
      playable: true,
      interactiveWatched: true,
      clickIntent: 'play',
    });
    expect(labels(h)).toEqual([
      'media_card.action_play',
      'media_card.action_open',
      'share.menu_item',
      'media_detail.add_to_list',
      'media_card.mark_watched',
    ]);
  });

  it('episode row, no file: Play and the watched toggle drop out; the playlist target survives on ids alone', async () => {
    const h = await createFixture(FULL_MEMBER, {
      link: ['/series', '1', 'episode', '2'],
      playlistMediaId: 1,
      playlistEpisodeId: 2,
      playable: false,
      interactiveWatched: false,
      clickIntent: 'open',
    });
    expect(labels(h)).toEqual(['media_card.action_open', 'share.menu_item', 'media_detail.add_to_list']);
  });

  it('season card (media-detail): interactiveWatched only, no playlist target — Add/Recommend absent without an id', async () => {
    const h = await createFixture(FULL_MEMBER, {
      link: ['/series', '1', 'season', '2'],
      interactiveWatched: true,
      status: null,
    });
    expect(shapes(h)).toEqual([
      { labelKey: 'media_card.action_open', icon: 'external-link', tone: 'default' },
      { labelKey: 'media_card.mark_watched', icon: 'eye', tone: 'default' },
    ]);
  });

  it('season card already watched: the toggle swaps to unwatched/eye-off', async () => {
    const h = await createFixture(FULL_MEMBER, {
      link: ['/series', '1', 'season', '2'],
      interactiveWatched: true,
      status: 'watched',
    });
    expect(shapes(h)).toContainEqual({ labelKey: 'media_card.mark_unwatched', icon: 'eye-off', tone: 'default' });
  });

  it('minimal card (person/profile/search-external): link only — Open is the sole action', async () => {
    const h = await createFixture(FULL_MEMBER, { link: ['/movies', '3'] });
    expect(labels(h)).toEqual(['media_card.action_open']);
  });

  it('a card with no link and nothing else offers no actions at all', async () => {
    const h = await createFixture(FULL_MEMBER, {});
    expect(labels(h)).toEqual([]);
  });
});

describe('MediaCardComponent — card.actions role variance (Recommend only)', () => {
  const base = { link: ['/movies', '7'], playlistMediaId: 7, playable: true };

  it('full member sees Recommend', async () => {
    const h = await createFixture(FULL_MEMBER, base);
    expect(labels(h)).toContain('share.menu_item');
  });
  it('TV viewer never sees Recommend', async () => {
    const h = await createFixture(TV_VIEWER, base);
    expect(labels(h)).not.toContain('share.menu_item');
  });
  it('a sharing-disabled viewer never sees Recommend', async () => {
    const h = await createFixture(SHARING_DISABLED, base);
    expect(labels(h)).not.toContain('share.menu_item');
  });
});

describe('MediaCardComponent — card action handlers do what their row promises', () => {
  it('Play (play-intent) triggers the card click path — parent owns navigation via `clicked`, not a route push', async () => {
    const h = await createFixture(FULL_MEMBER, { link: ['/movies', '7'], playable: true, clickIntent: 'play' });
    const navigateSpy = vi.spyOn(h.router, 'navigate').mockResolvedValue(true);
    let clicked = false;
    h.fixture.componentInstance.clicked.subscribe(() => (clicked = true));
    findAction(h, 'media_card.action_play').run();
    expect(clicked).toBe(true);
    expect(navigateSpy).not.toHaveBeenCalled();
  });

  it('Play (non-play-intent) delegates to PlayableMediaService via a media file', async () => {
    const h = await createFixture(FULL_MEMBER, {
      media: makeMedia({ files: [{ id: 42, quality: '1080p', relativePath: 'x', size: 1 }] }),
    });
    findAction(h, 'media_card.action_play').run();
    expect(h.mediaStart.start).toHaveBeenCalled();
  });

  it('Play on a book delegates to the kind-aware start, and a book with no part has no Play', async () => {
    const book = { authors: [], series: null, formats: ['text'], lastFamily: null };
    const h = await createFixture(FULL_MEMBER, { media: { ...makeMedia({ type: 'book' }), book } as Media });
    findAction(h, 'media_card.action_play').run();
    expect(h.mediaStart.start).toHaveBeenCalled();
    const none = await createFixture(FULL_MEMBER, { media: { ...makeMedia({ type: 'book' }), book: { ...book, formats: [] } } as Media });
    expect(labels(none)).not.toContain('media_card.action_play');
  });

  it('Open navigates to the detail link', async () => {
    const h = await createFixture(FULL_MEMBER, { link: ['/movies', '7'] });
    const navigateSpy = vi.spyOn(h.router, 'navigate').mockResolvedValue(true);
    findAction(h, 'media_card.action_open').run();
    expect(navigateSpy).toHaveBeenCalledWith(['/movies', '7'], expect.anything());
  });

  it('an episode card hands the still over, not a Media stub', async () => {
    const h = await createFixture(FULL_MEMBER, {
      link: ['/series', '5', 'episode', '42'],
      imageUrl: '/still.jpg',
    });
    const navigateSpy = vi.spyOn(h.router, 'navigate').mockResolvedValue(true);
    findAction(h, 'media_card.action_open').run();
    // The episode page resolves its episode out of the season tree, so it can
    // only use the still: it feeds the skeleton that carries the poster morph.
    expect(navigateSpy).toHaveBeenCalledWith(
      ['/series', '5', 'episode', '42'],
      expect.objectContaining({
        state: {
          episode: { id: 42, stillUrl: '/still.jpg', title: expect.anything(), label: null },
        },
      }),
    );
  });

  it('warms the media read on press, only for a detail link it opens', async () => {
    const press = async (inputs: Record<string, unknown>) => {
      const h = await createFixture(FULL_MEMBER, inputs);
      const getOne = vi.spyOn(TestBed.inject(MediaService), 'getOne').mockResolvedValue(makeMedia());
      (h.fixture.nativeElement as HTMLElement).querySelector('figure')!.dispatchEvent(new Event('pointerdown'));
      return getOne;
    };
    expect(await press({ link: ['/series', '5', 'episode', '42'] })).toHaveBeenCalledWith(5);
    expect(await press({ link: ['/movies', '7'], clickIntent: 'play' })).not.toHaveBeenCalled();
    expect(await press({ link: ['/people', '7'] })).not.toHaveBeenCalled();
  });

  it('warms on a touch that holds or clicks, not on one that scrolls', async () => {
    const h = await createFixture(FULL_MEMBER, { link: ['/movies', '7'] });
    const getOne = vi.spyOn(TestBed.inject(MediaService), 'getOne').mockResolvedValue(makeMedia());
    vi.spyOn(TestBed.inject(Router), 'navigate').mockResolvedValue(true);
    const figure = (h.fixture.nativeElement as HTMLElement).querySelector('figure')!;
    const press = () => figure.dispatchEvent(Object.assign(new Event('pointerdown'), { pointerType: 'touch' }));
    vi.useFakeTimers();
    try {
      press();
      figure.dispatchEvent(new Event('pointercancel'));
      vi.advanceTimersByTime(100);
      expect(getOne).not.toHaveBeenCalled();
      press();
      figure.click();
      vi.advanceTimersByTime(100);
      expect(getOne).toHaveBeenCalledOnce();
      press();
      vi.advanceTimersByTime(100);
      expect(getOne).toHaveBeenCalledTimes(2);
    } finally {
      vi.useRealTimers();
    }
  });

  it('warms the media read on TV once the focus holds, not when it moves on', async () => {
    const h = await createFixture(TV_VIEWER, { link: ['/movies', '7'] });
    const getOne = vi.spyOn(TestBed.inject(MediaService), 'getOne').mockResolvedValue(makeMedia());
    const figure = (h.fixture.nativeElement as HTMLElement).querySelector('figure')!;
    vi.useFakeTimers();
    try {
      figure.dispatchEvent(new FocusEvent('focusin', { bubbles: true }));
      vi.advanceTimersByTime(300);
      figure.dispatchEvent(new FocusEvent('focusout', { bubbles: true }));
      vi.advanceTimersByTime(400);
      expect(getOne).not.toHaveBeenCalled();
      figure.dispatchEvent(new FocusEvent('focusin', { bubbles: true }));
      vi.advanceTimersByTime(400);
      expect(getOne).toHaveBeenCalledWith(7);
      expect(TestBed.inject(StreamingApiService).warmPlaybackState).toHaveBeenCalledWith(7, false);
    } finally {
      vi.useRealTimers();
    }
  });

  it('a feed-row card hands the fanart over beside the poster', async () => {
    const h = await createFixture(FULL_MEMBER, {
      link: ['/movies', '7'],
      imageUrl: '/poster.jpg',
      fanartUrl: '/fanart.jpg',
    });
    const navigateSpy = vi.spyOn(h.router, 'navigate').mockResolvedValue(true);
    findAction(h, 'media_card.action_open').run();
    // The detail hero renders `fanartUrl ?? posterUrl`, so a rail that only
    // handed the poster morphed a portrait card into the landscape hero box.
    expect(navigateSpy).toHaveBeenCalledWith(
      ['/movies', '7'],
      expect.objectContaining({
        state: {
          media: expect.objectContaining({ posterUrl: '/poster.jpg', fanartUrl: '/fanart.jpg' }),
        },
      }),
    );
  });

  it('Add to playlist opens the modal with the resolved target', async () => {
    const h = await createFixture(FULL_MEMBER, { link: ['/movies', '7'], playlistMediaId: 7 });
    findAction(h, 'media_detail.add_to_list').run();
    expect(h.addToPlaylist.open).toHaveBeenCalledWith({ mediaId: 7 });
  });

  it('Recommend opens the modal with the resolved target', async () => {
    const h = await createFixture(FULL_MEMBER, { link: ['/movies', '7'], playlistMediaId: 7 });
    findAction(h, 'share.menu_item').run();
    expect(h.recommend.open).toHaveBeenCalledWith(expect.objectContaining({ targets: [{ mediaId: 7 }], recommend: { mediaId: 7 } }));
  });

  it('names the kind of a card that only has ids, from where it leads', async () => {
    const h = await createFixture(FULL_MEMBER, { link: ['/podcasts', '7'], playlistMediaId: 7 });
    findAction(h, 'share.menu_item').run();
    expect(h.recommend.open).toHaveBeenCalledWith(expect.objectContaining({ type: 'podcast' }));
  });

  it('flags a film without a file as nothing to play', async () => {
    const h = await createFixture(FULL_MEMBER, { media: makeMedia({ files: [] }) });
    findAction(h, 'share.menu_item').run();
    expect(h.recommend.open).toHaveBeenCalledWith(expect.objectContaining({ nothingToPlay: true }));
  });

  it('the watched toggle emits the target state', async () => {
    const h = await createFixture(FULL_MEMBER, { link: ['/movies', '7'], interactiveWatched: true, status: null });
    let emitted: boolean | undefined;
    h.fixture.componentInstance.watchedToggled.subscribe((v: boolean) => (emitted = v));
    findAction(h, 'media_card.mark_watched').run();
    expect(emitted).toBe(true);
  });

  it('Remove emits dismissed', async () => {
    const h = await createFixture(FULL_MEMBER, { link: ['/movies', '7'], dismissable: true });
    let dismissed = false;
    h.fixture.componentInstance.dismissed.subscribe(() => (dismissed = true));
    findAction(h, 'media_card.remove_from_list').run();
    expect(dismissed).toBe(true);
  });

  it('an extraActions row runs the caller-supplied callback verbatim, untouched by the registry', async () => {
    const run = vi.fn();
    const h = await createFixture(FULL_MEMBER, {
      link: ['/movies', '9'],
      dismissable: true,
      extraActions: [{ labelKey: 'x.custom', icon: 'eye', run }],
    });
    findAction(h, 'x.custom').run();
    expect(run).toHaveBeenCalled();
  });
});

// ── New in this PR: merging with plugin contributions. Meaningless before the
// registry existed, so these are additions, not part of the characterisation set above.

describe('MediaCardComponent: add to queue', () => {
  const QUEUE: Role = { queue: true };
  const file = { id: 1 } as never;

  it.each([
    ['a film', { media: makeMedia({ files: [file] }) }, { mediaId: 5 }],
    ['a series', { media: makeMedia({ type: 'series', files: [file] }) }, { mediaId: 5 }],
    ['an episode', { playlistMediaId: 7, playlistEpisodeId: 3, playable: true }, { episodeId: 3 }],
  ])('queues %s', async (_what, inputs, target) => {
    const h = await createFixture(QUEUE, inputs);
    expect(labels(h).filter((l) => l === 'queue.add')).toHaveLength(1);
    findAction(h, 'queue.add').run();
    expect(h.watchQueue.add).toHaveBeenCalledWith(target);
  });

  it('is not offered for a title with no file, or where the queue is not offered', async () => {
    expect(labels(await createFixture(QUEUE, { media: makeMedia() }))).not.toContain('queue.add');
    expect(labels(await createFixture(QUEUE, { media: makeMedia({ type: 'series' }) }))).not.toContain('queue.add');
    expect(labels(await createFixture(FULL_MEMBER, { media: makeMedia({ files: [file] }) }))).not.toContain('queue.add');
  });
});

describe('MediaCardComponent — card.actions merges with plugin contributions', () => {
  it('sorts a plugin item into position by weight, between two core items', async () => {
    const h = await createFixture(
      FULL_MEMBER,
      { link: ['/movies', '7'], playlistMediaId: 7, playable: true },
      {
        'card.actions': [
          {
            id: 'fliks.acme.before',
            slot: 'card.actions',
            weight: 120,
            labelKey: 'x.before',
            action: { kind: 'route', path: '/plugins/acme/before' },
          },
          {
            id: 'fliks.acme.between',
            slot: 'card.actions',
            weight: 250,
            labelKey: 'x.between',
            action: { kind: 'route', path: '/plugins/acme/between' },
          },
          {
            id: 'fliks.acme.after',
            slot: 'card.actions',
            weight: 990,
            labelKey: 'x.after',
            action: { kind: 'route', path: '/plugins/acme/after' },
          },
        ],
      },
    );
    // Bracketed by two contributions of its own, so the assertion is about the
    // weight sort and nothing else — adding a core row cannot move it.
    const shown = labels(h);
    const at = (label: string) => shown.indexOf(label);
    expect(at('x.before')).toBeGreaterThanOrEqual(0);
    expect(at('x.between')).toBeGreaterThan(at('x.before'));
    expect(at('x.after')).toBeGreaterThan(at('x.between'));
    // and still interleaved with core's own rows, not appended after them
    expect(at('x.between')).toBeGreaterThan(at('media_card.action_open'));
  });

  it('a route-kind plugin action navigates on click', async () => {
    const h = await createFixture(
      FULL_MEMBER,
      {},
      {
        'card.actions': [
          { id: 'fliks.acme.route', slot: 'card.actions', weight: 50, labelKey: 'x.route', action: { kind: 'route', path: '/plugins/acme' } },
        ],
      },
    );
    const navigateSpy = vi.spyOn(h.router, 'navigate').mockResolvedValue(true);
    findAction(h, 'x.route').run();
    expect(navigateSpy).toHaveBeenCalledWith(['/plugins/acme']);
  });

  it('an unrecognised icon passes through as data — the generic-glyph fallback is the panel template\'s job', async () => {
    const h = await createFixture(
      FULL_MEMBER,
      {},
      {
        'card.actions': [
          { id: 'fliks.acme.weird-icon', slot: 'card.actions', weight: 50, labelKey: 'x.weird', icon: 'not-a-real-lucide-name', action: { kind: 'route', path: '/x' } },
        ],
      },
    );
    expect(findAction(h, 'x.weird').icon).toBe('not-a-real-lucide-name');
  });

  it('VERDICT: an unknown actionId renders no row — fail closed, not a dead click', async () => {
    const h = await createFixture(
      FULL_MEMBER,
      {},
      {
        'card.actions': [
          { id: 'fliks.acme.bogus-action', slot: 'card.actions', weight: 50, labelKey: 'x.bogus', action: { kind: 'action', actionId: 'card.something-invented' } },
        ],
      },
    );
    expect(labels(h)).not.toContain('x.bogus');
  });

  it('VERDICT: an unrecognised action.kind renders no row', async () => {
    const h = await createFixture(
      FULL_MEMBER,
      {},
      {
        'card.actions': [
          { id: 'fliks.acme.broken', slot: 'card.actions', weight: 50, labelKey: 'x.broken', action: { kind: 'bogus' } as never },
        ],
      },
    );
    expect(labels(h)).not.toContain('x.broken');
  });

  it('a plugin can reuse a core actionId (its handler), but must bring its own `when` — core\'s `when` is per-contribution, not per-actionId', async () => {
    const gatedRegistry = {
      'card.actions': [
        {
          id: 'fliks.acme.remove-alias',
          slot: 'card.actions' as const,
          weight: 850,
          labelKey: 'x.remove_alias',
          when: ['isTv' as const],
          action: { kind: 'action' as const, actionId: 'media.remove' },
        },
      ],
    };
    const notDismissable = await createFixture(FULL_MEMBER, { link: ['/movies', '7'], dismissable: false }, gatedRegistry);
    expect(labels(notDismissable)).not.toContain('x.remove_alias');

    const dismissableButNotTv = await createFixture(FULL_MEMBER, { link: ['/movies', '7'], dismissable: true }, gatedRegistry);
    expect(labels(dismissableButNotTv)).not.toContain('x.remove_alias');

    const dismissableAndTv = await createFixture(TV_VIEWER, { link: ['/movies', '7'], dismissable: true }, gatedRegistry);
    expect(labels(dismissableAndTv)).toContain('x.remove_alias');
  });

  it('a plugin cannot widen a core action: an alias with no `when` stays hidden from a role core hides it from (read-only), and shows for one core shows it to (can-delete)', async () => {
    const wideOpen = {
      'card.actions': [
        {
          id: 'fliks.acme.remove-wide',
          slot: 'card.actions' as const,
          weight: 850,
          labelKey: 'x.remove_wide',
          action: { kind: 'action' as const, actionId: 'media.remove' },
        },
      ],
    };
    const readOnly = await createFixture(FULL_MEMBER, { link: ['/movies', '7'], dismissable: false }, wideOpen);
    expect(labels(readOnly)).not.toContain('x.remove_wide');

    const canDelete = await createFixture(FULL_MEMBER, { link: ['/movies', '7'], dismissable: true }, wideOpen);
    expect(labels(canDelete)).toContain('x.remove_wide');

    // The alias's own handler is core's Remove handler — clicking it still emits `dismissed`.
    let dismissed = false;
    canDelete.fixture.componentInstance.dismissed.subscribe(() => (dismissed = true));
    findAction(canDelete, 'x.remove_wide').run();
    expect(dismissed).toBe(true);
  });

  it('the metadata group needs a library row: offered on a card bound to media, absent on a search-page card without one', async () => {
    const inLibrary = await createFixture(ADMIN, { media: makeMedia(), link: ['/movies', '5'] });
    expect(labels(inLibrary)).toContain('media_detail.metadata_group');
    const group = findAction(inLibrary, 'media_detail.metadata_group');
    expect(group.children.map((c: { labelKey: string }) => c.labelKey)).toEqual([
      'media_detail.identify',
      'media_detail.refresh_metadata',
    ]);

    // A discovery / external-search card carries no `media`, so Identify and
    // Refresh would be no-ops — the group must not be offered at all.
    const notInLibrary = await createFixture(ADMIN, { title: 'Not here', link: null });
    expect(labels(notInLibrary)).not.toContain('media_detail.metadata_group');
    expect(labels(notInLibrary)).not.toContain('media_detail.identify');
    expect(labels(notInLibrary)).not.toContain('media_detail.refresh_metadata');
  });
});

/**
 * Artwork placeholder. Android resolves cached posters over the Capacitor
 * bridge, so a card can hold an unpainted <img> for a frame or two at cold
 * start; a poster URL that outlived its file never paints at all. Both must
 * show the film glyph rather than the WebView's broken-image icon.
 */
/** The figure clips with `overflow-hidden`, and that clip loses the border width
 *  when the card is highlighted, so the art has to follow. It cannot just sit at
 *  the smaller value either: a view transition snapshots the img out of the
 *  figure, and its own radius is the only one the poster morph has. */
describe('media-card artwork radius', () => {
  const img = (h: Harness): HTMLImageElement | null =>
    h.fixture.nativeElement.querySelector('img');

  it('VERDICT: matches the figure clip, so the poster morph keeps the resting radius', async () => {
    const art = { posterUrl: '/api/images/media/5/poster/AbC_-123456789012345' };
    const resting = await createFixture(FULL_MEMBER, { media: makeMedia(art) });
    expect(img(resting)!.classList.contains('rounded-lg')).toBe(true);
    expect(img(resting)!.classList.contains('rounded-md')).toBe(false);

    const active = await createFixture(FULL_MEMBER, { media: makeMedia(art), highlighted: true });
    expect(active.fixture.nativeElement.querySelector('figure')!.classList).toContain('border-2');
    expect(img(active)!.classList.contains('rounded-md')).toBe(true);
    expect(img(active)!.classList.contains('rounded-lg')).toBe(false);
  });
});

describe('media-card artwork placeholder', () => {
  const placeholder = (h: Harness) =>
    h.fixture.nativeElement.querySelector('[data-placeholder]');
  const img = (h: Harness): HTMLImageElement | null =>
    h.fixture.nativeElement.querySelector('img');

  it('shows the placeholder with no poster at all', async () => {
    const h = await createFixture(FULL_MEMBER, { media: makeMedia() });
    expect(placeholder(h)).toBeTruthy();
    expect(img(h)).toBeNull();
  });

  it('keeps the placeholder until the poster actually loads', async () => {
    const h = await createFixture(FULL_MEMBER, {
      media: makeMedia({ posterUrl: '/api/images/media/1/poster/AbC_-123456789012345' }),
    });
    expect(placeholder(h)).toBeTruthy();
    expect(img(h)!.classList).toContain('opacity-0');

    img(h)!.dispatchEvent(new Event('load'));
    h.fixture.detectChanges();
    await h.fixture.whenStable();
    h.fixture.detectChanges();

    expect(placeholder(h)).toBeNull();
    expect(img(h)!.classList).not.toContain('opacity-0');
  });

  it('never reuses the previous poster element for another poster', async () => {
    const h = await createFixture(FULL_MEMBER, { media: makeMedia({ posterUrl: '/api/images/media/1/poster/a' }) });
    const before = img(h);
    h.fixture.componentRef.setInput('media', makeMedia({ posterUrl: '/api/images/media/2/poster/b' }));
    await h.fixture.whenStable();
    expect(img(h)).not.toBe(before);
  });

  it('falls back to the placeholder when the poster fails to load', async () => {
    const h = await createFixture(FULL_MEMBER, {
      media: makeMedia({ posterUrl: '/api/images/media/9/poster/AbC_-123456789012345' }),
    });
    img(h)!.dispatchEvent(new Event('error'));
    h.fixture.detectChanges();
    await h.fixture.whenStable();
    h.fixture.detectChanges();

    expect(img(h)).toBeNull();
    expect(placeholder(h)).toBeTruthy();
  });
});

describe('media-card poster morph opt-out', () => {
  it('clears a stale stamp instead of naming a card that returns to its own page', async () => {
    // The guard is skipped where the engine has no View Transitions.
    (document as unknown as { startViewTransition: unknown }).startViewTransition = () => ({
      finished: Promise.resolve(),
    });
    // Stamped the way a click does it, since only those are this module's to
    // clear — a name a page declares for its own hero is left alone.
    const stale = document.createElement('img');
    document.body.appendChild(stale);
    stampPoster(stale, 3);

    const h = await createFixture(FULL_MEMBER, {
      media: makeMedia({ posterUrl: '/api/images/media/5/poster/AbC_-123456789012345' }),
      posterMorph: false,
    });
    (h.fixture.componentInstance as unknown as { flagPosterForTransition(): void })
      .flagPosterForTransition();

    // A name still on the card would pair with this page's own hero and abort
    // the transition on a duplicate.
    expect(h.fixture.nativeElement.querySelector('img').style.viewTransitionName).toBe('');
    expect(stale.style.viewTransitionName).toBe('');

    stale.remove();
    delete (document as unknown as { startViewTransition?: unknown }).startViewTransition;
  });
});

describe('media-card title link morph', () => {
  it('pairs an episode card with the series page its title opens', async () => {
    (document as unknown as { startViewTransition: unknown }).startViewTransition = () => ({
      finished: Promise.resolve(),
    });
    const h = await createFixture(FULL_MEMBER, {
      imageUrl: '/api/images/episode/3/AbC_-123456789012345',
      fanartUrl: '/api/images/media/5/fanart/AbC_-123456789012345',
      title: 'Arcane',
      link: ['/series', '7', 'episode', '42'],
      titleLink: ['/series', '7'],
      titlePosterUrl: '/api/images/media/5/poster/AbC_-123456789012345',
    });
    const card = h.fixture.componentInstance;

    expect(card.titleNavState()).toEqual({
      media: {
        id: 7,
        type: 'series',
        title: 'Arcane',
        posterUrl: '/api/images/media/5/poster/AbC_-123456789012345',
        fanartUrl: '/api/images/media/5/fanart/AbC_-123456789012345',
      },
    });
    (card as unknown as { onTitleAnchorPointerdown(): void }).onTitleAnchorPointerdown();
    expect(h.fixture.nativeElement.querySelector('img').style.viewTransitionName).toBe(
      'media-poster-7',
    );

    clearPosterStamps();
    delete (document as unknown as { startViewTransition?: unknown }).startViewTransition;
  });
});

describe('media-card preview handoff', () => {
  it('seeds the preview page and pairs on the preview name, not a library id', async () => {
    (document as unknown as { startViewTransition: unknown }).startViewTransition = () => ({
      finished: Promise.resolve(),
    });
    const h = await createFixture(FULL_MEMBER, {
      imageUrl: '/api/images/media/5/poster/AbC_-123456789012345',
      title: 'Placeholder',
      link: ['/discover/tv', 'tvdb', '42'],
    });
    const card = h.fixture.componentInstance;

    expect(card.navState()).toEqual({
      preview: {
        externalId: '42',
        title: 'Placeholder',
        posterUrl: '/api/images/media/5/poster/AbC_-123456789012345',
        fanartUrl: null,
      },
    });
    (card as unknown as { flagPosterForTransition(): void }).flagPosterForTransition();
    expect(h.fixture.nativeElement.querySelector('img').style.viewTransitionName).toBe(
      'preview-poster-tv-tvdb-42',
    );

    clearPosterStamps();
    delete (document as unknown as { startViewTransition?: unknown }).startViewTransition;
  });
});

describe('MediaCardComponent type badge scope', () => {
  const badgeOf = (h: Harness) =>
    (h.fixture.componentInstance as unknown as { typeBadge(): unknown }).typeBadge();

  it('hides the badge outside search under the default setting, shows it once set to "needed"', async () => {
    localStorage.removeItem('display.settings');
    const h = await createFixture(FULL_MEMBER, { mediaTypeBadge: 'movie' });
    expect(badgeOf(h)).toBeNull();

    TestBed.inject(DisplaySettingsService).save({ mediaTypeBadge: 'needed' });
    expect(badgeOf(h)).not.toBeNull();
    localStorage.removeItem('display.settings');
  });
});

describe('MediaCardComponent download indicator', () => {
  const host = (h: Harness) => h.fixture.nativeElement as HTMLElement;
  const download = (status: string, progress: number) => ({ copy: null, pending: { id: 1, status, progress } });

  it('shows nothing without a download', async () => {
    const h = await createFixture(FULL_MEMBER, { aspect: 'landscape', download: null });
    expect(host(h).querySelector('app-download-glyph')).toBeNull();
  });

  it('draws the copy beside what is on its way', async () => {
    const download = { copy: { id: 1, status: 'ready' }, pending: { id: 2, status: 'waiting_wifi' } };
    const h = await createFixture(FULL_MEMBER, { aspect: 'landscape', download });
    expect(host(h).querySelectorAll('app-download-glyph').length).toBe(2);
  });

  it('draws the state of the download, a failed or held one included', async () => {
    const h = await createFixture(FULL_MEMBER, { aspect: 'landscape', download: download('ready', 100) });
    expect(host(h).querySelector('[title="downloads.on_device"]')).not.toBeNull();
    expect(host(h).querySelector('.radial-progress')).toBeNull();
    const show = (status: string, progress: number) => {
      h.fixture.componentRef.setInput('download', download(status, progress));
      h.fixture.detectChanges();
    };
    show('downloading', 40);
    expect(host(h).querySelector('.radial-progress')).not.toBeNull();
    expect(host(h).querySelector('[title="downloads.downloading"]')).not.toBeNull();
    for (const status of ['failed', 'paused', 'waiting_wifi']) {
      show(status, 0);
      expect(host(h).querySelector(`[title="downloads.${status}"] svg`)).not.toBeNull();
    }
  });
});

describe('MediaCardComponent progress bar', () => {
  it('shows for a started title and hides once finished', async () => {
    const h = await createFixture(FULL_MEMBER, { aspect: 'landscape', progressPercent: 40 });
    const bar = () => (h.fixture.nativeElement as HTMLElement).querySelector('.bg-primary');
    expect(bar()).not.toBeNull();
    h.fixture.componentRef.setInput('progressPercent', 100);
    h.fixture.detectChanges();
    expect(bar()).toBeNull();
  });
});

describe('MediaCardComponent: selectOnly', () => {
  it('a mouse click only emits clicked: no link, play button, actions or navigation', async () => {
    const h = await createFixture(FULL_MEMBER, { media: makeMedia({ files: [{ id: 1 } as never] }), selectOnly: true });
    const host = h.fixture.nativeElement as HTMLElement;
    const navigate = vi.spyOn(h.router, 'navigate');
    let clicks = 0;
    h.fixture.componentInstance.clicked.subscribe(() => clicks++);
    h.fixture.detectChanges();
    expect(host.querySelector('a')).toBeNull();
    expect(host.querySelector('button')).toBeNull();
    expect(actions(h)).toEqual([]);
    host.querySelector<HTMLElement>('figure')!.click();
    expect(clicks).toBe(1);
    expect(navigate).not.toHaveBeenCalled();
    expect(h.mediaStart.start).not.toHaveBeenCalled();
  });
});

describe('MediaCardComponent: book card', () => {
  const host = (h: Harness) => h.fixture.nativeElement as HTMLElement;
  const bookMedia = (book: BookListInfo) =>
    makeMedia({ type: 'book', title: 'Book One', posterUrl: '/cover.jpg', releaseDate: '2020-01-01', book } as Partial<Media>);

  it('shows the authors, the #N badge and the format icons, with the last played one highlighted', async () => {
    const h = await createFixture(FULL_MEMBER, { media: bookMedia(bookListInfoFixture) });
    expect(host(h).textContent).toContain('Author One');
    expect(host(h).querySelector('.badge-neutral')?.textContent?.trim()).toBe('#1');
    expect(host(h).querySelector('svg.lucide-book-open')).not.toBeNull();
    expect(host(h).querySelector('svg.lucide-headphones')?.parentElement?.classList.contains('text-primary')).toBe(true);
    expect(host(h).querySelector('svg.lucide-book-open')?.parentElement?.classList.contains('text-primary')).toBe(false);
  });

  it('draws no missing or unreleased badge from the video status rules', async () => {
    const h = await createFixture(FULL_MEMBER, { media: bookMedia(bookListInfoFixture) });
    expect(host(h).querySelector('svg.lucide-circle-x')).toBeNull();
    expect(host(h).querySelector('app-acquisition-line')).toBeNull();
  });

  it('puts a square audio cover on a blurred fill, and keeps a text cover cropped', async () => {
    const audio = await createFixture(FULL_MEMBER, { media: bookMedia(bookListInfoFixture) });
    expect(host(audio).querySelector('img.blur-xl')).not.toBeNull();
    expect(host(audio).querySelector('img.object-contain')).not.toBeNull();
    const text = await createFixture(FULL_MEMBER, {
      media: bookMedia({ ...bookListInfoFixture, formats: ['text'], lastFamily: 'text' }),
    });
    expect(host(text).querySelector('img.blur-xl')).toBeNull();
    expect(host(text).querySelector('img.object-cover')).not.toBeNull();
  });

  it('draws an album as a square card with its cover filling the frame', async () => {
    const h = await createFixture(FULL_MEMBER, { imageUrl: '/c.jpg', title: 'Album', square: true });
    expect(host(h).querySelector('figure.aspect-square')).not.toBeNull();
    expect(host(h).querySelector('figure.aspect-2\\/3')).toBeNull();
    expect(host(h).querySelector('img.blur-xl')).toBeNull();
    expect(host(h).querySelector('img.object-cover')).not.toBeNull();
  });

  it('has no Identify action', async () => {
    const movie = await createFixture(ADMIN, { media: makeMedia() });
    const h = await createFixture(ADMIN, { media: bookMedia(bookListInfoFixture) });
    const all = (x: Harness) => actions(x).flatMap((a) => [a.labelKey, ...(a.children ?? []).map((c: { labelKey: string }) => c.labelKey)]);
    expect(all(movie)).toContain('media_detail.identify');
    expect(all(h)).not.toContain('media_detail.identify');
    expect(labels(h)).toContain('media_card.action_open');
  });

  it('badges a book in a mixed library', async () => {
    const h = await createFixture(FULL_MEMBER, { media: bookMedia(bookListInfoFixture), mediaTypeBadge: 'book' });
    TestBed.inject(DisplaySettingsService).save({ mediaTypeBadge: 'needed' });
    h.fixture.detectChanges();
    expect(host(h).querySelector('.badge-accent')?.textContent).toContain('books_library.type_book');
  });
});
