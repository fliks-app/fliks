import { Injectable, Signal, computed, inject, linkedSignal, untracked } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { NavigationEnd, Router } from '@angular/router';
import { distinctUntilChanged, filter, map, scan } from 'rxjs';
import { NetworkService } from './network.service';
import { TvService } from './tv.service';

/** The app without its server: Home and Library show what plays here and the menus that need it leave. */
@Injectable({ providedIn: 'root' })
export class OfflineViewService {
  private readonly network = inject(NetworkService);
  private readonly tv = inject(TvService);

  /** Never on TV, which keeps no downloads. */
  readonly active = computed(() => !this.tv.isTv() && this.network.reach() !== 'online');
  private readonly everything = linkedSignal({ source: this.active, computation: () => false });
  /** Bumps on each change of page; a query written by the page itself is not one. */
  private readonly entry = toSignal(
    inject(Router).events.pipe(
      filter((e) => e instanceof NavigationEnd),
      map((e) => e.urlAfterRedirects.split('?')[0]),
      distinctUntilChanged(),
      scan((n) => n + 1, 0),
    ),
    { initialValue: 0 },
  );

  /** Whether a page draws from the downloads. One already showing content keeps it through a lost server until the next entry. */
  pageView(hasContent: () => boolean): Signal<boolean> {
    return linkedSignal<{ away: boolean; chosen: boolean; entry: number }, boolean>({
      source: () => ({
        away: this.active() && !this.everything(),
        chosen: this.network.reach() === 'offline_mode',
        entry: this.entry(),
      }),
      computation: ({ away, chosen, entry }, previous) =>
        away && (chosen || !previous || previous.value || previous.source.entry !== entry || !untracked(hasContent)),
    });
  }

  /** The viewer asks for what else is cached, until the server is back. */
  showEverything(): void {
    this.everything.set(true);
  }
}
