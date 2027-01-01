import { Injector, inject, runInInjectionContext } from '@angular/core';
import { Router, type CanActivateFn, type GuardResult, type Routes } from '@angular/router';
import { firstValueFrom, isObservable } from 'rxjs';
import { authGuard } from '../../core/guards/auth.guard';
import { serverConfigGuard } from '../../core/guards/server-config.guard';
import { AccountSource } from '../../core/services/playback/account-source';
import { offPagePlayerGuard } from '../../core/services/playback/off-page-player';
import { PlaybackAccess } from '../../core/services/playback/playback-access';
import { ShareSource } from '../../core/services/playback/share-source';
import { TvService } from '../../core/services/tv.service';
import { loadPlayer } from '../player/load-player';

const page = () => import('./share-page').then((m) => m.SharePageComponent);

/** Checks run in turn: the guards of a route run together, and a refused address must stop nothing. */
const inTurn =
  (...checks: CanActivateFn[]): CanActivateFn =>
  async (route, state) => {
    const injector = inject(Injector);
    for (const check of checks) {
      const answer = runInInjectionContext(injector, () => check(route, state));
      const result = (await (isObservable(answer) ? firstValueFrom(answer) : answer)) as GuardResult;
      if (result !== true) return result;
    }
    return true;
  };

const toShare = () => inject(Router).createUrlTree(['/share']);
/** A player or reader address needs an opened share; without one, its page says what to do. */
const opened: CanActivateFn = () => inject(ShareSource).holds() || toShare();
const notTv: CanActivateFn = () => !inject(TvService).isTv() || toShare();
/** Playing or reading takes the players over from the account, never looking at the page. */
const taken: CanActivateFn = () => inject(PlaybackAccess).use(inject(ShareSource));

/** Opens a member's share before its address is recorded, so Back never returns to it. */
const openMember: CanActivateFn = async (route) => {
  const source = inject(ShareSource);
  const share = toShare();
  const via = `member:${route.paramMap.get('shareId')}`;
  try {
    if (!source.holds(via)) await source.openVia(via);
  } catch {
    return true; // The page opens it again, and says why it cannot.
  }
  return share;
};

/** `/share`: top level, with no account guard but on the member's own entry. */
export const shareRoute: Routes[number] = {
  path: 'share',
  canActivate: [serverConfigGuard],
  loadComponent: () => import('./share-shell').then((m) => m.ShareShellComponent),
  children: [
    { path: '', loadComponent: page },
    { path: 'with-me/:shareId', canActivate: [inTurn(authGuard, openMember)], loadComponent: page },
    { path: 'watch/:mediaFileId', canActivate: [inTurn(opened, offPagePlayerGuard, taken)], data: { player: true }, loadComponent: () => loadPlayer().then((m) => m.PlayerComponent) },
    { path: 'read/:itemId', canActivate: [inTurn(opened, notTv, taken)], loadComponent: () => import('./share-read').then((m) => m.ShareReadComponent) },
  ],
};

/** Outside the share the players are the account's again, before anything is built on them. */
const handBack: CanActivateFn = () => inject(PlaybackAccess).use(inject(AccountSource)).then(() => true);

/** Every other entry of the table hands them back; a redirect takes no guard. */
export const besideShare = (routes: Routes): Routes =>
  routes.map((r) => (r === shareRoute || r.redirectTo !== undefined ? r : { ...r, canActivate: [handBack, ...(r.canActivate ?? [])] }));
