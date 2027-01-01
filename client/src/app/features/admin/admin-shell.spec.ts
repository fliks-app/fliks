import { provideZonelessChangeDetection } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { Title } from '@angular/platform-browser';
import { Router, provideRouter } from '@angular/router';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { AdminShellComponent } from './admin-shell';
import { BackgroundService } from '../../core/services/background.service';
import { AuthService } from '../../core/services/auth.service';
import { DeviceService } from '../../core/services/device.service';
import { TvService } from '../../core/services/tv.service';
import { PluginUiRegistryService } from '../../core/plugin-ui/plugin-ui-registry.service';
import type { PluginUiEntry } from '../../core/plugin-ui/plugin-ui-response';
import type { UiContribution } from '@fliks/plugin-ui';

// Characterisation contract: this is the exact section/link shape the
// hand-written template rendered before the registry-driven refactor.
// Captured green against the untouched template, then re-run unchanged
// against the refactor — see the task report for both runs.
const BASELINE_SIDEBAR = [
  { label: 'admin.section_system', links: [
    { label: 'nav.statistics', href: '/admin/statistics' },
    { label: 'nav.server_activity', href: '/admin/activity' },
    { label: 'system.tab_streams', href: '/admin/streams' },
    { label: 'optimize.queue.title', href: '/admin/optimize' },
    { label: 'qoe.title', href: '/admin/playback-quality' },
  ] },
  { label: 'admin.section_settings', links: [
    { label: 'settings.nav.general', href: '/admin/settings/general' },
    { label: 'settings.nav.appearance', href: '/admin/settings/appearance' },
    { label: 'settings.nav.libraries', href: '/admin/settings/libraries' },
    { label: 'settings.nav.naming', href: '/admin/settings/naming' },
  ] },
  { label: 'admin.section_media', links: [
    { label: 'settings.nav.quality_profiles', href: '/admin/settings/quality-profiles' },
    { label: 'settings.nav.language_profiles', href: '/admin/settings/language-profiles' },
    { label: 'settings.nav.quality_definitions', href: '/admin/settings/quality-definitions' },
    { label: 'settings.nav.custom_formats', href: '/admin/settings/custom-formats' },
    { label: 'settings.nav.auto_approval', href: '/admin/settings/auto-approval' },
    { label: 'settings.nav.cleanup', href: '/admin/settings/cleanup' },
    { label: 'settings.nav.metadata', href: '/admin/settings/metadata' },
    { label: 'settings.nav.acquisition', href: '/admin/settings/acquisition' },
    { label: 'settings.nav.lyrics', href: '/admin/settings/music' },
    { label: 'settings.nav.karaoke', href: '/admin/settings/karaoke' },
  ] },
  { label: 'admin.section_subtitles', links: [
    { label: 'settings.nav.subtitles', href: '/admin/settings/subtitles' },
    { label: 'settings.nav.subtitle_providers', href: '/admin/settings/subtitle-providers' },
    { label: 'settings.nav.subtitles_activity', href: '/admin/settings/subtitles-activity' },
  ] },
  { label: 'admin.section_livetv', links: [
    { label: 'liveTv.admin.title', href: '/admin/settings/live-tv' },
  ] },
  { label: 'admin.section_integrations', links: [
    { label: 'settings.nav.plugins', href: '/admin/settings/plugins' },
    { label: 'settings.nav.media_servers', href: '/admin/settings/media-servers' },
    { label: 'settings.nav.data_imports', href: '/admin/settings/data-imports' },
    { label: 'settings.nav.notifications', href: '/admin/settings/notifications' },
  ] },
  { label: 'admin.section_users', links: [
    { label: 'settings.nav.users', href: '/admin/settings/users' },
    { label: 'settings.nav.roles', href: '/admin/settings/roles' },
  ] },
  { label: 'admin.section_optimize', links: [
    { label: 'settings.nav.optimize_profiles', href: '/admin/settings/optimize-profiles' },
    { label: 'settings.nav.optimize', href: '/admin/settings/optimize' },
    { label: 'settings.nav.optimize_workers', href: '/admin/settings/optimize-workers' },
  ] },
  { label: 'admin.section_advanced', links: [
    { label: 'settings.nav.streaming', href: '/admin/settings/streaming' },
    { label: 'settings.nav.engine', href: '/admin/settings/engine' },
    { label: 'system.tab_backups', href: '/admin/backups' },
    { label: 'system.tab_logs', href: '/admin/logs' },
  ] },
];

const contribution = (id: string, weight: number, overrides: Partial<UiContribution> = {}): UiContribution => ({
  id,
  slot: 'settings.page',
  weight,
  labelKey: `x.${id}`,
  action: { kind: 'route', path: `/admin/settings/plugins/x/${id}` },
  ...overrides,
});

