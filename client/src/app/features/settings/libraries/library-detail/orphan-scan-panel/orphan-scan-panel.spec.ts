import { vi } from 'vitest';
import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { OrphanScanPanelComponent, groupFileId } from './orphan-scan-panel';
import {
  ImportsApiService,
  OrphanFileId,
  OrphanGroup,
  OrphanScanResult,
  OrphanSkipped,
  RelinkOrphansBody,
} from '../../../../../core/services/api/imports-api.service';
import {
  MetadataService,
  MetadataSearchResult,
} from '../../../../../core/services/api/metadata.service';
import { ToastService } from '../../../../../core/services/toast.service';

const result = (
  tmdbId: number,
  title: string,
  extra: Partial<MetadataSearchResult> = {},
): MetadataSearchResult => ({
  tmdbId,
  externalId: String(tmdbId),
  provider: 'tmdb',
  title,
  originalTitle: title,
  overview: '',
  year: 2001,
  posterUrl: null,
  rating: 0,
  genres: [],
  mediaType: 'movie',
  existingMediaId: null,
  existingMediaType: null,
  ...extra,
});

const scanResult = (
  folders: string[],
  fileIds: OrphanFileId[] = [],
  mediaType: OrphanGroup['mediaType'] = 'movie',
  skipped: OrphanSkipped[] = [],
): OrphanScanResult => ({
  libraryPath: '/medias',
  groups: folders.map((folderName) => ({
    groupKey: `${mediaType}:${folderName}`,
    mediaType,
    folderName,
    guessTitle: folderName,
    guessYear: 2001,
    ...(mediaType === 'book' || mediaType === 'album' ? { guessAuthors: ['Author One'] } : {}),
    fileIds,
    suggestedProvider: 'tmdb',
    files: [
      {
        filePath: `/medias/${folderName}/a.mkv`,
        filename: 'a.mkv',
        size: 1,
        qualityName: 'HDTV-720p',
        qualityId: 1,
        seasonNumber: null,
        episodeNumber: null,
        episodeEnd: null,
      },
    ],
  })),
  scannedFiles: folders.length,
  orphanCount: folders.length,
  skipped,
});

function setup(
  folders: string[],
  metadataOverrides: Record<string, unknown> = {},
  fileIds: OrphanFileId[] = [],
  mediaType: OrphanGroup['mediaType'] = 'movie',
  skipped: OrphanSkipped[] = [],
) {
  const relinked: RelinkOrphansBody[] = [];
  const linked: RelinkOrphansBody[] = [];
  const importsApi = {
    previewOrphans: () => Promise.resolve(scanResult(folders, fileIds, mediaType, skipped)),
    relinkOrphansBatch: (items: RelinkOrphansBody[]) => {
      relinked.push(...items);
      return Promise.resolve({ queued: items.length });
    },
    relinkOrphans: (body: RelinkOrphansBody) => {
      linked.push(body);
      return Promise.resolve({ mediaId: 1, created: true, linked: body.files?.length ?? 1, errors: [] });
    },
  };
  const metadata = {
    searchMovie: () => Promise.resolve([result(11, 'First'), result(22, 'Second')]),
    searchTv: () => Promise.resolve([]),
    ...metadataOverrides,
  };

  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService({
        lang: 'en',
        loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } },
      }),
      { provide: ImportsApiService, useValue: importsApi as unknown as ImportsApiService },
      { provide: MetadataService, useValue: withSearchByKind(metadata) },
      { provide: ToastService, useValue: { success: () => undefined, info: () => undefined } },
    ],
  });
  const fixture = TestBed.createComponent(OrphanScanPanelComponent);
  return { panel: fixture.componentInstance, fixture, relinked, linked };
}

type KindSearch = { searchMovie: (...a: never[]) => unknown; searchTv: (...a: never[]) => unknown };
const withSearchByKind = (m: KindSearch) => {
  const search = (kind: string, query: never, opts?: { year?: number; provider?: string; author?: string }) =>
    (kind === 'series' ? m.searchTv : m.searchMovie)(
      query,
      opts?.year as never,
      opts?.provider as never,
      opts?.author as never,
    );
  return {
    ...m,
    search,
    searchAnswer: async (...a: Parameters<typeof search>) => ({
      hits: await search(...a),
      provider: null,
      degraded: false,
    }),
  } as unknown as MetadataService;
};

const FOLDER_IDS = new Map([['/medias', 10], ['/more', 20]]);

