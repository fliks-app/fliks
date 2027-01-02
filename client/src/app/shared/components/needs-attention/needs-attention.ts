import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../icons';
import { Component, OnInit, inject, signal } from '@angular/core';
import { RouterLink } from '@angular/router';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { LocaleDatePipe } from '../../../core/pipes/locale-date.pipe';
import { SystemChecksApiService, type SystemCheck } from '../../../core/services/api/system-checks-api.service';
import { parseDeviceLabel } from '../../../core/utils/format-device-label';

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
  imports: [RouterLink, TranslatePipe, LocaleDatePipe, LucideDynamicIcon],
  templateUrl: './needs-attention.html',
})
export class NeedsAttentionComponent implements OnInit {
  protected readonly icons = icons;
  private readonly api = inject(SystemChecksApiService);
  private readonly translate = inject(TranslateService);
  readonly report = this.api.report;
  readonly running = signal(false);

  ngOnInit() {
    void this.refresh();
  }

  /** Re-reads the checks; a parent that reloads its own data calls this instead of fetching them itself. */
  async refresh() {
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

  /** The struggling-device check carries a raw device and verdict; both are shown translated. */
  params(c: SystemCheck): SystemCheck['params'] {
    if (c.code !== 'playback_device_struggling') return c.params;
    const raw = String(c.params['device']);
    const label = parseDeviceLabel(raw, (c.params['systemName'] as string | null) ?? null);
    return {
      ...c.params,
      device: label ? this.translate.instant(label.key, label.params) : raw,
      verdict: this.translate.instant(`qoe.verdict.${c.params['verdict']}`),
    };
  }

  /** A plugin words its own issue: `textKey` names an entry of its i18n. */
  textKey(c: SystemCheck): string {
    if (c.code === 'plugin_issue') return String(c.params['textKey']);
    return KNOWN_CODES.has(c.code) ? `system.checks.${c.code}` : 'system.checks.unknown';
  }
}
