import { Component, output } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';

/** The "search unavailable, retry" line shown when a provider failed and no hit came back. */
@Component({
  selector: 'app-search-unavailable',
  imports: [TranslatePipe],
  templateUrl: './search-unavailable.html',
})
export class SearchUnavailableComponent {
  readonly retry = output<void>();
}