const entry = (pluginId: string, contributions: UiContribution[], extra: Partial<PluginUiEntry> = {}): PluginUiEntry => ({
  pluginId,
  contributions,
  configPages: [],
  ...extra,
});

function readSidebar(fixture: ComponentFixture<AdminShellComponent>) {
  const menu: Element = fixture.nativeElement.querySelector('nav.rail-list ul');
  const sections: { label: string; links: { label: string; href: string }[] }[] = [];
  let current: { label: string; links: { label: string; href: string }[] } | null = null;
  for (const li of Array.from(menu.children)) {
    if (li.classList.contains('rail-title')) {
      current = { label: (li.textContent ?? '').replace(/\s+/g, ' ').trim(), links: [] };
      sections.push(current);
    } else if (current) {
      const a = li.querySelector('a');
      if (a) {
        current.links.push({
          label: (a.textContent ?? '').replace(/\s+/g, ' ').trim(),
          href: a.getAttribute('href') ?? '',
        });
      }
    }
  }
  return sections;
}

function createFixture(opts: { isAdmin?: boolean; permissions?: string[]; entries?: PluginUiEntry[]; translations?: object } = {}) {
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideRouter([]),
      provideTranslateService({
        lang: 'en',
        loader: { provide: TranslateLoader, useValue: { getTranslation: () => of(opts.translations ?? {}) } },
      }),
      { provide: Title, useValue: { setTitle: () => {} } },
      { provide: BackgroundService, useValue: { url: () => null } },
      {
        provide: AuthService,
        useValue: {
          user: () => ({ id: 1, isAdmin: !!opts.isAdmin }),
          // Mirrors the real service: an admin holds every permission.
          hasPermission: (p: string) => !!opts.isAdmin || (opts.permissions ?? []).includes(p),
        },
      },
      { provide: TvService, useValue: { isTv: () => false, isAndroidTv: () => false } },
      { provide: DeviceService, useValue: { isTouch: () => false, isTv: () => false, isDesktopNative: () => false } },
      {
        provide: PluginUiRegistryService,
        useValue: { pluginEntries: () => opts.entries ?? [] },
      },
    ],
  });
  const fixture = TestBed.createComponent(AdminShellComponent);
  fixture.detectChanges();
  return fixture;
}

const ALL_PERMISSIONS = ['users.manage', 'roles.manage', 'media.read'];

describe('AdminShellComponent — sidebar characterisation', () => {
  // Entries gate on the permission their own pages need; E-mail, Single sign-on and API keys are admin only.
  it('renders the unchanged 8-section sidebar for a non-admin holding every permission', () => {
    const fixture = createFixture({ isAdmin: false, permissions: ALL_PERMISSIONS });
    expect(readSidebar(fixture)).toEqual(BASELINE_SIDEBAR);
  });

  it('adds E-mail, Boxes, Single sign-on and API keys, and only those, for an admin', () => {
    const expected = BASELINE_SIDEBAR.map((s) => {
      if (s.label === 'admin.section_settings') {
        return { ...s, links: [...s.links, { label: 'settings.nav.email', href: '/admin/settings/email' }] };
      }
      if (s.label === 'admin.section_users') {
        const added = [
          { label: 'share.all_title', href: '/admin/settings/shares' },
          { label: 'boxes.title', href: '/admin/settings/boxes' },
          { label: 'settings.nav.sso', href: '/admin/settings/sso' },
        ];
        return { ...s, links: [...s.links, ...added] };
      }
      if (s.label === 'admin.section_advanced') {
        const links = [...s.links];
        links.splice(2, 0, { label: 'settings.nav.api_keys', href: '/admin/settings/api-keys' });
        return { ...s, links };
      }
      return s;
    });
    expect(readSidebar(createFixture({ isAdmin: true, permissions: ALL_PERMISSIONS }))).toEqual(expected);
  });

  it('hides the pages a viewer\'s permissions cannot open, and the section left empty', () => {
    const sections = readSidebar(createFixture({ permissions: [] }));

    expect(sections.map((s) => s.label)).not.toContain('admin.section_users');
    expect(sections.find((s) => s.label === 'admin.section_subtitles')?.links.map((l) => l.href)).toEqual([
      '/admin/settings/subtitles',
      '/admin/settings/subtitle-providers',
    ]);
  });

  it('keeps a page per permission: users.manage alone opens Users, never Roles', () => {
    const sections = readSidebar(createFixture({ permissions: ['users.manage'] }));

    expect(sections.find((s) => s.label === 'admin.section_users')?.links.map((l) => l.href)).toEqual([
      '/admin/settings/users',
    ]);
  });

  it('shows Roles alone to a viewer holding roles.manage without users.manage', () => {
    const sections = readSidebar(createFixture({ permissions: ['roles.manage'] }));

    expect(sections.find((s) => s.label === 'admin.section_users')?.links.map((l) => l.href)).toEqual([
      '/admin/settings/roles',
    ]);
  });

  it('appends a plugin section after every core section, labelled by manifest name', () => {
    const fixture = createFixture({
      permissions: ALL_PERMISSIONS,
      entries: [
        entry('fliks.b', [contribution('page', 100, { labelKey: 'b.page' })], { name: 'B Plugin' }),
      ],
    });
    const sections = readSidebar(fixture);
    expect(sections).toHaveLength(10);
    expect(sections[9]).toEqual({ label: 'B Plugin', links: [{ label: 'b.page', href: '/admin/settings/plugins/x/page' }] });
  });

  it('orders plugin sections by plugin id, not install/array order', () => {
    const fixture = createFixture({
      permissions: ALL_PERMISSIONS,
      entries: [
        entry('fliks.zeta', [contribution('z', 100)], { name: 'Zeta' }),
        entry('fliks.alpha', [contribution('a', 100)], { name: 'Alpha' }),
      ],
    });
    const sections = readSidebar(fixture);
    expect(sections.slice(9).map((s) => s.label)).toEqual(['Alpha', 'Zeta']);
  });

  it('produces no section for a plugin with zero settings.page contributions', () => {
    const fixture = createFixture({
      permissions: ALL_PERMISSIONS,
      entries: [entry('fliks.empty', [contribution('nav-item', 100, { slot: 'nav.main' })], { name: 'Empty' })],
    });
    expect(readSidebar(fixture)).toHaveLength(9);
  });

  it('produces no section for a plugin whose only contribution is hidden by `when`', () => {
    const fixture = createFixture({
      permissions: ALL_PERMISSIONS,
      entries: [entry('fliks.hidden', [contribution('gone', 100, { when: ['isAdmin'] })], { name: 'Hidden' })],
    });
    // isAdmin is false in this fixture's default context, so the predicate fails.
    expect(readSidebar(fixture)).toHaveLength(9);
  });

  it('falls back to the plugin id when the manifest name is not yet in the response', () => {
    const fixture = createFixture({
      permissions: ALL_PERMISSIONS,
      entries: [entry('fliks.noname', [contribution('page', 100)])],
    });
    expect(readSidebar(fixture)[9].label).toBe('fliks.noname');
  });
});

