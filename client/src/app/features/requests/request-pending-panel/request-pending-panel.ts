import { NgTemplateOutlet } from '@angular/common';
import { Component, input, output, type TemplateRef } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import type { FliksRequestRow } from '../../../core/services/api/requests.service';
import { TvRowDirective } from '../../../shared/directives/tv-row.directive';
import { RequestRequestersComponent } from '../request-requesters/request-requesters.component';

/** A title's pending requests with the manager's approve, edit and decline; `details` adds the kind's own lines per row. */
@Component({
  selector: 'app-request-pending-panel',
  imports: [NgTemplateOutlet, TranslatePipe, TvRowDirective, RequestRequestersComponent],
  templateUrl: './request-pending-panel.html',
})
export class RequestPendingPanelComponent {
  readonly rows = input.required<FliksRequestRow[]>();
  readonly busyId = input<number | null>(null);
  readonly details = input<TemplateRef<{ $implicit: FliksRequestRow }> | null>(null);
  readonly approve = output<number>();
  readonly edit = output<FliksRequestRow>();
  readonly decline = output<number>();
}
