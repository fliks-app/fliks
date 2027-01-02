import {
  Component, signal, inject, ElementRef, viewChild, afterNextRender,
} from '@angular/core';
import { DatePipe, NgClass } from '@angular/common';
import { TvSelectDirective } from '../../../shared/directives/tv-select.directive';
import { FormsModule } from '@angular/forms';
import { HttpClient } from '@angular/common/http';
import { TranslatePipe } from '@ngx-translate/core';
import { firstValueFrom } from 'rxjs';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { visiblePoll } from '../../../core/utils/visible-poll';

@Component({
  selector: 'app-system-logs',
  imports: [TvSelectDirective, TranslatePipe, DatePipe, NgClass, FormsModule],
  templateUrl: './logs.html',
  host: { '(window:resize)': 'fit()' },
})
export class SystemLogsComponent {
  private readonly http = inject(HttpClient);

  readonly logs = signal<{ timestamp: string; level: string; context: string; message: string }[]>([]);
  readonly loading = signal(false);
  readonly logLevel = signal('');
  readonly logSearch = signal('');
  readonly height = signal<number | null>(null);
  private readonly box = viewChild.required<ElementRef<HTMLElement>>('box');
  constructor() {
    afterNextRender(() => this.fit());
    visiblePoll(5_000, 0).pipe(takeUntilDestroyed()).subscribe(() => void this.load());
  }

  // Fill the viewport below the table, minus <main>'s bottom padding, so the page itself never scrolls.
  fit() {
    const el = this.box().nativeElement;
    const pad = parseFloat(getComputedStyle(el.closest('main') ?? el).paddingBottom) || 0;
    this.height.set(window.innerHeight - el.getBoundingClientRect().top - window.scrollY - pad);
  }

  async load() {
    this.loading.set(true);
    try {
      const params: Record<string, string> = { limit: '200' };
      if (this.logLevel()) params['level'] = this.logLevel();
      if (this.logSearch()) params['q'] = this.logSearch();
      this.logs.set(await firstValueFrom(this.http.get<any[]>('/api/system/logs', { params })));
    } finally { this.loading.set(false); }
  }
}
