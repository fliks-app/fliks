import { provideZonelessChangeDetection, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { ActivatedRoute, Router } from '@angular/router';
import { DomSanitizer } from '@angular/platform-browser';
import { provideTranslateService, TranslateLoader } from '@ngx-translate/core';
import { of } from 'rxjs';
import { vi, afterEach, describe, it, expect } from 'vitest';
import { VideoPreviewComponent } from './video-preview.component';
import { PREVIEW_HOST } from '../../preview-host';
import { MetadataService, MetadataDetails } from '../../../../core/services/api/metadata.service';
import { ProfilesService } from '../../../../core/services/api/profiles.service';
import { LibrariesApiService } from '../../../../core/services/api/libraries-api.service';
import { RequestsService, FliksRequestRow } from '../../../../core/services/api/requests.service';
import { ToastService } from '../../../../core/services/toast.service';
import { TvService } from '../../../../core/services/tv.service';
import { NavbarService } from '../../../../core/services/navbar.service';
import { AuthService } from '../../../../core/services/auth.service';
import { SseService } from '../../../../core/services/sse.service';
import { sseStub } from '../../../../testing/sse.stub';

const FAKE_DETAILS = { tmdbId: 1, title: 'Test Title', logoUrl: null } as MetadataDetails;

const FAKE_APPROVED = {
  id: 7,
  mediaType: 'movie',
  media: { id: 99 },
} as FliksRequestRow;

const FAKE_EDIT_ROW = {
  id: 5,
  qualityProfileId: 1,
  languageProfileId: 1,
  libraryId: 1,
} as FliksRequestRow;

/** The answer to an approval and the import that follows it can both outlive the page. */
function createHarness(allowed: string[] = []) {
  const navigate = vi.fn();
  const getDetails = vi.fn(async () => FAKE_DETAILS);
  const approve = vi.fn(async () => FAKE_APPROVED);
  const update = vi.fn(async () => FAKE_EDIT_ROW);
  const decline = vi.fn(async () => FAKE_APPROVED);
  const list = vi.fn(async (_params?: unknown, _opts?: unknown) => ({ data: [], total: 0 }));
  const getTitleState = vi.fn(async () => ({}));
  const toast = { success: vi.fn() };
  const host = { setTitle: vi.fn(), setBackground: vi.fn() };
  const navbar = { markAsBackNavigation: vi.fn() };
  const get = vi.fn(async () => FAKE_APPROVED);
  const sse = sseStub();

  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService({
        lang: 'en',
        loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } },
      }),
      {
        provide: ActivatedRoute,
        useValue: { snapshot: { paramMap: { get: () => null }, data: { kind: 'movie' } } },
      },
      { provide: Router, useValue: { url: '/discover', navigate } },
      { provide: MetadataService, useValue: { getDetails } },
      { provide: ProfilesService, useValue: { getQualityProfiles: async () => [], getLanguageProfiles: async () => [] } },
      { provide: LibrariesApiService, useValue: { listMine: async () => [] } },
      {
        provide: RequestsService,
        useValue: { approve, get, update, decline, list, getTitleState, canAdd: signal(allowed.includes('requests.create')), autoKinds: signal(new Set()) },
      },
      { provide: SseService, useValue: sse },
      { provide: ToastService, useValue: toast },
      { provide: TvService, useValue: { isTv: () => false } },
      { provide: NavbarService, useValue: navbar },
      { provide: PREVIEW_HOST, useValue: host },
      { provide: AuthService, useValue: { hasPermission: (p: string) => allowed.includes(p) } },
      { provide: DomSanitizer, useValue: { bypassSecurityTrustResourceUrl: (u: string) => u } },
    ],
  });

  TestBed.overrideComponent(VideoPreviewComponent, { set: { template: '', imports: [] } });

  const fixture = TestBed.createComponent(VideoPreviewComponent);
  fixture.componentRef.setInput('provider', 'tmdb');
  fixture.componentRef.setInput('externalId', '1');

  return { fixture, navigate, approve, get, sse, update, decline, list, getTitleState, getDetails, toast, host };
}

