import { Component, OnInit, inject, signal } from '@angular/core';
import { RouterLink } from '@angular/router';
import { TranslatePipe } from '@ngx-translate/core';
import { LocaleDatePipe } from '../../../core/pipes/locale-date.pipe';
import { SystemChecksApiService } from '../../../core/services/api/system-checks-api.service';

const KNOWN_CODES = new Set([
  'plugin_failed',
  'plugin_degraded',
  'library_unmounted',
  'library_read_only',
  'space_low',
  'conf_volatile',
  'data_volatile',
  'job_failed',
  'accounts_differ_by_case',
  'tasks_paused',
  'update_available',
  'backup_stale',
  'playback_device_struggling',
]);

@Component({
  selector: 'app-needs-attention',
  imports: [RouterLink, TranslatePipe, LocaleDatePipe],
  templateUrl: './needs-attention.html',
})
export class NeedsAttentionComponent implements OnInit {
  private readonly api = inject(SystemChecksApiService);
  readonly report = this.api.report;
  readonly running = signal(false);

  async ngOnInit() {
    try {
      await this.api.get();
    } catch {
      // handled by global interceptor
    }
  }

  async run() {
    this.running.set(true);
    try {
      await this.api.run();
    } catch {
      // handled by global interceptor
    } finally {
      this.running.set(false);
    }
  }

  textKey(code: string): string {
    return KNOWN_CODES.has(code) ? `system.checks.${code}` : 'system.checks.unknown';
  }
}
