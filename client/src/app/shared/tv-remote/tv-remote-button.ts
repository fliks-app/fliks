import { Component, inject } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import { TvRemoteService } from '../../core/services/tv-remote.service';

/** Top-bar trigger of the remote, there only while a TV of the account is in use. */
@Component({
  selector: 'app-tv-remote-button',
  imports: [TranslatePipe],
  styles: [':host { display: contents; }'],
  templateUrl: './tv-remote-button.html',
})
export class TvRemoteButtonComponent {
  protected readonly tvRemote = inject(TvRemoteService);
}
