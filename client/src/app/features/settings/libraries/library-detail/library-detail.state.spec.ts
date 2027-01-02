import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { LibraryDetailState } from './library-detail.state';
import {
  CreateLibraryBody,
  LibrariesApiService,
  Library,
} from '../../../../core/services/api/libraries-api.service';
import { ToastService } from '../../../../core/services/toast.service';

function setup() {
  const created: CreateLibraryBody[] = [];
  const folders: string[] = [];
  const updated: unknown[] = [];
  const api = {
    addFolder: (_id: number, path: string) => {
      folders.push(path);
      return path === '/refused' ? Promise.reject(new Error('folder_overlap')) : Promise.resolve({ id: 20 });
    },
    update: (_id: number, body: unknown) => {
      updated.push(body);
      return Promise.resolve({});
    },
    setAccess: () => Promise.resolve(),
    get: () => Promise.resolve({ id: 7 } as unknown as Library),
    create: (body: CreateLibraryBody) => {
      created.push(body);
      return Promise.resolve({
        id: 7,
        name: body.name,
        icon: body.icon ?? null,
        color: body.color ?? null,
        mediaTypes: body.mediaTypes ?? [],
        providerOrder: body.providerOrder ?? {},
        metadataLanguage: body.metadataLanguage ?? null,
        metadataRegion: body.metadataRegion ?? null,
        defaultQualityProfileId: body.defaultQualityProfileId ?? null,
        defaultLanguageProfileId: body.defaultLanguageProfileId ?? null,
        path: body.path ?? null,
        folders: body.path ? [{ id: 10, path: body.path }] : [],
        userIds: body.userIds ?? [],
      } as unknown as Library);
    },
  };

  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService({
        lang: 'en',
        loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } },
      }),
      { provide: LibrariesApiService, useValue: api as unknown as LibrariesApiService },
      { provide: ToastService, useValue: { success: () => undefined } },
      LibraryDetailState,
    ],
  });
  return { state: TestBed.inject(LibraryDetailState), created, folders, updated };
}

describe('LibraryDetailState.validate', () => {
  it('rejects a blank name', () => {
    const { state } = setup();
    state.formName.set('   ');
    expect(state.validate()).toBe(false);
    expect(state.saveError()).toBe('settings.libraries.name_required');
  });

  it('rejects a library with no media type', () => {
    const { state } = setup();
    state.formName.set('Films');
    state.formKinds.set(new Set());
    expect(state.validate()).toBe(false);
    expect(state.saveError()).toBe('settings.libraries.media_type_required');
  });
});

describe('LibraryDetailState.create', () => {
  it('does not call the API when the form is invalid', async () => {
    const { state, created } = setup();
    expect(await state.create()).toBeNull();
    expect(created).toEqual([]);
  });

  it('sends the metadata locale and the selected users, then adopts the new library', async () => {
    const { state, created } = setup();
    state.formName.set('  Films  ');
    state.toggleKind('series', false);
    state.formMetadataLanguage.set('fr');
    state.formMetadataRegion.set('FR');
    state.formPaths.set(['/medias/movies']);
    state.toggleUser(3);
    state.toggleUser(5);

    expect(await state.create()).toBe(7);
    expect(created).toEqual([
      expect.objectContaining({
        name: 'Films',
        mediaTypes: ['movie'],
        metadataLanguage: 'fr',
        metadataRegion: 'FR',
        path: '/medias/movies',
        userIds: [3, 5],
      }),
    ]);
    expect(state.libraryId()).toBe(7);
    expect(state.formName()).toBe('Films');
  });

  it('adds the further folders once the library exists, keeping it when one is refused', async () => {
    const { state, folders } = setup();
    state.formName.set('Books');
    state.formPaths.set([' /medias/books', '/refused', ' /medias/audio ', '']);

    expect(await state.create()).toBe(7);
    expect(folders).toEqual(['/refused', '/medias/audio']);
    expect([...state.folderIds]).toEqual([['/medias/books', 10], ['/medias/audio', 20]]);
  });
});

describe('LibraryDetailState.save', () => {
  it('leaves the folders to their own routes', async () => {
    const { state, updated } = setup();
    state.libraryId.set(7);
    state.formName.set('Films');
    state.formPaths.set(['/medias/movies']);

    expect(await state.save()).toBe(true);
    expect(updated).toEqual([expect.not.objectContaining({ path: expect.anything() })]);
  });

  it('sends the kinds in registry order', async () => {
    const { state, created } = setup();
    state.formName.set('Mixed');
    state.formKinds.set(new Set());
    state.toggleKind('comic', true);
    state.toggleKind('book', true);
    state.formPaths.set(['/medias/mixed']);

    await state.create();
    expect(created).toEqual([expect.objectContaining({ mediaTypes: ['book', 'comic'] })]);
  });

  it('keeps the book type of a library and sends its m4b merge options', async () => {
    const { state, updated } = setup();
    state.hydrate({
      id: 7,
      name: 'Books',
      mediaTypes: ['book'],
      mergeM4b: false,
      mergeM4bReplace: false,
      userIds: [],
    } as unknown as Library);
    state.libraryId.set(7);
    state.formMergeM4b.set(true);
    state.formMergeM4bReplace.set(true);

    expect(await state.save()).toBe(true);
    expect(updated).toEqual([expect.objectContaining({ mediaTypes: ['book'], mergeM4b: true, mergeM4bReplace: true })]);
  });

  it('sends the metadata profile of a library of albums and no other', async () => {
    const { state, updated } = setup();
    state.hydrate({
      id: 7,
      name: 'Music',
      mediaTypes: ['book', 'album'],
      metadataProfile: { primaryTypes: ['album'], secondaryTypes: [], statuses: ['official'] },
      userIds: [],
    } as unknown as Library);
    state.libraryId.set(7);
    state.toggleProfile('primaryTypes', 'ep', true);
    state.toggleProfile('secondaryTypes', 'live', true);
    state.toggleProfile('statuses', 'official', false);

    expect(await state.save()).toBe(true);
    expect(updated).toEqual([
      expect.objectContaining({
        metadataProfile: { primaryTypes: ['album', 'ep'], secondaryTypes: ['live'], statuses: [] },
      }),
    ]);

    state.formKinds.set(new Set(['book']));
    await state.save();
    expect(updated[1]).not.toHaveProperty('metadataProfile');
  });

  it('refuses a library of albums that wants no type of release', () => {
    const { state } = setup();
    state.formName.set('Music');
    state.formKinds.set(new Set(['book', 'album'] as never));
    state.toggleProfile('primaryTypes', 'album', false);
    state.toggleProfile('primaryTypes', 'ep', false);
    expect(state.validate()).toBe(false);
  });
});
