import { signal } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { Router, provideRouter } from '@angular/router';
import { provideTranslateService } from '@ngx-translate/core';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { icons } from '../../icons';
import { NavbarService } from '../../../core/services/navbar.service';
import { SettingsDrawerComponent, type SettingsNavSection } from './settings-drawer';

const page = (id: string) => ({ id, route: `/admin/settings/${id}`, labelKey: id });
const SECTIONS: SettingsNavSection[] = [
  { id: 'core:system', label: 'System', items: [{ id: 'streams', route: '/admin/streams', labelKey: 'streams' }, page('logs')] },
  { id: 'core:media', label: 'Media', items: [page('libraries'), page('naming')] },
];
const TABS = [
  { id: 'streams', route: '/admin/streams', labelKey: 'Videos' },
  { id: 'settings', route: '/admin/settings', labelKey: 'Settings' },
];

describe('SettingsDrawerComponent', () => {
  const isLargeScreen = signal(false);
  const goBack = vi.fn();

  beforeEach(() => {
    isLargeScreen.set(false);
    goBack.mockClear();
    TestBed.configureTestingModule({
      providers: [
        provideTranslateService(),
        provideRouter([{ path: '**', children: [] }]),
        { provide: NavbarService, useValue: { isLargeScreen, goBack, markAsBackNavigation: vi.fn() } },
      ],
    });
  });

  async function open(url: string, inputs: Record<string, unknown> = {}) {
    await TestBed.inject(Router).navigateByUrl(url);
    const fixture = TestBed.createComponent(SettingsDrawerComponent);
    const all = { title: 'Admin', icon: icons.Shield, sections: SECTIONS, list: '/admin/settings', tabs: TABS, folded: true, ...inputs };
    Object.entries(all).forEach(([k, v]) => fixture.componentRef.setInput(k, v));
    fixture.detectChanges();
    return fixture;
  }
  const hrefs = (f: ComponentFixture<unknown>, selector: string) =>
    [...f.nativeElement.querySelectorAll(`${selector} a`)].map((a: HTMLAnchorElement) => a.getAttribute('href'));
  const currentTab = (f: ComponentFixture<unknown>) => f.nativeElement.querySelector('.dock [aria-current=page]')?.getAttribute('href');

  it('lists the sections below lg, a lone page standing for its section and the tabs left out', async () => {
    const fixture = await open('/admin/settings');
    expect(hrefs(fixture, '[data-settings-list]')).toEqual(['/admin/settings/logs', '/admin/settings/section/core-media']);
    expect(fixture.nativeElement.querySelector('.rail-list')).toBeNull();
  });

  it('opens a section on its pages', async () => {
    const fixture = await open('/admin/settings/section/core-media');
    expect(hrefs(fixture, '[data-settings-list]')).toEqual(['/admin/settings/libraries', '/admin/settings/naming']);
    expect(currentTab(fixture)).toBe('/admin/settings');
  });

  it('leaves the tabs out of a section too', async () => {
    const fixture = await open('/admin/settings/section/core-system');
    expect(hrefs(fixture, '[data-settings-list]')).toEqual(['/admin/settings/logs']);
  });

  it('shows every page when the sections are not folded', async () => {
    const fixture = await open('/admin/settings', { folded: false });
    expect(hrefs(fixture, '[data-settings-list]')).toHaveLength(4);
  });

  it('goes back to the list from a page, and lights the settings tab there', async () => {
    const fixture = await open('/admin/settings/naming');
    expect(fixture.nativeElement.querySelector('[data-settings-list]')).toBeNull();
    expect(currentTab(fixture)).toBe('/admin/settings');
    fixture.nativeElement.querySelector('nav.navbar button').click();
    expect(goBack).toHaveBeenCalledWith(['/admin/settings']);
  });

  it('names a page in the bar, and leaves the page under it its own heading', async () => {
    const show = async (url: string) => {
      const el = (await open(url)).nativeElement;
      return [el.querySelector('nav.navbar .truncate').textContent.trim(), el.querySelector('main').className.includes('[&_h1[class]]:sr-only')];
    };
    expect(await show('/admin/settings/naming')).toEqual([page('naming').labelKey, true]);
    expect(await show('/admin/settings/naming/4')).toEqual(['Admin', false]);
  });

  it('pins the sidebar from lg, without list nor dock, and leaves the list for a page', async () => {
    const fixture = await open('/admin/settings');
    const navigate = vi.spyOn(TestBed.inject(Router), 'navigateByUrl').mockResolvedValue(true);
    isLargeScreen.set(true);
    fixture.detectChanges();
    expect(hrefs(fixture, '.rail-list')).toHaveLength(4);
    expect(fixture.nativeElement.querySelector('[data-settings-list], .dock')).toBeNull();
    expect(navigate).toHaveBeenCalledWith('/admin/settings', { onSameUrlNavigation: 'reload', replaceUrl: true });
  });
});
