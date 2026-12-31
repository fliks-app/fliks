import { inject } from '@angular/core';
import { ActivatedRouteSnapshot, Router, Routes } from '@angular/router';
import { authGuard } from './core/guards/auth.guard';
import { setupGuard } from './core/guards/setup.guard';
import { adminGuard, isAdminGuard } from './core/guards/admin.guard';
import { serverConfigGuard } from './core/guards/server-config.guard';
import { passwordChangeGuard } from './core/guards/password-change.guard';
import { vegaSetupGuard } from './core/guards/vega-setup.guard';
import { noTvGuard } from './core/guards/no-tv.guard';
import { desktopGuard } from './core/guards/desktop.guard';
import { pluginViewGuard } from './core/guards/plugin-view.guard';
import { FULL_ACCESS } from './core/permissions';
import { permissionGuard } from './core/guards/permission.guard';
import { NavbarService } from './core/services/navbar.service';
import { offPagePlayerGuard } from './core/services/playback/off-page-player';
import { SERVER_SINCE, ServerVersionService } from './core/services/server-version.service';
import { ProfileContextService } from './features/profile/profile-context.service';
import { loadPlayer } from './features/player/load-player';

const mediaDetailPage = () => import('./features/media-detail/media-detail').then((m) => m.MediaDetailComponent);
const movieWorkPage = () => import('./features/media-detail/movie/movie-work.component').then((m) => m.MovieWorkComponent);
const seriesWorkPage = () => import('./features/media-detail/series/series-work.component').then((m) => m.SeriesWorkComponent);

/** Loads the movie and series pages ahead of the first open, which otherwise fetches and compiles ~25 chunks before its transition. */
export const preloadVideoDetailPages = () => Promise.all([mediaDetailPage(), movieWorkPage(), seriesWorkPage()]);

/** A URL of a settings list: beside the pinned sidebar it opens the area's first page, below `lg` the shell draws the list there. */
const listRoutes = (first: string, path = ''): Routes => [
  { path, pathMatch: 'full', canMatch: [() => !inject(NavbarService).isLargeScreen()], children: [] },
  { path, pathMatch: 'full', redirectTo: first },
];

