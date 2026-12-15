import { Component, inject } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { FormsModule } from '@angular/forms';
import { ActivatedRoute, ParamMap, Router } from '@angular/router';
import { TranslatePipe } from '@ngx-translate/core';
import { map } from 'rxjs';
import { PROBLEM_STATUS_FILTERS, ProblemStatusFilter } from '../../core/services/api/problems.service';
import { TvSelectDirective } from '../../shared/directives/tv-select.directive';
import { ProblemsListComponent } from './problems-list/problems-list';

/** `?status=` filter; absent means open reports, `all` means every status. */
function statusOf(q: ParamMap): ProblemStatusFilter | '' {
  const status = q.get('status');
  if (status === 'all') return '';
  return PROBLEM_STATUS_FILTERS.find((s) => s === status) ?? 'active';
}

@Component({
  selector: 'app-problems',
  imports: [FormsModule, TranslatePipe, TvSelectDirective, ProblemsListComponent],
  templateUrl: './problems.html',
})
export class ProblemsComponent {
  private readonly route = inject(ActivatedRoute);
  private readonly router = inject(Router);

  readonly status = toSignal(this.route.queryParamMap.pipe(map(statusOf)), {
    initialValue: statusOf(this.route.snapshot.queryParamMap),
  });

  onStatusChange(value: ProblemStatusFilter | '') {
    void this.router.navigate([], { queryParams: { status: value || 'all' }, replaceUrl: true });
  }
}
