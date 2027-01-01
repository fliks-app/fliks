import { Injectable, inject } from '@angular/core';
import { NavigationCancel, NavigationEnd, NavigationError, Router } from '@angular/router';
import { AccountSource } from '../../core/services/playback/account-source';
import { PlaybackAccess } from '../../core/services/playback/playback-access';
import { ShareSource } from '../../core/services/playback/share-source';
import { isShareUrl } from '../../core/utils/app-urls';

/** Hands the players to the share; a navigation that settles outside its pages hands them back. */
@Injectable({ providedIn: 'root' })
export class ShareTakeover {
  private readonly access = inject(PlaybackAccess);
  private readonly share = inject(ShareSource);

  constructor() {
    const router = inject(Router);
    const account = inject(AccountSource);
    // Not on the share shell's destruction: a failed or redirected navigation never creates it.
    router.events.subscribe((e) => {
      const settled = e instanceof NavigationEnd || e instanceof NavigationCancel || e instanceof NavigationError;
      if (settled && !isShareUrl(router.url)) void this.access.use(account);
    });
  }

  /** Resolves false when something else took the players meanwhile. */
  take(): Promise<boolean> {
    return this.access.use(this.share);
  }
}