export const routes: Routes = [
  {
    path: 'setup',
    data: { rootEntry: true },
    canActivate: [vegaSetupGuard],
    loadComponent: () =>
      import('./features/setup/setup').then((m) => m.SetupComponent),
  },
  {
    // Also reached signed out: a new device can be the first server.
    path: 'appliance-setup',
    data: { rootEntry: true },
    canActivate: [noTvGuard],
    loadComponent: () =>
      import('./features/appliance-setup/appliance-setup').then((m) => m.ApplianceSetupComponent),
  },
  {
    path: 'create-admin',
    data: { rootEntry: true },
    canActivate: [serverConfigGuard],
    loadComponent: () =>
      import('./features/create-admin/create-admin').then((m) => m.CreateAdminComponent),
  },
  {
    path: 'select-user',
    data: { rootEntry: true },
    canActivate: [serverConfigGuard, setupGuard],
    loadComponent: () =>
      import('./features/select-user/select-user').then((m) => m.SelectUserComponent),
  },
  {
    path: 'login',
    data: { rootEntry: true },
    canActivate: [serverConfigGuard, setupGuard],
    loadComponent: () =>
      import('./features/login/login').then((m) => m.LoginComponent),
  },
  {
    path: 'quick-connect',
    data: { rootEntry: true },
    canActivate: [serverConfigGuard],
    loadComponent: () =>
      import('./features/quick-connect/quick-connect-wait').then((m) => m.QuickConnectWaitComponent),
  },
  {
    path: 'oidc/complete',
    data: { rootEntry: true },
    loadComponent: () =>
      import('./features/login/oidc-complete').then((m) => m.OidcCompleteComponent),
  },
  {
    path: 'passkey',
    data: { rootEntry: true },
    loadComponent: () => import('./features/passkey/passkey').then((m) => m.PasskeyComponent),
  },
  {
    path: 'quick-connect/:userId',
    data: { rootEntry: true },
    canActivate: [serverConfigGuard],
    loadComponent: () =>
      import('./features/quick-connect/quick-connect-wait').then((m) => m.QuickConnectWaitComponent),
  },
  {
    path: 'forced-password-change',
    // Auth required (we need a logged-in user) but no passwordChangeGuard —
    // this is the page the guard redirects TO.
    canActivate: [serverConfigGuard, authGuard],
    loadComponent: () =>
      import('./features/forced-password-change/forced-password-change').then(
        (m) => m.ForcedPasswordChangeComponent,
      ),
  },
  {
    path: 'watch/:mediaFileId',
    canActivate: [serverConfigGuard, authGuard, passwordChangeGuard, offPagePlayerGuard],
    data: { player: true },
    loadComponent: () => loadPlayer().then((m) => m.PlayerComponent),
  },
  {
    path: 'read/:mediaId/:itemId',
    canActivate: [serverConfigGuard, authGuard, passwordChangeGuard, noTvGuard],
    loadComponent: () => import('./features/reader/reader-page').then((m) => m.ReaderPageComponent),
  },
  {
    path: 'party/:token',
    canActivate: [serverConfigGuard, authGuard, passwordChangeGuard],
    loadComponent: () => import('./features/party/party-join').then((m) => m.PartyJoinComponent),
  },
  {
    path: 'watch-live/:channelId',
    canActivate: [serverConfigGuard, authGuard, passwordChangeGuard, offPagePlayerGuard],
    loadComponent: () =>
      import('./features/live-tv/live-player/live-player').then((m) => m.LivePlayerComponent),
    // Channel up/down only moves the param on a page that keeps its own engine instance,
    // so zapping doesn't tear down and recreate the player on every channel change.
    data: { reuseOnParamChange: true },
  },
  {
    path: '',
    loadComponent: () =>
      import('./shared/layout/layout').then((m) => m.LayoutComponent),
    canActivate: [serverConfigGuard, authGuard, passwordChangeGuard],
    // Cached pages live in this shell's outlet: tearing it down for the player would orphan them.
    data: { reuse: true },
    children: [
      {
        path: '',
        pathMatch: 'full',
        loadComponent: () =>
          import('./features/home/home').then((m) => m.HomeComponent),
        data: { titleKey: 'nav.home', reuse: true },
      },
      {
        path: 'parties/:id',
        loadComponent: () => import('./features/party/party-page').then((m) => m.PartyPageComponent),
        data: { titleKey: 'party.rail_title' },
      },
      {
        path: 'libraries/:libraryName',
        loadComponent: () =>
          import('./features/library/library').then((m) => m.LibraryComponent),
        data: { reuse: true },
      },
      {
        path: 'downloads',
        canActivate: [noTvGuard],
        loadComponent: () =>
          import('./features/downloads/downloads').then((m) => m.DownloadsComponent),
        data: { titleKey: 'downloads.title' },
      },
      {
        path: 'persons',
        loadComponent: () =>
          import('./features/persons/persons').then((m) => m.PersonsComponent),
        data: { titleKey: 'persons.title', reuse: true },
      },
      {
        path: 'playlists',
        loadComponent: () =>
          import('./features/playlists/playlists').then(
            (m) => m.PlaylistsComponent,
          ),
        data: { titleKey: 'playlists.title', reuse: true },
      },
      {
        path: 'playlists/:id',
        loadComponent: () =>
          import('./features/playlists/playlist-detail/playlist-detail').then(
            (m) => m.PlaylistDetailComponent,
          ),
      },
      {
        path: 'profile/:userId',
        canActivate: [noTvGuard],
        providers: [ProfileContextService],
        loadComponent: () =>
          import('./features/profile/profile').then((m) => m.ProfileComponent),
        children: [
          {
            path: '',
            loadComponent: () =>
              import('./features/profile/profile-overview').then(
                (m) => m.ProfileOverviewComponent,
              ),
          },
          {
            path: 'followers',
            data: { mode: 'followers' },
            loadComponent: () =>
              import('./features/profile/profile-connections').then(
                (m) => m.ProfileConnectionsComponent,
              ),
          },
          {
            path: 'following',
            data: { mode: 'following' },
            loadComponent: () =>
              import('./features/profile/profile-connections').then(
                (m) => m.ProfileConnectionsComponent,
              ),
          },
          {
            path: 'statistics',
            loadComponent: () =>
              import('./features/profile/profile-statistics').then(
                (m) => m.ProfileStatisticsComponent,
              ),
          },
          {
            path: 'recommendations',
            loadComponent: () =>
              import('./features/profile/profile-recommendations').then(
                (m) => m.ProfileRecommendationsComponent,
              ),
          },
        ],
      },
      {
        path: 'persons/:id',
        loadComponent: () =>
          import('./features/person-detail/person-detail').then(
            (m) => m.PersonDetailComponent,
          ),
      },
      { path: 'persons/:id/filmography', redirectTo: 'persons/:id' },
      {
        path: 'search',
        loadComponent: () =>
          import('./features/search/search').then((m) => m.SearchComponent),
        data: { titleKey: 'search.title', reuse: true },
      },
      {
        path: 'discover/movie/:provider/:externalId',
        data: { kind: 'movie' },
        loadComponent: () =>
          import('./features/tmdb-preview/tmdb-preview').then((m) => m.TmdbPreviewComponent),
        resolve: { page: () => import('./features/tmdb-preview/components/video-preview/video-preview.component').then((m) => m.VideoPreviewComponent) },
      },
      {
        path: 'discover/tv/:provider/:externalId',
        data: { kind: 'series' },
        loadComponent: () =>
          import('./features/tmdb-preview/tmdb-preview').then((m) => m.TmdbPreviewComponent),
        resolve: { page: () => import('./features/tmdb-preview/components/video-preview/video-preview.component').then((m) => m.VideoPreviewComponent) },
      },
      {
        path: 'discover/book/:provider/:externalId',
        data: { kind: 'book' },
        loadComponent: () =>
          import('./features/tmdb-preview/tmdb-preview').then((m) => m.TmdbPreviewComponent),
        resolve: { page: () => import('./features/tmdb-preview/components/book-preview/book-preview.component').then((m) => m.BookPreviewComponent) },
      },
      {
        path: 'books/:id',
        loadComponent: mediaDetailPage,
        data: { kind: 'book', reuse: true },
        resolve: { page: () => import('./features/media-detail/book/book-work.component').then((m) => m.BookWorkComponent) },
      },
      {
        path: 'comics/:id',
        loadComponent: mediaDetailPage,
        data: { kind: 'comic', reuse: true },
        resolve: { page: () => import('./features/media-detail/comic/comic-volume.component').then((m) => m.ComicVolumeComponent) },
      },
      {
        path: 'albums/:id',
        loadComponent: mediaDetailPage,
        data: { kind: 'album', reuse: true },
        resolve: { page: () => import('./features/media-detail/album/album-page.component').then((m) => m.AlbumPageComponent) },
      },
      {
        path: 'podcasts/:id',
        loadComponent: mediaDetailPage,
        data: { kind: 'podcast', reuse: true },
        resolve: { page: () => import('./features/media-detail/podcast/podcast-page.component').then((m) => m.PodcastPageComponent) },
      },
      {
        path: 'artists/:id',
        loadComponent: () => import('./features/music/artist-page.component').then((m) => m.ArtistPageComponent),
        data: { reuse: true },
      },
      {
        path: 'composers/:id',
        loadComponent: () => import('./features/music/composer-page.component').then((m) => m.ComposerPageComponent),
        data: { reuse: true },
      },
      {
        path: 'discover/album/:provider/:externalId',
        data: { kind: 'album' },
        loadComponent: () =>
          import('./features/tmdb-preview/tmdb-preview').then((m) => m.TmdbPreviewComponent),
        resolve: { page: () => import('./features/tmdb-preview/components/album-preview/album-preview.component').then((m) => m.AlbumPreviewComponent) },
      },
      {
        path: 'collections/:id',
        loadComponent: () =>
          import('./features/collection-detail/collection-detail').then(
            (m) => m.CollectionDetailComponent,
          ),
      },
      // Deep links and notifications still carry the old /add/ paths.
      { path: 'add/movie/:tmdbId', redirectTo: 'discover/movie/tmdb/:tmdbId' },
      { path: 'add/tv/:tmdbId', redirectTo: 'discover/tv/tmdb/:tmdbId' },
      { path: 'add/movie/:provider/:externalId', redirectTo: 'discover/movie/:provider/:externalId' },
      { path: 'add/tv/:provider/:externalId', redirectTo: 'discover/tv/:provider/:externalId' },
      { path: 'add/book/:provider/:externalId', redirectTo: 'discover/book/:provider/:externalId' },
      { path: 'add/album/:provider/:externalId', redirectTo: 'discover/album/:provider/:externalId' },
      {
        path: 'discover/artist/:provider/:externalId',
        data: { reuse: true },
        loadComponent: () =>
          import('./features/tmdb-preview/tmdb-preview').then((m) => m.TmdbPreviewComponent),
        resolve: { page: () => import('./features/tmdb-preview/components/artist-preview/artist-preview.component').then((m) => m.ArtistPreviewComponent) },
      },
      {
        path: 'discover/person/:provider/:externalId',
        loadComponent: () =>
          import('./features/tmdb-preview/tmdb-preview').then((m) => m.TmdbPreviewComponent),
        resolve: { page: () => import('./features/tmdb-preview/components/person-preview/person-preview.component').then((m) => m.PersonPreviewComponent) },
      },
      {
        path: 'movies/:id',
        loadComponent: mediaDetailPage,
        data: { kind: 'movie', reuse: true },
        resolve: { page: movieWorkPage },
      },
      {
        path: 'series/:id',
        loadComponent: mediaDetailPage,
        data: { kind: 'series', reuse: true },
        resolve: { page: seriesWorkPage },
      },
      {
        path: 'series/:id/episode/:episodeId',
        loadComponent: mediaDetailPage,
        // Switching episodes only moves a param; the component reads params itself, so it keeps its instance.
        data: { kind: 'series', reuse: true, reuseOnParamChange: true },
        resolve: { page: seriesWorkPage },
      },
      {
        path: 'requests',
        loadComponent: () =>
          import('./features/requests/requests').then((m) => m.RequestsComponent),
        data: { titleKey: 'requests.title', reuse: true },
        // Push links of the problems still target `/requests?view=problems`.
        canActivate: [
          (r: ActivatedRouteSnapshot) =>
            r.queryParamMap.get('view') !== 'problems' ||
            inject(Router).createUrlTree(['/problems'], { queryParams: { status: r.queryParamMap.get('status') } }),
        ],
        runGuardsAndResolvers: 'paramsOrQueryParamsChange',
      },
      {
        path: 'problems',
        loadComponent: () =>
          import('./features/problems/problems').then((m) => m.ProblemsComponent),
        data: { titleKey: 'problems.title' },
      },
      {
        path: 'calendar',
        loadComponent: () =>
          import('./features/calendar/calendar').then((m) => m.CalendarComponent),
        data: { titleKey: 'calendar.title' },
      },
      { path: 'wanted', redirectTo: 'acquisition/wanted', pathMatch: 'full' },
      {
        path: 'live-tv',
        canActivate: [permissionGuard('livetv.read', '/')],
        loadComponent: () =>
          import('./features/live-tv/live-tv').then((m) => m.LiveTvComponent),
        data: { titleKey: 'liveTv.title' },
      },
      {
        path: 'history',
        loadComponent: () =>
          import('./features/watch-history/watch-history').then(
            (m) => m.WatchHistoryComponent,
          ),
        data: { titleKey: 'history.title', reuse: true },
      },
      {
        path: 'pending-requests',
        loadComponent: () =>
          import('./features/pending-requests/pending-requests').then(
            (m) => m.PendingRequestsComponent,
          ),
        data: { titleKey: 'pending_requests.title' },
      },
      {
        path: 'acquisition',
        canActivate: [permissionGuard('media.grab')],
        loadComponent: () => import('./features/activity/activity').then((m) => m.ActivityComponent),
        children: [
          {
            path: '',
            pathMatch: 'full',
            redirectTo: () => (inject(ServerVersionService).supports(SERVER_SINCE.acquisitionQueue) ? 'queue' : 'wanted'),
          },
          {
            path: 'queue',
            loadComponent: () => import('./features/acquisition-queue/acquisition-queue').then((m) => m.AcquisitionQueueComponent),
            data: { titleKey: 'acquisition_queue.page_title', view: 'queue' },
          },
          {
            path: 'wanted',
            loadComponent: () => import('./features/wanted/wanted').then((m) => m.WantedComponent),
            data: { titleKey: 'acquisition_queue.page_title' },
          },
          {
            path: 'history',
            loadComponent: () => import('./features/acquisition-queue/acquisition-queue').then((m) => m.AcquisitionQueueComponent),
            data: { titleKey: 'acquisition_queue.page_title', view: 'history' },
          },
        ],
      },
      {
        path: 'plugins/:pluginId/:view',
        canActivate: [pluginViewGuard],
        loadComponent: () =>
          import('./features/plugin-view/plugin-view').then((m) => m.PluginViewComponent),
      },
      {
        path: 'not-found',
        loadComponent: () =>
          import('./features/not-found/not-found').then((m) => m.NotFoundComponent),
        data: { titleKey: 'not_found.title' },
      },
    ],
  },
  // Account settings — own layout with sidebar
  {
    path: 'account',
    loadComponent: () =>
      import('./features/account/account-shell').then((m) => m.AccountShellComponent),
    canActivate: [serverConfigGuard, authGuard, passwordChangeGuard],
    children: [
      ...listRoutes('general'),
      {
        path: 'password',
        loadComponent: () =>
          import('./features/account/account').then((m) => m.AccountComponent),
      },
      {
        path: 'privacy',
        loadComponent: () =>
          import('./features/account/privacy').then(
            (m) => m.AccountPrivacyComponent,
          ),
      },
      {
        path: 'spoilers',
        loadComponent: () =>
          import('./features/account/spoilers').then(
            (m) => m.AccountSpoilersComponent,
          ),
      },
      {
        path: 'general',
        loadComponent: () =>
          import('./features/account/general').then(
            (m) => m.AccountGeneralComponent,
          ),
      },
      {
        path: 'devices',
        loadComponent: () =>
          import('./features/account/devices').then(
            (m) => m.AccountDevicesComponent,
          ),
      },
      {
        path: 'email-devices',
        loadComponent: () =>
          import('./features/account/email-devices').then(
            (m) => m.AccountEmailDevicesComponent,
          ),
      },
      {
        path: 'connections',
        loadComponent: () =>
          import('./features/account/connections').then(
            (m) => m.AccountConnectionsComponent,
          ),
      },
    ],
  },
  // App settings — own layout with sidebar
  {
    path: 'app-settings',
    loadComponent: () =>
      import('./features/app-settings/app-settings-shell').then((m) => m.AppSettingsShellComponent),
    canActivate: [serverConfigGuard, authGuard, passwordChangeGuard],
    children: [
      ...listRoutes('home'),
      {
        path: 'home',
        loadComponent: () =>
          import('./features/app-settings/home-settings/home-settings').then(
            (m) => m.HomeSettingsPageComponent,
          ),
      },
      {
        path: 'player',
        loadComponent: () =>
          import('./features/playback-settings/player-settings/player-settings').then(
            (m) => m.PlayerSettingsPageComponent,
          ),
      },
      {
        path: 'subtitles',
        loadComponent: () =>
          import('./features/playback-settings/subtitle-settings/subtitle-settings').then(
            (m) => m.SubtitleSettingsPageComponent,
          ),
      },
      {
        path: 'cast',
        canActivate: [noTvGuard],
        loadComponent: () =>
          import('./features/playback-settings/cast-settings/cast-settings').then(
            (m) => m.CastSettingsPageComponent,
          ),
      },
      {
        path: 'general',
        canActivate: [desktopGuard],
        loadComponent: () =>
          import('./features/app-settings/general-settings/general-settings').then(
            (m) => m.GeneralSettingsPageComponent,
          ),
      },
      {
        path: 'remote',
        loadComponent: () =>
          import('./features/app-settings/remote-settings/remote-settings').then(
            (m) => m.RemoteSettingsPageComponent,
          ),
      },
      {
        path: 'notifications',
        loadComponent: () =>
          import('./features/app-settings/notification-settings/notification-settings').then(
            (m) => m.NotificationSettingsPageComponent,
          ),
      },
      {
        path: 'appliance',
        canActivate: [noTvGuard],
        loadComponent: () =>
          import('./features/appliance-setup/appliance-setup').then((m) => m.ApplianceSetupComponent),
      },
      {
        path: 'storage',
        canActivate: [noTvGuard],
        loadComponent: () =>
          import('./features/playback-settings/storage-settings/storage-settings').then(
            (m) => m.StorageSettingsPageComponent,
          ),
      },
      {
        path: 'display',
        loadComponent: () =>
          import('./features/app-settings/display-settings/display-settings').then(
            (m) => m.DisplaySettingsPageComponent,
          ),
      },
      {
        path: 'update',
        canActivate: [desktopGuard],
        loadComponent: () =>
          import('./features/app-settings/update-settings/update-settings').then(
            (m) => m.UpdateSettingsPageComponent,
          ),
      },
    ],
  },
  // Admin area — own layout with dedicated sidebar
  {
    path: 'admin',
    loadComponent: () =>
      import('./features/admin/admin-shell').then((m) => m.AdminShellComponent),
    canActivate: [serverConfigGuard, authGuard, passwordChangeGuard, adminGuard, noTvGuard],
    children: [
      { path: '', pathMatch: 'full', redirectTo: 'statistics' },
      { path: 'statistics', loadComponent: () => import('./features/dashboard/dashboard').then((m) => m.DashboardComponent) },
      {
        path: 'users/:id',
        canActivate: [permissionGuard('users.manage')],
        loadComponent: () => import('./features/settings/users/user-detail/user-detail').then((m) => m.UserDetailComponent),
        children: [
          { path: '', loadComponent: () => import('./features/settings/users/user-detail/user-general').then((m) => m.UserGeneralComponent) },
          { path: 'requests', loadComponent: () => import('./features/settings/users/user-detail/user-requests').then((m) => m.UserRequestsComponent) },
          { path: 'stats', loadComponent: () => import('./features/settings/users/user-detail/user-stats').then((m) => m.UserStatsComponent) },
        ],
      },
      {
        path: 'activity',
        canActivate: [() => inject(ServerVersionService).supports(SERVER_SINCE.tasks) || inject(Router).createUrlTree(['/admin'])],
        loadComponent: () => import('./features/system/activity/activity-page').then((m) => m.ActivityPageComponent),
      },
      { path: 'backups', loadComponent: () => import('./features/system/backups/backups').then((m) => m.SystemBackupsComponent) },
      { path: 'logs', loadComponent: () => import('./features/system/logs/logs').then((m) => m.SystemLogsComponent) },
      // Links sent by servers before 7.5.0.
      { path: 'system', pathMatch: 'full', redirectTo: 'statistics' },
      { path: 'system/:page', redirectTo: ':page' },
      { path: 'streams', loadComponent: () => import('./features/system/streams/streams').then((m) => m.SystemStreamsComponent) },
      { path: 'optimize', loadComponent: () => import('./features/system/optimize-queue/optimize-queue').then((m) => m.OptimizeQueueComponent) },
      { path: 'playback-quality', loadComponent: () => import('./features/system/playback-quality/playback-quality').then((m) => m.SystemPlaybackQualityComponent) },
      {
        path: 'settings',
        loadComponent: () => import('./features/settings/settings-shell').then((m) => m.SettingsShellComponent),
        children: [
          ...listRoutes('general'),
          ...listRoutes('general', 'section/:section'),
          { path: 'general', loadComponent: () => import('./features/settings/general/general').then((m) => m.GeneralSettingsComponent) },
          { path: 'appearance', loadComponent: () => import('./features/settings/appearance/appearance').then((m) => m.AppearanceSettingsComponent) },
          { path: 'quality-profiles', loadComponent: () => import('./features/settings/quality-profiles/quality-profiles').then((m) => m.QualityProfilesComponent) },
          { path: 'language-profiles', loadComponent: () => import('./features/settings/language-profiles/language-profiles').then((m) => m.LanguageProfilesComponent) },
          { path: 'optimize', loadComponent: () => import('./features/settings/optimize/optimize-settings').then((m) => m.OptimizeSettingsComponent) },
          { path: 'optimize-workers', loadComponent: () => import('./features/settings/optimize-workers/optimize-workers').then((m) => m.OptimizeWorkersComponent) },
          { path: 'optimize-profiles', loadComponent: () => import('./features/settings/optimize-profiles/optimize-profiles').then((m) => m.OptimizeProfilesComponent) },
          { path: 'optimize-profiles/:id', loadComponent: () => import('./features/settings/optimize-profiles/profile-editor/profile-editor').then((m) => m.OptimizeProfileEditorComponent) },
          { path: 'quality-definitions', loadComponent: () => import('./features/settings/quality-definitions/quality-definitions').then((m) => m.QualityDefinitionsComponent) },
          { path: 'custom-formats', loadComponent: () => import('./features/settings/custom-formats/custom-formats').then((m) => m.CustomFormatsSettingsComponent) },
          { path: 'naming', loadComponent: () => import('./features/settings/naming/naming').then((m) => m.NamingSettingsComponent) },
          { path: 'notifications', loadComponent: () => import('./features/settings/notifications/notifications').then((m) => m.NotificationsSettingsComponent) },
          { path: 'media-servers', loadComponent: () => import('./features/settings/media-servers/media-servers').then((m) => m.MediaServersSettingsComponent) },
          { path: 'plugins', loadComponent: () => import('./features/settings/plugins/plugins').then((m) => m.PluginsSettingsComponent) },
          { path: 'plugins/:pluginId', loadComponent: () => import('./features/settings/plugins/plugin-detail/plugin-detail').then((m) => m.PluginDetailComponent) },
          // The server's setup checklist links here.
          { path: 'plugin-catalogue', redirectTo: () => inject(Router).createUrlTree(['/admin/settings/plugins'], { queryParams: { show: 'available' } }) },
          {
            path: 'plugins/:pluginId/:view',
            canActivate: [pluginViewGuard],
            loadComponent: () => import('./features/plugin-view/plugin-view').then((m) => m.PluginViewComponent),
          },
          { path: 'data-imports', loadComponent: () => import('./features/settings/data-imports/data-imports').then((m) => m.DataImportsSettingsComponent) },
          { path: 'libraries', loadComponent: () => import('./features/settings/libraries/libraries').then((m) => m.LibrariesSettingsComponent) },
          { path: 'libraries/new', loadComponent: () => import('./features/settings/libraries/library-wizard/library-wizard').then((m) => m.LibraryWizardComponent) },
          {
            path: 'libraries/:id',
            loadComponent: () => import('./features/settings/libraries/library-detail/library-detail').then((m) => m.LibraryDetailComponent),
            children: [
              { path: '', pathMatch: 'full', redirectTo: 'general' },
              { path: 'general', loadComponent: () => import('./features/settings/libraries/library-detail/library-general').then((m) => m.LibraryGeneralComponent) },
              { path: 'media', loadComponent: () => import('./features/settings/libraries/library-detail/library-media').then((m) => m.LibraryMediaComponent) },
              { path: 'optimize', loadComponent: () => import('./features/settings/libraries/library-detail/library-optimize').then((m) => m.LibraryOptimizeComponent) },
              { path: 'watch', canActivate: [() => inject(ServerVersionService).supports(SERVER_SINCE.libraryWatch)], loadComponent: () => import('./features/settings/libraries/library-detail/library-watch').then((m) => m.LibraryWatchComponent) },
              { path: 'users', loadComponent: () => import('./features/settings/libraries/library-detail/library-users').then((m) => m.LibraryUsersComponent) },
            ],
          },
          { path: 'users', canActivate: [permissionGuard('users.manage')], loadComponent: () => import('./features/settings/users/users').then((m) => m.UsersSettingsComponent) },
          { path: 'roles', canActivate: [permissionGuard('roles.manage')], loadComponent: () => import('./features/settings/roles/roles').then((m) => m.RolesSettingsComponent) },
          { path: 'api-keys', canActivate: [permissionGuard(FULL_ACCESS)], loadComponent: () => import('./features/settings/api-keys/api-keys').then((m) => m.ApiKeysSettingsComponent) },
          { path: 'boxes', canActivate: [permissionGuard(FULL_ACCESS)], loadComponent: () => import('./features/settings/boxes/boxes').then((m) => m.BoxesSettingsComponent) },
          { path: 'sso', canActivate: [isAdminGuard], loadComponent: () => import('./features/settings/sso/sso').then((m) => m.SsoSettingsComponent) },
          { path: 'acquisition', loadComponent: () => import('./features/settings/acquisition/acquisition-settings').then((m) => m.AcquisitionSettingsComponent) },
          { path: 'lyrics', redirectTo: 'music', pathMatch: 'full' },
          { path: 'music', loadComponent: () => import('./features/settings/lyrics/lyrics-settings').then((m) => m.LyricsSettingsComponent) },
          { path: 'subtitle-providers', loadComponent: () => import('./features/settings/subtitle-providers/subtitle-providers').then((m) => m.SubtitleProvidersSettingsComponent) },
          { path: 'subtitles-activity', canActivate: [permissionGuard('media.read')], loadComponent: () => import('./features/settings/subtitles-activity/subtitles-activity').then((m) => m.SubtitlesActivityComponent) },
          {
            path: 'subtitles',
            loadComponent: () => import('./features/settings/subtitles/subtitles-shell').then((m) => m.SubtitlesShellComponent),
            children: [
              { path: '', loadComponent: () => import('./features/settings/subtitles/subtitles-settings').then((m) => m.SubtitlesSettingsComponent) },
              { path: 'stats', loadComponent: () => import('./features/settings/subtitles/subtitles-stats').then((m) => m.SubtitlesStatsComponent) },
            ],
          },
          {
            path: 'schedulers',
            redirectTo: () => inject(Router).createUrlTree(['/admin/activity'], { queryParams: { tab: 'planned' } }),
          },
          { path: 'auto-approval', loadComponent: () => import('./features/settings/auto-approval/auto-approval').then((m) => m.AutoApprovalSettingsComponent) },
          { path: 'email', loadComponent: () => import('./features/settings/email/email').then((m) => m.EmailSettingsComponent) },
          { path: 'metadata', loadComponent: () => import('./features/settings/metadata/metadata').then((m) => m.MetadataSettingsComponent) },
          { path: 'cleanup', loadComponent: () => import('./features/settings/cleanup/cleanup').then((m) => m.CleanupSettingsComponent) },
          { path: 'streaming', loadComponent: () => import('./features/settings/streaming/streaming').then((m) => m.StreamingSettingsComponent) },
          { path: 'engine', loadComponent: () => import('./features/settings/engine/engine').then((m) => m.EngineSettingsComponent) },
          { path: 'karaoke', loadComponent: () => import('./features/settings/karaoke/karaoke-settings').then((m) => m.KaraokeSettingsComponent) },
          {
            path: 'live-tv',
            loadComponent: () =>
              import('./features/settings/live-tv/live-tv-settings-shell').then((m) => m.LiveTvSettingsShellComponent),
            children: [
              { path: '', pathMatch: 'full', redirectTo: 'sources' },
              { path: 'sources', loadComponent: () => import('./features/settings/live-tv/sources/live-tv-sources').then((m) => m.LiveTvSourcesComponent) },
              { path: 'channels', loadComponent: () => import('./features/settings/live-tv/channels/live-tv-channels').then((m) => m.LiveTvChannelsComponent) },
              { path: 'guide', loadComponent: () => import('./features/settings/live-tv/guide/live-tv-guide-admin').then((m) => m.LiveTvGuideAdminComponent) },
              { path: 'settings', loadComponent: () => import('./features/settings/live-tv/settings/live-tv-settings').then((m) => m.LiveTvSettingsComponent) },
              {
                path: 'access',
                loadComponent: () =>
                  import('./features/settings/live-tv/access/live-tv-access').then(
                    (m) => m.LiveTvAccessComponent,
                  ),
              },
            ],
          },
        ],
      },
    ],
  },
  { path: '**', redirectTo: 'not-found' },
];
