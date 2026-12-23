import { Component, inject } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../icons';
import { ConnectionSignalService } from './connection-signal.service';

/** The lasting mark of a lost server, in the top bar; opens the connection sheet. */
@Component({
  selector: 'app-connection-chip',
  imports: [TranslatePipe, LucideDynamicIcon],
  templateUrl: './connection-chip.html',
})
export class ConnectionChipComponent {
  protected readonly icons = icons;
  protected readonly connection = inject(ConnectionSignalService);
}
