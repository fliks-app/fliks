import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { ActivatedRoute, Router } from '@angular/router';
import { provideTranslateService } from '@ngx-translate/core';
import { LibraryDetailComponent } from './library-detail';
import { LibraryDetailState } from './library-detail.state';
import { SERVER_SINCE, ServerVersionService } from '../../../../core/services/server-version.service';
import { AuthService } from '../../../../core/services/auth.service';
import { ConfirmationService } from '../../../../core/services/confirmation.service';
import { LibrariesApiService, Library } from '../../../../core/services/api/libraries-api.service';
import { UsersApiService } from '../../../../core/services/api/users-api.service';
import { ProfilesService } from '../../../../core/services/api/profiles.service';

function tab(supported: boolean, mediaTypes: string[], allKinds = supported) {
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService({ lang: 'en' }),
      { provide: ActivatedRoute, useValue: { snapshot: { paramMap: { get: () => '1' } } } },
      { provide: Router, useValue: {} },
      { provide: LibrariesApiService, useValue: {} },
      { provide: UsersApiService, useValue: {} },
      { provide: ProfilesService, useValue: {} },
      { provide: ConfirmationService, useValue: {} },
      { provide: AuthService, useValue: {} },
      {
        provide: ServerVersionService,
        useValue: { supports: (v: string) => (v === SERVER_SINCE.libraryWatchAllKinds ? allKinds : supported) },
      },
      LibraryDetailState,
    ],
  });
  const cmp = TestBed.runInInjectionContext(() => new LibraryDetailComponent());
  cmp.state.library.set({ mediaTypes } as unknown as Library);
  return cmp.watch();
}

describe('LibraryDetailComponent watch tab', () => {
  it('shows for a video library on a server that has the route', () => {
    expect(tab(true, ['movie', 'album'])).toBe(true);
  });
  it('hides on an older server', () => {
    expect(tab(false, ['movie'])).toBe(false);
  });
  it('shows for a library of any kind on a server that watches them', () => {
    expect(tab(true, ['book', 'album'])).toBe(true);
  });
  it('hides a library with no video type on a server that only watches video', () => {
    expect(tab(true, ['book', 'album'], false)).toBe(false);
  });
});