describe('VideoPreviewComponent.approveRequest', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('does not navigate once the component was destroyed while approving', async () => {
    const { fixture, navigate } = createHarness();
    fixture.detectChanges();

    const pending = fixture.componentInstance.pending.approve(7);
    fixture.destroy();
    await pending;

    expect(navigate).not.toHaveBeenCalled();
  });

  it('navigates to the imported media on a normal approval', async () => {
    const { fixture, navigate } = createHarness();
    fixture.detectChanges();

    await fixture.componentInstance.pending.approve(7);

    expect(navigate).toHaveBeenCalledWith(['/movies', '99'], { replaceUrl: true });
  });

  it('opens the media once the import that follows the answer has ended', async () => {
    const { fixture, navigate, approve, get, sse } = createHarness();
    approve.mockResolvedValue({ ...FAKE_APPROVED, media: null } as FliksRequestRow);
    fixture.detectChanges();

    await fixture.componentInstance.pending.approve(7);
    expect(navigate).not.toHaveBeenCalled();
    sse.deliver({ type: 'request.changed', requestId: 8 });
    expect(get).not.toHaveBeenCalled();
    sse.deliver({ type: 'request.changed', requestId: 7 });

    await vi.waitFor(() => expect(navigate).toHaveBeenCalledWith(['/movies', '99'], { replaceUrl: true }));
  });

  it('reads the title state again while the import runs, so the page offers no second approval', async () => {
    const { fixture, approve, getTitleState } = createHarness();
    approve.mockResolvedValue({ ...FAKE_APPROVED, media: null } as FliksRequestRow);
    await fixture.componentInstance.ngOnInit();
    getTitleState.mockClear();

    await fixture.componentInstance.pending.approve(7);

    expect(getTitleState).toHaveBeenCalledTimes(1);
  });

  it('stays on the page when the import gives the request back', async () => {
    const { fixture, navigate, approve, get, sse } = createHarness();
    approve.mockResolvedValue({ ...FAKE_APPROVED, media: null } as FliksRequestRow);
    get.mockResolvedValueOnce({ ...FAKE_APPROVED, status: 'pending', media: null } as FliksRequestRow);
    fixture.detectChanges();

    await fixture.componentInstance.pending.approve(7);
    sse.deliver({ type: 'request.changed', requestId: 7 });
    await vi.waitFor(() => expect(get).toHaveBeenCalledTimes(1));
    await Promise.resolve();
    sse.deliver({ type: 'request.changed', requestId: 7 });

    expect(get).toHaveBeenCalledTimes(1);
    expect(navigate).not.toHaveBeenCalled();
  });
});

describe('VideoPreviewComponent.ngOnInit', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('does not name the hero page once the component was destroyed while loading', async () => {
    const { fixture, host } = createHarness();

    const pending = fixture.componentInstance.ngOnInit();
    fixture.destroy();
    await pending;

    expect(host.setTitle).not.toHaveBeenCalled();
  });

  it('names the hero page after the title once it lands', async () => {
    const { fixture, host } = createHarness();

    await fixture.componentInstance.ngOnInit();

    expect(host.setTitle).toHaveBeenCalledWith('Test Title', null);
  });
});

describe('VideoPreviewComponent request state', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('loads the request state and the pending requests beside the details', async () => {
    const { fixture, getDetails, getTitleState, list } = createHarness(['requests.create', 'requests.manage']);
    let land!: (d: MetadataDetails) => void;
    getDetails.mockImplementationOnce(() => new Promise<MetadataDetails>((r) => (land = r)));

    const loading = fixture.componentInstance.ngOnInit();
    await Promise.resolve();
    expect(getTitleState).toHaveBeenCalledTimes(1);
    expect(list).toHaveBeenCalledTimes(1);
    expect(list.mock.calls[0]![0]).toMatchObject({ provider: 'tmdb', externalId: '1' });
    land(FAKE_DETAILS);
    await loading;
    expect(getTitleState).toHaveBeenCalledTimes(1);
    expect(list).toHaveBeenCalledTimes(1);
  });
});

describe('VideoPreviewComponent.saveEdit', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('does not toast success once the component was destroyed while saving', async () => {
    const { fixture, toast } = createHarness();
    fixture.detectChanges();
    fixture.componentInstance.pending.edit.row.set(FAKE_EDIT_ROW);

    const pending = fixture.componentInstance.pending.saveEdit();
    fixture.destroy();
    await pending;

    expect(toast.success).not.toHaveBeenCalled();
  });
});

describe('VideoPreviewComponent.submitDecline', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('does not refresh pending requests once the component was destroyed while declining', async () => {
    const { fixture, list } = createHarness();
    // media must be loaded first: refreshPendingRequests is a no-op without it.
    await fixture.componentInstance.ngOnInit();
    fixture.componentInstance.pending.decline.forId.set(5);

    const pending = fixture.componentInstance.pending.submitDecline();
    fixture.destroy();
    await pending;

    expect(list).not.toHaveBeenCalled();
  });
});