describe('OrphanScanPanelComponent skipped files', () => {
  it('lists the files the scan skipped under a collapsed summary', async () => {
    const skipped: OrphanSkipped[] = [
      { filePath: '/c/a.mobi', filename: 'a.mobi', reason: 'unsupported_format' },
      { filePath: '/c/b.epub', filename: 'b.epub', reason: 'text_epub' },
    ];
    const { panel, fixture } = setup(['F'], {}, [], 'comic', skipped);
    await panel.scanPaths(['/c'], ['comic'], undefined);
    fixture.detectChanges();
    const details = fixture.nativeElement.querySelector('details') as HTMLDetailsElement;
    expect(details.open).toBe(false);
    const rows = [...details.querySelectorAll('li')].map((li) => li.textContent ?? '');
    expect(rows).toHaveLength(2);
    expect(rows[0]).toContain('a.mobi');
    expect(rows[1]).toContain('b.epub');
    expect(panel.skipped()).toEqual(skipped);
  });

  it('shows nothing when no file was skipped', async () => {
    const { panel, fixture } = setup(['F']);
    await panel.scanPaths(['/c'], ['movie'], undefined);
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelector('details')).toBeNull();
  });
});

describe('OrphanScanPanelComponent joined groups', () => {
  const joinedScan = (): OrphanScanResult => {
    const scan = scanResult(['Alpha'], [], 'album');
    scan.groups[0].mediaId = 7;
    scan.groups[0].mediaTitle = 'Alpha Album';
    return scan;
  };

  it('links a group that adds to a title into it, with no search and no match', async () => {
    const { panel, linked } = setup(['F'], {}, [], 'album');
    vi.spyOn(TestBed.inject(ImportsApiService), 'previewOrphans').mockResolvedValue(joinedScan());
    await panel.scanPaths(['/c'], ['album'], undefined);
    await panel.link(0);
    expect(linked[0].mediaId).toBe(7);
    expect(linked[0].externalId).toBeUndefined();
    expect(linked[0].title).toBeUndefined();
  });

  it('shows what the group is added to in place of the match picker', async () => {
    const { panel, fixture } = setup(['F'], {}, [], 'album');
    vi.spyOn(TestBed.inject(ImportsApiService), 'previewOrphans').mockResolvedValue(joinedScan());
    await panel.scanPaths(['/c'], ['album'], undefined);
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    expect(el.textContent).toContain('settings.libraries.scan_added_to');
    expect(el.querySelector('input[type="text"]')).toBeNull();
  });
});

describe('OrphanScanPanelComponent with several folders', () => {
  const series = (root: string) => {
    const res = scanResult(['Show'], [], 'series');
    res.groups[0].files[0].filePath = `${root}/Show/a.mkv`;
    return res;
  };

  function several(answers: Record<string, () => Promise<OrphanScanResult>>) {
    const ctx = setup([]);
    const asked: string[] = [];
    Object.assign(TestBed.inject(ImportsApiService), {
      previewOrphans: ({ path }: { path: string }) => {
        asked.push(path);
        return answers[path]();
      },
    });
    return { ...ctx, asked };
  }

  it('lists every folder and imports each group into the one it was found in', async () => {
    const { panel, relinked, asked } = several({
      '/medias': async () => series('/medias'),
      '/more': async () => series('/more'),
    });
    await panel.scanPaths(['/medias', '/more'], ['series'], undefined);
    expect(asked).toEqual(['/medias', '/more']);
    expect(panel.orphanCount()).toBe(2);
    expect(panel.filesIn('/more')).toBe(1);

    expect(await panel.importAll(7, FOLDER_IDS)).toBe(2);
    expect(relinked.map((r) => [r.folderName, r.scanRoot, r.folderId])).toEqual([
      ['Show', '/medias', 10],
      ['Show', '/more', 20],
    ]);
  });

  it('asks for no other folder once the page is left', async () => {
    const { panel, fixture, asked } = several({
      '/medias': async () => {
        fixture.destroy();
        return series('/medias');
      },
      '/more': async () => series('/more'),
    });
    expect(await panel.scanPaths(['/medias', '/more'], ['series'], undefined)).toBe(false);
    expect(asked).toEqual(['/medias']);
  });

  it('keeps the groups of the folders it could read and reports the other', async () => {
    const { panel, fixture } = several({
      '/medias': () => Promise.reject(new Error('gone')),
      '/more': async () => ({ ...series('/more'), incomplete: true }),
    });
    await panel.scanPaths(['/medias', '/more'], ['series'], undefined);
    fixture.detectChanges();
    expect(panel.incompleteRoots()).toEqual(['/more']);
    expect(panel.groups()).toHaveLength(1);
    expect(panel.scanErrors().map((e) => e.root)).toEqual(['/medias']);
    expect(fixture.nativeElement.querySelector('[role=alert]')?.textContent).toContain('gone');
  });

  it('leaves out the groups of a folder the library refused', async () => {
    const { panel, relinked } = several({
      '/medias': async () => series('/medias'),
      '/more': async () => series('/more'),
    });
    await panel.scanPaths(['/medias', '/more'], ['series'], undefined);
    expect(await panel.importAll(7, new Map([['/medias', 10]]))).toBe(1);
    expect(relinked.map((r) => r.scanRoot)).toEqual(['/medias']);
  });
});

