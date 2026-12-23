import { Component, computed, inject } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { NetworkService } from '../../core/services/network.service';
import { icons } from '../icons';
import { ConnectionSignalService, REACH_LABELS } from './connection-signal.service';

/** The lasting mark of a lost server, in the top bar; opens the connection sheet. */
@Component({
  selector: 'app-connection-chip',
  imports: [TranslatePipe, LucideDynamicIcon],
  templateUrl: './connection-chip.html',
})
export class ConnectionChipComponent {
  protected readonly icons = icons;
  protected readonly connection = inject(ConnectionSignalService);
  private readonly network = inject(NetworkService);
  protected readonly label = computed(() => {
    const reach = this.network.reach();
    return reach === 'online' ? '' : REACH_LABELS[reach];
  });
}
