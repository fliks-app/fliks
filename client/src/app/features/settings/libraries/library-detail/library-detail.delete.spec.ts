import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { ActivatedRoute, Router } from '@angular/router';
import { provideTranslateService } from '@ngx-translate/core';
import { LibraryDetailComponent } from './library-detail';
import { LibraryDetailState } from './library-detail.state';
import { ServerVersionService } from '../../../../core/services/server-version.service';
import { AuthService } from '../../../../core/services/auth.service';
import { ConfirmationService } from '../../../../core/services/confirmation.service';
import { LibrariesApiService, Library } from '../../../../core/services/api/libraries-api.service';
import { UsersApiService } from '../../../../core/services/api/users-api.service';
import { ProfilesService } from '../../../../core/services/api/profiles.service';

function setup({ supported = true, allowed = true } = {}) {
  const remove = vi.fn().mockResolvedValue(undefined);
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService({ lang: 'en' }),
      { provide: ActivatedRoute, useValue: {} },
      { provide: Router, useValue: { navigate: vi.fn() } },
      { provide: LibrariesApiService, useValue: { remove } },
      { provide: UsersApiService, useValue: {} },
      { provide: ProfilesService, useValue: {} },
      { provide: AuthService, useValue: { hasPermission: () => allowed } },
      { provide: ServerVersionService, useValue: { supports: () => supported } },
      LibraryDetailState,
    ],
  });
  const cmp = TestBed.runInInjectionContext(() => new LibraryDetailComponent());
  cmp.state.library.set({ id: 3, name: 'Films', folders: [{ path: '/data/films' }] } as unknown as Library);
  return { cmp, remove, confirmation: TestBed.inject(ConfirmationService) };
}

describe('LibraryDetailComponent delete', () => {
  it('keeps the folders unless the box is ticked', async () => {
    const { cmp, remove, confirmation } = setup();
    const done = cmp.remove();
    expect(confirmation.state()?.toggleLabel).toBeTruthy();
    expect(confirmation.toggle()).toBe(false);
    confirmation.accept();
    await done;
    expect(remove).toHaveBeenCalledWith(3, false);
  });

  it('deletes the folders once the box is ticked', async () => {
    const { cmp, remove, confirmation } = setup();
    const done = cmp.remove();
    confirmation.toggle.set(true);
    confirmation.accept();
    await done;
    expect(remove).toHaveBeenCalledWith(3, true);
  });

  it.each([{ supported: false }, { allowed: false }])('offers no box with %o', async (opts) => {
    const { cmp, remove, confirmation } = setup(opts);
    const done = cmp.remove();
    expect(confirmation.state()?.toggleLabel).toBeUndefined();
    confirmation.accept();
    await done;
    expect(remove).toHaveBeenCalledWith(3, false);
  });
});