describe('OrphanScanPanelComponent.importAll', () => {
  it('queues every detected group without searching, the server picking the match', async () => {
    const searchMovie = vi.fn(() => Promise.resolve([result(11, 'First')]));
    const folders = Array.from({ length: 21 }, (_, i) => `F${i}`);
    const { panel, relinked } = setup(folders, { searchMovie });
    await panel.scanPaths(['/medias'], ['movie'], undefined);
    const searched = searchMovie.mock.calls.length;

    expect(await panel.importAll(7, FOLDER_IDS)).toBe(21);
    expect(searchMovie).toHaveBeenCalledTimes(searched);
    expect(relinked[20]).toMatchObject({ folderName: 'F20', auto: true, provider: 'tmdb', libraryId: 7 });
    expect(relinked[20].externalId).toBeUndefined();
  });

  it('adds a group whose default pick was deselected as unmatched, without dropping it', async () => {
    const { panel, relinked } = setup(['Alpha', 'Beta']);
    await panel.scanPaths(['/medias'], ['movie'], undefined);
    panel.pick(0, panel.groups()[0].pick!); // clicking the selected row clears it

    expect(await panel.importAll(7, FOLDER_IDS)).toBe(2);
    const alpha = relinked.find((b) => b.folderName === 'Alpha')!;
    expect(alpha.externalId).toBeUndefined();
    expect(alpha.auto).toBeUndefined();
    expect(alpha.title).toBe('Alpha');
    expect(alpha.year).toBe(2001);
    expect(alpha.reorganize).toBe(false);
    const beta = relinked.find((b) => b.folderName === 'Beta')!;
    expect(beta.externalId).toBe('11');
  });

  it('selects the first result as soon as a group is searched', async () => {
    const { panel } = setup(['Alpha']);
    await panel.scanPaths(['/medias'], ['movie'], undefined);

    expect(panel.groups()[0].pick?.title).toBe('First');
    expect(panel.groups()[0].fromFile).toBe(false);
  });

  it('picks the result a file id names and marks it as from the file', async () => {
    const { panel } = setup(['Alpha'], {}, [{ provider: 'tmdb', externalId: '22' }]);
    await panel.scanPaths(['/medias'], ['movie'], undefined);

    expect(panel.groups()[0].pick?.title).toBe('Second');
    expect(panel.groups()[0].fromFile).toBe(true);
  });

  it('identifies a book with an ISBN from its file: no pick, no external id sent', async () => {
    const { panel, relinked } = setup(
      ['Alpha'],
      {},
      [{ provider: 'isbn', externalId: '9780000000002' }],
      'book',
    );
    await panel.scanPaths(['/medias'], ['book'], undefined);

    expect(panel.groups()[0].pick).toBeNull();
    expect(panel.groups()[0].fromFile).toBe(true);
    await panel.importAll(7, FOLDER_IDS);
    expect(relinked[0].externalId).toBeUndefined();
    expect(relinked[0].title).toBe('Alpha');
  });

  it('leaves a book with no file id to the file identification, searching with its author', async () => {
    const searchMovie = vi.fn(() => Promise.resolve([result(11, 'First')]));
    const { panel, relinked } = setup(['Alpha'], { searchMovie }, [], 'book');
    await panel.scanPaths(['/medias'], ['book'], undefined);

    expect(searchMovie).toHaveBeenCalledWith('Alpha', 2001, 'tmdb', 'Author One');
    expect(panel.groups()[0].pick).toBeNull();
    expect(panel.groups()[0].fromFile).toBe(true);
    await panel.autoImportAll();
    expect(relinked[0].externalId).toBeUndefined();
    expect(relinked[0].auto).toBeUndefined();
  });

  it('identifies an album from its files, searching with its artist and picking no hit', async () => {
    const searchMovie = vi.fn(() => Promise.resolve([result(11, 'First')]));
    const { panel } = setup(['Alpha'], { searchMovie }, [], 'album');
    await panel.scanPaths(['/medias'], ['album'], undefined);

    expect(searchMovie).toHaveBeenCalledWith('Alpha', 2001, 'tmdb', 'Author One');
    expect(panel.groups()[0].pick).toBeNull();
    expect(panel.groups()[0].fromFile).toBe(true);
  });

  it('keeps the file-id choice on autoImportAll and on re-clicking the identify option', async () => {
    const { panel, relinked } = setup(['Alpha'], {}, [{ provider: 'isbn', externalId: '9780000000002' }], 'book');
    await panel.scanPaths(['/medias'], ['book'], undefined);
    panel.pickUnmatched(0);
    expect(panel.groups()[0].fromFile).toBe(true);
    await panel.autoImportAll();
    expect(relinked[0].externalId).toBeUndefined();
  });

  it('keeps an nfo auto-pick on autoImportAll', async () => {
    const { panel, relinked } = setup(['Alpha'], {}, [{ provider: 'tmdb', externalId: '22' }]);
    await panel.scanPaths(['/medias'], ['movie'], undefined);
    await panel.autoImportAll();
    expect(relinked[0].externalId).toBe('22');
    expect(relinked[0].auto).toBeUndefined();
  });

  it('shows a movie its nfo named as the file card and imports it with the nfo id', async () => {
    const { panel, relinked } = setup(['Alpha'], {}, [{ provider: 'tmdb', externalId: '99' }]);
    await panel.scanPaths(['/medias'], ['movie'], undefined);
    const vm = panel.groups()[0];

    expect(vm.fromFile).toBe(true);
    expect(vm.pick).toBeNull();
    expect(groupFileId(vm.group)).toEqual({ provider: 'tmdb', externalId: '99' });
    await panel.autoImportAll();
    expect(relinked[0]).toMatchObject({ provider: 'tmdb', externalId: '99' });
    expect(relinked[0].auto).toBeUndefined();
  });

  it('links a movie its nfo named by that id, not by its first hit', async () => {
    const { panel, linked } = setup(['Alpha'], {}, [{ provider: 'imdb', externalId: 'tt0000099' }]);
    await panel.scanPaths(['/medias'], ['movie'], undefined);
    await panel.link(0);
    expect(linked[0]).toMatchObject({ provider: 'imdb', externalId: 'tt0000099' });
  });

  it('prefers the nfo id of the suggested provider', () => {
    const ids = [
      { provider: 'tmdb', externalId: '99' },
      { provider: 'tvdb', externalId: '77' },
    ];
    const group = scanResult(['Alpha'], ids, 'series').groups[0];
    expect(groupFileId({ ...group, suggestedProvider: 'tvdb' })).toEqual(ids[1]);
    expect(groupFileId({ ...group, suggestedProvider: 'imdb' })).toEqual(ids[0]);
  });

  it('keeps a movie with no nfo id a plain search, imported by its title with auto', async () => {
    const { panel, relinked } = setup(['Alpha'], { searchMovie: () => Promise.resolve([]) });
    await panel.scanPaths(['/medias'], ['movie'], undefined);

    expect(panel.groups()[0].fromFile).toBe(false);
    expect(groupFileId(panel.groups()[0].group)).toBeUndefined();
    await panel.autoImportAll();
    expect(relinked[0]).toMatchObject({ title: 'Alpha', auto: true, provider: 'tmdb' });
  });

  it('keeps an explicit pick over the first result', async () => {
    const { panel, relinked } = setup(['Alpha']);
    await panel.scanPaths(['/medias'], ['movie'], undefined);
    panel.pick(0, result(22, 'Second'));

    await panel.importAll(7, FOLDER_IDS);
    expect(relinked[0].externalId).toBe('22');
  });
});

