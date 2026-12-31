import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { Router, type Route, type Routes, provideRouter } from '@angular/router';
import { describe, expect, it } from 'vitest';
import { routes } from './app.routes';
import { NavbarService } from './core/services/navbar.service';

/** The table without what its pages need: guards and components. */
const bare = (list: Routes): Routes =>
  list.map(({ canActivate: _guards, loadComponent: _page, ...r }): Route =>
    r.redirectTo !== undefined ? r : { ...r, children: bare(r.children ?? []) },
  );

describe('app routes', () => {
  const isLargeScreen = signal(false);

  async function land(url: string, large: boolean, table: Routes) {
    isLargeScreen.set(large);
    TestBed.configureTestingModule({
      providers: [provideRouter(table), { provide: NavbarService, useValue: { isLargeScreen } }],
    });
    const router = TestBed.inject(Router);
    await router.navigateByUrl(url);
    return router.url;
  }

  it('is a table the router accepts', () => {
    TestBed.configureTestingModule({ providers: [provideRouter(routes)] });
    expect(() => TestBed.inject(Router)).not.toThrow();
  });

  it.each([
    ['/settings', '/settings/security'],
    ['/admin/settings', '/admin/settings/general'],
    ['/admin/settings/section/core-media', '/admin/settings/general'],
  ])('%s is a list below lg, and its first page from lg', async (url, first) => {
    expect(await land(url, false, bare(routes))).toBe(url);
    TestBed.resetTestingModule();
    expect(await land(url, true, bare(routes))).toBe(first);
  });

  it.each([
    ['/account', '/settings/security'],
    ['/account/general', '/settings'],
    ['/account/password', '/settings/security'],
    ['/account/email-devices', '/settings/services'],
    ['/problems', '/settings/problems'],
    ['/app-settings', '/settings'],
    ['/app-settings/subtitles', '/settings/playback?tab=subtitles'],
    ['/app-settings/appliance', '/settings/tv/appliance'],
    ['/app-settings/update', '/settings/application'],
  ])('%s moved to %s', async (url, target) => {
    expect(await land(url, false, bare(routes))).toBe(target);
  });
});
