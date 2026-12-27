import { provideZonelessChangeDetection, signal } from '@angular/core';
import { HttpErrorResponse } from '@angular/common/http';
import { TestBed } from '@angular/core/testing';
import { ActivatedRoute, Router } from '@angular/router';
import { provideTranslateService, TranslateLoader } from '@ngx-translate/core';
import { EMPTY, of } from 'rxjs';
import { vi, afterEach, describe, it, expect } from 'vitest';
import { MediaDetailComponent } from './media-detail';
import { MediaService, Media } from '../../core/services/api/media.service';
import { MediaDetailReleasePickerService } from './media-detail-release-picker.service';
import { AuthService } from '../../core/services/auth.service';
import { ProfilesService } from '../../core/services/api/profiles.service';
import { LibrariesApiService } from '../../core/services/api/libraries-api.service';
import { NavbarService } from '../../core/services/navbar.service';
import { BackgroundService } from '../../core/services/background.service';
import { StreamingApiService } from '../../core/services/api/streaming-api.service';
import { MarkersApiService } from '../../core/services/api/markers-api.service';
import { RequestsService } from '../../core/services/api/requests.service';
import { ConfirmationService } from '../../core/services/confirmation.service';
import { ToastService } from '../../core/services/toast.service';
import { SseService } from '../../core/services/sse.service';
import { DownloadManagerService } from '../../core/services/download-manager.service';
import { DownloadProgressService } from '../../core/services/download-progress.service';
import { TvService } from '../../core/services/tv.service';
import { ScrollMemoryService } from '../../core/services/scroll-memory.service';
import { AddToPlaylistService } from '../../core/services/add-to-playlist.service';
import { RecommendService } from '../../core/services/recommend.service';
import { LikesApiService } from '../../core/services/api/likes-api.service';
import { sseStub } from '../../testing/sse.stub';

const MEDIA_ID = 42;

const MOVIE: Media = {
  id: MEDIA_ID,
  title: 'Test Movie',
  originalTitle: 'Test Movie',
  year: 2024,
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
  runtime: 100,
  files: [],
};

function createHarness() {
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService({
        lang: 'en',
        loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } },
      }),
      {
        provide: ActivatedRoute,
        useValue: {
          paramMap: EMPTY,
          snapshot: { data: { kind: 'movie' }, paramMap: { get: () => null } },
        },
      },
      { provide: Router, useValue: { navigate: vi.fn(), currentNavigation: () => null, lastSuccessfulNavigation: () => null, getCurrentNavigation: () => null } },
      { provide: MediaService, useValue: { knownNow: () => undefined, getOne: vi.fn(async () => MOVIE) } },
      { provide: MediaDetailReleasePickerService, useValue: {} },
      { provide: AuthService, useValue: { hasPermission: () => false } },
      { provide: ProfilesService, useValue: {} },
      { provide: LibrariesApiService, useValue: {} },
      { provide: NavbarService, useValue: {} },
      { provide: BackgroundService, useValue: { set: vi.fn(), release: vi.fn(), suspend: vi.fn(), url: signal(null) } },
      { provide: ConfirmationService, useValue: {} },
      { provide: ToastService, useValue: { success: vi.fn(), error: vi.fn() } },
      { provide: SseService, useValue: sseStub() },
      { provide: StreamingApiService, useValue: {} },
      { provide: MarkersApiService, useValue: {} },
      { provide: RequestsService, useValue: {} },
      { provide: DownloadManagerService, useValue: {} },
      { provide: DownloadProgressService, useValue: { progress: signal(new Map()), rereadOnEnd: vi.fn(() => () => {}) } },
      { provide: TvService, useValue: { isTv: () => false } },
      { provide: ScrollMemoryService, useValue: { activate: vi.fn(), deactivateIf: vi.fn(), restoreSticky: vi.fn() } },
      { provide: AddToPlaylistService, useValue: {} },
      { provide: RecommendService, useValue: {} },
      {
        provide: LikesApiService,
        useValue: {
          state: vi.fn(async () => ({ media: false, seasonIds: [], episodeIds: [] })),
          changed: signal(null),
        },
      },
    ],
  });

  // Template/child components are irrelevant to the SSE-guard logic under test.
  TestBed.overrideComponent(MediaDetailComponent, { set: { template: '', imports: [] } });

  const fixture = TestBed.createComponent(MediaDetailComponent);
  const toast = TestBed.inject(ToastService) as unknown as { success: ReturnType<typeof vi.fn> };
  const mediaService = TestBed.inject(MediaService) as unknown as { getOne: ReturnType<typeof vi.fn> };

  fixture.detectChanges(); // runs ngOnInit + the initial effect pass

  return { fixture, toast, mediaService };
}

describe('MediaDetailComponent: SSE events', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('a new event for the same media fires the toast', () => {
    const { fixture, toast } = createHarness();
    fixture.componentInstance.media.set(MOVIE);

    sse().deliver({ type: 'metadata.refreshed', mediaId: MEDIA_ID });

    expect(toast.success).toHaveBeenCalled();
  });

  it('an automatic refresh reloads the page without a toast', () => {
    const { fixture, toast, mediaService } = createHarness();
    fixture.componentInstance.media.set(MOVIE);

    sse().deliver({ type: 'metadata.refreshed', mediaId: MEDIA_ID, manual: false });

    expect(mediaService.getOne).toHaveBeenCalled();
    expect(toast.success).not.toHaveBeenCalled();
  });

  it('rereads the page when one of its downloads ends', async () => {
    const { fixture, mediaService } = createHarness();
    fixture.componentInstance.media.set(MOVIE);
    fixture.detectChanges();

    const { rereadOnEnd } = TestBed.inject(DownloadProgressService) as unknown as { rereadOnEnd: ReturnType<typeof vi.fn> };
    const [id, read] = rereadOnEnd.mock.calls.at(-1)!;
    expect(id).toBe(MEDIA_ID);
    await read();
    expect(mediaService.getOne).toHaveBeenCalled();
  });

  it('an import followed at once by queue.updated still reloads the page', () => {
    const { fixture, mediaService } = createHarness();
    fixture.componentInstance.media.set(MOVIE);

    sse().deliver({ type: 'import.complete', mediaId: MEDIA_ID });
    sse().deliver({ type: 'queue.updated' });

    expect(mediaService.getOne).toHaveBeenCalled();
  });

  it('ignores an event of another media', () => {
    const { fixture, toast } = createHarness();
    fixture.componentInstance.media.set(MOVIE);

    sse().deliver({ type: 'metadata.refreshed', mediaId: MEDIA_ID + 1 });

    expect(toast.success).not.toHaveBeenCalled();
  });
  it('an unreachable server shows the offline state, then reloads once the stream is back', async () => {
    const { fixture, mediaService } = createHarness();
    Object.assign(TestBed.inject(NavbarService), { navigatedBack: () => false });
    const c = fixture.componentInstance;
    const internals = c as unknown as { loadedId: number; loadMedia(id: number): Promise<void> };
    mediaService.getOne.mockRejectedValueOnce(new HttpErrorResponse({ status: 0 }));
    internals.loadedId = MEDIA_ID;
    await internals.loadMedia(MEDIA_ID);
    expect(c.unanswered()).toBe(true);
    expect(c.notFound()).toBe(false);

    sse().connected.set(true);
    TestBed.tick();
    await vi.waitFor(() => expect(c.media()?.id).toBe(MEDIA_ID));
    expect(c.unanswered()).toBe(false);
  });
});

function sse() {
  return TestBed.inject(SseService) as unknown as ReturnType<typeof sseStub>;
}
