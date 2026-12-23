import { Injectable, computed, inject, linkedSignal } from '@angular/core';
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
  /** Pages draw from the downloads until the viewer asks for what else is cached. */
  readonly deviceOnly = computed(() => this.active() && !this.everything());

  showEverything(): void {
    this.everything.set(true);
  }
}
