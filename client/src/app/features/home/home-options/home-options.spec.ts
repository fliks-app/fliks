import { provideZonelessChangeDetection, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideTranslateService } from '@ngx-translate/core';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { LibrariesApiService } from '../../../core/services/api/libraries-api.service';
import { HomeSettingsService } from '../../../core/services/home-settings.service';
import { LibraryPrefsService } from '../../../core/services/library-prefs.service';
import { ServerVersionService } from '../../../core/services/server-version.service';
import { HomeOptionsComponent } from './home-options';

describe('HomeOptionsComponent', () => {
  beforeEach(() => {
    vi.stubGlobal('matchMedia', () => ({ matches: false, addEventListener: vi.fn(), removeEventListener: vi.fn() }));
    HTMLDialogElement.prototype.showModal ??= vi.fn();
  });

  async function toggles(newServer: boolean) {
    const setSynced = vi.fn();
    const home = { setSynced, synced: signal(false), optionsOpen: signal(false), settings: signal({ order: [], recentlyAddedMode: 'file' }) };
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideTranslateService(),
        { provide: HomeSettingsService, useValue: home },
        { provide: ServerVersionService, useValue: { supports: () => newServer } },
        { provide: LibrariesApiService, useValue: {} },
        { provide: LibraryPrefsService, useValue: {} },
      ],
    });
    const f = TestBed.createComponent(HomeOptionsComponent);
    await f.whenStable();
    return { setSynced, inputs: [...(f.nativeElement as HTMLElement).querySelectorAll<HTMLInputElement>('app-toggle-field input')] };
  }

  it('turns the sync on', async () => {
    const { inputs, setSynced } = await toggles(true);
    inputs[1].click();
    expect(setSynced).toHaveBeenCalledWith(true);
  });

  it('offers the sync only when the server can hold it', async () => {
    expect((await toggles(false)).inputs.length).toBe(1);
  });
});