describe('OrphanScanPanelComponent.autoImportAll', () => {
  it('hands every group to one server batch, keeping the rows shown selected, and reports it queued', async () => {
    const { panel, relinked, linked } = setup(['Alpha', 'Beta']);
    await panel.scanPaths(['/medias'], ['movie'], undefined);
    panel.edit(1, { query: 'Renamed' });
    let queued = false;
    panel.queued.subscribe(() => (queued = true));

    await panel.autoImportAll();

    expect(linked).toEqual([]);
    expect(relinked.map((b) => [b.folderName, b.auto, b.externalId, b.title])).toEqual([
      ['Alpha', undefined, '11', undefined],
      ['Beta', true, undefined, 'Renamed'],
    ]);
    expect(panel.groups().every((g) => g.done)).toBe(true);
    expect(queued).toBe(true);
  });
});

describe('OrphanScanPanelComponent: series sent by folder', () => {
  it('sends a series group without its files', async () => {
    const { panel, relinked } = setup(['Show'], {}, [], 'series');
    await panel.scanPaths(['/medias'], ['series'], undefined);
    await panel.autoImportAll();
    expect(relinked[0]).toMatchObject({ folderName: 'Show', type: 'series', scanRoot: '/medias' });
    expect(relinked[0].files).toBeUndefined();
  });

  it('sends a movie group with its files', async () => {
    const { panel, relinked } = setup(['Film']);
    await panel.scanPaths(['/medias'], ['movie'], undefined);
    await panel.autoImportAll();
    expect(relinked[0].files).toEqual([{ filePath: '/medias/Film/a.mkv' }]);
  });
});

