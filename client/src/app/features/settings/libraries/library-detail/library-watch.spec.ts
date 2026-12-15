import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { LibraryWatchComponent } from './library-watch';
import { LibraryDetailState } from './library-detail.state';
import { ConfirmationService } from '../../../../core/services/confirmation.service';
import { ToastService } from '../../../../core/services/toast.service';
import { ImportsApiService } from '../../../../core/services/api/imports-api.service';
import {
  LibrariesApiService,
  Library,
  LibraryWatch,
  WatchFolderStatus,
} from '../../../../core/services/api/libraries-api.service';

interface Opts {
  lib?: Partial<Library>;
  watch?: LibraryWatch | Error;
  groups?: { mediaType: string; files: unknown[] }[];
  scanFails?: boolean;
  confirmed?: number;
  accept?: boolean;
}

const folder = (over: Partial<WatchFolderStatus> = {}): WatchFolderStatus => ({
  folderId: 1,
  path: '/a',
  detector: 'polling',
  pending: 0,
  lastWalkMs: 5,
  ...over,
});
const watchOf = (...folders: WatchFolderStatus[]): LibraryWatch => ({ mode: 'auto', userId: 1, folders });

async function setup(o: Opts = {}) {
  const updates: unknown[] = [];
  const confirms: string[] = [];
  const toasts: string[] = [];
  let confirmCalls = 0;
  const base = {
    id: 3,
    mediaTypes: ['movie'],
    watchMode: 'off',
    watchPollSeconds: 300,
    watchSettleSeconds: 60,
    ...o.lib,
  } as Library;
  const api = {
    watch: () => (o.watch instanceof Error ? Promise.reject(o.watch) : Promise.resolve(o.watch ?? watchOf())),
    confirmWatch: () => {
      confirmCalls++;
      return Promise.resolve({ confirmed: o.confirmed ?? 1 });
    },
    update: (_id: number, body: Record<string, unknown>) => {
      updates.push(body);
      return Promise.resolve({ ...base, ...body } as Library);
    },
  };
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService({
        lang: 'en',
        loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } },
      }),
      { provide: LibrariesApiService, useValue: api },
      {
        provide: ImportsApiService,
        useValue: {
          scanOrphans: () =>
            o.scanFails
              ? Promise.reject(new Error('scan'))
              : Promise.resolve({ orphanCount: 99, groups: o.groups ?? [] }),
        },
      },
      {
        provide: ConfirmationService,
        useValue: { confirm: (m: { message: string }) => (confirms.push(m.message), Promise.resolve(o.accept ?? true)) },
      },
      {
        provide: ToastService,
        useValue: {
          success: (m: string) => toasts.push(`success:${m}`),
          info: (m: string) => toasts.push(`info:${m}`),
        },
      },
      LibraryDetailState,
    ],
  });
  TestBed.inject(LibraryDetailState).library.set(base);
  const fixture = TestBed.createComponent(LibraryWatchComponent);
  fixture.detectChanges();
  await new Promise((r) => setTimeout(r));
  fixture.detectChanges();
  const el = fixture.nativeElement as HTMLElement;
  return { cmp: fixture.componentInstance, fixture, el, updates, confirms, toasts, confirmCalls: () => confirmCalls };
}

const confirmButton = (el: HTMLElement) =>
  [...el.querySelectorAll('button')].find((b) => b.textContent?.includes('settings.watch.confirm_removals'));

