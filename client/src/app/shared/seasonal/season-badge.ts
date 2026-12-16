import { Component, inject } from '@angular/core';
import { SeasonalService } from './seasonal.service';

/** The holiday accessory worn by the logo; the caller places it over the logo's corner. */
@Component({
  selector: 'app-season-badge',
  templateUrl: './season-badge.html',
  host: { class: 'pointer-events-none', 'aria-hidden': 'true' },
})
export class SeasonBadgeComponent {
  protected readonly season = inject(SeasonalService).season;
}