describe('OrphanScanPanelComponent.link: files already present', () => {
  it('marks the group done with an info toast instead of a false error', async () => {
    const folders = ['Alpha'];
    const importsApi = {
      previewOrphans: () => Promise.resolve(scanResult(folders)),
      relinkOrphansBatch: () => Promise.resolve({ queued: 0 }),
      relinkOrphans: () =>
        Promise.resolve({
          mediaId: 1,
          created: false,
          linked: 0,
          alreadyPresent: 1,
          errors: [],
        }),
    };
    const metadata = {
      searchMovie: () => Promise.resolve([result(11, 'First')]),
      searchTv: () => Promise.resolve([]),
    };
    let infoMessage = '';
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideTranslateService({
          lang: 'en',
          loader: {
            provide: TranslateLoader,
            useValue: { getTranslation: () => of({ settings: { libraries: { scan_already_present_one: '1 already present', scan_already_present_other: '{{count}} already present' } } }) },
          },
        }),
        { provide: ImportsApiService, useValue: importsApi as unknown as ImportsApiService },
        { provide: MetadataService, useValue: withSearchByKind(metadata) },
        {
          provide: ToastService,
          useValue: { success: () => undefined, info: (m: string) => (infoMessage = m) },
        },
      ],
    });
    const panel = TestBed.createComponent(OrphanScanPanelComponent).componentInstance;
    await panel.scanPaths(['/medias'], ['movie'], undefined);

    await panel.link(0);

    expect(panel.groups()[0].done).toBe(true);
    expect(panel.groups()[0].error).toBe('');
    expect(infoMessage).toBe('1 already present');
  });
});

describe('OrphanScanPanelComponent: scan generation', () => {
  it('drops a reply from an earlier scan instead of patching the wrong group in a newer one', async () => {
    const folders = Array.from({ length: 21 }, (_, i) => `A${i}`);
    let release!: (r: MetadataSearchResult[]) => void;
    const { panel } = setup(folders, {
      searchMovie: (query: string) =>
        query === 'A20'
          ? new Promise<MetadataSearchResult[]>((r) => (release = r))
          : Promise.resolve([result(11, 'First')]),
    });
    await panel.scanPaths(['/medias'], ['movie'], undefined);
    // Page 2 (index 20): load() itself only auto-searches page 1.
    const stalePending = panel.search(20);
    await vi.waitFor(() => expect(release).toBeDefined());

    // A second scan (the library changed) replaces the groups before that search resolves.
    await panel.scanPaths(['/medias'], ['movie'], undefined);
    expect(panel.groups()).toHaveLength(21);
    expect(panel.groups()[20].searched).toBe(false);

    release([result(99, 'Wrong group')]);
    await stalePending;

    // The reply belongs to the first scan's group 20, not the second scan's.
    expect(panel.groups()[20].searched).toBe(false);
    expect(panel.groups()[20].pick).toBeNull();
  });

  it('drops a link reply from an earlier scan instead of patching the wrong group in a newer one', async () => {
    let release!: (r: unknown) => void;
    const importsApi = {
      previewOrphans: () => Promise.resolve(scanResult(['Alpha'])),
      relinkOrphansBatch: () => Promise.resolve({ queued: 0 }),
      relinkOrphans: () => new Promise((r) => (release = r)),
    };
    const metadata = {
      searchMovie: () => Promise.resolve([result(11, 'First')]),
      searchTv: () => Promise.resolve([]),
    };
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideTranslateService({
          lang: 'en',
          loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } },
        }),
        { provide: ImportsApiService, useValue: importsApi as unknown as ImportsApiService },
        { provide: MetadataService, useValue: withSearchByKind(metadata) },
        { provide: ToastService, useValue: { success: () => undefined, info: () => undefined } },
      ],
    });
    const panel = TestBed.createComponent(OrphanScanPanelComponent).componentInstance;
    await panel.scanPaths(['/medias'], ['movie'], undefined);

    const pendingLink = panel.link(0);
    await vi.waitFor(() => expect(release).toBeDefined());

    // A second scan (the library changed) replaces the groups before the link resolves.
    await panel.scanPaths(['/medias'], ['movie'], undefined);

    release({ mediaId: 1, created: true, linked: 1, alreadyPresent: 0, errors: [] });
    await pendingLink;

    // The reply belongs to the first scan's group, not the second scan's.
    expect(panel.groups()[0].done).toBe(false);
    expect(panel.groups()[0].linking).toBe(false);
  });
});

