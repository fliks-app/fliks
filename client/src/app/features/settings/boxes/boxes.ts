import { DatePipe } from '@angular/common';
import { Component, OnInit, inject, signal } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import { Box, BoxHealth, BoxesApiService } from '../../../core/services/api/boxes-api.service';
import { LoadFailedComponent } from '../../../shared/components/load-failed/load-failed';

interface Warning {
  key: string;
  params?: Record<string, unknown>;
}

const LOW_BATTERY = 20;

const REASONS = ['app', 'storage', 'network', 'source', 'server'];

/** Why an update was undone, as a translation key; a code this server does not know is "other". */
export function reasonKey(code: string): string {
  return `boxes.reason.${REASONS.includes(code) ? code : 'other'}`;
}

/** The problems a box reports, as translation keys; none means all is well. */
export function boxWarnings(h: BoxHealth): Warning[] {
  const out: Warning[] = [];
  if (h.update === 'available') out.push({ key: 'boxes.update_available' });
  if (h.update === 'returned') out.push({ key: 'boxes.update_returned' });
  if (h.power) out.push({ key: 'boxes.weak_power' });
  if (h.card === 'worn') out.push({ key: 'boxes.card_worn' });
  if (h.card === 'readonly') out.push({ key: 'boxes.card_readonly' });
  if (h.diskFull) out.push({ key: 'boxes.disk_full' });
  if (h.remoteBattery !== undefined && h.remoteBattery <= LOW_BATTERY) {
    out.push({ key: 'boxes.remote_battery', params: { percent: h.remoteBattery } });
  }
  return out;
}

/** The TV boxes of the server: state only, never what is watched. */
@Component({
  selector: 'app-boxes-settings',
  imports: [DatePipe, TranslatePipe, LoadFailedComponent],
  templateUrl: './boxes.html',
})
export class BoxesSettingsComponent implements OnInit {
  private readonly api = inject(BoxesApiService);

  readonly boxes = signal<Box[] | null>(null);
  readonly failed = signal(false);
  readonly warnings = boxWarnings;
  readonly reason = reasonKey;

  ngOnInit(): void {
    void this.load();
  }

  async load(): Promise<void> {
    this.failed.set(false);
    try {
      this.boxes.set(await this.api.list());
    } catch {
      this.failed.set(true);
    }
  }
}
