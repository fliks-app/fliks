import { inject } from '@angular/core';
import { Router, type Routes } from '@angular/router';
import { authGuard } from '../../core/guards/auth.guard';
import { noTvGuard } from '../../core/guards/no-tv.guard';
import { serverConfigGuard } from '../../core/guards/server-config.guard';
import { offPagePlayerGuard } from '../../core/services/playback/off-page-player';
import { PlaybackAccess } from '../../core/services/playback/playback-access';
import { ShareSource } from '../../core/services/playback/share-source';
import { loadPlayer } from '../player/load-player';

const page = () => import('./share-page').then((m) => m.SharePageComponent);

/** A player or reader address needs an opened share; without one, its page says what to do. */
const opened = () => inject(ShareSource).holds() || inject(Router).createUrlTree(['/share']);

/** `/share`: top level, with no account guard but on the member's own entry. */
export const shareRoute: Routes[number] = {
  path: 'share',
  canActivate: [serverConfigGuard, () => inject(PlaybackAccess).use(inject(ShareSource)).then(() => true)],
  loadComponent: () => import('./share-shell').then((m) => m.ShareShellComponent),
  children: [
    { path: '', loadComponent: page },
    { path: 'with-me/:shareId', canActivate: [authGuard], loadComponent: page },
    { path: 'watch/:mediaFileId', canActivate: [opened, offPagePlayerGuard], data: { player: true }, loadComponent: () => loadPlayer().then((m) => m.PlayerComponent) },
    { path: 'read/:itemId', canActivate: [opened, noTvGuard], loadComponent: () => import('./share-read').then((m) => m.ShareReadComponent) },
  ],
};
