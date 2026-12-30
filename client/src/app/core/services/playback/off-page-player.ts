import { ComponentRef, Injectable, ViewContainerRef, inject, signal } from '@angular/core';
import type { ActivatedRouteSnapshot, CanActivateFn, DetachedRouteHandle } from '@angular/router';

/** The video player, as seen by what keeps it going once its page is left. */
export interface OffPageHost {
  /** Its picture shows on a receiver, so leaving the page ends nothing. */
  outlivesPage(): boolean;
  /** File playing now; read by computeds. */
  fileId(): number;
  /** The page is gone: what only makes sense on screen is released. */
  left(): void;
  /** The page is back on screen. */
  shown(): void;
}

/** Keeps the player route's view in the app's tree, hidden, while its video plays on a receiver without its page.
 *  In the tree because a detached view runs no component effect: no next item, no remote command. */
@Injectable({ providedIn: 'root' })
export class OffPagePlayer {
  private slot: ViewContainerRef | null = null;
  private host: OffPageHost | null = null;
  private handle: DetachedRouteHandle | null = null;
  private readonly _active = signal(false);
  readonly active = this._active.asReadonly();
  /** The player closes because another one opens: the queue its launcher prepared stays. */
  replaced = false;

  mount(slot: ViewContainerRef): void {
    this.slot = slot;
  }

  /** The disposer only clears its own registration. */
  attach(host: OffPageHost): () => void {
    this.host = host;
    return () => {
      if (this.host === host) this.host = null;
    };
  }

  keeps(): boolean {
    return !!this.slot && !!this.host?.outlivesPage();
  }

  fileId(): number {
    return this.host?.fileId() ?? 0;
  }

  hold(handle: DetachedRouteHandle): void {
    this.handle = handle;
    this.slot!.insert(viewOf(handle).hostView);
    this._active.set(true);
    this.host?.left();
  }

  /** Whether `route` opens what plays here; a party's link loads its own. */
  holds(route: ActivatedRouteSnapshot): boolean {
    return !!this.handle && +route.params['mediaFileId'] === this.fileId() && !route.queryParams['party'];
  }

  held(): DetachedRouteHandle | null {
    return this.handle;
  }

  /** The router takes the view back. */
  release(): void {
    if (!this.handle) return;
    this.slot!.detach(this.slot!.indexOf(viewOf(this.handle).hostView));
    this.handle = null;
    this._active.set(false);
    this.host?.shown();
  }

  close(replaced = false): void {
    const handle = this.handle;
    if (!handle) return;
    this.handle = null;
    this.replaced = replaced;
    viewOf(handle).destroy();
    this.replaced = false;
    this._active.set(false);
  }
}

/** DetachedRouteHandle is opaque; its component is the only way to its view. */
function viewOf(handle: DetachedRouteHandle) {
  return (handle as unknown as { componentRef: ComponentRef<unknown> }).componentRef;
}

/** Last guard of every player route: one video plays at a time, so another title closes the one left playing. */
export const offPagePlayerGuard: CanActivateFn = (route) => {
  const offPage = inject(OffPagePlayer);
  // Live TV has no queue of its own to keep.
  if (!offPage.holds(route)) offPage.close(!!route.data['player']);
  return true;
};