describe('LibraryWatchComponent', () => {
  it('counts the orphans of every kind in the switch-on confirmation', async () => {
    const { cmp, confirms, updates } = await setup({
      groups: [
        { mediaType: 'movie', files: [1] },
        { mediaType: 'book', files: Array(50).fill(0) },
      ],
    });
    cmp.setMode('auto');
    await cmp.apply();
    expect(confirms).toEqual(['settings.watch.confirm_on_orphans_other']);
    expect(updates.length).toBe(1);
  });

  it('still switches on when the orphan scan fails', async () => {
    const { cmp, confirms, updates } = await setup({ scanFails: true });
    cmp.setMode('auto');
    await cmp.apply();
    expect(confirms).toEqual(['settings.watch.confirm_on']);
    expect(updates.length).toBe(1);
  });

  it('saves nothing when the switch-on is declined', async () => {
    const { cmp, updates } = await setup({ accept: false, groups: [{ mediaType: 'movie', files: [1, 2] }] });
    cmp.setMode('polling');
    await cmp.apply();
    expect(updates).toEqual([]);
  });

  it('sends only the mode when switching off, and takes the library from the response', async () => {
    const { cmp, updates, confirms, fixture } = await setup({ lib: { watchMode: 'auto' } });
    cmp.poll.set('1');
    cmp.setMode('off');
    expect(cmp.dirty()).toBe(true);
    await cmp.apply();
    expect(confirms).toEqual([]);
    expect(updates).toEqual([{ watchMode: 'off' }]);
    expect(cmp.state.library()!.watchMode).toBe('off');
    expect(cmp.dirty()).toBe(false);
    fixture.detectChanges();
  });

  it('refuses a non-integer or out-of-range interval', async () => {
    const { cmp, updates } = await setup({ lib: { watchMode: 'auto' } });
    cmp.poll.set('90.5');
    expect(cmp.valid()).toBe(false);
    cmp.poll.set('30');
    await cmp.apply();
    cmp.poll.set('60');
    cmp.settle.set('5');
    await cmp.apply();
    expect(updates).toEqual([]);
    cmp.settle.set('3600');
    expect(cmp.valid()).toBe(true);
  });

  it('shows one alert and one confirm button for all folders with removals', async () => {
    const { el, cmp } = await setup({
      lib: { watchMode: 'auto' },
      watch: watchOf(
        folder({ folderId: 1, path: '/a', attention: { removals: [{ mediaId: 1, title: 'Alien' }] } }),
        folder({ folderId: 2, path: '/b', attention: { removals: [{ mediaId: 2, title: 'Heat' }] } }),
        folder({ folderId: 3, path: '/c' }),
      ),
    });
    expect(el.querySelectorAll('.alert-warning').length).toBe(1);
    expect([...el.querySelectorAll('button')].filter((b) => b.textContent?.includes('confirm_removals')).length).toBe(1);
    expect(el.textContent).toContain('Alien');
    expect(el.textContent).toContain('Heat');
    expect(cmp.attention().length).toBe(2);
  });

  it('shows no removals alert for the no_actor case and names its reason', async () => {
    const { el } = await setup({
      lib: { watchMode: 'auto' },
      watch: watchOf(folder({ detector: 'attention', reason: 'no_actor', attention: { removals: [] } })),
    });
    expect(el.querySelector('.alert-warning')).toBeNull();
    expect(confirmButton(el)).toBeUndefined();
    expect(el.textContent).toContain('no_actor');
  });

  it('falls back to the raw reason code when it has no translation', async () => {
    const { cmp } = await setup({ lib: { watchMode: 'auto' } });
    expect(cmp.reasonText('weird')).toBe('weird');
  });

  it('confirms the removals and reloads the status', async () => {
    const { cmp, toasts, confirmCalls } = await setup({
      lib: { watchMode: 'auto' },
      watch: watchOf(folder({ attention: { removals: [{ mediaId: 1, title: 'x' }] } })),
    });
    await cmp.confirmRemovals();
    expect(confirmCalls()).toBe(1);
    expect(toasts).toEqual(['success:settings.watch.confirmed']);
  });

  it('says so when nothing was left to confirm', async () => {
    const { cmp, toasts } = await setup({ lib: { watchMode: 'auto' }, confirmed: 0 });
    await cmp.confirmRemovals();
    expect(toasts).toEqual(['info:settings.watch.already_confirmed']);
  });

  it('shows a status error apart from the off state, and recovers on refresh', async () => {
    const { cmp, fixture, el } = await setup({ lib: { watchMode: 'auto' }, watch: new Error('down') });
    expect(cmp.statusError()).toBe(true);
    expect(el.textContent).toContain('settings.watch.status_error');
    await cmp.loadStatus();
    fixture.detectChanges();
    expect(cmp.statusLoading()).toBe(false);
    expect(cmp.statusError()).toBe(true);
  });

  it('loads no status while the watch is off', async () => {
    const { cmp, el } = await setup();
    expect(cmp.status()).toBeNull();
    expect(cmp.statusError()).toBe(false);
    expect(el.textContent).not.toContain('settings.watch.status');
  });
});
