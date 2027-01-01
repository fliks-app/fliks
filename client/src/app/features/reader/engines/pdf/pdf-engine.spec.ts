import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { AuthService } from '../../../../core/services/auth.service';
import { OfflineBookStoreService } from '../../../../core/services/offline-book-store.service';
import { ServerConfigService } from '../../../../core/services/server-config.service';
import { ToastService } from '../../../../core/services/toast.service';
import { StorageScopeService } from '../../../../core/services/storage-scope.service';
import { AnnotationsApiService } from '../../annotations-api.service';
import { ReaderApiService } from '../../reader-api.service';
import { ReaderProgressService } from '../../reader-progress.service';
import { ReaderSession } from '../../reader-session';
import { ReaderSettingsService } from '../../reader-settings.service';
import { PdfEngineComponent } from './pdf-engine';

const OPS = { paintImageXObject: 1, paintInlineImageXObject: 2, paintInlineImageXObjectGroup: 3, paintImageXObjectRepeat: 4, paintImageMaskXObject: 5, showText: 6 };
const pageOps = [[OPS.showText], [OPS.paintImageXObject], [OPS.showText, OPS.paintImageMaskXObject], [OPS.showText, OPS.paintInlineImageXObject]];

vi.mock('pdfjs-dist', () => ({
  OPS,
  GlobalWorkerOptions: {},
  getDocument: () => ({
    promise: Promise.resolve({
      numPages: pageOps.length,
      getPage: async (n: number) => ({
        getViewport: ({ scale }: { scale: number }) => ({ width: 100 * scale, height: 140 * scale }),
        getOperatorList: async () => ({ fnArray: pageOps[n - 1] }),
        render: () => ({ promise: Promise.resolve(), cancel() {} }),
        cleanup() {},
      }),
      getOutline: async () => null,
    }),
    destroy() {},
  }),
}));

async function open() {
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService({ lang: 'en', loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } } }),
      ReaderSettingsService,
      { provide: StorageScopeService, useValue: { suffix: () => 's::1', canPersist: () => true } },
      { provide: AuthService, useValue: { accessToken: null, ensureStreamToken: async () => 't', playbackTokenFor: () => 't' } },
      { provide: OfflineBookStoreService, useValue: {} },
      { provide: ServerConfigService, useValue: { resolveUrl: (u: string) => u, isNative: false } },
      { provide: ToastService, useValue: { error: vi.fn() } },
      { provide: AnnotationsApiService, useValue: { list: async () => [] } },
      { provide: ReaderApiService, useValue: { loadProgress: async () => null } },
      { provide: ReaderProgressService, useValue: { report: vi.fn(), flush: async () => undefined } },
      { provide: ReaderSession, useValue: { attach: vi.fn(), toggleChrome: vi.fn(), close: vi.fn() } },
    ],
  });
  const fixture = TestBed.createComponent(PdfEngineComponent);
  fixture.componentRef.setInput('target', { mediaId: 1, itemId: 2, fileId: 3 });
  await fixture.whenStable();
  await vi.waitFor(() => expect(fixture.nativeElement.querySelectorAll('[data-page][data-drawn]').length).toBe(pageOps.length));
  const slot = (n: number): HTMLElement => fixture.nativeElement.querySelector(`[data-page="${n}"]`);
  return { fixture, slot };
}

describe('the pdf engine themes', () => {
  beforeEach(() => {
    vi.stubGlobal('ResizeObserver', class { observe() {} disconnect() {} });
    vi.stubGlobal(
      'IntersectionObserver',
      class {
        constructor(private cb: (e: unknown[]) => void) {}
        observe(el: Element) { this.cb([{ target: el, isIntersecting: true }]); }
        disconnect() {}
      },
    );
  });
  afterEach(() => vi.unstubAllGlobals());

  it('darkens text pages and leaves pages with a raster image as they are', async () => {
    const { fixture, slot } = await open();
    TestBed.inject(ReaderSettingsService).save({ theme: 'night' });
    await fixture.whenStable();
    expect(slot(1).classList).toContain('pdf-page-dark');
    expect(slot(2).classList).not.toContain('pdf-page-dark');
    expect(slot(3).classList).toContain('pdf-page-dark');
    expect(slot(4).classList).not.toContain('pdf-page-dark');
  });

  it('follows a theme change', async () => {
    const { fixture, slot } = await open();
    const settings = TestBed.inject(ReaderSettingsService);
    settings.save({ theme: 'night' });
    await fixture.whenStable();
    expect(slot(1).classList).toContain('pdf-page-dark');
    settings.save({ theme: 'original' });
    await fixture.whenStable();
    expect(slot(1).classList).not.toContain('pdf-page-dark');
  });
});
