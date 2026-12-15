import { provideZonelessChangeDetection, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { Router } from '@angular/router';
import { of } from 'rxjs';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { AddDialogComponent } from './add-dialog';
import type { AddRequest, AddResult } from './add-plan';
import { BooksApiService } from '../../../core/services/api/books-api.service';
import { MusicApiService } from '../../../core/services/api/music-api.service';
import { LibrariesApiService, type LibrarySummary } from '../../../core/services/api/libraries-api.service';
import { MetadataService } from '../../../core/services/api/metadata.service';
import { PodcastApiService } from '../../../core/services/api/podcast-api.service';
import { ProfilesService } from '../../../core/services/api/profiles.service';
import { RequestsService, type FliksRequestRow, type RequestAllowance } from '../../../core/services/api/requests.service';
import { PushService } from '../../../core/services/push.service';
import { AuthService } from '../../../core/services/auth.service';
import { ToastService } from '../../../core/services/toast.service';

const lib = (id: number, types: string[], folders: number[] = [10], q: number | null = null): LibrarySummary =>
  ({
    id,
    name: `lib${id}`,
    icon: null,
    color: null,
    mediaTypes: types,
    defaultQualityProfileId: q,
    defaultLanguageProfileId: null,
    folders: folders.map((f) => ({ id: f, name: `f${f}` })),
  }) as unknown as LibrarySummary;

type Opts = { allowance?: RequestAllowance | null; auto?: string[]; status?: string; seasons?: number[]; oldServer?: boolean; series?: boolean; held?: number[]; requested?: number[]; nullTitle?: number[]; listingFails?: number; skipped?: number; empty?: boolean; albumTracks?: number };

function setup(libraries: LibrarySummary[], perms: string[] = ['media.create'], o: Opts = {}) {
  const calls: Record<string, unknown[]> = { request: [], series: [], listing: [], import: [], podcast: [], book: [], album: [], want: [] };
  const toast = { success: vi.fn(), error: vi.fn(), info: vi.fn() };
  const ask = vi.fn();
  const show = vi.fn();
  const reload = vi.fn(async () => undefined);
  const auto = new Set(o.auto ?? (perms.includes('media.create') ? ['movie', 'series', 'book', 'album'] : []));
  HTMLDialogElement.prototype.showModal = show;
  HTMLDialogElement.prototype.close = () => undefined;
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService({ lang: 'en', loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } } }),
      { provide: LibrariesApiService, useValue: { listMine: async () => libraries } },
      {
        provide: ProfilesService,
        useValue: {
          getQualityProfiles: async (family = 'video') => [{ id: family === 'video' ? 7 : family === 'text' ? 8 : 9, name: family }],
          getLanguageProfiles: async () => [{ id: 3, name: 'L' }],
        },
      },
      {
        provide: MetadataService,
        useValue: {
          getSeasonStubs: async () => (o.seasons ?? [0, 1]).map((n) => ({ seasonNumber: n, episodeCount: 8 })),
          importMedia: async (b: unknown) => (calls['import']!.push(b), { id: 41 }),
        },
      },
      {
        provide: BooksApiService,
        useValue: {
          import: async (b: unknown) => (calls['book']!.push(b), { id: 42 }),
          seriesOf: async () => ({ series: o.series ? { namespace: 'hardcover', id: 's1', name: 'Saga' } : null }),
          seriesListing: async (_ns: string, _id: string, libraryId: number | null) => {
            calls['listing']!.push(libraryId);
            if (o.listingFails && calls['listing']!.length >= o.listingFails) throw new Error('listing');
            return {
            namespace: 'hardcover', id: 's1', name: 'Saga', authors: [], collectionId: 5,
            volumes: (o.empty ? [] : [1, 2, 3]).map((n) => ({ externalId: `w${n}`, position: String(n), title: o.nullTitle?.includes(n) ? null : `V${n}`, releaseDate: '2001-01-01', posterUrl: null, existingMediaId: o.held?.includes(n) ? 90 : null, requested: !!o.requested?.includes(n) })),
            };
          },
        },
      },
      {
        provide: MusicApiService,
        useValue: {
          albumTracks: async () => {
            if (!o.albumTracks) throw new Error('tracks');
            return Array.from({ length: o.albumTracks }, (_, i) => ({ recordingId: `rec${i + 1}`, discNumber: 1, position: i + 1, number: i + 1, title: `T${i + 1}`, durationMs: 61000 }));
          },
          importAlbum: async (b: unknown) => (calls['album']!.push(b), { id: 43 }),
          wantRecording: async (b: unknown) => (calls['want']!.push(b), { mediaId: 44, itemId: 5 }),
        },
      },
      {
        provide: RequestsService,
        useValue: {
          autoKinds: signal(auto),
          addsByImport: signal(!!o.oldServer && perms.includes('media.create')),
          requestsFollowNewSeasons: signal(!o.oldServer),
          seriesRequests: signal(!!o.series),
          createSeries: async (b: unknown) => (calls['series']!.push(b), { mediaId: null, status: 'approved', absorbed: [], collectionId: 5, skipped: Array.from({ length: o.skipped ?? 0 }, (_, i) => ({ externalId: `x${i}`, reason: 'held' })) }),
          reloadAutoKinds: reload,
          allowance: async () => o.allowance ?? null,
          create: async (b: unknown) => (calls['request']!.push(b), { mediaId: 41, status: o.status ?? (auto.size ? 'approved' : 'pending'), absorbed: [] }),
        },
      },
      { provide: PodcastApiService, useValue: { add: async (...a: unknown[]) => (calls['podcast']!.push(a), { id: 45 }) } },
      { provide: AuthService, useValue: { hasPermission: (p: string) => perms.includes(p) } },
      { provide: ToastService, useValue: toast },
      { provide: PushService, useValue: { askInContext: ask } },
    ],
  });
  const fixture = TestBed.createComponent(AddDialogComponent);
  const done: AddResult[] = [];
  fixture.componentInstance.done.subscribe((r) => done.push(r));
  fixture.detectChanges();
  return { cmp: fixture.componentInstance, fixture, calls, done, show, toast, ask, reload };
}