describe('OrphanScanPanelComponent.linkAll', () => {
  it('searches a not-yet-searched group before linking it, rather than adding it unmatched blind', async () => {
    const folders = Array.from({ length: 25 }, (_, i) => `F${i}`);
    const { panel, linked } = setup(folders);
    await panel.scanPaths(['/medias'], ['movie'], undefined);
    // Page 2 was never opened, so its groups never went through search().
    expect(panel.groups()[24].searched).toBe(false);

    await panel.linkAll();

    expect(panel.groups()[24].searched).toBe(true);
    const last = linked.find((b) => b.folderName === 'F24');
    expect(last?.externalId).toBe('11');
  });

  it('stops at a rescan instead of linking the newer scan\'s groups by index', async () => {
    const releases: ((r: unknown) => void)[] = [];
    const linked: RelinkOrphansBody[] = [];
    const importsApi = {
      previewOrphans: () => Promise.resolve(scanResult(['Alpha', 'Beta'])),
      relinkOrphansBatch: () => Promise.resolve({ queued: 0 }),
      relinkOrphans: (body: RelinkOrphansBody) => {
        linked.push(body);
        return new Promise((r) => releases.push(r));
      },
    };
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideTranslateService({
          lang: 'en',
          loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } },
        }),
        { provide: ImportsApiService, useValue: importsApi as unknown as ImportsApiService },
        {
          provide: MetadataService,
          useValue: withSearchByKind({
            searchMovie: () => Promise.resolve([result(11, 'First')]),
            searchTv: () => Promise.resolve([]),
          }),
        },
        { provide: ToastService, useValue: { success: () => undefined, info: () => undefined } },
      ],
    });
    const panel = TestBed.createComponent(OrphanScanPanelComponent).componentInstance;
    await panel.scanPaths(['/medias'], ['movie'], undefined);

    const all = panel.linkAll();
    await vi.waitFor(() => expect(releases.length).toBe(1));
    await panel.scanPaths(['/medias'], ['movie'], undefined);
    releases[0]({ mediaId: 1, created: true, linked: 1, alreadyPresent: 0, errors: [] });
    await all;

    expect(linked.map((b) => b.folderName)).toEqual(['Alpha']);
    expect(panel.anyLinked()).toBe(true);
  });
});

describe('OrphanScanPanelComponent: a group whose search errored', () => {
  const withOneFailing = (folders: string[], failing: string) =>
    setup(folders, {
      searchMovie: (query: string) =>
        query === failing
          ? Promise.reject({ status: 500, error: {} })
          : Promise.resolve([result(11, 'First')]),
    });

  it('is queued by importAll for the server to search again', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => undefined);
    const { panel, relinked } = withOneFailing(['Alpha', 'Beta'], 'Beta');
    await panel.scanPaths(['/medias'], ['movie'], undefined);

    expect(await panel.importAll(7, FOLDER_IDS)).toBe(2);
    expect(relinked.map((b) => [b.folderName, b.externalId, b.auto])).toEqual([
      ['Alpha', '11', undefined],
      ['Beta', undefined, true],
    ]);
  });

  it('shows no error and leaves the search to the server on autoImportAll', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => undefined);
    const { panel, relinked } = withOneFailing(['Alpha', 'Beta'], 'Beta');
    await panel.scanPaths(['/medias'], ['movie'], undefined);
    expect(panel.groups()[1]).toMatchObject({ searchFailed: true, error: '', results: [] });

    await panel.autoImportAll();

    expect(relinked.map((b) => [b.folderName, b.auto])).toEqual([
      ['Alpha', undefined],
      ['Beta', true],
    ]);
  });
});

