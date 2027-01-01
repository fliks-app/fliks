import type { UiContribution } from '@fliks/plugin-ui';
import { SERVER_SINCE } from '../services/server-version.service';

// `WhenPredicate` lacks the evaluator's "!" negation; cast at the two call sites rather than fork the shared type.
type When = NonNullable<UiContribution['when']>;
const since = (key: keyof typeof SERVER_SINCE) => `server:${SERVER_SINCE[key]}` as const;
const not = (p: string) => `!${p}` as unknown as When[number];

/** Core's own `nav.main` / `nav.acquisition` items as contributions, merged with plugin ones by weight/id; weight 200 in `nav.acquisition` is free for a plugin. */
export const CORE_NAV_CONTRIBUTIONS: readonly UiContribution[] = [
  { id: 'core.home', slot: 'nav.main', weight: 100, labelKey: 'nav.home', icon: 'home', action: { kind: 'route', path: '/' } },
  { id: 'core.search', slot: 'nav.main', weight: 200, labelKey: 'search.title', icon: 'search', action: { kind: 'route', path: '/search' } },
  { id: 'core.live_tv', slot: 'nav.main', weight: 900, labelKey: 'liveTv.title', icon: 'tv', when: ['hasPermission:livetv.read', 'liveTv'], action: { kind: 'route', path: '/live-tv' } },
  { id: 'core.playlists', slot: 'nav.main', weight: 2000, labelKey: 'nav.playlists', icon: 'list-video', action: { kind: 'route', path: '/playlists' } },
  { id: 'core.downloads', slot: 'nav.main', weight: 2100, labelKey: 'downloads.title', icon: 'download', badge: 'activeDownloads', when: [not('isTv')], action: { kind: 'route', path: '/downloads' } },
  { id: 'core.history', slot: 'nav.main', weight: 2200, labelKey: 'nav.history', icon: 'history', action: { kind: 'route', path: '/history' } },

  { id: 'core.requests', slot: 'nav.acquisition', weight: 100, labelKey: 'nav.requests', icon: 'clipboard-list', badge: 'pendingRequests', tone: 'danger', when: [not('isTv'), 'hasPermission:requests.create'], action: { kind: 'route', path: '/requests' } },
  { id: 'core.activity', slot: 'nav.acquisition', weight: 150, labelKey: 'acquisition_queue.page_title', icon: 'activity', when: [not('isTv'), 'hasPermission:media.grab'], action: { kind: 'route', path: '/acquisition' } },
  { id: 'core.calendar', slot: 'nav.acquisition', weight: 300, labelKey: 'nav.calendar', icon: 'calendar', when: [not('isTv')], action: { kind: 'route', path: '/calendar' } },
];

/** Libraries render as their own block between the weight-300 and weight-2000 core items; where a plugin's `nav.main` weight 1000-1999 lands after them. */
export const LIBRARIES_BLOCK_WEIGHT = 1000;

/** One `menu-title` group in the admin settings sidebar. */
export interface CoreSettingsSection {
  labelKey: string;
  /** The section's row in the phone list; an `app-nav-icon` name. */
  icon: string;
  items: readonly UiContribution[];
}

/** Core's admin settings links as `settings.page` contributions in the 8 sidebar sections; plugins get their own section
 *  (see `SettingsSectionsService`), so weight only orders core items, kept 100-spaced like `CORE_NAV_CONTRIBUTIONS`. */
