import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { LibraryWizardMediaComponent } from './library-wizard-media';
import { LibraryDetailState } from '../library-detail/library-detail.state';
import { ImportsApiService } from '../../../../core/services/api/imports-api.service';
import { LibrariesApiService } from '../../../../core/services/api/libraries-api.service';
import { MetadataService } from '../../../../core/services/api/metadata.service';
import { ToastService } from '../../../../core/services/toast.service';

async function setup() {
  const asked: string[] = [];
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService({
        lang: 'en',
        loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } },
      }),
      LibraryDetailState,
      {
        provide: ImportsApiService,
        useValue: {
          previewOrphans: async ({ path }: { path: string }) => {
            asked.push(path);
            return { libraryPath: path, groups: [], scannedFiles: 0, orphanCount: 0 };
          },
        },
      },
      { provide: LibrariesApiService, useValue: {} },
      { provide: MetadataService, useValue: {} },
      { provide: ToastService, useValue: {} },
    ],
  });
  const fixture = TestBed.createComponent(LibraryWizardMediaComponent);
  await fixture.whenStable();
  return { step: fixture.componentInstance, state: TestBed.inject(LibraryDetailState), asked };
}

describe('LibraryWizardMediaComponent', () => {
  it('scans every folder, and asks again once one is added', async () => {
    const { step, state, asked } = await setup();
    state.formPaths.set(['/medias/movies ', '', '/more']);
    await step.scan();
    expect(asked).toEqual(['/medias/movies', '/more']);
    expect(step.scanned()).toBe(true);

    step.add();
    expect(step.scanned()).toBe(true);
    step.move(2, 0);
    expect(state.paths()).toEqual(['/more', '/medias/movies']);
    expect(step.scanned()).toBe(true);
    step.set(3, '/third');
    expect(step.scanned()).toBe(false);
  });

  it.each([
    ['/medias', '/medias/'],
    ['/medias', '/medias/movies'],
    ['/medias/movies', '/medias'],
    ['D:\\Films', 'D:\\Films\\HD'],
  ])('refuses to scan %s with %s', async (a, b) => {
    const { step, state, asked } = await setup();
    state.formPaths.set([a, b]);
    expect(step.rows().map((r) => r.overlaps)).toEqual([false, true]);
    await step.scan();
    expect(asked).toEqual([]);
  });

  it('accepts two folders that only share a prefix', async () => {
    const { step, state } = await setup();
    state.formPaths.set(['/medias/movies', '/medias/movies-4k']);
    expect(step.canScan()).toBe(true);
  });
});
