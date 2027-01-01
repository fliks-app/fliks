import { describe, expect, it, vi } from 'vitest';
import { Component, runInInjectionContext, Injector } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { Router, RouterOutlet, UrlTree, provideRouter, type CanActivateFn } from '@angular/router';
import { AccountSource } from '../../core/services/playback/account-source';
import { OffPagePlayer } from '../../core/services/playback/off-page-player';
import { PlaybackAccess } from '../../core/services/playback/playback-access';
import { ShareSource } from '../../core/services/playback/share-source';
import { TvService } from '../../core/services/tv.service';
import { besideShare, shareRoute } from './share-routes';

@Component({ template: '' })
class Page {}
@Component({ imports: [RouterOutlet], template: '<router-outlet />' })
class RouterOutletHost {}

function setup({ holds = false, tv = false } = {}) {
  const use = vi.fn(async () => true);
  const source = { holds: () => holds };
  const account = {};
  TestBed.configureTestingModule({
    providers: [
      provideRouter([{ path: '', component: Page }, { path: 'films', component: Page }, { path: 'share', component: Page }]),
      { provide: PlaybackAccess, useValue: { use } },
      { provide: ShareSource, useValue: source },
      { provide: AccountSource, useValue: account },
      { provide: TvService, useValue: { isTv: () => tv } },
      { provide: OffPagePlayer, useValue: { holds: () => false, close: vi.fn() } },
    ],
  });
  const run = (path: string) => {
    const guard = shareRoute.children!.find((r) => r.path === path)!.canActivate![0] as CanActivateFn;
    return runInInjectionContext(TestBed.inject(Injector), () => guard({ data: {} } as never, {} as never)) as Promise<unknown>;
  };
  return { use, source, account, run, router: TestBed.inject(Router) };
}

describe('share routes', () => {
  it('stops nothing for an address it refuses', async () => {
    const { run, use } = setup({ holds: false });
    expect(await run('watch/:mediaFileId')).toBeInstanceOf(UrlTree);
    expect(use).not.toHaveBeenCalled();
  });

  it('sends a TV from the reader back to the share, without switching', async () => {
    const { run, use } = setup({ holds: true, tv: true });
    expect(String(await run('read/:itemId'))).toBe('/share');
    expect(use).not.toHaveBeenCalled();
  });

  it('switches once every check passed', async () => {
    const { run, use, source } = setup({ holds: true });
    expect(await run('watch/:mediaFileId')).toBe(true);
    expect(use).toHaveBeenCalledWith(source);
  });

  it('gives the players back before a page outside the share is built', async () => {
    const built: number[] = [];
    const { use, account } = setup();
    @Component({ template: '' })
    class Films {
      constructor() {
        built.push(use.mock.calls.length);
      }
    }
    const router = TestBed.inject(Router);
    router.resetConfig(besideShare([{ path: 'films', component: Films }, { path: 'old', redirectTo: 'films' }]));
    const root = TestBed.createComponent(RouterOutletHost);
    await router.navigateByUrl('/old');
    root.detectChanges();
    expect(use).toHaveBeenCalledWith(account);
    expect(built).toEqual([1]);
  });

  it('leaves the share entry as it is', () => {
    expect(besideShare([shareRoute])[0]).toBe(shareRoute);
  });
});
