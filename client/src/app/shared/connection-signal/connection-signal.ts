import { Component, computed, effect, inject, signal, untracked } from '@angular/core';
import { Router } from '@angular/router';
import { TranslatePipe } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { NetworkService } from '../../core/services/network.service';
import { ServerConfigService } from '../../core/services/server-config.service';
import { SseService } from '../../core/services/sse.service';
import { BottomSheetComponent } from '../components/bottom-sheet';
import { icons } from '../icons';
import { ConnectionSignalService, REACH_LABELS } from './connection-signal.service';

/** Past this the dial has settled either way, so Retry is offered again. */
const RETRY_MS = 10_000;

/** The strip under the top bar and the connection sheet. */
@Component({
  selector: 'app-connection-signal',
  imports: [TranslatePipe, LucideDynamicIcon, BottomSheetComponent],
  templateUrl: './connection-signal.html',
})
export class ConnectionSignalComponent {
  protected readonly icons = icons;
  protected readonly connection = inject(ConnectionSignalService);
  protected readonly network = inject(NetworkService);
  private readonly sse = inject(SseService);
  private readonly router = inject(Router);
  protected readonly canChangeServer = inject(ServerConfigService).isNative;

  protected readonly label = computed(() => {
    const reach = this.network.reach();
    return reach === 'online' ? 'connectivity.back_online' : REACH_LABELS[reach];
  });
  protected readonly retrying = signal(false);

  private readonly retried = effect(() => {
    if (this.sse.connected()) untracked(() => this.retrying.set(false));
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
