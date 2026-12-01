import { Component, computed, inject } from '@angular/core';
import { SERVER_SINCE, ServerVersionService } from '../../core/services/server-version.service';
import { RouterLink, RouterLinkActive, RouterOutlet } from '@angular/router';
import { TranslatePipe } from '@ngx-translate/core';

@Component({
  selector: 'app-system',
  imports: [TranslatePipe, RouterLink, RouterLinkActive, RouterOutlet],
  templateUrl: './system.html',
})
export class SystemComponent {
  protected readonly tasksSupported = computed(() => inject(ServerVersionService).supports(SERVER_SINCE.tasks));
}
