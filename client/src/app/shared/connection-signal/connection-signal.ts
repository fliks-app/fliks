import { Component, computed, effect, inject, signal, untracked } from '@angular/core';
import { Router } from '@angular/router';
import { TranslatePipe } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { NavbarService } from '../../core/services/navbar.service';
import { NetworkService } from '../../core/services/network.service';
import { ServerConfigService } from '../../core/services/server-config.service';
import { SseService } from '../../core/services/sse.service';
import { BottomSheetComponent } from '../components/bottom-sheet';
import { icons } from '../icons';
import { ConnectionSignalService } from './connection-signal.service';

/** Past this the dial has settled either way, so Retry is offered again. */
const RETRY_MS = 10_000;

/** The strip at the top of the page and the connection sheet. */
@Component({
  selector: 'app-connection-signal',
  imports: [TranslatePipe, LucideDynamicIcon, BottomSheetComponent],
  templateUrl: './connection-signal.html',
})
export class ConnectionSignalComponent {
  protected readonly icons = icons;
  protected readonly connection = inject(ConnectionSignalService);
  protected readonly network = inject(NetworkService);
  protected readonly navbar = inject(NavbarService);
  /** Under the phone navbar; on the line of the desktop and TV bar, whose middle is empty. */
  protected readonly top = computed(() => `calc(env(safe-area-inset-top, 0px) + ${this.navbar.railDocked() ? '1rem' : '4.75rem'})`);
  private readonly sse = inject(SseService);
  private readonly router = inject(Router);
  protected readonly canChangeServer = inject(ServerConfigService).canChangeServer;

  protected readonly retrying = signal(false);

  private readonly retried = effect(() => {
    if (!this.connection.copy()) untracked(() => this.retrying.set(false));
  });

  protected retry(): void {
    this.retrying.set(true);
    this.sse.reconnect();
    setTimeout(() => this.retrying.set(false), RETRY_MS);
  }

  protected changeServer(): void {
    this.connection.sheetOpen.set(false);
    void this.router.navigate(['/setup']);
  }
}
