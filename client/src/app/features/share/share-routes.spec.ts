import { describe, expect, it, vi } from 'vitest';
import { Component, runInInjectionContext, Injector } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { Router, UrlTree, provideRouter, type CanActivateFn } from '@angular/router';
import { AccountSource } from '../../core/services/playback/account-source';
import { OffPagePlayer } from '../../core/services/playback/off-page-player';
import { PlaybackAccess } from '../../core/services/playback/playback-access';
import { ShareSource } from '../../core/services/playback/share-source';
import { TvService } from '../../core/services/tv.service';
import { shareRoute } from './share-routes';
import { ShareTakeover } from './share-takeover';

@Component({ template: '' })
class Page {}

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

  it('hands the players back once a navigation settles outside the share', async () => {
    const { use, account, router } = setup();
    TestBed.inject(ShareTakeover);
    await router.navigateByUrl('/share');
    expect(use).not.toHaveBeenCalled();
    await router.navigateByUrl('/films');
    expect(use).toHaveBeenCalledWith(account);
  });
});