export const CORE_SETTINGS_SECTIONS: readonly CoreSettingsSection[] = [
  {
    labelKey: 'admin.section_system',
    icon: 'server',
    items: [
      { id: 'core.statistics', slot: 'settings.page', weight: 100, labelKey: 'nav.statistics', icon: 'bar-chart-3', action: { kind: 'route', path: '/admin/statistics' } },
      { id: 'core.server_activity', slot: 'settings.page', weight: 200, labelKey: 'nav.server_activity', icon: 'activity', when: [since('tasks')], action: { kind: 'route', path: '/admin/activity' } },
      { id: 'core.streams', slot: 'settings.page', weight: 300, labelKey: 'system.tab_streams', icon: 'play', action: { kind: 'route', path: '/admin/streams' } },
      { id: 'core.optimize_queue', slot: 'settings.page', weight: 350, labelKey: 'optimize.queue.title', icon: 'zap', when: [since('optimize')], action: { kind: 'route', path: '/admin/optimize' } },
      { id: 'core.playback-quality', slot: 'settings.page', weight: 400, labelKey: 'qoe.title', icon: 'bar-chart-3', action: { kind: 'route', path: '/admin/playback-quality' } },
    ],
  },
  {
    labelKey: 'admin.section_settings',
    icon: 'settings',
    items: [
      { id: 'core.general', slot: 'settings.page', weight: 100, labelKey: 'settings.nav.general', action: { kind: 'route', path: '/admin/settings/general' } },
      { id: 'core.appearance', slot: 'settings.page', weight: 150, labelKey: 'settings.nav.appearance', when: [since('branding')], action: { kind: 'route', path: '/admin/settings/appearance' } },
      { id: 'core.libraries', slot: 'settings.page', weight: 200, labelKey: 'settings.nav.libraries', action: { kind: 'route', path: '/admin/settings/libraries' } },
      { id: 'core.naming', slot: 'settings.page', weight: 300, labelKey: 'settings.nav.naming', action: { kind: 'route', path: '/admin/settings/naming' } },
      { id: 'core.email', slot: 'settings.page', weight: 400, labelKey: 'settings.nav.email', when: ['hasPermission:manage:all'], action: { kind: 'route', path: '/admin/settings/email' } },
    ],
  },
  {
    labelKey: 'admin.section_media',
    icon: 'film',
    items: [
      { id: 'core.quality_profiles', slot: 'settings.page', weight: 100, labelKey: 'settings.nav.quality_profiles', action: { kind: 'route', path: '/admin/settings/quality-profiles' } },
      { id: 'core.language_profiles', slot: 'settings.page', weight: 200, labelKey: 'settings.nav.language_profiles', action: { kind: 'route', path: '/admin/settings/language-profiles' } },
      { id: 'core.quality_definitions', slot: 'settings.page', weight: 300, labelKey: 'settings.nav.quality_definitions', action: { kind: 'route', path: '/admin/settings/quality-definitions' } },
      { id: 'core.custom_formats', slot: 'settings.page', weight: 400, labelKey: 'settings.nav.custom_formats', action: { kind: 'route', path: '/admin/settings/custom-formats' } },
      { id: 'core.auto_approval', slot: 'settings.page', weight: 500, labelKey: 'settings.nav.auto_approval', action: { kind: 'route', path: '/admin/settings/auto-approval' } },
      { id: 'core.cleanup', slot: 'settings.page', weight: 600, labelKey: 'settings.nav.cleanup', when: ['server:5.1.0'], action: { kind: 'route', path: '/admin/settings/cleanup' } },
      { id: 'core.metadata', slot: 'settings.page', weight: 700, labelKey: 'settings.nav.metadata', action: { kind: 'route', path: '/admin/settings/metadata' } },
      { id: 'core.acquisition', slot: 'settings.page', weight: 720, labelKey: 'settings.nav.acquisition', when: [since('acquisitionSettings')], action: { kind: 'route', path: '/admin/settings/acquisition' } },
      { id: 'core.lyrics', slot: 'settings.page', weight: 750, labelKey: 'settings.nav.lyrics', when: [since('lyrics')], action: { kind: 'route', path: '/admin/settings/music' } },
      { id: 'core.karaoke', slot: 'settings.page', weight: 800, labelKey: 'settings.nav.karaoke', when: [since('karaoke')], action: { kind: 'route', path: '/admin/settings/karaoke' } },
    ],
  },
  {
    labelKey: 'admin.section_subtitles',
    icon: 'captions',
    items: [
      { id: 'core.subtitles', slot: 'settings.page', weight: 100, labelKey: 'settings.nav.subtitles', action: { kind: 'route', path: '/admin/settings/subtitles' } },
      { id: 'core.subtitle_providers', slot: 'settings.page', weight: 200, labelKey: 'settings.nav.subtitle_providers', action: { kind: 'route', path: '/admin/settings/subtitle-providers' } },
      { id: 'core.subtitles_activity', slot: 'settings.page', weight: 300, labelKey: 'settings.nav.subtitles_activity', when: ['hasPermission:media.read'], action: { kind: 'route', path: '/admin/settings/subtitles-activity' } },
    ],
  },
  {
    labelKey: 'admin.section_livetv',
    icon: 'tv',
    items: [
      { id: 'core.live_tv_settings', slot: 'settings.page', weight: 100, labelKey: 'liveTv.admin.title', action: { kind: 'route', path: '/admin/settings/live-tv' } },
    ],
  },
  {
    labelKey: 'admin.section_integrations',
    icon: 'webhook',
    items: [
      { id: 'core.plugins', slot: 'settings.page', weight: 50, labelKey: 'settings.nav.plugins', action: { kind: 'route', path: '/admin/settings/plugins' } },
      { id: 'core.media_servers', slot: 'settings.page', weight: 100, labelKey: 'settings.nav.media_servers', action: { kind: 'route', path: '/admin/settings/media-servers' } },
      { id: 'core.data_imports', slot: 'settings.page', weight: 200, labelKey: 'settings.nav.data_imports', action: { kind: 'route', path: '/admin/settings/data-imports' } },
      { id: 'core.notifications', slot: 'settings.page', weight: 300, labelKey: 'settings.nav.notifications', action: { kind: 'route', path: '/admin/settings/notifications' } },
    ],
  },
  {
    labelKey: 'admin.section_users',
    icon: 'users',
    items: [
      { id: 'core.users', slot: 'settings.page', weight: 100, labelKey: 'settings.nav.users', when: ['hasPermission:users.manage'], action: { kind: 'route', path: '/admin/settings/users' } },
      { id: 'core.roles', slot: 'settings.page', weight: 200, labelKey: 'settings.nav.roles', when: ['hasPermission:roles.manage'], action: { kind: 'route', path: '/admin/settings/roles' } },
      { id: 'core.shares', slot: 'settings.page', weight: 220, labelKey: 'share.all_title', when: ['hasPermission:shares.manage', since('shares')], action: { kind: 'route', path: '/admin/settings/shares' } },
      { id: 'core.boxes', slot: 'settings.page', weight: 250, labelKey: 'boxes.title', when: ['hasPermission:manage:all', since('boxes')], action: { kind: 'route', path: '/admin/settings/boxes' } },
      { id: 'core.sso', slot: 'settings.page', weight: 300, labelKey: 'settings.nav.sso', when: ['isAdmin'], action: { kind: 'route', path: '/admin/settings/sso' } },
    ],
  },
  {
    labelKey: 'admin.section_optimize',
    icon: 'zap',
    items: [
      { id: 'core.optimize_profiles', slot: 'settings.page', weight: 100, labelKey: 'settings.nav.optimize_profiles', when: [since('optimize')], action: { kind: 'route', path: '/admin/settings/optimize-profiles' } },
      { id: 'core.optimize_settings', slot: 'settings.page', weight: 200, labelKey: 'settings.nav.optimize', when: [since('optimize')], action: { kind: 'route', path: '/admin/settings/optimize' } },
      { id: 'core.optimize_workers', slot: 'settings.page', weight: 300, labelKey: 'settings.nav.optimize_workers', when: [since('optimize')], action: { kind: 'route', path: '/admin/settings/optimize-workers' } },
    ],
  },
  {
    labelKey: 'admin.section_advanced',
    icon: 'sliders-horizontal',
    items: [
      { id: 'core.streaming', slot: 'settings.page', weight: 200, labelKey: 'settings.nav.streaming', action: { kind: 'route', path: '/admin/settings/streaming' } },
      { id: 'core.engine', slot: 'settings.page', weight: 250, labelKey: 'settings.nav.engine', action: { kind: 'route', path: '/admin/settings/engine' } },
      { id: 'core.api_keys', slot: 'settings.page', weight: 260, labelKey: 'settings.nav.api_keys', when: ['hasPermission:manage:all', since('apiKeys')], action: { kind: 'route', path: '/admin/settings/api-keys' } },
      { id: 'core.backups', slot: 'settings.page', weight: 300, labelKey: 'system.tab_backups', action: { kind: 'route', path: '/admin/backups' } },
      { id: 'core.logs', slot: 'settings.page', weight: 400, labelKey: 'system.tab_logs', action: { kind: 'route', path: '/admin/logs' } },
    ],
  },
];