/** A TVDB work TheMovieDB does not know is reported with `tmdbId: 0`, so every
 *  such row would answer to the same identity. */
describe('OrphanScanPanelComponent — picking among TVDB-only results', () => {
  it('links a TVDB pick by the hit externalId', async () => {
    const { panel, relinked } = setup(['Alpha']);
    await panel.scanPaths(['/medias'], ['movie'], undefined);
    panel.pick(0, result(0, 'First', { provider: 'tvdb', tvdbId: 101, externalId: '101' }));
    await panel.importAll(7, FOLDER_IDS);
    expect(relinked[0]).toMatchObject({ provider: 'tvdb', externalId: '101' });
  });

  const tvdb = (tvdbId: number, title: string) => result(0, title, { provider: 'tvdb', tvdbId, externalId: String(tvdbId) });

  it('VERDICT: switches the pick between two results that share tmdbId 0', async () => {
    const { panel } = setup(['Alpha']);
    await panel.scanPaths(['/medias'], ['movie'], undefined);
    const first = tvdb(101, 'First');
    const second = tvdb(202, 'Second');

    panel.pick(0, first);
    panel.pick(0, second);

    expect(panel.groups()[0].pick).toBe(second);
  });

  it('still deselects when the same result is clicked twice', async () => {
    const { panel } = setup(['Alpha']);
    await panel.scanPaths(['/medias'], ['movie'], undefined);
    const first = tvdb(101, 'First');

    panel.pick(0, first);
    panel.pick(0, { ...first });

    expect(panel.groups()[0].pick).toBeNull();
  });

  it('marks only the picked row as selected', () => {
    const { panel } = setup(['Alpha']);
    const first = tvdb(101, 'First');
    const second = tvdb(202, 'Second');

    expect(panel.isPicked(first, first)).toBe(true);
    expect(panel.isPicked(first, second)).toBe(false);
  });
});

describe('OrphanScanPanelComponent - a movie file directly at the library root', () => {
  function setupRoot(filename: string, metadataOverrides: Record<string, unknown> = {}) {
    const relinked: RelinkOrphansBody[] = [];
    const rootResult: OrphanScanResult = {
      libraryPath: '/medias',
      groups: [
        {
          groupKey: `movie:/medias/${filename}`,
          mediaType: 'movie',
          folderName: '',
          guessTitle: 'Sample Movie',
          guessYear: 2020,
          fileIds: [],
          suggestedProvider: 'tmdb',
          files: [
            {
              filePath: `/medias/${filename}`,
              filename,
              size: 1,
              qualityName: 'HDTV-720p',
              qualityId: 1,
              seasonNumber: null,
              episodeNumber: null,
              episodeEnd: null,
            },
          ],
        },
      ],
      scannedFiles: 1,
      orphanCount: 1,
    };
    const importsApi = {
      previewOrphans: () => Promise.resolve(rootResult),
      relinkOrphansBatch: (items: RelinkOrphansBody[]) => {
        relinked.push(...items);
        return Promise.resolve({ queued: items.length });
      },
      relinkOrphans: (body: RelinkOrphansBody) => {
        relinked.push(body);
        return Promise.resolve({ mediaId: 1, created: true, linked: body.files?.length ?? 1, errors: [] });
      },
    };
    const metadata = {
      searchMovie: () => Promise.resolve([result(11, 'Sample Movie')]),
      searchTv: () => Promise.resolve([]),
      ...metadataOverrides,
    };

    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideTranslateService({
          lang: 'en',
          loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } },
        }),
        { provide: ImportsApiService, useValue: importsApi as unknown as ImportsApiService },
        { provide: MetadataService, useValue: withSearchByKind(metadata) },
        { provide: ToastService, useValue: { success: () => undefined } },
      ],
    });
    const fixture = TestBed.createComponent(OrphanScanPanelComponent);
    return { panel: fixture.componentInstance, fixture, relinked };
  }

  it('shows the file name in the collapsed header instead of the empty folder name', async () => {
    const { panel, fixture } = setupRoot('sample.movie.2001.mkv');
    await panel.scanPaths(['/medias'], ['movie'], undefined);
    fixture.detectChanges();

    const header = fixture.nativeElement.querySelector('.collapse-title .font-mono');
    expect(header?.textContent?.trim()).toBe('sample.movie.2001.mkv');
  });

  it('forwards folderName \'\' untouched and forces reorganize off', async () => {
    const { panel, relinked } = setupRoot('sample.movie.2001.mkv');
    await panel.scanPaths(['/medias'], ['movie'], undefined);
    expect(panel.groups()[0].pick?.title).toBe('Sample Movie');

    await panel.importAll(7, FOLDER_IDS);

    expect(relinked).toHaveLength(1);
    expect(relinked[0].folderName).toBe('');
    expect(relinked[0].externalId).toBe('11');
    expect(relinked[0].reorganize).toBe(false);
  });

  it('explains why reorganize is skipped for a root-level movie', async () => {
    const { panel } = setupRoot('sample.movie.2001.mkv');
    await panel.scanPaths(['/medias'], ['movie'], undefined);

    expect(panel.reorganizeTooltip(panel.groups()[0])).toBe(
      'settings.libraries.scan_reorganize_needs_folder',
    );
  });
});