type Inner = {
  submit(): Promise<void>;
  followNewSeasons(): boolean;
  toggleSeason(n: number): void;
  toggleFollowNewSeasons(): void;
  allowance(): { blocked: boolean } | null;
  canSubmit(): boolean;
  selectedSeasons(): Set<number>;
  tickFrom(n: number): void;
  auto(): boolean;
  confirmKey(): string;
  alreadyRequested(): Set<number>;
  selectLibrary(id: number | null): void;
  seasons(): { label: string }[];
  seasonsFailed(): boolean;
  seriesMode(): boolean;
};
const inner = (c: AddDialogComponent) => c as unknown as Inner;

const movie: AddRequest = { kind: 'movie', provider: 'tmdb', externalId: '603', title: 'T' };

describe('AddDialogComponent', () => {
  beforeEach(() => localStorage.clear());
  afterEach(() => TestBed.resetTestingModule());

  it('adds a movie straight away through a request when one library takes it, with the library defaults', async () => {
    const { cmp, calls, done, show, toast, ask } = setup([lib(1, ['movie'], [10, 11], 5)]);
    await cmp.add(movie);
    expect(show).not.toHaveBeenCalled();
    expect(ask).not.toHaveBeenCalled();
    expect(calls['request']).toEqual([
      { mediaType: 'movie', tmdbId: 603, title: 'T', qualityProfileId: 5, languageProfileId: 3, libraryId: 1, folderId: 10 },
    ]);
    expect(toast.success).toHaveBeenCalledWith('discover.request_approved');
    expect(done).toEqual([{ status: 'approved', mediaId: 41 }]);
  });

  it('opens the dialog when several libraries take the kind, and preselects the one chosen last time', async () => {
    const libs = [lib(1, ['movie']), lib(2, ['movie']), lib(3, ['book'])];
    localStorage.setItem('fliks-add-library-movie', '2');
    const { cmp, calls, show } = setup(libs);
    await cmp.add(movie);
    expect(show).toHaveBeenCalledOnce();
    expect(calls['request']).toEqual([]);
    await inner(cmp).submit();
    expect((calls['request']![0] as { libraryId: number }).libraryId).toBe(2);
    expect(localStorage.getItem('fliks-add-library-movie')).toBe('2');
  });

  it('shows the remaining requests and blocks the button at zero', async () => {
    const libs = [lib(1, ['movie']), lib(2, ['movie'])];
    const left = { movie: { limit: 5, used: 3, periodDays: 7, nextFreeAt: null } };
    const a = setup(libs, ['requests.create'], { allowance: left });
    await a.cmp.add(movie);
    expect(inner(a.cmp).allowance()?.blocked).toBe(false);
    expect(inner(a.cmp).canSubmit()).toBe(true);
    TestBed.resetTestingModule();
    const soon = new Date(Date.now() + 1.5 * 86_400_000).toISOString();
    const b = setup(libs, ['requests.create'], { allowance: { movie: { limit: 5, used: 5, periodDays: 7, nextFreeAt: soon } } });
    await b.cmp.add(movie);
    expect(inner(b.cmp).allowance()?.blocked).toBe(true);
    expect(inner(b.cmp).canSubmit()).toBe(false);
  });

  it('keeps the remembered library as a preselection only', async () => {
    localStorage.setItem('fliks-add-library-movie', '9');
    const { cmp, calls } = setup([lib(1, ['movie']), lib(2, ['movie'])]);
    await cmp.add(movie);
    await inner(cmp).submit();
    expect((calls['request']![0] as { libraryId: number }).libraryId).toBe(1);
  });

  it('always asks for a series, and every regular season ticked asks for the whole series', async () => {
    const { cmp, calls, show } = setup([lib(1, ['series'])]);
    await cmp.add({ ...movie, kind: 'series' });
    await new Promise((r) => setTimeout(r));
    expect(show).toHaveBeenCalledOnce();
    await inner(cmp).submit();
    const body = calls['request']![0] as { seasons?: number[]; monitorNewSeasons: boolean };
    expect(body.seasons).toBeUndefined();
    expect(body.monitorNewSeasons).toBe(true);
  });

  it('sends the picked seasons when not every regular one is ticked', async () => {
    const { cmp, calls } = setup([lib(1, ['series'])], ['media.create'], { seasons: [0, 1, 2] });
    await cmp.add({ ...movie, kind: 'series' });
    await new Promise((r) => setTimeout(r));
    inner(cmp).toggleSeason(2);
    await inner(cmp).submit();
    expect((calls['request']![0] as { seasons: number[] }).seasons).toEqual([1]);
  });

  it('presets follow-new-seasons on when the latest season is picked, off when it is unticked, and sends the choice', async () => {
    const { cmp, calls } = setup([lib(1, ['series'])]);
    await cmp.add({ ...movie, kind: 'series' });
    await new Promise((r) => setTimeout(r));
    const c = inner(cmp);
    expect(c.followNewSeasons()).toBe(true);
    c.toggleSeason(1);
    c.toggleSeason(0);
    expect(c.followNewSeasons()).toBe(false);
    c.toggleFollowNewSeasons();
    expect(c.followNewSeasons()).toBe(true);
    await c.submit();
    expect((calls['request']![0] as { monitorNewSeasons: boolean }).monitorNewSeasons).toBe(true);
  });

  it('sends follow-new-seasons on a member request too, but not for a series that follows them already', async () => {
    const a = setup([lib(1, ['series'])], ['requests.create']);
    await a.cmp.add({ ...movie, kind: 'series', preselectedSeasons: [1] });
    await new Promise((r) => setTimeout(r));
    await inner(a.cmp).submit();
    expect((a.calls['request']![0] as { monitorNewSeasons: boolean }).monitorNewSeasons).toBe(true);
    TestBed.resetTestingModule();
    const b = setup([lib(1, ['series'])], ['requests.create']);
    await b.cmp.add({ ...movie, kind: 'series', preselectedSeasons: [1], followsNewSeasons: true });
    await new Promise((r) => setTimeout(r));
    await inner(b.cmp).submit();
    expect(b.calls['request']![0]).not.toHaveProperty('monitorNewSeasons');
  });

  it('starts from the pending row it will approve, and asks even when one library takes the title', async () => {
    const pending = { id: 5, libraryId: 2, qualityProfileId: 11, languageProfileId: 12, seasons: null, monitorNewSeasons: false } as unknown as FliksRequestRow;
    const { cmp, calls, show } = setup([lib(1, ['movie']), lib(2, ['movie'])]);
    await cmp.add({ ...movie, pending: [pending], requesterCount: 2 });
    expect(show).toHaveBeenCalledOnce();
    await inner(cmp).submit();
    expect(calls['request']![0]).toMatchObject({ libraryId: 2, qualityProfileId: 11, languageProfileId: 12 });
  });

  it('ticks the union of the pending rows seasons for an add that approves them', async () => {
    const rows = [{ id: 1, seasons: [1] }, { id: 2, seasons: [3] }] as unknown as FliksRequestRow[];
    const { cmp, calls } = setup([lib(1, ['series'])], ['media.create'], { seasons: [0, 1, 2, 3] });
    await cmp.add({ ...movie, kind: 'series', pending: rows });
    await new Promise((r) => setTimeout(r));
    await inner(cmp).submit();
    expect((calls['request']![0] as { seasons: number[] }).seasons).toEqual([1, 3]);
  });

  it('asks the question when no library takes the kind and cannot submit', async () => {
    const { cmp, show } = setup([lib(1, ['book'])]);
    await cmp.add(movie);
    expect(show).toHaveBeenCalledOnce();
    expect(inner(cmp).canSubmit()).toBe(false);
  });

  it('requests for a caller whose create waits for approval, without profiles', async () => {
    const { cmp, calls, done, ask, toast } = setup([lib(1, ['movie'])], ['requests.create']);
    await cmp.add(movie);
    expect(ask).toHaveBeenCalledWith('request');
    expect(calls['request']).toEqual([{ mediaType: 'movie', tmdbId: 603, title: 'T', libraryId: 1 }]);
    expect(toast.success).toHaveBeenCalledWith('discover.request_success');
    expect(done[0]!.status).toBe('pending');
  });

  it('says an add ended pending and reloads which kinds are approved at once', async () => {
    const { cmp, toast, reload } = setup([lib(1, ['movie'])], ['media.create'], { status: 'pending' });
    await cmp.add(movie);
    expect(toast.info).toHaveBeenCalledWith('discover.request_sent_for_approval');
    expect(reload).toHaveBeenCalledOnce();
  });

  it('shows a member no folder or profile picker, and a manager the folder picker', async () => {
    const libs = [lib(1, ['movie']), lib(2, ['movie'])];
    const member = setup(libs, ['requests.create']);
    await member.cmp.add(movie);
    member.fixture.detectChanges();
    const el = member.fixture.nativeElement as HTMLElement;
    expect(el.querySelectorAll('select')).toHaveLength(1);
    expect(el.querySelector('app-library-folder-select')).toBeNull();
    TestBed.resetTestingModule();
    const manager = setup(libs, ['requests.create', 'requests.manage']);
    await manager.cmp.add(movie);
    manager.fixture.detectChanges();
    expect((manager.fixture.nativeElement as HTMLElement).querySelector('app-library-folder-select')).not.toBeNull();
  });

  it('adds a podcast by import into the only library that takes it, with no request', async () => {
    const { cmp, calls, done, show } = setup([lib(1, ['podcast'])], ['media.create'], { auto: [] });
    await cmp.add({ kind: 'podcast', provider: 'itunes', externalId: '9', title: 'P' });
    expect(show).not.toHaveBeenCalled();
    expect(calls['request']).toEqual([]);
    expect(calls['podcast']).toEqual([['itunes', '9', 1]]);
    expect(done).toEqual([{ status: 'approved', mediaId: 45 }]);
  });

  it('adds a book with a text want on the first text profile', async () => {
    const { cmp, calls } = setup([lib(1, ['book'])]);
    await cmp.add({ kind: 'book', provider: 'openlibrary', externalId: 'OL1W', title: 'B' });
    expect(calls['request']).toEqual([
      { mediaType: 'book', externalId: 'OL1W', title: 'B', wants: [{ family: 'text', language: null, qualityProfileId: 8 }], libraryId: 1 },
    ]);
  });

  it('asks for a book when the page says it shows the editions', async () => {
    const { cmp, show } = setup([lib(1, ['book'])]);
    await cmp.add({ kind: 'book', provider: 'openlibrary', externalId: 'OL1W', title: 'B', alwaysAsk: true });
    expect(show).toHaveBeenCalledOnce();
  });

  const album: AddRequest = { kind: 'album', provider: 'musicbrainz', externalId: 'g1', title: 'A' };
  const track: AddRequest = { ...album, recording: { externalId: 'r1', albumExternalId: 'g1' } };

  it('opens the dialog for a whole album without waiting for its tracks', async () => {
    const { cmp, show } = setup([lib(1, ['album'])], ['requests.create'], { albumTracks: 3 });
    await cmp.add(album);
    expect(show).toHaveBeenCalledOnce();
    expect((cmp as unknown as { titleKey(): string }).titleKey()).toBe('discover.request_music');
  });

  it('requests the picked tracks of an album, all ticked first', async () => {
    const { cmp, calls, done } = setup([lib(1, ['album'])], ['requests.create'], { albumTracks: 3 });
    await cmp.add(album);
    await new Promise((r) => setTimeout(r));
    (cmp as unknown as { toggleSeason(n: number): void }).toggleSeason(2);
    await inner(cmp).submit();
    expect(calls['request']).toEqual([expect.objectContaining({ recordings: ['rec1', 'rec3'] })]);
    expect(done[0]!.recordings).toEqual(['rec1', 'rec3']);
  });

  it('requests the whole album when every track stays ticked', async () => {
    const { cmp, calls, done } = setup([lib(1, ['album'])], ['requests.create'], { albumTracks: 3 });
    await cmp.add(album);
    await new Promise((r) => setTimeout(r));
    await inner(cmp).submit();
    expect(calls['request']![0]).not.toHaveProperty('recordings');
    expect(done[0]!.recordings).toBeUndefined();
  });

  it('asks which tracks of an imported album stay monitored, all ticked', async () => {
    const { cmp, calls, show } = setup([lib(1, ['album'])], ['media.create'], { oldServer: true, albumTracks: 3 });
    await cmp.add(album);
    await new Promise((r) => setTimeout(r));
    expect(show).toHaveBeenCalledOnce();
    (cmp as unknown as { toggleSeason(n: number): void }).toggleSeason(2);
    await inner(cmp).submit();
    expect(calls['album']).toEqual([expect.objectContaining({ monitoredRecordings: ['rec1', 'rec3'] })]);
  });

  it('adds an album whole when its tracklist does not load', async () => {
    const { cmp, calls } = setup([lib(1, ['album'])]);
    await cmp.add(album);
    await new Promise((r) => setTimeout(r));
    await inner(cmp).submit();
    expect(calls['request']![0]).not.toHaveProperty('recordings');
  });

  it('asks for a track only with several libraries and none remembered', async () => {
    const libs = [lib(1, ['album']), lib(2, ['album'])];
    const first = setup(libs);
    await first.cmp.add(track);
    expect(first.show).toHaveBeenCalledOnce();
    TestBed.resetTestingModule();
    localStorage.setItem('fliks-add-library-album', '2');
    const second = setup(libs);
    await second.cmp.add(track);
    expect(second.show).not.toHaveBeenCalled();
    expect((second.calls['request']![0] as { libraryId: number }).libraryId).toBe(2);
  });

  it('titles a track add by the track', async () => {
    const { cmp } = setup([lib(1, ['album'])], ['media.create'], { auto: [] });
    await cmp.add({ ...track, alwaysAsk: true });
    expect((cmp as unknown as { titleKey(): string }).titleKey()).toBe('discover.request_track');
  });

  it('asks for one track of an album as an album request with that recording', async () => {
    const { cmp, calls, done } = setup([lib(1, ['album'])], ['requests.create']);
    await cmp.add({ kind: 'album', provider: 'musicbrainz', externalId: 'g1', title: 'A', recording: { externalId: 'r1', albumExternalId: 'g1' } });
    expect(calls['request']).toEqual([
      { mediaType: 'album', externalId: 'g1', title: 'A', wants: [{ family: 'audio', language: null, qualityProfileId: 9 }], recordings: ['r1'], libraryId: 1 },
    ]);
    expect(done[0]!.recordings).toEqual(['r1']);
  });

  it('starts each add from the defaults of its own kind', async () => {
    const { cmp, calls } = setup([lib(1, ['book', 'album'])]);
    await cmp.add({ kind: 'book', provider: 'p', externalId: 'b1', title: 'B' });
    await cmp.add(album);
    await new Promise((r) => setTimeout(r));
    await inner(cmp).submit();
    expect((calls['request']![1] as { wants: unknown[] }).wants).toEqual([{ family: 'audio', language: null, qualityProfileId: 9 }]);
  });

  it('imports directly for an adder on a server older than auto-approval', async () => {
    const { cmp, calls, done, toast } = setup([lib(1, ['movie', 'book', 'album'], [10], 5)], ['media.create'], { oldServer: true });
    await cmp.add(movie);
    await cmp.add({ kind: 'book', provider: 'p', externalId: 'b1', title: 'B' });
    await cmp.add(album);
    await new Promise((r) => setTimeout(r));
    await inner(cmp).submit();
    await cmp.add(track);
    expect(calls['request']).toEqual([]);
    expect(calls['import']).toEqual([{ type: 'movie', provider: 'tmdb', externalId: '603', qualityProfileId: 5, languageProfileId: 3, libraryId: 1 }]);
    expect(calls['book']).toHaveLength(1);
    expect(calls['album']).toHaveLength(1);
    expect(calls['want']).toHaveLength(1);
    expect(toast.success).toHaveBeenCalledWith('discover.import_success');
    expect(done[0]).toEqual({ status: 'approved', mediaId: 41 });
  });

  it('requests without follow-new-seasons on a server older than auto-approval', async () => {
    const { cmp, calls } = setup([lib(1, ['series'])], ['requests.create'], { oldServer: true });
    await cmp.add({ ...movie, kind: 'series', preselectedSeasons: [1] });
    await new Promise((r) => setTimeout(r));
    await inner(cmp).submit();
    expect(calls['request']![0]).not.toHaveProperty('monitorNewSeasons');
  });

  it('ignores an add while another one loads', async () => {
    const { cmp, calls } = setup([lib(1, ['album'])]);
    const first = cmp.add(track);
    expect(cmp.idle).toBe(false);
    await cmp.add({ ...track, externalId: 'g2', title: 'B' });
    await first;
    expect(calls['request']).toHaveLength(1);
    expect(cmp.idle).toBe(true);
  });

  describe('book series', () => {
    const book: AddRequest = { kind: 'book', provider: 'openlibrary', externalId: 'OL1W', title: 'B', series: true };

    it('opens the dialog for a book of a known series and ticks every volume not held', async () => {
      const { cmp, show } = setup([lib(1, ['book'])], ['media.create'], { series: true, held: [2] });
      await cmp.add(book);
      expect(show).toHaveBeenCalledOnce();
      expect([...inner(cmp).selectedSeasons()]).toEqual([1, 3]);
      expect(inner(cmp).followNewSeasons()).toBe(true);
    });

    it('sends one series request with the ticked volumes and opens the series page', async () => {
      const { cmp, calls, done } = setup([lib(1, ['book'])], ['media.create'], { series: true, held: [2] });
      const navigate = vi.spyOn(TestBed.inject(Router), 'navigate').mockResolvedValue(true);
      await cmp.add(book);
      inner(cmp).tickFrom(3);
      await inner(cmp).submit();
      expect(calls['request']).toEqual([]);
      expect(calls['series']).toEqual([
        { mediaType: 'book', provider: 'hardcover', externalId: 's1', title: 'Saga', volumes: ['w3'], wants: [{ family: 'text', language: null, qualityProfileId: 8 }], monitorNewSeasons: true, libraryId: 1 },
      ]);
      expect(navigate).toHaveBeenCalledWith(['/collections', 5]);
      expect(done[0]!.status).toBe('approved');
    });

    it('adds a book of no known series as one book, without a question', async () => {
      const { cmp, calls, show } = setup([lib(1, ['book'])], ['media.create'], { series: false });
      await cmp.add(book);
      expect(show).not.toHaveBeenCalled();
      expect(calls['request']).toHaveLength(1);
    });

    it('lets a member request a series: request mode, requested volumes locked and unticked', async () => {
      const { cmp, calls } = setup([lib(1, ['book'])], ['requests.create'], { series: true, auto: ['book'], held: [1], requested: [2] });
      await cmp.add(book);
      const d = inner(cmp);
      expect(d.auto()).toBe(false);
      expect(d.confirmKey()).toBe('add_dialog.request_volumes');
      expect([...d.alreadyRequested()]).toEqual([1, 2]);
      expect([...d.selectedSeasons()]).toEqual([3]);
      vi.spyOn(TestBed.inject(Router), 'navigate').mockResolvedValue(true);
      await d.submit();
      expect(calls['series']).toHaveLength(1);
    });

    it('locks the volumes requested by others for an adder too', async () => {
      const { cmp } = setup([lib(1, ['book'])], ['media.create'], { series: true, requested: [2] });
      await cmp.add(book);
      expect([...inner(cmp).alreadyRequested()]).toEqual([2]);
      expect([...inner(cmp).selectedSeasons()]).toEqual([1, 3]);
    });

    it('says "Add N volumes" for an adder, "Request" for a member', async () => {
      const adder = setup([lib(1, ['book'])], ['media.create'], { series: true });
      await adder.cmp.add(book);
      expect(inner(adder.cmp).confirmKey()).toBe('add_dialog.add_volumes');
    });

    it('stays a single book add unless the caller opts into the series', async () => {
      const { cmp, calls } = setup([lib(1, ['book'])], ['media.create'], { series: true });
      await cmp.add({ ...book, series: undefined });
      expect(calls['series']).toEqual([]);
      expect(calls['request']).toHaveLength(1);
    });

    it('labels a volume with no title by its position', async () => {
      const { cmp } = setup([lib(1, ['book'])], ['media.create'], { series: true, nullTitle: [2] });
      await cmp.add(book);
      await new Promise((r) => setTimeout(r));
      expect(inner(cmp).seasons().map((s) => s.label)).toEqual(['#1 V1', 'add_dialog.volume_n', '#3 V3']);
    });

    it('toasts how many volumes the server left out', async () => {
      const { cmp, toast } = setup([lib(1, ['book'])], ['media.create'], { series: true, skipped: 2 });
      vi.spyOn(TestBed.inject(Router), 'navigate').mockResolvedValue(true);
      await cmp.add(book);
      await inner(cmp).submit();
      expect(toast.info).toHaveBeenCalledOnce();
    });

    it('lists the volumes again for the library picked', async () => {
      const { cmp, calls } = setup([lib(1, ['book']), lib(2, ['book'])], ['media.create'], { series: true });
      await cmp.add(book);
      inner(cmp).selectLibrary(2);
      await new Promise((r) => setTimeout(r));
      expect(calls['listing']).toEqual([1, 2]);
    });

    it('keeps series mode with an error state when the listing fails after a library change', async () => {
      const { cmp } = setup([lib(1, ['book']), lib(2, ['book'])], ['media.create'], { series: true, listingFails: 2 });
      await cmp.add(book);
      inner(cmp).selectLibrary(2);
      await new Promise((r) => setTimeout(r));
      expect(inner(cmp).seriesMode()).toBe(true);
      expect(inner(cmp).seasonsFailed()).toBe(true);
      expect(inner(cmp).canSubmit()).toBe(false);
    });

    it('treats an empty listing as no series', async () => {
      const { cmp } = setup([lib(1, ['book'])], ['media.create'], { series: true, empty: true });
      await cmp.add(book);
      await new Promise((r) => setTimeout(r));
      expect(inner(cmp).seriesMode()).toBe(false);
    });
  });
});