describe('AdminShellComponent sidebar filter', () => {
  const translations = {
    settings: { nav: { email: 'Outgoing mail', libraries: 'Libraries' }, nav_words: { email: 'smtp mail' } },
  };

  function type(fixture: ComponentFixture<AdminShellComponent>, value: string) {
    const input: HTMLInputElement = fixture.nativeElement.querySelector('input[type=search]');
    input.value = value;
    input.dispatchEvent(new Event('input'));
    fixture.detectChanges();
    return input;
  }

  it('matches the translated label and the synonym words, and hides the sections left empty', () => {
    const fixture = createFixture({ isAdmin: true, translations });
    type(fixture, 'smtp');
    expect(readSidebar(fixture)).toEqual([
      { label: 'admin.section_settings', links: [{ label: 'Outgoing mail', href: '/admin/settings/email' }] },
    ]);
    type(fixture, 'librar');
    expect(readSidebar(fixture)[0].links.map((l) => l.href)).toEqual(['/admin/settings/libraries']);
  });

  it('matches a plugin page by label', () => {
    const fixture = createFixture({
      permissions: ALL_PERMISSIONS,
      entries: [entry('fliks.b', [contribution('page', 100, { labelKey: 'Zebra page' })], { name: 'B Plugin' })],
    });
    type(fixture, 'zebra');
    expect(readSidebar(fixture).map((s) => s.label)).toEqual(['B Plugin']);
  });

  it('opens the first match on Enter', () => {
    const fixture = createFixture({ isAdmin: true, translations });
    const navigate = vi.spyOn(TestBed.inject(Router), 'navigateByUrl').mockResolvedValue(true);
    const input = type(fixture, 'mail');
    input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter' }));
    expect(navigate).toHaveBeenCalledWith('/admin/settings/email');
  });

  it('focuses the field on "/" unless focus is in a text field', () => {
    const fixture = createFixture({ permissions: ALL_PERMISSIONS });
    document.body.appendChild(fixture.nativeElement);
    const input: HTMLInputElement = fixture.nativeElement.querySelector('input[type=search]');
    document.body.dispatchEvent(new KeyboardEvent('keydown', { key: '/', bubbles: true }));
    expect(document.activeElement).toBe(input);
    input.blur();
    const other = document.createElement('input');
    document.body.appendChild(other);
    other.focus();
    other.dispatchEvent(new KeyboardEvent('keydown', { key: '/', bubbles: true }));
    expect(document.activeElement).toBe(other);
    other.remove();
    fixture.nativeElement.remove();
  });
});