describe('OrphanScanPanelComponent pagination', () => {
  it('pages the groups and only searches the visible ones', async () => {
    const folders = Array.from({ length: 25 }, (_, i) => `F${i}`);
    const { panel } = setup(folders);
    await panel.scanPaths(['/medias'], ['movie'], undefined);

    expect(panel.pageCount()).toBe(2);
    expect(panel.pagedGroups().length).toBe(20);
    expect(panel.groups().filter((g) => g.searched).length).toBe(20);

    await panel.goToPage(2);
    expect(panel.pagedGroups().length).toBe(5);
    expect(panel.groups().filter((g) => g.searched).length).toBe(25);
  });
});

describe('OrphanScanPanelComponent in transfer mode', () => {
  it('links into the scanned library with the chosen transfer method', async () => {
    const { panel, fixture, linked } = setup(['Alpha']);
    fixture.componentRef.setInput('transfer', 'copy');
    await panel.scanPaths(['/downloads'], ['movie'], undefined, 7);
    await panel.link(0);

    expect(linked.map((b) => [b.libraryId, b.externalId, b.transfer])).toEqual([[7, '11', 'copy']]);
  });
});

describe('OrphanScanPanelComponent.edit', () => {
  const byQuery = {
    searchMovie: (query: string) =>
      Promise.resolve(query === 'Renamed' ? [result(33, 'Renamed')] : [result(11, 'First')]),
  };

  it('sends the renamed title for the server to search instead of the old name match', async () => {
    const { panel, relinked } = setup(['Alpha', 'Beta'], byQuery);
    await panel.scanPaths(['/medias'], ['movie'], undefined);
    panel.edit(1, { query: 'Renamed' });

    expect(panel.groups()[1].pick).toBeNull();
    await panel.importAll(7, FOLDER_IDS);
    expect(relinked.map((b) => [b.folderName, b.externalId, b.title, b.auto])).toEqual([
      ['Alpha', '11', undefined, undefined],
      ['Beta', undefined, 'Renamed', true],
    ]);
  });

  it('saves the edited name on the group it was typed in when added unmatched', async () => {
    const { panel, linked } = setup(['Alpha', 'Beta'], byQuery);
    await panel.scanPaths(['/medias'], ['movie'], undefined);
    panel.edit(1, { query: 'Renamed' });
    await panel.search(1);
    panel.pickUnmatched(1);
    await panel.link(1);

    expect(linked).toHaveLength(1);
    expect(linked[0].folderName).toBe('Beta');
    expect(linked[0].title).toBe('Renamed');
    expect(linked[0].externalId).toBeUndefined();
  });

  it('drops a search that finishes after the name changed', async () => {
    let release!: () => void;
    const { panel } = setup(['Alpha'], {
      searchMovie: (query: string) =>
        query === 'Alpha'
          ? new Promise((r) => (release = () => r([result(11, 'First')])))
          : Promise.resolve([result(33, 'Renamed')]),
    });
    const scanned = panel.scanPaths(['/medias'], ['movie'], undefined);
    await vi.waitFor(() => expect(release).toBeDefined());
    panel.edit(0, { query: 'Renamed' });
    await panel.search(0);
    release();
    await scanned;

    expect(panel.groups()[0].pick?.tmdbId).toBe(33);
    expect(panel.groups()[0].searching).toBe(false);
  });
});
